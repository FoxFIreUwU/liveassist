//! Сторожевой таймер: интерфейс (главное окно) раз в 3 секунды говорит «я жив».
//! Если сигналов нет больше 20 секунд, а окно открыто и не свёрнуто, значит интерфейс завис.
//! Тогда Rust открывает отдельное окно «Программа не отвечает» (`frontend/crash.html`) с грустным лисом.
//! Окно живёт в своей веб-странице, поэтому показывается, даже когда главное окно намертво повисло.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

/// Время последнего сигнала в мс. 0 — сторож выключен (ещё не было сигнала или страницу перезагружают).
static LAST: AtomicU64 = AtomicU64::new(0);
/// Окно «не отвечает» уже показано (чтобы не открывать второе).
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Пропала связь с чатом Twitch/YouTube (см. `link_alert`): значок мигает так же, как при зависании.
static LINK_DOWN: AtomicBool = AtomicBool::new(false);
/// Поток мигания уже запущен (второй не нужен: обе причины делят один).
static BLINKING: AtomicBool = AtomicBool::new(false);
const LIMIT_MS: u64 = 20_000;
const CHECK_EVERY: Duration = Duration::from_secs(3);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(1)
        .max(1)
}

/// Интерфейс: «я жив».
#[tauri::command]
pub fn watchdog_ping() {
    LAST.store(now_ms(), Ordering::Relaxed);
}

/// Интерфейс закрывается или перезагружается штатно: сторож выключаем, чтобы пауза не сочлась зависанием.
#[tauri::command]
pub fn watchdog_disarm() {
    LAST.store(0, Ordering::Relaxed);
}

/// Кнопка «Подождать» в окне «не отвечает».
#[tauri::command]
pub fn watchdog_close_notice(app: AppHandle) {
    if let Some(w) = app.get_window("crash") {
        let _ = w.close();
    }
}

/// Кнопка «Закрыть программу» в окне «не отвечает».
#[tauri::command]
pub fn watchdog_quit(app: AppHandle) {
    crate::crash_note("пользователь закрыл зависшую программу");
    app.exit(1);
}

fn show_notice(app: &AppHandle) {
    if app.get_window("crash").is_some() {
        return;
    }
    crate::crash_note("интерфейс не отвечает больше 20 секунд");
    let built = tauri::WindowBuilder::new(app, "crash", tauri::WindowUrl::App("crash.html".into()))
        .title("Live Assist — не отвечает")
        .inner_size(460.0, 440.0)
        .resizable(false)
        .decorations(false)
        .center()
        .always_on_top(true)
        .build();
    if let Err(e) = built {
        eprintln!("не удалось открыть окно сбоя: {}", e);
    }
}

/// Связь с чатом потеряна (`true`) или вернулась (`false`): включает и выключает мигание значка.
pub fn link_alert(app: &AppHandle, on: bool) {
    LINK_DOWN.store(on, Ordering::Relaxed);
    if on {
        blink(app.clone());
    }
}

/// Пока программа не отвечает или нет связи с чатом, значок в панели задач мигает: обычный ⇄ красный (`icons/128x128-error.png`).
fn blink(app: AppHandle) {
    if BLINKING.swap(true, Ordering::SeqCst) {
        return; // уже мигает
    }
    let _ = std::thread::Builder::new()
        .name("watchdog-blink".into())
        .spawn(move || {
            let normal: &[u8] = include_bytes!("../icons/128x128.png");
            let error: &[u8] = include_bytes!("../icons/128x128-error.png");
            let mut red = false;
            while SHOWN.load(Ordering::Relaxed) || LINK_DOWN.load(Ordering::Relaxed) {
                red = !red;
                if let Some(w) = app.get_window("main") {
                    let _ = w.set_icon(tauri::Icon::Raw(if red { error } else { normal }.to_vec()));
                }
                std::thread::sleep(Duration::from_millis(600));
            }
            if let Some(w) = app.get_window("main") {
                let _ = w.set_icon(tauri::Icon::Raw(normal.to_vec()));
            }
            BLINKING.store(false, Ordering::SeqCst);
        });
}

/// Запускается один раз при старте программы.
pub fn start(app: AppHandle) {
    let _ = std::thread::Builder::new()
        .name("watchdog".into())
        .spawn(move || loop {
            std::thread::sleep(CHECK_EVERY);
            let last = LAST.load(Ordering::Relaxed);
            if last == 0 {
                continue;
            }
            let main = match app.get_window("main") {
                Some(w) => w,
                None => continue,
            };
            // Окно спрятано (в трей) или свёрнуто — браузер сам замедляет таймеры, это не зависание.
            let active =
                main.is_visible().unwrap_or(false) && !main.is_minimized().unwrap_or(false);
            if !active {
                LAST.store(now_ms(), Ordering::Relaxed);
                continue;
            }
            let silent = now_ms().saturating_sub(last);
            if silent > LIMIT_MS {
                if !SHOWN.swap(true, Ordering::Relaxed) {
                    show_notice(&app);
                    blink(app.clone());
                }
            } else if SHOWN.swap(false, Ordering::Relaxed) {
                // Интерфейс ожил сам — окно «не отвечает» больше не нужно.
                if let Some(w) = app.get_window("crash") {
                    let _ = w.close();
                }
            }
        });
}
