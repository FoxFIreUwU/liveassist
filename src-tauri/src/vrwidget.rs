//! Виджет стримера для SteamVR (вкладка «VR-виджет»): чат внутри шлема.
//!
//! Окно в SteamVR рисует отдельная программа — Python-скрипт `vr/live_vr.py`. Здесь мы только запускаем его
//! **отдельным процессом** и следим за ним, поэтому любой его сбой (вылет, зависание, нет SteamVR, нет библиотек)
//! не трогает остальную программу:
//!   • процесс не наш поток: упал — мы получаем код выхода, показываем причину и (по настройке) перезапускаем;
//!   • «Остановить» — просим скрипт выйти сам (он убирает окна из SteamVR), через 8 с добиваем;
//!   • «Крашнуть процесс» — сразу убиваем процесс (на случай полного зависания);
//!   • закрылась или упала сама программа — у скрипта закрывается stdin, и он выходит сам (не остаётся «призраком»);
//!   • скрипт общается с LiveAssist по тому же WebSocket, что и оверлей OBS: Rust и скрипт больше ничем не связаны.
//! Позже скрипт можно заменить на Rust-версию: менять нужно только `build_args` и `find_python`.
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::state::SharedState;

const FILE: &str = "vr_widget.json";
const LOG_KEEP: usize = 200;
const LOG_SHOWN: usize = 60;
const STOP_GRACE: Duration = Duration::from_secs(8);
/// Сколько раз подряд перезапускать упавший процесс за окно времени (дальше — показываем ошибку и ждём человека).
const MAX_AUTO_RESTARTS: usize = 3;
const RESTART_WINDOW: Duration = Duration::from_secs(120);
const PLACES: [&str; 5] = ["saved", "world", "left", "right", "head"];
/// Библиотеки: (имя модуля для проверки, имя для pip, обязательная).
const LIBS: [(&str, &str, bool); 4] = [("openvr", "openvr", true), ("PIL", "pillow", true), ("glfw", "glfw", false), ("OpenGL", "PyOpenGL", false)];
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

// ---------- настройки ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct VrSettings {
    /// Путь к python.exe; пусто — искать самому (`python`, `py -3`, `python3`).
    pub python: String,
    /// Где повесить окно при запуске: `saved` (как запомнено), `world`, `left`, `right`, `head`.
    pub place: String,
    /// Отдавать картинку в SteamVR текстурой видеокарты (без мерцания). Нет библиотек — скрипт сам перейдёт на файлы.
    pub gpu: bool,
    /// Демо: фальшивый чат вместо настоящего (проверить только VR, без LiveAssist).
    pub demo: bool,
    /// Запускать виджет вместе с программой.
    pub autostart: bool,
    /// Перезапускать, если процесс упал (не больше 3 раз за 2 минуты).
    pub auto_restart: bool,
    /// Подробный вывод скрипта в журнал (что видят контроллеры, медленная перерисовка).
    pub debug: bool,
}

impl Default for VrSettings {
    fn default() -> Self {
        VrSettings { python: String::new(), place: "saved".into(), gpu: true, demo: false, autostart: false, auto_restart: true, debug: false }
    }
}

impl VrSettings {
    /// Приводит присланное окном к допустимому виду (окну не доверяем).
    fn sanitized(mut self) -> Self {
        self.python = self.python.trim().trim_matches('"').trim().chars().filter(|c| *c != '\0').take(400).collect();
        if !PLACES.contains(&self.place.as_str()) {
            self.place = "saved".into();
        }
        self
    }
}

// ---------- состояние ----------

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum RunState {
    Stopped,
    Starting,
    Running,
    Stopping,
    Crashed,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum StopKind {
    Soft,
    Hard,
}

/// Что нужно, чтобы запустить скрипт (находит команда, не сервис).
#[derive(Debug, Clone)]
pub struct Launch {
    pub script: PathBuf,
    pub icon: Option<PathBuf>,
    pub port: Option<u16>,
}

struct Inner {
    settings: VrSettings,
    state: RunState,
    pid: Option<u32>,
    stdin: Option<ChildStdin>,
    started_ms: Option<u64>,
    message: String,
    installing: bool,
    script_found: bool,
    log: VecDeque<String>,
    /// Номер запуска: события от старого процесса (позднее «умер», строки журнала) не должны менять состояние нового.
    gen: u64,
    stop: Option<StopKind>,
    restart_after: bool,
    shutting_down: bool,
    launch: Option<Launch>,
    crashes: VecDeque<Instant>,
}

#[derive(Clone)]
pub struct VrService {
    dir: PathBuf,
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VrStatus {
    state: RunState,
    pid: Option<u32>,
    started_ms: Option<u64>,
    message: String,
    installing: bool,
    script_found: bool,
    settings: VrSettings,
    log: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VrEnv {
    /// Версия Python или `None`, если не найден.
    python: Option<String>,
    /// Без этого окно не запустится (имена для `pip install`).
    missing: Vec<String>,
    /// Без этого работает, но хуже (GPU-режим).
    optional_missing: Vec<String>,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl VrService {
    pub fn load(dir: &Path) -> Self {
        let settings: VrSettings = crate::config::load_json::<VrSettings>(dir, FILE).sanitized();
        VrService {
            dir: dir.to_path_buf(),
            inner: Arc::new(Mutex::new(Inner {
                settings,
                state: RunState::Stopped,
                pid: None,
                stdin: None,
                started_ms: None,
                message: String::new(),
                installing: false,
                script_found: true,
                log: VecDeque::new(),
                gen: 0,
                stop: None,
                restart_after: false,
                shutting_down: false,
                launch: None,
                crashes: VecDeque::new(),
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn snapshot(g: &Inner) -> VrStatus {
        let skip = g.log.len().saturating_sub(LOG_SHOWN);
        VrStatus {
            state: g.state,
            pid: g.pid,
            started_ms: g.started_ms,
            message: g.message.clone(),
            installing: g.installing,
            script_found: g.script_found,
            settings: g.settings.clone(),
            log: g.log.iter().skip(skip).cloned().collect(),
        }
    }

    pub fn status(&self) -> VrStatus {
        Self::snapshot(&self.lock())
    }

    fn emit(&self, app: &AppHandle) {
        let _ = app.emit_all("vr-status", self.status());
    }

    fn log(&self, app: &AppHandle, line: String) {
        {
            let mut g = self.lock();
            g.log.push_back(line.clone());
            while g.log.len() > LOG_KEEP {
                g.log.pop_front();
            }
        }
        let _ = app.emit_all("vr-log", line);
    }

    pub fn set_script_found(&self, found: bool) {
        self.lock().script_found = found;
    }

    pub fn settings_set(&self, app: &AppHandle, settings: VrSettings) -> Result<VrStatus, String> {
        let settings = settings.sanitized();
        crate::config::save_json(&self.dir, FILE, &settings)?;
        self.lock().settings = settings;
        self.emit(app);
        Ok(self.status())
    }

    /// Ставит состояние «упал / не запустился» с понятным сообщением.
    fn fail(&self, app: &AppHandle, msg: String) {
        {
            let mut g = self.lock();
            g.state = RunState::Crashed;
            g.pid = None;
            g.stdin = None;
            g.started_ms = None;
            g.message = msg;
        }
        self.emit(app);
    }

    // ---------- запуск ----------

    pub fn start(&self, app: &AppHandle, launch: Launch) -> Result<(), String> {
        let settings = {
            let mut g = self.lock();
            if g.installing {
                return Err("Идёт установка библиотек: дождитесь её окончания.".into());
            }
            if matches!(g.state, RunState::Starting | RunState::Running | RunState::Stopping) {
                return Err("Виджет уже запущен.".into());
            }
            g.state = RunState::Starting; // занимаем место до запуска процесса: второй «Запустить» не пройдёт
            g.message = "Запускается…".into();
            g.launch = Some(launch.clone());
            g.settings.clone()
        };
        self.emit(app);
        let result = self.spawn(app, &settings, &launch);
        if let Err(e) = &result {
            self.fail(app, e.clone());
        }
        result
    }

    fn spawn(&self, app: &AppHandle, settings: &VrSettings, launch: &Launch) -> Result<(), String> {
        let (prog, pre) = find_python(&settings.python)?;
        let mut cmd = Command::new(&prog);
        cmd.args(&pre)
            .args(["-X", "utf8", "-u"])
            .arg(&launch.script)
            .args(build_args(settings, launch))
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = launch.script.parent() {
            cmd.current_dir(dir);
        }
        hide_window(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| format!("Не удалось запустить Python ({}): {}", prog, e))?;
        let (stdin, stdout, stderr, pid) = (child.stdin.take(), child.stdout.take(), child.stderr.take(), child.id());
        let gen = {
            let mut g = self.lock();
            g.gen += 1;
            g.pid = Some(pid);
            g.stdin = stdin;
            g.started_ms = Some(now_ms());
            g.stop = None;
            g.message = "Запускается…".into();
            g.log.clear();
            g.gen
        };
        self.log(app, format!("запуск: процесс {}", pid));
        if let Some(r) = stdout {
            self.pump(app.clone(), Some(gen), r);
        }
        if let Some(r) = stderr {
            self.pump(app.clone(), Some(gen), r);
        }
        let me = self.clone();
        let app2 = app.clone();
        let spawned = thread::Builder::new().name("vr-wait".into()).spawn(move || {
            let code = child.wait().ok().and_then(|s| s.code());
            me.on_exit(&app2, gen, code);
        });
        if spawned.is_err() {
            kill_pid(pid);
            return Err("Не удалось создать поток слежения за процессом.".into());
        }
        self.emit(app);
        // Сторож запуска: скрипт сам выходит через 25 с, но если и он завис — скажем человеку, что делать.
        let (me, app3) = (self.clone(), app.clone());
        let _ = thread::Builder::new().name("vr-startwatch".into()).spawn(move || {
            thread::sleep(Duration::from_secs(35));
            let stuck = {
                let mut g = me.lock();
                let stuck = g.gen == gen && g.state == RunState::Starting;
                if stuck {
                    g.message = "Запуск затянулся: SteamVR не отвечает. Нажмите «Крашнуть процесс», проверьте SteamVR и запустите снова.".into();
                }
                stuck
            };
            if stuck {
                me.emit(&app3);
            }
        });
        Ok(())
    }

    /// Читает вывод процесса построчно в журнал. `gen = None` — вывод установки библиотек (маркеров нет).
    fn pump<R: Read + Send + 'static>(&self, app: AppHandle, gen: Option<u64>, r: R) {
        let me = self.clone();
        let _ = thread::Builder::new().name("vr-log".into()).spawn(move || {
            for chunk in BufReader::new(r).split(b'\n') {
                let Ok(bytes) = chunk else { break };
                let text: String = String::from_utf8_lossy(&bytes).trim_end().chars().take(300).collect();
                if text.is_empty() {
                    continue;
                }
                if let Some(gen) = gen {
                    if me.lock().gen != gen {
                        break; // это уже вывод старого процесса
                    }
                    if text == "@@ready" {
                        let changed = {
                            let mut g = me.lock();
                            let was = g.state == RunState::Starting;
                            if was {
                                g.state = RunState::Running;
                                g.message = "Работает.".into();
                            }
                            was
                        };
                        if changed {
                            me.emit(&app);
                        }
                        continue;
                    }
                }
                me.log(&app, text);
            }
        });
    }

    fn on_exit(&self, app: &AppHandle, gen: u64, code: Option<i32>) {
        let mut restart: Option<(Launch, Duration)> = None;
        {
            let mut g = self.lock();
            if g.gen != gen {
                return;
            }
            g.pid = None;
            g.stdin = None;
            g.started_ms = None;
            let stop = g.stop.take();
            let last = g.log.back().cloned().unwrap_or_default();
            let mut pending_restart = std::mem::take(&mut g.restart_after);
            if g.shutting_down {
                g.state = RunState::Stopped;
                pending_restart = false;
            } else {
                match (stop, code) {
                    (Some(StopKind::Soft), _) => {
                        g.state = RunState::Stopped;
                        g.message = "Остановлен.".into();
                    }
                    (Some(StopKind::Hard), _) => {
                        g.state = RunState::Stopped;
                        g.message = "Процесс завершён принудительно. Программа работает как обычно.".into();
                    }
                    (None, Some(0)) => {
                        g.state = RunState::Stopped;
                        g.message = "Виджет закрылся сам (например, закрыт SteamVR).".into();
                    }
                    (None, Some(2)) => {
                        g.state = RunState::Crashed;
                        g.message = format!("Не запустился: {}", if last.is_empty() { "см. журнал" } else { &last });
                    }
                    (None, Some(3)) => {
                        // OpenGL завис при запуске: чаще всего проходит со второй попытки
                        g.state = RunState::Crashed;
                        let now = Instant::now();
                        g.crashes.push_back(now);
                        if g.crashes.len() <= 2 {
                            pending_restart = true;
                            g.message = "OpenGL завис при запуске. Пробую ещё раз…".into();
                        } else {
                            g.message = "OpenGL (режим GPU) зависает при запуске. Перезапустите SteamVR или выключите «Видеокарта вместо файлов» в настройках.".into();
                        }
                    }
                    (None, c) => {
                        g.state = RunState::Crashed;
                        let c = c.map(|c| format!(" (код {})", c)).unwrap_or_default();
                        g.message = format!("Процесс виджета упал{}. Программа работает как обычно.", c);
                        let now = Instant::now();
                        while g.crashes.front().map_or(false, |t| now.duration_since(*t) > RESTART_WINDOW) {
                            g.crashes.pop_front();
                        }
                        g.crashes.push_back(now);
                        if g.settings.auto_restart && g.crashes.len() <= MAX_AUTO_RESTARTS {
                            pending_restart = true;
                            g.message.push_str(" Перезапускаю…");
                        } else if g.settings.auto_restart {
                            g.message.push_str(" Слишком много падений подряд — автоперезапуск остановлен.");
                        }
                    }
                }
            }
            if pending_restart {
                if let Some(l) = g.launch.clone() {
                    let delay = if stop.is_some() { Duration::from_millis(300) } else { Duration::from_secs(2) };
                    restart = Some((l, delay));
                }
            }
        }
        self.log(app, format!("процесс завершился, код: {}", code.map(|c| c.to_string()).unwrap_or_else(|| "нет".into())));
        self.emit(app);
        if let Some((launch, delay)) = restart {
            let (me, app2) = (self.clone(), app.clone());
            let _ = thread::Builder::new().name("vr-restart".into()).spawn(move || {
                thread::sleep(delay);
                let ok = {
                    let g = me.lock();
                    g.gen == gen && !g.shutting_down && matches!(g.state, RunState::Crashed | RunState::Stopped)
                };
                if ok {
                    let _ = me.start(&app2, launch); // ошибку start уже записал в состояние
                }
            });
        }
    }

    // ---------- остановка ----------

    /// «Остановить»: просим скрипт выйти сам (он убирает окна из SteamVR); не вышел за 8 с — убиваем.
    pub fn stop(&self, app: &AppHandle) {
        self.stop_impl(app, false);
    }

    fn stop_impl(&self, app: &AppHandle, restart: bool) {
        let (pid, gen) = {
            let mut g = self.lock();
            if !matches!(g.state, RunState::Starting | RunState::Running) {
                return;
            }
            g.stop = Some(StopKind::Soft);
            g.restart_after = restart;
            g.state = RunState::Stopping;
            g.message = if restart { "Сброс: перезапускаю виджет…".into() } else { "Останавливается…".into() };
            if let Some(mut si) = g.stdin.take() {
                let _ = si.write_all(b"quit\n");
                let _ = si.flush();
            } // stdin закрывается здесь: это тоже сигнал выхода
            (g.pid, g.gen)
        };
        self.emit(app);
        if let Some(pid) = pid {
            let me = self.clone();
            let _ = thread::Builder::new().name("vr-stop".into()).spawn(move || {
                thread::sleep(STOP_GRACE);
                let still = { let g = me.lock(); g.gen == gen && g.pid == Some(pid) };
                if still {
                    kill_pid(pid);
                }
            });
        }
    }

    /// «Крашнуть процесс»: сразу и без вопросов (для полного зависания). Автоперезапуска после этого нет.
    pub fn kill(&self, app: &AppHandle) {
        self.kill_impl(app, false);
    }

    fn kill_impl(&self, app: &AppHandle, restart: bool) {
        let pid = {
            let mut g = self.lock();
            let Some(pid) = g.pid else { return };
            g.stop = Some(StopKind::Hard);
            g.restart_after = restart;
            g.state = RunState::Stopping;
            g.message = if restart { "Сброс: перезапускаю виджет…".into() } else { "Завершается принудительно…".into() };
            g.stdin = None;
            pid
        };
        self.emit(app);
        kill_pid(pid);
    }

    /// «Сбросить виджет»: забыть сохранённое место, размер и наклон луча. Работал — перезапускаем (выходит сам, не вышел за 8 с — убиваем).
    pub fn reset(&self, app: &AppHandle, launch: Launch) {
        let removed = remove_saved_config();
        let was_running = {
            let mut g = self.lock();
            g.launch = Some(launch);
            g.pid.is_some()
        };
        self.log(app, if removed { "сброс: сохранённые место, размер и наклон луча удалены".into() } else { "сброс: сохранённых данных не было".into() });
        if was_running {
            // Мягко: принудительное завершение процесса с OpenGL может оставить SteamVR/драйвер в странном состоянии,
            // и следующий запуск зависнет. Не вышел за 8 с — сторож убьёт сам.
            self.stop_impl(app, true);
        } else {
            self.lock().message = "Сброшено: при запуске окно появится перед вами на значениях по умолчанию.".into();
            self.emit(app);
        }
    }

    /// Выход из программы: даём скрипту секунду убрать окна из SteamVR, потом убиваем.
    pub fn shutdown(&self) {
        let (pid, gen) = {
            let mut g = self.lock();
            g.shutting_down = true;
            if let Some(mut si) = g.stdin.take() {
                let _ = si.write_all(b"quit\n");
            }
            (g.pid, g.gen)
        };
        let Some(pid) = pid else { return };
        let deadline = Instant::now() + Duration::from_millis(1000);
        while Instant::now() < deadline {
            let gone = {
                let g = self.lock();
                g.gen != gen || g.pid != Some(pid)
            };
            if gone {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        kill_pid(pid);
    }

    // ---------- Python и библиотеки ----------

    pub fn check(&self) -> VrEnv {
        let setting = self.lock().settings.python.clone();
        match find_python(&setting) {
            Err(_) => VrEnv { python: None, missing: vec![], optional_missing: vec![] },
            Ok((prog, pre)) => {
                let mods: Vec<String> = LIBS.iter().map(|l| format!("'{}'", l.0)).collect();
                let code = format!(
                    "import importlib.util as u,sys;print(sys.version.split()[0]);print(','.join(m for m in ({},) if u.find_spec(m) is None))",
                    mods.join(",")
                );
                let mut cmd = Command::new(prog);
                cmd.args(pre).arg("-c").arg(code);
                hide_window(&mut cmd);
                let out = cmd.output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
                parse_env(&out)
            }
        }
    }

    /// «Установить библиотеки»: pip в отдельном процессе, вывод — в журнал.
    pub fn install(&self, app: &AppHandle) -> Result<(), String> {
        {
            let g = self.lock();
            if g.installing {
                return Err("Установка уже идёт.".into());
            }
            if g.pid.is_some() {
                return Err("Сначала остановите виджет.".into());
            }
        }
        let (prog, pre) = find_python(&self.lock().settings.python)?;
        let mut cmd = Command::new(&prog);
        cmd.args(&pre).args(["-m", "pip", "install", "--disable-pip-version-check"]);
        cmd.args(LIBS.iter().map(|l| l.1)).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
        hide_window(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| format!("Не удалось запустить pip: {}", e))?;
        {
            let mut g = self.lock();
            g.installing = true;
            g.message = "Устанавливаю библиотеки (pip)…".into();
        }
        self.emit(app);
        if let Some(r) = child.stdout.take() {
            self.pump(app.clone(), None, r);
        }
        if let Some(r) = child.stderr.take() {
            self.pump(app.clone(), None, r);
        }
        let (me, app2) = (self.clone(), app.clone());
        let _ = thread::Builder::new().name("vr-pip".into()).spawn(move || {
            let ok = child.wait().map(|s| s.success()).unwrap_or(false);
            {
                let mut g = me.lock();
                g.installing = false;
                g.message = if ok { "Библиотеки установлены.".into() } else { "Установка не удалась: подробности в журнале (нужен интернет).".into() };
            }
            me.emit(&app2);
        });
        Ok(())
    }
}

// ---------- чистые функции (их проверяют тесты внизу) ----------

/// Аргументы скрипта по настройкам.
fn build_args(s: &VrSettings, l: &Launch) -> Vec<String> {
    let mut a: Vec<String> = vec!["--managed".into()];
    if let Some(icon) = &l.icon {
        a.push("--icon".into());
        a.push(icon.to_string_lossy().into_owned());
    }
    if s.demo {
        a.push("--demo".into());
    } else if let Some(p) = l.port {
        a.push("--port".into());
        a.push(p.to_string());
    }
    if s.place != "saved" && PLACES.contains(&s.place.as_str()) {
        a.push("--mode".into());
        a.push(s.place.clone());
    }
    if !s.gpu {
        a.push("--no-gpu".into());
    }
    if s.debug {
        a.push("--debug-input".into());
    }
    a
}

/// Ответ пробного скрипта: строка 1 — версия Python, строка 2 — недостающие модули через запятую.
fn parse_env(out: &str) -> VrEnv {
    let mut lines = out.lines();
    let python = lines.next().map(|l| l.trim().to_string()).filter(|l| !l.is_empty());
    let absent: Vec<&str> = lines.next().unwrap_or("").split(',').map(|m| m.trim()).filter(|m| !m.is_empty()).collect();
    let (mut missing, mut optional_missing) = (vec![], vec![]);
    for (module, pip, required) in LIBS.iter() {
        if absent.contains(module) {
            if *required { missing.push(pip.to_string()) } else { optional_missing.push(pip.to_string()) }
        }
    }
    VrEnv { python, missing, optional_missing }
}

fn hide_window(_cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        _cmd.creation_flags(NO_WINDOW);
    }
}

fn kill_pid(pid: u32) {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("taskkill");
        c.args(["/F", "/T", "/PID", &pid.to_string()]);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("kill");
        c.args(["-9", &pid.to_string()]);
        c
    };
    hide_window(&mut cmd);
    let _ = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Python запускается ли: `python --version` печатает «Python 3.x» (заглушка Microsoft Store — нет).
fn probe(prog: &str, pre: &[&str]) -> bool {
    let mut cmd = Command::new(prog);
    cmd.args(pre).arg("--version").stdin(Stdio::null());
    hide_window(&mut cmd);
    match cmd.output() {
        Ok(o) => o.status.success() && (String::from_utf8_lossy(&o.stdout).starts_with("Python") || String::from_utf8_lossy(&o.stderr).starts_with("Python")),
        Err(_) => false,
    }
}

fn find_python(setting: &str) -> Result<(String, Vec<String>), String> {
    let setting = setting.trim();
    if !setting.is_empty() {
        return if probe(setting, &[]) {
            Ok((setting.to_string(), vec![]))
        } else {
            Err(format!("Python по пути «{}» не запускается. Проверьте путь в настройках или очистите поле.", setting))
        };
    }
    for (prog, pre) in [("python", vec![]), ("py", vec!["-3"]), ("python3", vec![])] {
        if probe(prog, &pre) {
            return Ok((prog.to_string(), pre.into_iter().map(String::from).collect()));
        }
    }
    Err("Python не найден. Установите Python 3.10+ с python.org (отметьте «Add to PATH») или укажите путь к python.exe в настройках.".into())
}

/// Файл, где скрипт запоминает место, размер и наклон луча (та же папка, что в `live_vr.py`).
fn saved_config_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("HOME")).or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(base).join("LiveAssistVR").join("config.json"))
}

fn remove_saved_config() -> bool {
    saved_config_path().map_or(false, |p| std::fs::remove_file(p).is_ok())
}

/// Ищет скрипт и иконку: в ресурсах установленной программы, потом рядом с .exe, потом в папке разработки (`src-tauri/vr`).
fn locate(app: &AppHandle) -> Option<(PathBuf, Option<PathBuf>)> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(p) = app.path_resolver().resolve_resource("vr/live_vr.py") {
        if let Some(d) = p.parent() {
            dirs.push(d.to_path_buf());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            dirs.push(d.join("vr"));
            dirs.push(d.join("../../vr"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("vr"));
        dirs.push(cwd.join("src-tauri/vr"));
    }
    dirs.into_iter().find(|d| d.join("live_vr.py").is_file()).map(|d| {
        let icon = Some(d.join("icon.png")).filter(|i| i.is_file());
        (d.join("live_vr.py"), icon)
    })
}

fn launch_for(app: &AppHandle, state: &SharedState) -> Result<Launch, String> {
    let found = locate(app);
    state.vr.set_script_found(found.is_some());
    let (script, icon) = found.ok_or("Файл виджета (vr/live_vr.py) не найден рядом с программой. Переустановите программу или скопируйте папку vr.")?;
    Ok(Launch { script, icon, port: state.server_info().port })
}

/// Автозапуск вместе с программой (если включён в настройках). Ждём пару секунд, чтобы сервер и окно успели подняться.
pub fn autostart(app: AppHandle, state: SharedState) {
    if !state.vr.status().settings.autostart {
        return;
    }
    let _ = thread::Builder::new().name("vr-autostart".into()).spawn(move || {
        thread::sleep(Duration::from_secs(3));
        match launch_for(&app, &state) {
            Ok(l) => {
                let _ = state.vr.start(&app, l);
            }
            Err(e) => state.vr.fail(&app, e),
        }
    });
}

// ---------- команды окна (регистрируются в main.rs; фронтенд зовёт их через js/api.js) ----------

#[tauri::command]
pub fn vr_get(app: AppHandle, state: tauri::State<'_, SharedState>) -> VrStatus {
    state.vr.set_script_found(locate(&app).is_some());
    state.vr.status()
}

#[tauri::command]
pub fn vr_settings_set(app: AppHandle, state: tauri::State<'_, SharedState>, settings: VrSettings) -> Result<VrStatus, String> {
    state.vr.settings_set(&app, settings)
}

#[tauri::command]
pub async fn vr_start(app: AppHandle, state: tauri::State<'_, SharedState>) -> Result<(), String> {
    let launch = launch_for(&app, &state)?;
    state.vr.start(&app, launch)
}

#[tauri::command]
pub async fn vr_stop(app: AppHandle, state: tauri::State<'_, SharedState>) -> Result<(), String> {
    state.vr.stop(&app);
    Ok(())
}

/// «Крашнуть процесс».
#[tauri::command]
pub async fn vr_kill(app: AppHandle, state: tauri::State<'_, SharedState>) -> Result<(), String> {
    state.vr.kill(&app);
    Ok(())
}

#[tauri::command]
pub async fn vr_reset(app: AppHandle, state: tauri::State<'_, SharedState>) -> Result<(), String> {
    let launch = launch_for(&app, &state)?;
    state.vr.reset(&app, launch);
    Ok(())
}

#[tauri::command]
pub async fn vr_check(state: tauri::State<'_, SharedState>) -> Result<VrEnv, String> {
    let vr = state.vr.clone();
    tauri::async_runtime::spawn_blocking(move || vr.check()).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn vr_install(app: AppHandle, state: tauri::State<'_, SharedState>) -> Result<(), String> {
    let vr = state.vr.clone();
    tauri::async_runtime::spawn_blocking(move || vr.install(&app)).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(port: Option<u16>) -> Launch {
        Launch { script: PathBuf::from("vr/live_vr.py"), icon: Some(PathBuf::from("vr/icon.png")), port }
    }

    #[test]
    fn default_args_use_server_port_and_saved_place() {
        let a = build_args(&VrSettings::default(), &launch(Some(47801)));
        assert_eq!(a, ["--managed", "--icon", "vr/icon.png", "--port", "47801"]);
    }

    #[test]
    fn settings_become_flags() {
        let s = VrSettings { place: "head".into(), gpu: false, demo: true, debug: true, ..Default::default() };
        let a = build_args(&s, &launch(Some(47801)));
        assert!(a.contains(&"--demo".to_string()) && !a.contains(&"--port".to_string()));
        assert!(a.windows(2).any(|w| w == ["--mode", "head"]));
        assert!(a.contains(&"--no-gpu".to_string()) && a.contains(&"--debug-input".to_string()));
    }

    #[test]
    fn sanitize_rejects_unknown_place_and_trims_python() {
        let s = VrSettings { place: "ceiling".into(), python: "  \"C:\\Python312\\python.exe\" ".into(), ..Default::default() }.sanitized();
        assert_eq!(s.place, "saved");
        assert_eq!(s.python, "C:\\Python312\\python.exe");
    }

    #[test]
    fn env_probe_output_is_parsed() {
        let e = parse_env("3.12.1\nopenvr,glfw\n");
        assert_eq!(e.python.as_deref(), Some("3.12.1"));
        assert_eq!(e.missing, ["openvr"]);
        assert_eq!(e.optional_missing, ["glfw"]);
        let ok = parse_env("3.11.0\n\n");
        assert!(ok.missing.is_empty() && ok.optional_missing.is_empty());
        assert!(parse_env("").python.is_none());
    }

    #[test]
    fn settings_file_missing_fields_get_defaults() {
        let s: VrSettings = serde_json::from_str("{\"demo\":true}").unwrap();
        assert!(s.demo && s.gpu && s.auto_restart && !s.autostart);
    }
}
