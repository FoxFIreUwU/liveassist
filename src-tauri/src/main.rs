// Точка входа StreamAssist. Здесь только сборка приложения и регистрация команд.
// Вся логика живёт в модулях ниже — по одному на раздел фронтенда.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auction;
mod safe;
mod watchdog;
mod chat;
mod config;
mod connections;
mod dash;
mod diag;
mod events;
mod flows;
mod history;
mod memealerts;
mod memecoins;
mod migrate;
mod mixer;
mod music;
mod netwatch;
mod popout;
mod rewards_draft;
mod songreq;
mod server;
mod state;
mod vrwidget;

use std::sync::{Arc, Mutex};
use tauri::{Manager, RunEvent};

use crate::server::ServerInfo;
use crate::dash::DashLayout;
use crate::events::{EventItem, Totals};
use crate::state::{AppState, SharedState, UiFlags};

// ---------- Команды, которые вызывает интерфейс (через frontend/js/api.js) ----------

/// Адрес локального сервера для OBS: реальный порт или причина, почему сервер не запустился.
#[tauri::command]
fn get_server_info(state: tauri::State<'_, SharedState>) -> ServerInfo {
    state.server_info()
}

/// Окно программы передаёт сюда сцены (после «Сохранить» и при запуске): страницы оверлея в OBS
/// обновляются сами, ссылка остаётся прежней. Сейчас в оверлей попадают «Чат» и «Плеер».
#[tauri::command]
fn overlay_publish(
    state: tauri::State<'_, SharedState>,
    scenes: serde_json::Value,
) -> Result<(), String> {
    let parsed = server::scene::parse_scenes(&scenes)?;
    state.overlay.set_scenes(parsed);
    // в сцене мог появиться или исчезнуть виджет «Плеер» с живым визуализатором
    state.music.refresh_capture();
    Ok(())
}

/// Сколько страниц оверлея сейчас открыто (источники в OBS и вкладки браузера).
#[tauri::command]
fn obs_clients(state: tauri::State<'_, SharedState>) -> usize {
    state.overlay.clients()
}

/// Кнопка «–» в заголовке окна.
#[tauri::command]
fn win_minimize(window: tauri::Window) -> Result<(), String> {
    window
        .minimize()
        .map_err(|e| format!("Не удалось свернуть окно: {}", e))
}

/// Кнопка «□» в заголовке окна: развернуть / вернуть прежний размер.
#[tauri::command]
fn win_toggle_maximize(window: tauri::Window) -> Result<(), String> {
    let maximized = window
        .is_maximized()
        .map_err(|e| format!("Не удалось узнать состояние окна: {}", e))?;
    let result = if maximized {
        window.unmaximize()
    } else {
        window.maximize()
    };
    result.map_err(|e| format!("Не удалось изменить размер окна: {}", e))
}

/// Кнопка «✕»: в главном окне — останавливаем фоновые потоки и выходим из программы;
/// во вынесенном окне (например, «Окно стримера») закрывается только оно само.
#[tauri::command]
fn win_close(app: tauri::AppHandle, window: tauri::Window) {
    if window.label() != "main" {
        let _ = window.close();
        return;
    }
    app.state::<SharedState>().shutdown();
    app.exit(0);
}

/// Кнопка «на весь экран» во вынесенном окне: включить / выключить полноэкранный режим.
#[tauri::command]
fn win_toggle_fullscreen(window: tauri::Window) -> Result<bool, String> {
    let full = window
        .is_fullscreen()
        .map_err(|e| format!("Не удалось узнать состояние окна: {}", e))?;
    window
        .set_fullscreen(!full)
        .map_err(|e| format!("Не удалось переключить полный экран: {}", e))?;
    Ok(!full)
}

/// Esc во вынесенном окне: выйти из полного экрана (если окно не на весь экран — ничего не делает).
#[tauri::command]
fn win_exit_fullscreen(window: tauri::Window) {
    if window.is_fullscreen().unwrap_or(false) {
        let _ = window.set_fullscreen(false);
    }
}

// ---------- Окно стримера (пункт 3.5) ----------

/// Раскладка окна стримера и признак «уже сохранена на диске» (по нему интерфейс решает,
/// переносить ли старую раскладку из `localStorage`).
#[derive(serde::Serialize)]
struct DashLayoutReply {
    layout: DashLayout,
    saved: bool,
}

#[tauri::command]
fn dash_layout_get(state: tauri::State<'_, SharedState>) -> DashLayoutReply {
    let (layout, saved) = dash::load(&state.data_dir);
    DashLayoutReply { layout, saved }
}

/// «Применить изменения»: проверяет раскладку, пишет на диск и возвращает то, что реально сохранено.
#[tauri::command]
fn dash_layout_save(
    state: tauri::State<'_, SharedState>,
    layout: serde_json::Value,
) -> Result<DashLayout, String> {
    let layout = DashLayout::from_value(&layout)?;
    dash::save(&state.data_dir, &layout)?;
    Ok(layout)
}

/// Текущие быстрые переключатели (чтобы только что открытое окно блока показало верное состояние).
#[tauri::command]
fn ui_flags_get(state: tauri::State<'_, SharedState>) -> UiFlags {
    *state.lock_ui()
}

/// Оповещает все окна программы об изменении переключателей.
fn announce_flags(app: &tauri::AppHandle, flags: UiFlags) {
    let _ = app.emit_all("ui-flags", flags);
}

/// Состояние «Аукциона» и «Колеса фортуны» для виджетов в OBS (JSON от окна программы). Проверяется, что это
/// объект и что он не больше 64 КБ: в оверлей уходит уже перекодированный JSON, а не присланная строка.
#[tauri::command]
fn overlay_set_inter(state: tauri::State<'_, SharedState>, json: String) -> Result<(), String> {
    if json.len() > 64 * 1024 {
        return Err("слишком большое состояние".into());
    }
    let v: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if !v.is_object() {
        return Err("ожидался объект".into());
    }
    state.overlay.set_inter(v.to_string());
    Ok(())
}

/// «Скрыть оверлей»: сразу доходит до всех страниц в OBS.
#[tauri::command]
fn overlay_set_hidden(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    hidden: bool,
) -> UiFlags {
    state.overlay.set_hidden(hidden);
    let flags = {
        let mut f = state.lock_ui();
        f.overlay_hidden = hidden;
        *f
    };
    announce_flags(&app, flags);
    flags
}

/// «Выключить звук алертов» (тихий режим). Алерты появятся в пункте 3.6, переключатель уже хранится.
#[tauri::command]
fn alerts_set_muted(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    muted: bool,
) -> UiFlags {
    let flags = {
        let mut f = state.lock_ui();
        f.alerts_muted = muted;
        *f
    };
    announce_flags(&app, flags);
    flags
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// «Тестовый донат»: запись в журнал событий и событие `events-new` для всех окон.
#[tauri::command]
fn events_test_donation(app: tauri::AppHandle, state: tauri::State<'_, SharedState>) -> EventItem {
    let (item, totals) = state.events.test_donation(now_ms());
    events::announce(&app, item.clone(), totals);
    item
}

/// Последние события (новые первыми), не больше `limit`.
#[tauri::command]
fn events_recent(state: tauri::State<'_, SharedState>, limit: Option<usize>) -> Vec<EventItem> {
    state.events.recent(limit.unwrap_or(50).min(200))
}

/// Сумма донатов за сессию.
#[tauri::command]
fn events_totals(state: tauri::State<'_, SharedState>) -> Totals {
    state.events.totals()
}

/// Вынести блок в отдельное окно. Команда `async`: на Windows окно нельзя создавать из обычной
/// (синхронной) команды — программа зависает.
#[tauri::command]
async fn window_pop_out(app: tauri::AppHandle, id: String) -> Result<(), String> {
    popout::open(&app, &id)
}

/// Закрыть окно блока («Вернуть сюда»).
#[tauri::command]
async fn window_pop_close(app: tauri::AppHandle, id: String) -> Result<(), String> {
    popout::close(&app, &id)
}

/// Папка, куда пишется `crash.log`. До `setup` — стандартная папка данных по переменным окружения.
static CRASH_DIR: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

fn set_crash_dir(dir: &std::path::Path) {
    *CRASH_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.to_path_buf());
}

/// Журнал аварий: программа без консоли (`windows_subsystem = "windows"`), поэтому при сбое пользователь ничего
/// не видит. Любая паника (в любом потоке) дописывается в `crash.log` в папке данных приложения. Сами по себе
/// паники фоновых потоков программу не закрывают (см. `panic = "unwind"` в Cargo.toml).
fn install_crash_log() {
    let early = std::env::var_os("APPDATA")
        .map(|a| std::path::PathBuf::from(a).join("com.foxfire.streamassist"))
        .unwrap_or_else(|| std::env::temp_dir().join("com.foxfire.streamassist"));
    set_crash_dir(&early);
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        let line = format!(
            "[{}] поток «{}»: {}\n",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            thread.name().unwrap_or("?"),
            info
        );
        eprintln!("{}", line);
        let dir = CRASH_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(dir) = dir {
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
                use std::io::Write;
                let _ = f.write_all(line.as_bytes());
            }
        }
    }));
}

/// Дописывает строку в `crash.log` (для сторожевого таймера и подобных случаев без паники).
pub(crate) fn crash_note(msg: &str) {
    let dir = CRASH_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(dir) = dir {
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
            use std::io::Write;
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = f.write_all(format!("[{}] {}\n", secs, msg).as_bytes());
        }
    }
}

/// Окно сбоя: последние строки `crash.log` (пустая строка — аварий не было).
#[tauri::command]
fn crash_log_read() -> String {
    let dir = CRASH_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let text = dir.and_then(|d| std::fs::read_to_string(d.join("crash.log")).ok()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(30)..].join("\n")
}

/// «Очистить журнал аварий» после того, как пользователь увидел окно сбоя.
#[tauri::command]
fn crash_log_clear() {
    let dir = CRASH_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(d) = dir {
        let _ = std::fs::remove_file(d.join("crash.log"));
    }
}

/// Общая папка программ FoxFire: `%APPDATA%\FoxFire` (на Windows). Здесь же лежат темы для обмена между программами.
fn foxfire_dir() -> std::path::PathBuf {
    tauri::api::path::data_dir().unwrap_or_else(std::env::temp_dir).join("FoxFire")
}
const NEW_DIR_NAME: &str = "LiveAssist";

/// (старая, новая) папка, пока перенос данных не сделан. `None` — переносить нечего.
struct Migration(Mutex<Option<(std::path::PathBuf, std::path::PathBuf)>>);

fn pending(m: &Migration) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    m.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Окно «Данные программы переехали»: есть ли что переносить.
#[tauri::command]
fn migrate_status(m: tauri::State<'_, Migration>) -> Option<serde_json::Value> {
    pending(&m).map(|(old, new)| {
        let (files, bytes) = migrate::stats(&old);
        serde_json::json!({ "old": old.display().to_string(), "new": new.display().to_string(), "files": files, "bytes": bytes })
    })
}

/// «Скачать архив настроек»: спрашивает, куда сохранить, и кладёт туда zip старой папки. `None` — отменили.
#[tauri::command]
async fn migrate_backup(m: tauri::State<'_, Migration>) -> Result<Option<String>, String> {
    let (old, _) = pending(&m).ok_or("Переносить нечего.")?;
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let name = format!("LiveAssist-settings-{}.zip", migrate::date_stamp(secs));
    let dest = tauri::api::dialog::blocking::FileDialogBuilder::new()
        .set_file_name(&name)
        .add_filter("ZIP", &["zip"])
        .save_file();
    match dest {
        None => Ok(None),
        Some(p) => migrate::write_zip(&old, &p).map(|_| Some(p.display().to_string())),
    }
}

/// «Перенести»: копирует и сверяет. Программа продолжает работать со старой папкой до перезапуска.
#[tauri::command]
async fn migrate_run(m: tauri::State<'_, Migration>) -> Result<usize, String> {
    let (old, new) = pending(&m).ok_or("Переносить нечего.")?;
    migrate::migrate(&old, &new)
}

/// После переноса: ещё раз досинхронизирует (вдруг что-то записалось после копирования) и закрывает программу.
#[tauri::command]
async fn migrate_exit(app: tauri::AppHandle, m: tauri::State<'_, Migration>) -> Result<(), String> {
    if let Some((old, new)) = pending(&m) {
        migrate::migrate(&old, &new)?;
    }
    app.exit(0);
    Ok(())
}

/// Тема интерфейса для других программ FoxFire: `%APPDATA%\FoxFire\themes\liveassist.json`.
/// Только проверенный JSON с цветами (#RRGGBB), до 8 КБ; ничего, кроме цветов, сюда не попадает.
#[tauri::command]
fn theme_export(json: String) -> Result<(), String> {
    if json.len() > 8192 {
        return Err("Слишком большая тема.".into());
    }
    let v: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if !v.is_object() {
        return Err("Тема должна быть объектом.".into());
    }
    let dir = foxfire_dir().join("themes");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("liveassist.json.part");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join("liveassist.json")).map_err(|e| e.to_string())
}

/// Темы других программ FoxFire из `%APPDATA%\FoxFire\themes\*.json` (кроме своей и служебных `_*.json`).
/// Возвращает тексты файлов (до 8 КБ, не больше 16); разбор и проверка цветов — в интерфейсе.
#[tauri::command]
fn themes_discover() -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(foxfire_dir().join("themes")) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.ends_with(".json") || name == "liveassist.json" || name.starts_with('_') {
            continue;
        }
        if entry.metadata().map(|m| m.is_file() && m.len() <= 8192).unwrap_or(false) {
            if let Ok(t) = std::fs::read_to_string(&p) {
                out.push(t);
            }
        }
        if out.len() >= 16 {
            break;
        }
    }
    out
}

/// «Применить ко всем программам» из FoxFire Hub: файл `_global.json` (тема + номер версии `rev`).
#[tauri::command]
fn theme_global() -> Option<String> {
    let p = foxfire_dir().join("themes").join("_global.json");
    let m = std::fs::metadata(&p).ok()?;
    if !m.is_file() || m.len() > 8192 {
        return None;
    }
    std::fs::read_to_string(p).ok()
}

fn main() {
    install_crash_log();
    tauri::Builder::default()
        // Первым: второй запуск не плодит копию, а показывает уже открытое окно.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            watchdog::start(app.handle());
            netwatch::init(app.handle());
            // Папка данных приложения (на Windows: %APPDATA%\com.foxfire.streamassist),
            // а не папка рядом с .exe.
            // Если системная папка недоступна (нет прав, странный профиль) — запасная во временной папке:
            // лучше запуститься с настройками «на сегодня», чем не запуститься вовсе.
            // Новая папка данных: %APPDATA%\FoxFire\LiveAssist (общая папка FoxFire нужна и для обмена темами).
            // Старая (%APPDATA%\com.foxfire.streamassist) остаётся рабочей, пока пользователь не согласится на перенос.
            let old_dir = match app.path_resolver().app_data_dir() {
                Some(d) => d,
                None => std::env::temp_dir().join("com.foxfire.streamassist"),
            };
            let new_dir = foxfire_dir().join(NEW_DIR_NAME);
            let plan = migrate::resolve(&old_dir, &new_dir);
            let data_dir = match std::fs::create_dir_all(&plan.active) {
                Ok(()) => plan.active.clone(),
                Err(_) => {
                    let d = std::env::temp_dir().join("com.foxfire.streamassist");
                    std::fs::create_dir_all(&d)?;
                    d
                }
            };
            app.manage(Migration(Mutex::new(plan.pending.clone())));
            set_crash_dir(&data_dir);
            diag::set_log_dir(&data_dir);
            diag::applog(&format!("запуск, версия {}", env!("CARGO_PKG_VERSION")));

            // Безопасный режим / выключенные пользователем модули (safe.json).
            let safe_cfg = safe::load(&data_dir);
            let on = |id: &str| !safe_cfg.is_off(id);
            app.manage(safe::SafeState::new(data_dir.clone(), safe_cfg.clone()));

            // Сервер для OBS: сначала прошлый порт, чтобы ссылка в OBS не менялась.
            let mut settings = config::load(&data_dir);
            let overlay = server::hub::Hub::new();
            let runtime = if on("server") {
                server::start(settings.server_port, Arc::clone(&overlay))
            } else {
                server::stopped("Сервер выключен (безопасный режим или выключен вручную)")
            };
            if let Some(port) = runtime.info.port {
                if settings.server_port != Some(port) {
                    settings.server_port = Some(port);
                    if let Err(e) = config::save(&data_dir, &settings) {
                        eprintln!("{}", e);
                    }
                }
            }

            let secrets = config::scrub_legacy_secrets(&data_dir, &old_dir, config::load_secrets(&data_dir));
            let music = music::MusicService::new(data_dir.clone(), Arc::clone(&overlay));
            let mixer = mixer::MixerService::new(data_dir.clone());
            let flows = flows::FlowsService::load(&data_dir);
            let drafts = rewards_draft::DraftService::load(&data_dir);
            let songreq = songreq::SongreqService::load(&data_dir);
            songreq.attach_hub(Arc::clone(&overlay));
            let memecoins = memecoins::MemecoinsService::load(&data_dir);
            let vr = vrwidget::VrService::load(&data_dir);
            let history = history::History::load(&data_dir);
            let shared: SharedState = Arc::new(AppState {
                data_dir,
                server: Mutex::new(runtime),
                overlay: Arc::clone(&overlay),
                conn: Mutex::new(connections::ConnData::new(settings, secrets)),
                chat: chat::ChatService::new(),
                ui: Mutex::new(if on("alerts") { UiFlags::default() } else { UiFlags { overlay_hidden: true, alerts_muted: true } }),
                events: events::EventLog::new(),
                history,
                music: music.clone(),
                mixer: mixer.clone(),
                twitch_auth: connections::twitch_auth::TwitchAuth::new(),
                flows,
                drafts,
                songreq,
                memecoins,
                vr,
            });
            app.manage(shared.clone());

            // Число открытых страниц оверлея → интерфейс («OBS: N источников»).
            let handle = app.handle();
            let music_for_clients = music.clone();
            overlay.on_clients(move |n| {
                let _ = handle.emit_all("obs-clients", n);
                // открылась или закрылась последняя страница OBS — захват звука для визуализатора включается или выключается
                music_for_clients.refresh_capture();
            });

            // Эмоуты 7TV / BetterTTV и чтение чатов, подключённых раньше (в фоне, окно не ждёт).
            if on("chat") {
                chat::spawn_emote_loader(shared.clone());
            }
            // Музыка из Windows («Сейчас играет» для виджета «Плеер»): в фоне, подписка на события системы.
            if on("music") {
                music.start(app.handle());
            }
            // Микшер: поток спит, пока микшер не открыт и ограничитель выключен.
            if on("mixer") {
                mixer.start(app.handle());
            }
            if on("vr") {
                vrwidget::autostart(app.handle(), shared.clone());
            }
            if on("connections") {
                connections::spawn_startup_checks(app.handle(), shared);
            }
            Ok(())
        })
        // Закрылось окно блока — главное окно возвращает блок на место; закрылось главное — закрываем
        // и все вынесенные окна, иначе программа осталась бы висеть без главного окна.
        .on_window_event(|event| {
            if let tauri::WindowEvent::Destroyed = event.event() {
                let win = event.window();
                let label = win.label().to_string();
                let app = win.app_handle();
                if let Some(id) = popout::id_from_label(&label) {
                    let _ = app.emit_to("main", "pop-closed", id.to_string());
                } else if label == memealerts::login::LABEL {
                    // окно «Войти через MemeAlerts» закрыли: токен не пришёл — окну программы покажем инструкцию
                    memealerts::login_window_closed(&app);
                } else if label == "main" {
                    popout::close_all(&app);
                    memealerts::login_close_all(&app);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            crash_log_read,
            safe::safe_mode_status,
            safe::safe_mode_enter,
            safe::safe_mode_exit,
            watchdog::watchdog_ping,
            watchdog::watchdog_disarm,
            watchdog::watchdog_close_notice,
            watchdog::watchdog_quit,
            crash_log_clear,
            migrate_status,
            migrate_backup,
            migrate_run,
            migrate_exit,
            theme_export,
            themes_discover,
            theme_global,
            get_server_info,
            dash_layout_get,
            dash_layout_save,
            ui_flags_get,
            overlay_set_hidden,
            overlay_set_inter,
            alerts_set_muted,
            events_test_donation,
            events_recent,
            events_totals,
            history::history_list,
            history::history_session,
            history::history_chat_all,
            window_pop_out,
            window_pop_close,
            overlay_publish,
            obs_clients,
            win_minimize,
            win_toggle_maximize,
            win_close,
            win_toggle_fullscreen,
            win_exit_fullscreen,
            connections::connections_get,
            connections::twitch_connect,
            connections::twitch_disconnect,
            connections::youtube_connect,
            connections::youtube_disconnect,
            connections::donatex_connect,
            connections::donatex_disconnect,
            memealerts::memealerts_connect,
            memealerts::memealerts_disconnect,
            memealerts::memealerts_status,
            memealerts::memealerts_login_start,
            memealerts::memealerts_login_cancel,
            memecoins::memecoins_get,
            memecoins::memecoins_set,
            memecoins::memecoins_remove,
            memecoins::memecoins_viewers_get,
            memecoins::memecoins_viewers_load,
            memecoins::memecoins_viewer_find,
            memecoins::memecoins_give,
            connections::twitch_auth::twitch_login_start,
            connections::twitch_auth::twitch_login_cancel,
            connections::twitch_auth::twitch_login_open,
            connections::twitch_auth::twitch_logout,
            connections::twitch_auth::twitch_auth_recheck,
            connections::twitch_rewards::twitch_rewards_list,
            connections::twitch_rewards::twitch_reward_set_action,
            connections::twitch_rewards::twitch_redemption_status,
            connections::twitch_rewards::twitch_redemptions_recent,
            connections::twitch_rewards::twitch_alert_test,
            flows::flows_get,
            flows::flows_save,
            flows::flows_test,
            rewards_draft::draft_get,
            rewards_draft::draft_add,
            rewards_draft::draft_remove,
            rewards_draft::draft_clear,
            rewards_draft::draft_apply,
            rewards_draft::template_list,
            rewards_draft::template_save,
            rewards_draft::template_delete,
            rewards_draft::template_use,
            songreq::songreq_get,
            songreq::songreq_check,
            songreq::songreq_search,
            songreq::songreq_video_info,
            songreq::songreq_resolve_current,
            songreq::songreq_add,
            songreq::songreq_remove,
            songreq::songreq_skip,
            songreq::songreq_clear,
            songreq::songreq_report,
            songreq::songreq_control,
            songreq::songreq_set_rules,
            chat::chat_snapshot,
            chat::live::live_stats_get,
            music::music_get,
            diag::music_diag_run,
            music::music_set_source,
            music::music_levels_watch,
            mixer::mixer_get,
            mixer::mixer_watch,
            mixer::mixer_set_volume,
            mixer::mixer_set_mute,
            mixer::mixer_set_master,
            mixer::mixer_set_device,
            mixer::mixer_set_limiter,
            mixer::mixer_set_rule,
            vrwidget::vr_get,
            vrwidget::vr_settings_set,
            vrwidget::vr_start,
            vrwidget::vr_stop,
            vrwidget::vr_kill,
            vrwidget::vr_reset,
            vrwidget::vr_check,
            vrwidget::vr_install
        ])
        .build(tauri::generate_context!())
        .expect("не удалось собрать Live Assist")
        .run(|app_handle, event| {
            // Закрытие окна крестиком ОС, Alt+F4, выход из панели задач — тоже сюда.
            if let RunEvent::Exit = event {
                app_handle.state::<SharedState>().shutdown();
            }
        });
}
