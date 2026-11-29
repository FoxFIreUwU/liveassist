//! Безопасный режим: после аварии пользователь может запустить программу с выключенными модулями
//! (всё, что он мог настроить и что могло привести к сбою), выключить подозрительные и выйти обратно.
//! Состояние лежит в `safe.json` в папке данных и действует при следующем запуске.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::Manager;

/// (id, название, пояснение). Порядок — как показывается в окне.
pub const MODULES: &[(&str, &str, &str)] = &[
    ("server", "Сервер для OBS", "Локальный сервер, который отдаёт оверлей в OBS"),
    ("connections", "Подключения", "Twitch, YouTube, донаты и MemeAlerts (автоподключение при запуске)"),
    ("alerts", "Оповещения и оверлей", "Алерты на стриме и показ оверлея (при выключении оверлей скрыт, алерты заглушены)"),
    ("chat", "Чат и эмоуты", "Загрузка эмоутов 7TV и BetterTTV, чтение чатов"),
    ("music", "Музыка из Windows", "Виджет «Плеер», захват звука для визуализатора"),
    ("mixer", "Микшер", "Громкость приложений и ограничитель"),
    ("vr", "VR-виджет", "Автозапуск VR-виджета"),
];

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct SafeConfig {
    /// Безопасный режим включён: выключено всё из `MODULES`.
    #[serde(default)]
    pub safe: bool,
    /// Модули, которые пользователь оставил выключенными и в обычном режиме.
    #[serde(default)]
    pub off: Vec<String>,
}

impl SafeConfig {
    /// Модуль выключен (безопасным режимом или самим пользователем).
    pub fn is_off(&self, id: &str) -> bool {
        self.safe || self.off.iter().any(|m| m == id)
    }
}

fn file(dir: &Path) -> PathBuf {
    dir.join("safe.json")
}

pub fn load(dir: &Path) -> SafeConfig {
    std::fs::read_to_string(file(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(dir: &Path, cfg: &SafeConfig) -> Result<(), String> {
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(file(dir), text).map_err(|e| format!("Не удалось сохранить safe.json: {}", e))
}

pub struct SafeState {
    dir: PathBuf,
    cfg: Mutex<SafeConfig>,
}

impl SafeState {
    pub fn new(dir: PathBuf, cfg: SafeConfig) -> Self {
        SafeState { dir, cfg: Mutex::new(cfg) }
    }
}

/// Перезапуск программы. В режиме разработки (`tauri dev`) он невозможен: вместе с процессом закрывается
/// встроенный сервер страниц, и новое окно открывает пустоту. Тогда возвращаем `false`: пользователь запускает сам.
fn restart_soon(app: &tauri::AppHandle) -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    let env = app.env();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        tauri::api::process::restart(&env);
    });
    true
}

/// Для окна: включён ли режим, что выключено пользователем, список модулей.
#[tauri::command]
pub fn safe_mode_status(state: tauri::State<'_, SafeState>) -> serde_json::Value {
    let c = state.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let modules: Vec<serde_json::Value> = MODULES
        .iter()
        .map(|(id, name, desc)| serde_json::json!({ "id": id, "name": name, "desc": desc }))
        .collect();
    serde_json::json!({ "safe": c.safe, "off": c.off, "modules": modules })
}

/// «Безопасный запуск»: запоминаем и перезапускаем программу.
#[tauri::command]
pub fn safe_mode_enter(app: tauri::AppHandle, state: tauri::State<'_, SafeState>) -> Result<bool, String> {
    let mut c = state.cfg.lock().unwrap_or_else(|e| e.into_inner());
    c.safe = true;
    save(&state.dir, &c)?;
    drop(c);
    Ok(restart_soon(&app))
}

/// «Выйти из безопасного режима»: `off` — модули, которые остаются выключенными. Затем перезапуск.
#[tauri::command]
pub fn safe_mode_exit(app: tauri::AppHandle, state: tauri::State<'_, SafeState>, off: Vec<String>) -> Result<bool, String> {
    let mut c = state.cfg.lock().unwrap_or_else(|e| e.into_inner());
    c.safe = false;
    c.off = off.into_iter().filter(|id| MODULES.iter().any(|m| m.0 == id.as_str())).collect();
    save(&state.dir, &c)?;
    drop(c);
    Ok(restart_soon(&app))
}
