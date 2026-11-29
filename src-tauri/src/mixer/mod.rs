//! Микшер: громкость отдельных приложений через аудио-сессии Windows (только Windows) и «защита от оглушения».
//!
//! Устройство (по образцу `music/`):
//!   • `limiter.rs` — чистая логика ограничителя и журнал возврата громкости. Без Windows, с тестами.
//!   • `win.rs`     — только Windows: устройство вывода, список программ со звуком, громкость, mute, пик звука.
//!                    Все обращения к Windows идут из ОДНОГО потока «mixer»; окно общается с ним командами `Ctl`.
//!   • этот файл    — общее состояние, настройки на диск (`mixer.json`), рассылка в окно и команды интерфейса.
//! Rust — единственный источник правды: окно только показывает то, что пришло событием `mixer-changed`
//! (структура: список программ, громкости, устройства) и `mixer-levels` (уровни звука и «приглушено на N%»).
//!
//! Нагрузка. Пока микшер не открыт и ограничитель выключен, поток спит и ничего не делает. Уровни звука у Windows
//! нельзя получить событием (только измерением), поэтому измерение идёт 20 раз в секунду при включённом
//! ограничителе и 10 раз в секунду, пока микшер виден в окне; список программ перечитывается 2–4 раза в секунду.
//! Закрытие программы ждёт поток не дольше 0,5 с: он возвращает громкость, которую успел приглушить ограничитель.
pub mod limiter;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub(crate) use win::device_name;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::config;
use crate::state::SharedState;
use limiter::{AppRule, Config as LimiterCfg};

/// Файл с настройками микшера в папке данных.
const FILE: &str = "mixer.json";
/// Самое длинное имя-ключ программы и идентификатор устройства (защита от мусора из окна и с диска).
const KEY_MAX: usize = 80;
const ID_MAX: usize = 200;
/// Сколько мс ждём, пока поток микшера вернёт громкость при закрытии программы.
const STOP_WAIT_MS: u64 = 500;
const UNSUPPORTED: &str = "Микшер работает только в Windows.";

/// Что можно сказать потоку микшера.
#[derive(Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Ctl {
    /// Микшер показан (`true`) или скрыт в окне программы.
    Watch(bool),
    /// Громкость программы, 0…100.
    Volume(String, u8),
    /// Выключить / включить звук программы.
    Mute(String, bool),
    /// Общая громкость устройства, 0…100.
    Master(u8),
    /// Выбрано другое устройство вывода (выбор уже лежит в настройках).
    Device,
    /// Изменились настройки ограничителя (они уже лежат в настройках).
    Limiter,
    /// Изменились личные настройки программ (они уже лежат в настройках).
    Rules,
    /// Программа закрывается.
    Stop,
}

/// То, что хранится на диске.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    limiter: LimiterCfg,
    /// Выбранное устройство вывода; `None` — всегда устройство по умолчанию.
    device: Option<String>,
    /// Журнал возврата громкости (см. `limiter::Engine`): программа → её настоящая громкость, %.
    journal: BTreeMap<String, u8>,
    /// Личные настройки программ: имя-ключ → правило (только то, что отличается от «как у всех»).
    rules: BTreeMap<String, AppRule>,
}

impl Saved {
    fn sanitize(mut self) -> Saved {
        self.limiter = self.limiter.sanitize();
        self.device = self
            .device
            .filter(|d| !d.is_empty() && d.chars().count() <= ID_MAX && !d.chars().any(|c| c.is_control()));
        self.journal.retain(|k, v| !k.is_empty() && k.chars().count() <= KEY_MAX && *v <= 100);
        self.rules = std::mem::take(&mut self.rules)
            .into_iter()
            .filter(|(k, _)| !k.is_empty() && k.chars().count() <= KEY_MAX)
            .map(|(k, r)| (k, r.sanitize()))
            .filter(|(_, r)| !r.is_default())
            .take(limiter::JOURNAL_MAX)
            .collect();
        while self.journal.len() > limiter::JOURNAL_MAX {
            let last = self.journal.keys().next_back().cloned();
            match last {
                Some(k) => {
                    self.journal.remove(&k);
                }
                None => break,
            }
        }
        self
    }
}

/// Программа в списке микшера (все её аудио-сессии сведены в одну строку).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppView {
    /// Постоянное имя (имя файла программы без `.exe`, строчными); по нему окно и Rust узнают строку.
    pub key: String,
    pub name: String,
    pub pid: u32,
    /// Сколько у программы аудио-сессий (например, у браузера их бывает несколько).
    pub count: u32,
    /// Громкость, которую выбрал пользователь, 0…100 (ограничитель её не меняет).
    pub volume: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceItem {
    pub id: String,
    pub name: String,
    #[serde(rename = "isDefault")]
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceView {
    /// Выбранное устройство; пустая строка — «по умолчанию».
    pub selected: String,
    /// Устройство, которое сейчас показано (то же, что выбрано, или то, что по умолчанию).
    #[serde(rename = "activeName")]
    pub active_name: Option<String>,
    pub list: Vec<DeviceItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct MasterView {
    pub volume: u8,
    pub muted: bool,
}

/// Всё, что видит окно. `rev` растёт при каждом изменении: окно отбрасывает устаревшее.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MixerView {
    pub rev: u64,
    pub supported: bool,
    pub note: Option<String>,
    pub device: DeviceView,
    pub master: Option<MasterView>,
    pub apps: Vec<AppView>,
    pub limiter: LimiterCfg,
    /// Личные настройки программ (только отличающиеся от «как у всех»).
    pub rules: BTreeMap<String, AppRule>,
}

/// Уровень одной программы для индикатора: `l` — шкала 0…100 (−60…0 дБ), `c` — «приглушено на N%».
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LevelItem {
    pub k: String,
    pub l: u8,
    pub c: u8,
}

/// Что поток микшера приносит в общее состояние.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct Content {
    pub note: Option<String>,
    pub device_active: Option<String>,
    pub devices: Vec<DeviceItem>,
    pub master: Option<MasterView>,
    pub apps: Vec<AppView>,
}

struct Data {
    view: MixerView,
    saved: Saved,
    /// Микшер сейчас виден в окне: только тогда события уходят в окно.
    watch: bool,
}

pub(crate) struct Shared {
    data: Mutex<Data>,
    data_dir: PathBuf,
    /// Запись на диск идёт по одной: иначе два потока могли бы записать старое поверх нового.
    io: Mutex<()>,
    app: Mutex<Option<AppHandle>>,
    tx: Mutex<Option<Sender<Ctl>>>,
    /// Поток сообщает сюда, что закончил (вернул громкость) — `stop` ждёт этого недолго.
    done: Mutex<Option<Receiver<()>>>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit<T: Serialize + Clone>(&self, name: &str, payload: T) {
        let app = self.app.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(app) = app {
            let _ = app.emit_all(name, payload);
        }
    }

    fn send(&self, c: Ctl) -> Result<(), String> {
        match self.tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            Some(tx) => tx.send(c).map_err(|_| "Микшер остановлен.".to_string()),
            None => Err(UNSUPPORTED.to_string()),
        }
    }

    /// Записывает настройки на диск (всегда самое свежее состояние).
    fn persist(&self) -> Result<(), String> {
        let _io = self.io.lock().unwrap_or_else(|e| e.into_inner());
        let saved = self.lock().saved.clone();
        config::save_json(&self.data_dir, FILE, &saved)
    }

    // ——— для потока микшера (win.rs) ———

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn limiter(&self) -> LimiterCfg {
        self.lock().saved.limiter
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn rules(&self) -> HashMap<String, AppRule> {
        self.lock().saved.rules.iter().map(|(k, v)| (k.clone(), *v)).collect()
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn device_pref(&self) -> Option<String> {
        self.lock().saved.device.clone()
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn journal(&self) -> BTreeMap<String, u8> {
        self.lock().saved.journal.clone()
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn save_journal(&self, journal: &BTreeMap<String, u8>) {
        self.lock().saved.journal = journal.clone();
        // не получилось записать — не страшно: журнал останется в памяти до закрытия программы
        let _ = self.persist();
    }

    /// Новое содержимое списка. Рассылается, только если что-то изменилось и микшер виден в окне.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn publish(&self, c: Content) {
        let (view, emit) = {
            let mut d = self.lock();
            let mut next = MixerView {
                rev: d.view.rev,
                supported: true,
                note: c.note,
                device: DeviceView {
                    selected: d.saved.device.clone().unwrap_or_default(),
                    active_name: c.device_active,
                    list: c.devices,
                },
                master: c.master,
                apps: c.apps,
                limiter: d.saved.limiter,
                rules: d.saved.rules.clone(),
            };
            if next == d.view {
                return;
            }
            next.rev = d.view.rev + 1;
            d.view = next.clone();
            (next, d.watch)
        };
        if emit {
            self.emit("mixer-changed", view);
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn levels(&self, items: Vec<LevelItem>) {
        self.emit("mixer-levels", items);
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn set_unsupported(&self, note: &str) {
        let view = {
            let mut d = self.lock();
            d.view.supported = false;
            d.view.note = Some(note.to_string());
            d.view.apps.clear();
            d.view.master = None;
            d.view.rev += 1;
            d.view.clone()
        };
        self.emit("mixer-changed", view);
    }
}

#[derive(Clone)]
pub struct MixerService {
    inner: Arc<Shared>,
}

fn check_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.chars().count() > KEY_MAX {
        return Err("Неизвестная программа.".to_string());
    }
    Ok(())
}

impl MixerService {
    pub fn new(data_dir: PathBuf) -> MixerService {
        let saved = config::load_json::<Saved>(&data_dir, FILE).sanitize();
        let view = MixerView {
            rev: 0,
            supported: cfg!(windows),
            note: if cfg!(windows) { None } else { Some(UNSUPPORTED.to_string()) },
            device: DeviceView { selected: saved.device.clone().unwrap_or_default(), active_name: None, list: Vec::new() },
            master: None,
            apps: Vec::new(),
            limiter: saved.limiter,
            rules: saved.rules.clone(),
        };
        MixerService {
            inner: Arc::new(Shared {
                data: Mutex::new(Data { view, saved, watch: false }),
                data_dir,
                io: Mutex::new(()),
                app: Mutex::new(None),
                tx: Mutex::new(None),
                done: Mutex::new(None),
            }),
        }
    }

    /// Запускает поток микшера (в фоне, окно не ждёт). Не на Windows честно сообщает «недоступно».
    pub fn start(&self, app: AppHandle) {
        *self.inner.app.lock().unwrap_or_else(|e| e.into_inner()) = Some(app);
        #[cfg(windows)]
        {
            let (tx, rx) = std::sync::mpsc::channel::<Ctl>();
            let (dtx, drx) = std::sync::mpsc::channel::<()>();
            *self.inner.tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
            *self.inner.done.lock().unwrap_or_else(|e| e.into_inner()) = Some(drx);
            let shared = Arc::clone(&self.inner);
            let spawned = std::thread::Builder::new()
                .name("mixer".to_string())
                .spawn(move || win::run(shared, rx, dtx));
            if spawned.is_err() {
                *self.inner.tx.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *self.inner.done.lock().unwrap_or_else(|e| e.into_inner()) = None;
                self.inner.set_unsupported("Не удалось запустить микшер.");
            }
        }
    }

    /// Останавливает поток. Он возвращает громкость, которую приглушил ограничитель; ждём его не дольше 0,5 с,
    /// чтобы зависшая звуковая служба не мешала закрыть окно. Безопасно вызывать несколько раз.
    pub fn stop(&self) {
        let tx = self.inner.tx.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(tx) = tx {
            let _ = tx.send(Ctl::Stop);
        }
        let done = self.inner.done.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(rx) = done {
            let _ = rx.recv_timeout(Duration::from_millis(STOP_WAIT_MS));
        }
    }

    pub fn view(&self) -> MixerView {
        self.inner.lock().view.clone()
    }

    /// Окно показало / скрыло микшер.
    pub fn set_watch(&self, on: bool) {
        self.inner.lock().watch = on;
        let _ = self.inner.send(Ctl::Watch(on));
    }

    pub fn set_volume(&self, key: String, volume: u8) -> Result<(), String> {
        check_key(&key)?;
        self.inner.send(Ctl::Volume(key, volume.min(100)))
    }

    pub fn set_mute(&self, key: String, muted: bool) -> Result<(), String> {
        check_key(&key)?;
        self.inner.send(Ctl::Mute(key, muted))
    }

    pub fn set_master(&self, volume: u8) -> Result<(), String> {
        self.inner.send(Ctl::Master(volume.min(100)))
    }

    /// Выбор устройства вывода: `None` — по умолчанию.
    pub fn set_device(&self, id: Option<String>) -> Result<(), String> {
        let id = id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        if let Some(i) = &id {
            if i.chars().count() > ID_MAX || i.chars().any(|c| c.is_control()) {
                return Err("Неверный идентификатор устройства.".to_string());
            }
        }
        {
            let mut d = self.inner.lock();
            if d.saved.device == id {
                return Ok(());
            }
            d.saved.device = id;
        }
        let saved = self.inner.persist();
        self.inner.send(Ctl::Device)?;
        saved
    }

    /// Настройки «Защиты от оглушения». Значения приводятся к допустимым; возвращается то, что действует.
    pub fn set_limiter(
        &self,
        enabled: bool,
        threshold: u8,
        max_cut: u8,
        attack: u16,
        release: u16,
    ) -> Result<LimiterCfg, String> {
        let cfg = LimiterCfg { enabled, threshold, max_cut, attack, release }.sanitize();
        let view = {
            let mut d = self.inner.lock();
            if d.saved.limiter == cfg {
                return Ok(cfg);
            }
            d.saved.limiter = cfg;
            d.view.limiter = cfg;
            d.view.rev += 1;
            d.view.clone()
        };
        let saved = self.inner.persist();
        let _ = self.inner.send(Ctl::Limiter);
        self.inner.emit("mixer-changed", view);
        saved.map_err(|e| format!("{} Настройка действует до закрытия программы.", e))?;
        Ok(cfg)
    }

    /// Личные настройки одной программы (`key` из списка). Правило «как у всех» с обычными значениями удаляется.
    /// Возвращает то, что действует.
    pub fn set_rule(&self, key: String, rule: AppRule) -> Result<AppRule, String> {
        check_key(&key)?;
        let rule = rule.sanitize();
        let view = {
            let mut d = self.inner.lock();
            let old = d.saved.rules.get(&key).copied().unwrap_or_default();
            if old == rule {
                return Ok(rule);
            }
            if rule.is_default() {
                d.saved.rules.remove(&key);
            } else {
                if !d.saved.rules.contains_key(&key) && d.saved.rules.len() >= limiter::JOURNAL_MAX {
                    return Err("Слишком много программ с личными настройками.".to_string());
                }
                d.saved.rules.insert(key, rule);
            }
            d.view.rules = d.saved.rules.clone();
            d.view.rev += 1;
            d.view.clone()
        };
        let saved = self.inner.persist();
        let _ = self.inner.send(Ctl::Rules);
        self.inner.emit("mixer-changed", view);
        saved.map_err(|e| format!("{} Настройка действует до закрытия программы.", e))?;
        Ok(rule)
    }
}

// ---------------------------------------------------------------------------
// Команды для интерфейса (frontend/js/api.js: mixerGet, mixerWatch, mixerSet…)
// ---------------------------------------------------------------------------

/// Всё состояние микшера: устройства, программы, громкости, настройки ограничителя.
#[tauri::command]
pub fn mixer_get(state: tauri::State<'_, SharedState>) -> MixerView {
    state.mixer.view()
}

/// Окно сообщает, что микшер виден (`on`) или скрыт: только пока он виден, идут уровни звука для индикаторов.
#[tauri::command]
pub fn mixer_watch(state: tauri::State<'_, SharedState>, on: bool) {
    state.mixer.set_watch(on);
}

/// Громкость программы (`key` из списка), 0…100.
#[tauri::command]
pub fn mixer_set_volume(state: tauri::State<'_, SharedState>, key: String, volume: u8) -> Result<(), String> {
    state.mixer.set_volume(key, volume)
}

/// Выключить / включить звук программы.
#[tauri::command]
pub fn mixer_set_mute(state: tauri::State<'_, SharedState>, key: String, muted: bool) -> Result<(), String> {
    state.mixer.set_mute(key, muted)
}

/// Общая громкость выбранного устройства, 0…100.
#[tauri::command]
pub fn mixer_set_master(state: tauri::State<'_, SharedState>, volume: u8) -> Result<(), String> {
    state.mixer.set_master(volume)
}

/// Устройство вывода: идентификатор из списка или `null` — «по умолчанию».
#[tauri::command]
pub fn mixer_set_device(state: tauri::State<'_, SharedState>, id: Option<String>) -> Result<(), String> {
    state.mixer.set_device(id)
}

/// «Защита от оглушения»: включена ли, порог (50…100), насколько можно приглушить (10…90, %),
/// скорость снижения (20…1000 мс) и скорость возврата громкости (300…8000 мс).
#[tauri::command]
pub fn mixer_set_limiter(
    state: tauri::State<'_, SharedState>,
    enabled: bool,
    threshold: u8,
    max_cut: u8,
    attack: u16,
    release: u16,
) -> Result<LimiterCfg, String> {
    state.mixer.set_limiter(enabled, threshold, max_cut, attack, release)
}

/// Личные настройки программы: `mode` — `global` (как у всех), `custom` (свой порог и предел), `off` (не ограничивать),
/// `ignore` (не считать источником звука).
#[tauri::command]
pub fn mixer_set_rule(
    state: tauri::State<'_, SharedState>,
    key: String,
    mode: String,
    threshold: u8,
    max_cut: u8,
) -> Result<AppRule, String> {
    let mode = match mode.as_str() {
        "global" => limiter::Mode::Global,
        "custom" => limiter::Mode::Custom,
        "off" => limiter::Mode::Off,
        "ignore" => limiter::Mode::Ignore,
        _ => return Err("Неизвестный режим программы.".to_string()),
    };
    state.mixer.set_rule(key, AppRule { mode, threshold, max_cut })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_sanitize_cleans_everything_from_disk() {
        let mut journal = BTreeMap::new();
        journal.insert("game".to_string(), 80u8);
        journal.insert("".to_string(), 50u8);
        journal.insert("big".to_string(), 250u8);
        journal.insert("x".repeat(KEY_MAX + 1), 10u8);
        let s = Saved {
            limiter: LimiterCfg { enabled: true, threshold: 1, max_cut: 255, ..LimiterCfg::default() },
            device: Some("bad\u{0}id".to_string()),
            journal,
            rules: BTreeMap::new(),
        }
        .sanitize();
        assert_eq!(s.limiter.threshold, limiter::THRESHOLD_MIN);
        assert_eq!(s.limiter.max_cut, limiter::CUT_MAX);
        assert_eq!(s.device, None);
        assert_eq!(s.journal.len(), 1);
        assert_eq!(s.journal.get("game"), Some(&80));
    }

    #[test]
    fn saved_defaults_are_safe() {
        let s: Saved = serde_json::from_str("{}").unwrap();
        let s = s.sanitize();
        assert!(!s.limiter.enabled);
        assert_eq!(s.device, None);
        assert!(s.journal.is_empty());
    }

    #[test]
    fn saved_rules_are_cleaned_and_defaults_dropped() {
        let mut rules = BTreeMap::new();
        rules.insert("game".to_string(), AppRule { mode: limiter::Mode::Custom, threshold: 1, max_cut: 255 });
        rules.insert("plain".to_string(), AppRule::default());
        rules.insert("".to_string(), AppRule { mode: limiter::Mode::Off, ..AppRule::default() });
        rules.insert("x".repeat(KEY_MAX + 1), AppRule { mode: limiter::Mode::Off, ..AppRule::default() });
        let s = Saved { rules, ..Saved::default() }.sanitize();
        assert_eq!(s.rules.len(), 1);
        let g = s.rules.get("game").unwrap();
        assert_eq!((g.threshold, g.max_cut), (limiter::THRESHOLD_MIN, limiter::CUT_MAX));
    }

    #[test]
    fn key_check() {
        assert!(check_key("chrome").is_ok());
        assert!(check_key("").is_err());
        assert!(check_key(&"a".repeat(KEY_MAX + 1)).is_err());
    }

    #[test]
    fn view_serializes_with_names_the_window_expects() {
        let v = MixerView {
            rev: 3,
            supported: true,
            note: None,
            device: DeviceView {
                selected: String::new(),
                active_name: Some("Наушники".to_string()),
                list: vec![DeviceItem { id: "a".into(), name: "Наушники".into(), is_default: true }],
            },
            master: Some(MasterView { volume: 70, muted: false }),
            apps: vec![AppView { key: "chrome".into(), name: "Google Chrome".into(), pid: 1, count: 1, volume: 80, muted: false }],
            limiter: LimiterCfg::default(),
            rules: BTreeMap::new(),
        };
        let j = serde_json::to_value(&v).unwrap();
        assert_eq!(j["device"]["activeName"], "Наушники");
        assert_eq!(j["device"]["list"][0]["isDefault"], true);
        assert_eq!(j["limiter"]["maxCut"], 50);
        assert_eq!(j["limiter"]["attack"], 50);
        assert_eq!(j["limiter"]["release"], 2000);
        assert_eq!(j["apps"][0]["key"], "chrome");
    }
}
