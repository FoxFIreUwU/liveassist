//! Микшер для Windows: поток «mixer» говорит со звуковой службой (Core Audio / WASAPI).
//!
//! Что он делает:
//!   1. Находит устройство вывода (выбранное в окне или по умолчанию) и берёт у него «менеджер аудио-сессий» —
//!      Windows создаёт отдельную сессию для каждой программы, которая играет звук.
//!   2. Для каждой сессии узнаёт номер процесса (PID), по нему — имя программы, а затем читает громкость, mute,
//!      состояние (играет / нет) и пик звука. Сессии одной программы сводятся в одну строку.
//!   3. Выполняет команды окна (громкость, mute, общая громкость, смена устройства) и отдаёт ограничителю
//!      (`limiter.rs`) каждый такт свежие пики; то, что он решил, записывает обратно в Windows.
//!
//! Когда работает (поток не крутится зря):
//!   • ничего не показано и ограничитель выключен — поток просто ждёт команду;
//!   • показан микшер — такт раз в 100 мс; включён ограничитель — такт раз в 50 мс.
//!   • в такте читаются только громкость и пик уже открытых сессий; полный список сессий — раз в 5 тактов,
//!     устройство по умолчанию — раз в 4 списка, список устройств для выпадающего меню — раз в 20 списков.
//!   Подписки на события Windows здесь нет: у уровня звука события не бывает, а список программ меняется редко.
//! Поток заканчивается по `Ctl::Stop`: перед выходом возвращает громкость, которую приглушил ограничитель.
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::Interface;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, BOOL};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl, IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

use super::limiter::{self, peak_to_ui, to_pct, AppRule, AppSnap, Engine, MirrorDetector, MirrorObs, Mode};
use super::{AppView, Content, Ctl, DeviceItem, LevelItem, MasterView, Shared};

const TICK_LIMITER: Duration = Duration::from_millis(limiter::TICK_MS);
const TICK_WATCH: Duration = Duration::from_millis(100);
/// Каждый N-й такт перечитываем список сессий.
const RESCAN_EVERY: u32 = 5;
/// Если сессия «сломалась» (закрылась), перечитываем список раньше, но не чаще, чем раз в столько тактов.
const RESCAN_MIN_GAP: u32 = 4;
/// Каждое N-е перечитывание сессий проверяем устройство по умолчанию.
const DEVCHECK_EVERY: u32 = 4;
/// Каждое N-е перечитывание сессий обновляем список устройств для меню.
const DEVLIST_EVERY: u32 = 20;

/// Известные программы: имя файла без `.exe` (строчными) → как показывать.
const FRIENDLY: &[(&str, &str)] = &[
    ("chrome", "Google Chrome"),
    ("msedge", "Microsoft Edge"),
    ("firefox", "Firefox"),
    ("opera", "Opera"),
    ("brave", "Brave"),
    ("yandex", "Яндекс Браузер"),
    ("discord", "Discord"),
    ("spotify", "Spotify"),
    ("obs64", "OBS Studio"),
    ("obs32", "OBS Studio"),
    ("telegram", "Telegram"),
    ("steam", "Steam"),
    ("vlc", "VLC"),
    ("yandexmusic", "Яндекс Музыка"),
    ("zoom", "Zoom"),
    ("teams", "Microsoft Teams"),
];

struct Dev {
    id: String,
    name: String,
    mgr: IAudioSessionManager2,
    master: IAudioEndpointVolume,
    /// Пик всего устройства (после общей громкости): по нему узнаём «зеркальные» сессии записывающих программ.
    meter: Option<IAudioMeterInformation>,
}

/// Одна аудио-сессия (одна программа может иметь несколько).
struct Sess {
    key: String,
    name: String,
    pid: u32,
    ctl: IAudioSessionControl,
    vol: ISimpleAudioVolume,
    meter: IAudioMeterInformation,
}

/// Программа: все её сессии вместе.
struct Row {
    key: String,
    name: String,
    pid: u32,
    count: u32,
    vol: f32,
    muted: bool,
    active: bool,
    peak: f32,
}

struct Worker {
    sh: Arc<Shared>,
    rx: Receiver<Ctl>,
    enumerator: Option<IMMDeviceEnumerator>,
    dev: Option<Dev>,
    sessions: Vec<Sess>,
    /// PID → имя файла программы (чтобы не просматривать список процессов каждый раз).
    names: HashMap<u32, String>,
    /// Идентификатор устройства → его название.
    dev_names: HashMap<String, String>,
    engine: Engine,
    cfg: limiter::Config,
    pref: Option<String>,
    watch: bool,
    devices: Vec<DeviceItem>,
    default_id: Option<String>,
    /// Выбранного устройства нет, показано устройство по умолчанию.
    fallback: bool,
    note: Option<String>,
    master: Option<MasterView>,
    rows: Vec<Row>,
    /// Громкость, которую хочет пользователь, по программам (после ограничителя).
    users: HashMap<String, u8>,
    /// Надо ли скорее перечитать сессии.
    dirty: bool,
    tick_n: u32,
    last_rescan_tick: u32,
    rescans: u32,
    /// Самый высокий пик с прошлой отправки уровней (чтобы короткие всплески не терялись).
    hold: HashMap<String, f32>,
    /// Находит сессии программ, которые ЗАПИСЫВАЮТ звук компьютера (OBS, Discord, MusicPlug…): их измеритель
    /// повторяет звук всей системы, а не их собственный.
    mirror: MirrorDetector,
    /// Личные настройки программ (нужны здесь для режима «не считать источником звука»).
    rules: HashMap<String, AppRule>,
}

pub(super) fn run(shared: Arc<Shared>, rx: Receiver<Ctl>, done: Sender<()>) {
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if com.is_err() {
        shared.set_unsupported("Не удалось запустить звуковую службу Windows.");
        let _ = done.send(());
        return;
    }
    {
        // все объекты Windows живут только внутри этого блока: они освобождаются до CoUninitialize
        let mut w = Worker::new(shared, rx);
        w.run_loop();
        w.finish();
    }
    unsafe { CoUninitialize() };
    let _ = done.send(());
}

impl Worker {
    fn new(sh: Arc<Shared>, rx: Receiver<Ctl>) -> Worker {
        let mut engine = Engine::new(sh.journal());
        let rules = sh.rules();
        engine.set_rules(rules.clone());
        let cfg = sh.limiter();
        let pref = sh.device_pref();
        Worker {
            sh,
            rx,
            enumerator: None,
            dev: None,
            sessions: Vec::new(),
            names: HashMap::new(),
            dev_names: HashMap::new(),
            engine,
            cfg,
            pref,
            watch: false,
            devices: Vec::new(),
            default_id: None,
            fallback: false,
            note: None,
            master: None,
            rows: Vec::new(),
            users: HashMap::new(),
            dirty: false,
            tick_n: 0,
            last_rescan_tick: 0,
            rescans: 0,
            hold: HashMap::new(),
            mirror: MirrorDetector::default(),
            rules,
        }
    }

    // ——— главный цикл ———————————————————————————————————————————————————

    fn run_loop(&mut self) {
        self.full_refresh();
        if !self.engine.journal().is_empty() {
            // прошлый запуск закончился, пока кто-то был приглушён: один такт вернёт громкость тем, кто сейчас запущен
            self.tick();
        }
        self.publish();
        let mut next_tick = Instant::now();
        loop {
            let need = self.watch || self.cfg.enabled;
            let msg = if need {
                let wait = next_tick.saturating_duration_since(Instant::now());
                match self.rx.recv_timeout(wait) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                // ничего не нужно — спим до команды, таймера нет
                match self.rx.recv() {
                    Ok(m) => Some(m),
                    Err(_) => return,
                }
            };
            if let Some(m) = msg {
                if self.handle(m) {
                    return;
                }
                // команды, накопившиеся за это время (ползунок шлёт их пачкой), выполняем сразу
                while let Ok(m) = self.rx.try_recv() {
                    if self.handle(m) {
                        return;
                    }
                }
            }
            if self.watch || self.cfg.enabled {
                let now = Instant::now();
                if now >= next_tick {
                    self.tick();
                    let step = if self.cfg.enabled { TICK_LIMITER } else { TICK_WATCH };
                    next_tick = now + step;
                }
            } else {
                next_tick = Instant::now();
            }
        }
    }

    /// Выполняет команду. `true` — программа закрывается.
    fn handle(&mut self, c: Ctl) -> bool {
        match c {
            Ctl::Stop => return true,
            Ctl::Watch(on) => {
                self.watch = on;
                if on {
                    self.full_refresh();
                    self.publish();
                }
            }
            Ctl::Volume(key, v) => {
                if !self.engine.knows(&key) {
                    self.tick();
                }
                if let Some(w) = self.engine.user_set(&self.cfg, &key, v as f32 / 100.0) {
                    self.write_volume(&key, w);
                    self.users.insert(key, v);
                }
                self.save_journal_if_dirty();
                self.publish();
            }
            Ctl::Mute(key, muted) => {
                for s in &self.sessions {
                    if s.key == key {
                        unsafe {
                            let _ = s.vol.SetMute(BOOL(if muted { 1 } else { 0 }), std::ptr::null());
                        }
                    }
                }
                for r in self.rows.iter_mut() {
                    if r.key == key {
                        r.muted = muted;
                    }
                }
                self.publish();
            }
            Ctl::Master(v) => {
                if let Some(d) = &self.dev {
                    unsafe {
                        let _ = d.master.SetMasterVolumeLevelScalar(v as f32 / 100.0, std::ptr::null());
                    }
                }
                self.read_master();
                self.publish();
            }
            Ctl::Device => {
                self.pref = self.sh.device_pref();
                self.check_device();
                self.list_devices();
                self.enum_sessions();
                self.read_master();
                self.publish();
            }
            Ctl::Rules => {
                self.rules = self.sh.rules();
                self.engine.set_rules(self.rules.clone());
                self.publish();
            }
            Ctl::Limiter => {
                let was = self.cfg.enabled;
                self.cfg = self.sh.limiter();
                if was && !self.cfg.enabled {
                    // ограничитель выключили: всем программам сразу вернуть громкость
                    self.restore_all();
                }
                self.publish();
            }
        }
        false
    }

    /// Один такт: свежие пики → ограничитель → запись громкости → окно.
    fn tick(&mut self) {
        self.tick_n = self.tick_n.wrapping_add(1);
        let due = self.tick_n % RESCAN_EVERY == 0
            || (self.dirty && self.tick_n.wrapping_sub(self.last_rescan_tick) >= RESCAN_MIN_GAP);
        if due {
            self.rescan();
        }
        let mut rows = self.read_rows();
        self.silence_mirrors(&mut rows);
        let snaps: Vec<AppSnap> = rows
            .iter()
            .map(|r| AppSnap { key: r.key.clone(), volume: r.vol, muted: r.muted, active: r.active, peak: r.peak })
            .collect();
        let out = self.engine.process(&self.cfg, &snaps);
        for (k, v) in &out.writes {
            self.write_volume(k, *v);
        }
        self.save_journal_if_dirty();
        self.users = out.users;
        self.rows = rows;
        self.publish();
        if self.watch {
            self.send_levels(&out.cuts);
        }
    }

    fn save_journal_if_dirty(&mut self) {
        if self.engine.take_dirty() {
            self.sh.save_journal(self.engine.journal());
        }
    }

    fn restore_all(&mut self) {
        let writes = self.engine.restore_all();
        for (k, v) in &writes {
            self.write_volume(k, *v);
        }
        self.save_journal_if_dirty();
    }

    /// Закрытие: вернуть громкость, которую приглушил ограничитель.
    fn finish(&mut self) {
        self.restore_all();
    }

    // ——— отправка в окно —————————————————————————————————————————————————

    fn publish(&self) {
        let apps: Vec<AppView> = self
            .rows
            .iter()
            .map(|r| AppView {
                key: r.key.clone(),
                name: r.name.clone(),
                pid: r.pid,
                count: r.count,
                volume: self.users.get(&r.key).copied().unwrap_or_else(|| to_pct(r.vol)),
                muted: r.muted,
            })
            .collect();
        self.sh.publish(Content {
            note: self.note.clone(),
            device_active: self.dev.as_ref().map(|d| d.name.clone()),
            devices: self.devices.clone(),
            master: self.master,
            apps,
        });
    }

    /// Уровни для индикаторов: при включённом ограничителе такт 50 мс, отправляем через такт (10 раз в секунду).
    fn send_levels(&mut self, cuts: &HashMap<String, u8>) {
        for r in &self.rows {
            let e = self.hold.entry(r.key.clone()).or_insert(0.0);
            if r.peak > *e {
                *e = r.peak;
            }
        }
        let every = if self.cfg.enabled { 2 } else { 1 };
        if self.tick_n % every != 0 {
            return;
        }
        let items: Vec<LevelItem> = self
            .rows
            .iter()
            .map(|r| LevelItem {
                k: r.key.clone(),
                l: if r.muted { 0 } else { peak_to_ui(self.hold.get(&r.key).copied().unwrap_or(0.0)) },
                c: cuts.get(&r.key).copied().unwrap_or(0),
            })
            .collect();
        self.hold.clear();
        self.sh.levels(items);
    }

    // ——— устройства ——————————————————————————————————————————————————————

    fn enumerator(&mut self) -> Option<IMMDeviceEnumerator> {
        if self.enumerator.is_none() {
            let made: windows::core::Result<IMMDeviceEnumerator> =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) };
            self.enumerator = made.ok();
        }
        self.enumerator.clone()
    }

    /// Открывает нужное устройство: выбранное, а если его нет — по умолчанию.
    fn open_device(&mut self) {
        self.dev = None;
        self.fallback = false;
        self.sessions.clear();
        let en = match self.enumerator() {
            Some(e) => e,
            None => {
                self.note = Some("Не удалось запустить звуковую службу Windows.".to_string());
                return;
            }
        };
        let mut picked: Option<IMMDevice> = None;
        if let Some(want) = self.pref.clone() {
            picked = find_device(&en, &want);
            if picked.is_none() {
                self.fallback = true;
            }
        }
        if picked.is_none() {
            picked = unsafe { en.GetDefaultAudioEndpoint(eRender, eConsole) }.ok();
        }
        let device = match picked {
            Some(d) => d,
            None => {
                self.note = Some("Не найдено устройство вывода звука.".to_string());
                return;
            }
        };
        match unsafe { build_dev(&device) } {
            Ok(d) => {
                self.dev = Some(d);
                self.note = if self.fallback {
                    Some("Выбранное устройство сейчас недоступно — показано устройство по умолчанию.".to_string())
                } else {
                    None
                };
            }
            Err(e) => self.note = Some(e),
        }
    }

    /// Проверяет, то ли устройство открыто, какое нужно; если нет — возвращает громкость старому и открывает нужное.
    fn check_device(&mut self) {
        let en = match self.enumerator() {
            Some(e) => e,
            None => return,
        };
        let default_id = unsafe { en.GetDefaultAudioEndpoint(eRender, eConsole).ok().and_then(|d| device_id(&d)) };
        self.default_id = default_id.clone();
        let target = match &self.pref {
            Some(p) if find_device(&en, p).is_some() => Some(p.clone()),
            _ => default_id,
        };
        let current = self.dev.as_ref().map(|d| d.id.clone());
        if target != current || self.dev.is_none() {
            // перед сменой устройства вернуть громкость программам старого
            self.restore_all();
            self.engine.forget();
            self.mirror = MirrorDetector::default();
            self.open_device();
            self.list_devices();
        }
    }

    fn list_devices(&mut self) {
        self.devices.clear();
        let en = match self.enumerator() {
            Some(e) => e,
            None => return,
        };
        unsafe {
            let default_id = en.GetDefaultAudioEndpoint(eRender, eConsole).ok().and_then(|d| device_id(&d));
            self.default_id = default_id.clone();
            let coll = match en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
                Ok(c) => c,
                Err(_) => return,
            };
            let n = coll.GetCount().unwrap_or(0);
            for i in 0..n {
                if let Ok(d) = coll.Item(i) {
                    if let Some(id) = device_id(&d) {
                        let is_default = default_id.as_deref() == Some(id.as_str());
                        let name = self.dev_names.entry(id.clone()).or_insert_with(|| device_name(&d)).clone();
                        self.devices.push(DeviceItem { id, name, is_default });
                    }
                }
            }
        }
    }

    /// Полное обновление: устройство, их список, программы, общая громкость.
    fn full_refresh(&mut self) {
        self.check_device();
        self.list_devices();
        self.enum_sessions();
        self.read_master();
        self.dirty = false;
        self.last_rescan_tick = self.tick_n;
    }

    // ——— программы ———————————————————————————————————————————————————————

    fn rescan(&mut self) {
        self.rescans = self.rescans.wrapping_add(1);
        if self.dev.is_none() || self.rescans % DEVCHECK_EVERY == 0 {
            self.check_device();
        }
        if self.rescans % DEVLIST_EVERY == 0 {
            self.list_devices();
        }
        self.enum_sessions();
        self.read_master();
        self.dirty = false;
        self.last_rescan_tick = self.tick_n;
    }

    fn enum_sessions(&mut self) {
        let mgr = match &self.dev {
            Some(d) => d.mgr.clone(),
            None => {
                self.sessions.clear();
                return;
            }
        };
        match read_sessions(&mgr, &mut self.names) {
            Ok(list) => self.sessions = list,
            Err(_) => {
                // устройство пропало или звуковая служба перезапустилась: откроем заново при следующей проверке
                self.sessions.clear();
                self.dev = None;
                self.note = Some("Звуковое устройство недоступно. Пробую подключиться снова…".to_string());
            }
        }
    }

    fn read_master(&mut self) {
        self.master = match &self.dev {
            Some(d) => unsafe {
                match (d.master.GetMasterVolumeLevelScalar(), d.master.GetMute()) {
                    (Ok(v), Ok(m)) => Some(MasterView { volume: to_pct(v), muted: m.as_bool() }),
                    _ => None,
                }
            },
            None => None,
        };
    }

    /// Читает громкость, mute, состояние и пик каждой сессии и сводит по программам.
    fn read_rows(&mut self) -> Vec<Row> {
        let mut order: Vec<String> = Vec::new();
        let mut map: HashMap<String, Row> = HashMap::new();
        let mut bad = false;
        for s in &self.sessions {
            let read = unsafe { (s.vol.GetMasterVolume(), s.vol.GetMute(), s.meter.GetPeakValue(), s.ctl.GetState()) };
            let (vol, mute, peak, state) = match read {
                (Ok(a), Ok(b), Ok(c), Ok(d)) => (a, b.as_bool(), c, d),
                _ => {
                    bad = true;
                    continue;
                }
            };
            if state == AudioSessionStateExpired {
                bad = true;
                continue;
            }
            let active = state == AudioSessionStateActive;
            let row = map.entry(s.key.clone()).or_insert_with(|| {
                order.push(s.key.clone());
                Row {
                    key: s.key.clone(),
                    name: s.name.clone(),
                    pid: s.pid,
                    count: 0,
                    vol: 0.0,
                    muted: true,
                    active: false,
                    peak: 0.0,
                }
            });
            row.count += 1;
            if s.pid != 0 && (row.pid == 0 || s.pid < row.pid) {
                row.pid = s.pid;
            }
            row.vol = row.vol.max(vol);
            row.muted = row.muted && mute;
            row.active = row.active || active;
            row.peak = row.peak.max(peak);
        }
        if bad {
            self.dirty = true;
        }
        let mut rows: Vec<Row> = order.into_iter().filter_map(|k| map.remove(&k)).collect();
        rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.key.cmp(&b.key)));
        rows
    }

    /// Убирает из такта «зеркальные» программы: у них нет собственного звука, поэтому полоска нулевая,
    /// они «не играют» и ограничитель их не трогает (а если уже приглушил — вернёт громкость).
    fn silence_mirrors(&mut self, rows: &mut [Row]) {
        let ep = match self.dev.as_ref().and_then(|d| d.meter.as_ref()) {
            Some(m) => unsafe { m.GetPeakValue().unwrap_or(0.0) },
            None => 0.0,
        };
        let obs: Vec<MirrorObs> = rows
            .iter()
            .map(|r| MirrorObs { key: r.key.clone(), volume: r.vol, peak: r.peak })
            .collect();
        let mirrors = self.mirror.update(ep, &obs);
        for r in rows.iter_mut() {
            let ignored = matches!(self.rules.get(&r.key), Some(rule) if rule.mode == Mode::Ignore);
            if ignored || mirrors.contains(&r.key) {
                r.peak = 0.0;
                r.active = false;
            }
        }
    }

    /// Записывает громкость во все сессии программы.
    fn write_volume(&mut self, key: &str, v: f32) {
        let v = v.max(0.0).min(1.0);
        let mut failed = false;
        for s in &self.sessions {
            if s.key == key && unsafe { s.vol.SetMasterVolume(v, std::ptr::null()) }.is_err() {
                failed = true;
            }
        }
        if failed {
            self.dirty = true;
        }
    }
}

// ——— функции для Windows ————————————————————————————————————————————————

/// Список аудио-сессий устройства. Просроченные пропускаются.
fn read_sessions(mgr: &IAudioSessionManager2, names: &mut HashMap<u32, String>) -> Result<Vec<Sess>, String> {
    let mut list: Vec<Sess> = Vec::new();
    unsafe {
        let en = mgr.GetSessionEnumerator().map_err(|_| "нет списка сессий".to_string())?;
        let n = en.GetCount().map_err(|_| "нет числа сессий".to_string())?;
        for i in 0..n {
            let ctl = match en.GetSession(i) {
                Ok(c) => c,
                Err(_) => continue,
            };
            if let Ok(st) = ctl.GetState() {
                if st == AudioSessionStateExpired {
                    continue;
                }
            }
            let ctl2: IAudioSessionControl2 = match ctl.cast() {
                Ok(c) => c,
                Err(_) => continue,
            };
            let vol: ISimpleAudioVolume = match ctl.cast() {
                Ok(c) => c,
                Err(_) => continue,
            };
            let meter: IAudioMeterInformation = match ctl.cast() {
                Ok(c) => c,
                Err(_) => continue,
            };
            let pid = ctl2.GetProcessId().unwrap_or(0);
            let (key, name) = identify(names, pid);
            list.push(Sess { key, name, pid, ctl, vol, meter });
        }
    }
    // PID в памяти оставляем только у тех, кто сейчас в списке: номера процессов Windows использует повторно
    let seen: Vec<u32> = list.iter().map(|s| s.pid).collect();
    names.retain(|p, _| seen.contains(p));
    Ok(list)
}

/// Постоянное имя (ключ) и красивое название программы по номеру процесса.
fn identify(cache: &mut HashMap<u32, String>, pid: u32) -> (String, String) {
    if pid == 0 {
        return ("system".to_string(), "Системные звуки".to_string());
    }
    if !cache.contains_key(&pid) {
        for (p, exe) in list_procs() {
            cache.insert(p, exe);
        }
        // процесса в списке нет (уже закрылся) — запоминаем пустое имя, чтобы не просматривать список снова и снова
        cache.entry(pid).or_insert_with(String::new);
    }
    let exe = cache.get(&pid).cloned().unwrap_or_default();
    if exe.is_empty() {
        return (format!("pid{}", pid), format!("Процесс {}", pid));
    }
    let stem = if exe.to_lowercase().ends_with(".exe") { exe[..exe.len() - 4].to_string() } else { exe.clone() };
    let key = stem.to_lowercase();
    let name = match FRIENDLY.iter().find(|(k, _)| *k == key) {
        Some((_, n)) => n.to_string(),
        None => {
            let mut chars = stem.chars();
            match chars.next() {
                Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                None => key.clone(),
            }
        }
    };
    (key, name)
}

/// Все запущенные процессы: (номер, имя файла). Один снимок списка; делается только когда встретилась новая программа.
fn list_procs() -> Vec<(u32, String)> {
    let mut out: Vec<(u32, String)> = Vec::new();
    unsafe {
        let snap = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            Ok(h) => h,
            Err(_) => return out,
        };
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

unsafe fn device_id(d: &IMMDevice) -> Option<String> {
    let p = d.GetId().ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const c_void));
    s
}

/// Начало PROPVARIANT в памяти (раскладка описана Microsoft и не меняется).
#[repr(C)]
struct RawPropVariant {
    vt: u16,
    _r1: u16,
    _r2: u16,
    _r3: u16,
    ptr: *const u16,
}

/// Название устройства («Наушники (Realtek Audio)»). Если Windows не ответила — общее слово.
pub(crate) unsafe fn device_name(d: &IMMDevice) -> String {
    let fallback = "Устройство вывода".to_string();
    let store = match d.OpenPropertyStore(STGM_READ) {
        Ok(s) => s,
        Err(_) => return fallback,
    };
    let mut value = match store.GetValue(&PKEY_Device_FriendlyName) {
        Ok(v) => v,
        Err(_) => return fallback,
    };
    // Тип PROPVARIANT в библиотеке закрыт, поэтому читаем строку по раскладке из документации Microsoft:
    // тип (VT_LPWSTR = 31), три зарезервированных слова, затем указатель на строку со смещением 8.
    let name = if std::mem::size_of_val(&value) >= 16 {
        let raw = &value as *const _ as *const RawPropVariant;
        if (*raw).vt == 31 && !(*raw).ptr.is_null() {
            let mut units: Vec<u16> = Vec::new();
            let mut i = 0usize;
            while i < 512 {
                let c = *(*raw).ptr.add(i);
                if c == 0 {
                    break;
                }
                units.push(c);
                i += 1;
            }
            String::from_utf16_lossy(&units)
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    let _ = PropVariantClear(&mut value);
    if name.is_empty() {
        fallback
    } else {
        name
    }
}

/// Устройство вывода по идентификатору (только включённые).
fn find_device(en: &IMMDeviceEnumerator, want: &str) -> Option<IMMDevice> {
    unsafe {
        let coll = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).ok()?;
        let n = coll.GetCount().ok()?;
        for i in 0..n {
            if let Ok(d) = coll.Item(i) {
                if device_id(&d).as_deref() == Some(want) {
                    return Some(d);
                }
            }
        }
    }
    None
}

unsafe fn build_dev(device: &IMMDevice) -> Result<Dev, String> {
    let id = device_id(device).ok_or_else(|| "Не удалось определить устройство вывода.".to_string())?;
    let name = device_name(device);
    let mgr = device
        .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
        .map_err(|_| "Не удалось получить список программ со звуком.".to_string())?;
    let master = device
        .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
        .map_err(|_| "Не удалось получить общую громкость устройства.".to_string())?;
    let meter = device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
    Ok(Dev { id, name, mgr, master, meter })
}
