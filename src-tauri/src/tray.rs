use bypass_core::config::Mode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const MAIN: &str = "main";
pub const MINI: &str = "mini";

/// Одинаковые для всех окон: WebView2 требует общий набор аргументов для окон с одним профилем.
#[cfg(windows)]
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --no-proxy-server";

/// Окна создаются по требованию и уничтожаются при закрытии: пока окна нет, WebView2 не занимает память
/// (в трее остаётся только процесс на Rust).
static MINI_PENDING_SHOW: AtomicBool = AtomicBool::new(false);
static MINI_SHOWN_MS: AtomicU64 = AtomicU64::new(0);

/// When the mini window last hid itself. Clicking the tray icon first blurs (= hides) the mini window and only then
/// delivers the click; without this guard that click would immediately re-open it.
static LAST_HIDE_MS: AtomicU64 = AtomicU64::new(0);

/// true: the popup sits above the tray icon (bottom edge fixed, it grows upwards); false: below it.
static ANCHOR_BOTTOM: AtomicBool = AtomicBool::new(true);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn note_mini_hidden() {
    LAST_HIDE_MS.store(now_ms(), Ordering::Relaxed);
}

/// Главное окно (без системной рамки). `visible = false` — создать скрытым.
pub fn create_main(app: &AppHandle, visible: bool) -> tauri::Result<WebviewWindow> {
    let b = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("BypassHub")
        .inner_size(1000.0, 700.0)
        .min_inner_size(860.0, 580.0)
        .decorations(false)
        .center()
        .visible(visible);
    #[cfg(windows)]
    let b = b.additional_browser_args(BROWSER_ARGS);
    b.build()
}

/// Показать главное окно; если его закрыли (и webview выгружен) — создать заново.
/// Создание окна идёт из фоновой задачи: из обработчика событий на Windows оно может зависнуть.
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        match create_main(&app, true) {
            Ok(w) => {
                let _ = w.set_focus();
            }
            Err(e) => tracing::error!("не удалось создать главное окно: {e}"),
        }
    });
}

/// Закрыть (уничтожить) всплывающее окно у трея, если оно есть.
pub fn hide_mini(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MINI) {
        MINI_PENDING_SHOW.store(false, Ordering::Relaxed);
        let _ = w.destroy();
        note_mini_hidden();
    }
}

/// Мини-окно потеряло фокус → закрываем. Но не раньше, чем оно показано (WebView2 при создании сам дёргает
/// фокус, и скрытое окно получало «потерю фокуса» ещё до показа), и не в первые мгновения после показа.
pub fn on_mini_blur(w: &tauri::Window) {
    let shown = MINI_SHOWN_MS.load(Ordering::Relaxed);
    if MINI_PENDING_SHOW.load(Ordering::Relaxed) || shown == 0 || now_ms().saturating_sub(shown) < 500 {
        return;
    }
    let _ = w.destroy();
    note_mini_hidden();
}

fn reveal_mini(w: &WebviewWindow) {
    if MINI_PENDING_SHOW.swap(false, Ordering::Relaxed) {
        MINI_SHOWN_MS.store(now_ms(), Ordering::Relaxed);
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Put the popup next to the tray icon, above it when the icon is in the lower half of the screen, clamped to the monitor.
fn place_near(w: &WebviewWindow, click: PhysicalPosition<f64>) {
    let size = w.outer_size().unwrap_or(PhysicalSize::new(320, 430));
    let (cw, ch) = (size.width as f64, size.height as f64);
    let margin = 12.0;
    let monitors = w.available_monitors().unwrap_or_default();
    let found = monitors.iter().find(|m| {
        let (p, s) = (m.position(), m.size());
        click.x >= p.x as f64 && click.x < p.x as f64 + s.width as f64 && click.y >= p.y as f64 && click.y < p.y as f64 + s.height as f64
    });
    let (mx, my, mw, mh) = match found {
        Some(m) => (m.position().x as f64, m.position().y as f64, m.size().width as f64, m.size().height as f64),
        None => (0.0, 0.0, 1920.0, 1080.0),
    };
    let x = (click.x - cw / 2.0).clamp(mx + margin, (mx + mw - cw - margin).max(mx + margin));
    let above = click.y > my + mh / 2.0;
    ANCHOR_BOTTOM.store(above, Ordering::Relaxed);
    let y = if above { click.y - ch - margin } else { click.y + margin };
    let y = y.clamp(my + margin, (my + mh - ch - margin).max(my + margin));
    let _ = w.set_position(PhysicalPosition::new(x as i32, y as i32));
}

/// The popup's content height changes (error banner, no-key hints…): resize the window to fit and keep the edge that
/// faces the taskbar where it is, so it never slides under the taskbar.
pub fn fit_mini(app: &AppHandle, height_logical: f64) {
    let Some(w) = app.get_webview_window(MINI) else { return };
    if let (Ok(pos), Ok(size)) = (w.outer_position(), w.outer_size()) {
        let scale = w.scale_factor().unwrap_or(1.0);
        let h = height_logical.clamp(260.0, 640.0);
        let (new_h, old_h) = ((h * scale).round() as i32, size.height as i32);
        if (new_h - old_h).abs() >= 2 {
            let _ = w.set_size(LogicalSize::new(320.0, h));
            if ANCHOR_BOTTOM.load(Ordering::Relaxed) {
                let _ = w.set_position(PhysicalPosition::new(pos.x, pos.y + old_h - new_h));
            }
        }
    }
    // Первая подгонка = содержимое отрисовано: только теперь показываем окно (без белой вспышки).
    reveal_mini(&w);
}

fn create_mini(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let b = WebviewWindowBuilder::new(app, MINI, WebviewUrl::App("mini.html".into()))
        .title("BypassHub")
        .inner_size(320.0, 430.0)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(true)
        .visible(false);
    #[cfg(windows)]
    let b = b.additional_browser_args(BROWSER_ARGS);
    b.build()
}

pub fn toggle_mini(app: &AppHandle, click: PhysicalPosition<f64>) {
    if app.get_webview_window(MINI).is_some() {
        hide_mini(app);
        return;
    }
    if now_ms().saturating_sub(LAST_HIDE_MS.load(Ordering::Relaxed)) < 300 {
        return; // этот самый клик только что закрыл окно, отняв у него фокус
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        MINI_SHOWN_MS.store(0, Ordering::Relaxed);
        MINI_PENDING_SHOW.store(true, Ordering::Relaxed); // до создания: страница может запросить показ раньше, чем build() вернётся
        // Старое окно с этим именем могло ещё не успеть уничтожиться — пробуем несколько раз.
        let mut created = create_mini(&app);
        for _ in 0..10 {
            if created.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
            created = create_mini(&app);
        }
        let w = match created {
            Ok(w) => w,
            Err(e) => {
                MINI_PENDING_SHOW.store(false, Ordering::Relaxed);
                tracing::error!("не удалось создать мини-окно: {e}");
                return;
            }
        };
        place_near(&w, click);
        // Страница обычно сама просит показать окно (fit_mini); если нет — показываем через 1,5 с.
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        reveal_mini(&w);
    });
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Открыть", true, None::<&str>)?;
    let off = MenuItem::with_id(app, "mode-off", "Выкл", true, None::<&str>)?;
    let zapret = MenuItem::with_id(app, "mode-zapret", "Zapret", true, None::<&str>)?;
    let vpn = MenuItem::with_id(app, "mode-vpn", "VPN", true, None::<&str>)?;
    let hybrid = MenuItem::with_id(app, "mode-hybrid", "Гибрид (Zapret + VPN для игр)", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &sep1, &off, &zapret, &vpn, &hybrid, &sep2, &quit])?;

    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().expect("window icon").clone())
        .tooltip("BypassHub")
        .menu(&menu)
        // Left click = mini popup, right click = this menu.
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, position, .. } => {
                toggle_mini(tray.app_handle(), position);
            }
            TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => {
                hide_mini(tray.app_handle());
                show_main(tray.app_handle());
            }
            _ => {}
        })
        .on_menu_event(|app, event| {
            let mode = match event.id.as_ref() {
                "open" => return show_main(app),
                "quit" => return app.exit(0),
                "mode-off" => Mode::Off,
                "mode-zapret" => Mode::Zapret,
                "mode-vpn" => Mode::Vpn,
                "mode-hybrid" => Mode::Hybrid,
                _ => return,
            };
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = crate::commands::apply_mode_prompted(&handle, mode, true).await {
                    tracing::error!("tray: apply_mode failed: {err}");
                }
            });
        })
        .build(app)?;
    Ok(())
}
