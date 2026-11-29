//! Музыка. Сейчас здесь «Сейчас играет» для виджета «Плеер»: программа читает системный плеер
//! Windows (то, что показывается в окошке громкости: Spotify, браузер, Яндекс Музыка…) и раздаёт
//! название, исполнителя, обложку и позицию в окно программы и в оверлей OBS.
//! Очередь заказов по команде !song, пауза, пропуск — пункт 3.7 плана, их здесь пока нет.
//!
//! Устройство:
//!   • `pick.rs`  — чистая логика: какое приложение показывать, как узнать его после переименования,
//!                  как считать время. Проверяется обычными тестами.
//!   • `spectrum.rs` — анализ звука для визуализатора: БПФ, 16 полос, автоусиление (чистая математика, тесты).
//!   • `audio.rs` — только Windows: захват системного звука (loopback) и подача его в `spectrum`; включается лишь
//!                  когда нужен живой визуализатор и играет трек.
//!   • `win.rs`   — только Windows: подписка на события системного плеера (опроса по таймеру нет,
//!                  поток спит, пока ничего не происходит) и чтение обложки.
//!   • этот файл — общее состояние, запись выбора на диск, рассылка и команды для интерфейса.
//! Rust — единственный источник правды: окно и страницы OBS только показывают то, что отсюда пришло.
//! Обложка попадает в оверлей картинкой внутри данных (`data:image/…`), поэтому оверлею не нужен
//! доступ к интернету или к диску.
pub mod pick;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod spectrum;
#[cfg(windows)]
mod audio;
#[cfg(all(windows, feature = "app-loopback"))]
mod audio_app;
#[cfg(windows)]
mod procs;
#[cfg(windows)]
mod win;

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::config;
use crate::server::hub::Hub;
use crate::state::SharedState;
use pick::{Session, Source, SourceItem, TrackState};

/// Файл с выбором приложения в папке данных (рядом с `settings.json`).
const FILE: &str = "music.json";
/// Позиция «ушла» от ожидаемой больше чем на столько мс — считаем перемоткой и сообщаем заново.
const SEEK_SLACK_MS: u64 = 2_000;

/// Что можно сказать потоку, читающему Windows.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Wake {
    /// Что-то изменилось — прочитать всё заново.
    Refresh,
    /// Изменился список приложений — заново подписаться на их события и прочитать.
    Resub,
    /// Программа закрывается.
    Stop,
}

/// Что можно сказать потоку захвата звука.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum AudioCtl {
    /// Включить (`true`) или выключить (`false`) захват.
    Want(bool),
    /// Устройство вывода пропало или сменилось — открыть захват заново.
    Rebuild,
    /// Программа закрывается.
    Stop,
}

/// Столько мс без звука от Windows — считаем, что тихо, и опускаем столбики.
const LEVELS_IDLE_MS: u128 = 400;

/// Всё, что видит интерфейс. `rev` растёт при каждом изменении: окно отбрасывает устаревшее.
#[derive(Debug, Clone, Serialize)]
pub struct MusicView {
    pub rev: u64,
    /// Умеет ли эта версия программы читать музыку (только Windows 10 1809 и новее).
    pub supported: bool,
    pub note: Option<String>,
    /// Почему не работает живой визуализатор (нет устройства, ошибка захвата); `None` — всё в порядке.
    #[serde(rename = "levelsNote")]
    pub levels_note: Option<String>,
    /// Что слушает живой визуализатор: `"app"` — только выбранное приложение, `"all"` — весь звук компьютера, `"none"` — ничего (выключен).
    #[serde(rename = "levelsScope")]
    pub levels_scope: String,
    /// Для `"app"` — имя приложения; для `"all"` при выбранном приложении — почему слушается весь звук.
    #[serde(rename = "levelsScopeText")]
    pub levels_scope_text: Option<String>,
    pub source: Source,
    pub sources: Vec<SourceItem>,
    pub state: TrackState,
}

struct Data {
    rev: u64,
    supported: bool,
    note: Option<String>,
    source: Source,
    sources: Vec<SourceItem>,
    state: TrackState,
    /// Приложение, которое показывали в прошлый раз: пока оно подходит, показ не прыгает между двумя плеерами.
    last_id: Option<String>,
    /// Когда состояние отправляли в последний раз (для отличия перемотки от обычного хода времени).
    last_at: Instant,
    /// Открыт ли в окне программы предпросмотр виджета «Плеер» с живым визуализатором.
    watch: bool,
    /// Сейчас ли запрошен захват звука (чтобы не отправлять потоку одно и то же).
    capture: bool,
    levels_note: Option<String>,
    levels_scope: String,
    levels_scope_text: Option<String>,
    /// Когда в последний раз пришёл звук и отдали ли мы уже «тишину».
    levels_at: Instant,
    levels_zero: bool,
}

pub(crate) struct Shared {
    data: Mutex<Data>,
    data_dir: PathBuf,
    hub: Arc<Hub>,
    app: Mutex<Option<AppHandle>>,
    tx: Mutex<Option<Sender<Wake>>>,
    audio_tx: Mutex<Option<Sender<AudioCtl>>>,
}

#[derive(Clone)]
pub struct MusicService {
    inner: Arc<Shared>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn view_of(d: &Data) -> MusicView {
        MusicView {
            rev: d.rev,
            supported: d.supported,
            note: d.note.clone(),
            levels_note: d.levels_note.clone(),
            levels_scope: d.levels_scope.clone(),
            levels_scope_text: d.levels_scope_text.clone(),
            source: d.source.clone(),
            sources: d.sources.clone(),
            state: d.state.clone(),
        }
    }

    /// Разослать: окну программы (событие) и страницам OBS (через шину оверлея). Вызывать БЕЗ замка данных.
    fn announce(&self, view: &MusicView) {
        if let Ok(json) = serde_json::to_string(&view.state) {
            self.hub.set_music(json);
        }
        let app = self.app.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(app) = app {
            let _ = app.emit_all("music-changed", view.clone());
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn wake(&self, w: Wake) {
        if let Some(tx) = self.tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(w);
        }
    }

    /// Какое приложение показывать (вызывает поток Windows).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn choose(&self, sessions: &[Session]) -> Option<usize> {
        let d = self.lock();
        pick::choose(sessions, &d.source, d.last_id.as_deref())
    }

    /// Поток Windows принёс свежие данные. Рассылает только если что-то действительно изменилось.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn report(&self, sessions: Vec<Session>, chosen: Option<usize>, cover: Option<String>) {
        let now = Instant::now();
        let (view, save) = {
            let mut d = self.lock();
            // Выбранное приложение нашлось под другим идентификатором или именем — запоминаем новое.
            let mut save: Option<Source> = None;
            if let Some(i) = chosen {
                if let Some(h) = pick::healed(&d.source, &sessions[i]) {
                    d.source = h.clone();
                    save = Some(h);
                }
            }
            let state = match chosen {
                Some(i) => TrackState::from_session(&sessions[i], cover),
                None => TrackState::none(),
            };
            if let Some(i) = chosen {
                if state.status != "none" {
                    d.last_id = Some(sessions[i].id.clone());
                }
            }
            let sources = pick::sources_list(&sessions, &d.source);
            let elapsed = now.duration_since(d.last_at).as_millis() as u64;
            let p = &d.state;
            let same_track = p.status == state.status
                && p.title == state.title
                && p.artist == state.artist
                && p.album == state.album
                && p.app == state.app
                && p.dur == state.dur
                && p.cover == state.cover;
            let jumped = same_track
                && state.status != "none"
                && pick::pos_jumped(p.pos, p.status == "playing", elapsed, state.pos, SEEK_SLACK_MS);
            if same_track && !jumped && d.sources == sources && save.is_none() && d.supported {
                return;
            }
            d.rev += 1;
            d.state = state;
            d.sources = sources;
            d.supported = true;
            d.note = None;
            d.last_at = now;
            (Shared::view_of(&d), save)
        };
        if let Some(s) = save {
            // не получилось записать — не страшно: выбор останется до закрытия программы
            let _ = config::save_json(&self.data_dir, FILE, &s);
        }
        self.announce(&view);
        self.refresh_capture();
    }

    // ——— Живой визуализатор ———————————————————————————————————————————————

    /// Нужен ли сейчас захват звука: трек играет, и либо открыт предпросмотр в окне, либо оверлей в OBS
    /// с живым виджетом. Пересчитывается при смене трека, сцен, числа страниц OBS и предпросмотра.
    pub(crate) fn refresh_capture(&self) {
        let overlay = self.hub.levels_wanted(); // замок шины берём ДО замка данных
        let want = {
            let mut d = self.lock();
            let want = cfg!(windows) && d.supported && d.state.status == "playing" && (overlay || d.watch);
            if d.capture == want {
                return;
            }
            d.capture = want;
            want
        };
        if let Some(tx) = self.audio_tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(AudioCtl::Want(want));
        }
    }

    /// Окно программы сообщает, что предпросмотр с живым визуализатором открылся или закрылся.
    pub(crate) fn set_watch(&self, on: bool) {
        self.lock().watch = on;
        self.refresh_capture();
    }

    fn publish_levels(&self, json: String, window: Option<Vec<u8>>) {
        if self.hub.levels_wanted() {
            self.hub.set_levels(json);
        }
        let app = self.app.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(app) = app {
            let _ = app.emit_all("music-levels", window);
        }
    }

    /// Поток звука принёс очередной кадр: 16 столбиков 0…255.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn push_levels(&self, b: &[u8; spectrum::BANDS]) {
        let watch = {
            let mut d = self.lock();
            d.levels_at = Instant::now();
            d.levels_zero = false;
            d.watch
        };
        self.publish_levels(spectrum::to_json(b), if watch { Some(b.to_vec()) } else { None });
    }

    /// Раз в 250 мс: если звука нет дольше 0,4 с (в тишине Windows ничего не присылает) — опускаем столбики.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn levels_tick(&self) {
        let (idle, watch) = {
            let mut d = self.lock();
            let idle = !d.levels_zero && d.levels_at.elapsed().as_millis() >= LEVELS_IDLE_MS;
            if idle {
                d.levels_zero = true;
            }
            (idle, d.watch)
        };
        if idle {
            self.publish_levels(spectrum::to_json(&[0u8; spectrum::BANDS]), if watch { Some(vec![0u8; spectrum::BANDS]) } else { None });
        }
    }

    /// Захват остановлен (пауза, закрыли OBS): страницы возвращаются к простой анимации.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn levels_stopped(&self) {
        self.hub.set_levels("null".to_string());
        let app = self.app.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(app) = app {
            let _ = app.emit_all("music-levels", None::<Vec<u8>>);
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn levels_ok(&self) {
        self.set_levels_note(None);
        // захват открыт: страницы сразу переходят в живой режим с ровными столбиками (в тишине Windows звук не присылает)
        let watch = {
            let mut d = self.lock();
            d.levels_at = Instant::now();
            d.levels_zero = true;
            d.watch
        };
        self.publish_levels(spectrum::to_json(&[0u8; spectrum::BANDS]), if watch { Some(vec![0u8; spectrum::BANDS]) } else { None });
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn levels_failed(&self, note: &str) {
        self.set_levels_note(Some(note.to_string()));
        self.levels_stopped();
    }

    /// Выбранное пользователем приложение (поток захвата решает по нему, что слушать).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn source(&self) -> Source {
        self.lock().source.clone()
    }

    /// Что сейчас слушает визуализатор — для строки в «Подключения».
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn set_levels_scope(&self, scope: &str, text: Option<String>) {
        crate::diag::applog(&format!("музыка: захват «{}» {}", scope, text.clone().unwrap_or_default()));
        let view = {
            let mut d = self.lock();
            if d.levels_scope == scope && d.levels_scope_text == text {
                return;
            }
            d.levels_scope = scope.to_string();
            d.levels_scope_text = text;
            d.rev += 1;
            Shared::view_of(&d)
        };
        self.announce(&view);
    }

    /// Выбрали другое приложение: захват должен перейти на него (поток сам решит, нужен ли он сейчас).
    pub(crate) fn rebuild_capture(&self) {
        if let Some(tx) = self.audio_tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(AudioCtl::Rebuild);
        }
    }

    fn set_levels_note(&self, note: Option<String>) {
        let view = {
            let mut d = self.lock();
            if d.levels_note == note {
                return;
            }
            if let Some(n) = &note { crate::diag::applog(&format!("музыка: визуализатор не работает: {}", n)); }
            d.levels_note = note;
            d.rev += 1;
            Shared::view_of(&d)
        };
        self.announce(&view);
    }

    /// Windows не дала доступ к музыке (старая версия, служба недоступна).
    pub(crate) fn set_unsupported(&self, note: &str) {
        let view = {
            let mut d = self.lock();
            d.supported = false;
            d.note = Some(note.to_string());
            d.state = TrackState::none();
            d.sources.clear();
            d.rev += 1;
            Shared::view_of(&d)
        };
        self.announce(&view);
    }
}

impl MusicService {
    pub fn new(data_dir: PathBuf, hub: Arc<Hub>) -> MusicService {
        let source: Source = config::load_json::<Source>(&data_dir, FILE).sanitize();
        MusicService {
            inner: Arc::new(Shared {
                data: Mutex::new(Data {
                    rev: 0,
                    supported: cfg!(windows),
                    note: None,
                    source,
                    sources: Vec::new(),
                    state: TrackState::none(),
                    last_id: None,
                    last_at: Instant::now(),
                    watch: false,
                    capture: false,
                    levels_note: None,
                    levels_scope: "none".to_string(),
                    levels_scope_text: None,
                    levels_at: Instant::now(),
                    levels_zero: true,
                }),
                data_dir,
                hub,
                app: Mutex::new(None),
                tx: Mutex::new(None),
                audio_tx: Mutex::new(None),
            }),
        }
    }

    /// Запускает чтение музыки (в фоне, окно не ждёт). Не на Windows честно сообщает «недоступно».
    pub fn start(&self, app: AppHandle) {
        *self.inner.app.lock().unwrap_or_else(|e| e.into_inner()) = Some(app);
        #[cfg(windows)]
        {
            let (tx, rx) = std::sync::mpsc::channel::<Wake>();
            *self.inner.tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
            let shared = Arc::clone(&self.inner);
            let spawned = std::thread::Builder::new()
                .name("music".to_string())
                .spawn(move || win::run(shared, tx, rx));
            if spawned.is_err() {
                self.inner.set_unsupported("Не удалось запустить чтение музыки из Windows.");
            }
            // отдельный поток для захвата звука: он ничего не делает, пока визуализатор не нужен
            let (atx, arx) = std::sync::mpsc::channel::<AudioCtl>();
            *self.inner.audio_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(atx.clone());
            let shared = Arc::clone(&self.inner);
            let _ = std::thread::Builder::new()
                .name("audio-levels".to_string())
                .spawn(move || audio::run(shared, atx, arx));
        }
        #[cfg(not(windows))]
        {
            self.inner.set_unsupported("Музыка из системного плеера читается только в Windows.");
        }
    }

    /// Сигнал остановки. Поток просыпается сразу и заканчивается сам. Закрытие программы его не ждёт:
    /// если какое-то приложение «зависло» и не отвечает Windows, это не должно мешать закрыть окно.
    pub fn stop(&self) {
        let tx = self.inner.tx.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(tx) = tx {
            let _ = tx.send(Wake::Stop);
        }
        let atx = self.inner.audio_tx.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(atx) = atx {
            let _ = atx.send(AudioCtl::Stop);
        }
    }

    /// Пересчитать, нужен ли захват звука (сцены или число страниц OBS изменились).
    pub fn refresh_capture(&self) {
        self.inner.refresh_capture();
    }

    pub fn view(&self) -> MusicView {
        Shared::view_of(&self.inner.lock())
    }

    /// Выбор приложения. `mode`: `"auto"` или `"app"` (тогда нужен `app_id`).
    pub fn set_source(&self, mode: &str, app_id: Option<String>) -> Result<MusicView, String> {
        if mode != "auto" && mode != "app" {
            return Err("Неизвестный способ выбора музыки.".to_string());
        }
        let id = app_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        if mode == "app" && id.is_none() {
            return Err("Выберите приложение из списка.".to_string());
        }
        let name = {
            let d = self.inner.lock();
            id.as_ref().map(|i| {
                d.sources.iter().find(|x| &x.id == i).map(|x| x.name.clone()).unwrap_or_else(|| pick::display_name(i))
            })
        };
        let src = Source { mode: mode.to_string(), app_id: id, app_name: name }.sanitize();
        config::save_json(&self.inner.data_dir, FILE, &src)?;
        {
            let mut d = self.inner.lock();
            d.source = src;
            d.last_id = None;
        }
        // Поток перечитает всё сам и разошлёт новое состояние; а ответ на эту команду — уже с новым выбором.
        self.inner.wake(Wake::Refresh);
        self.inner.rebuild_capture();
        Ok(self.view())
    }
}

// ---------------------------------------------------------------------------
// Команды для интерфейса (frontend/js/api.js: musicGet, musicSetSource)
// ---------------------------------------------------------------------------

/// Текущее состояние музыки: выбор, найденные приложения, трек.
#[tauri::command]
pub fn music_get(state: tauri::State<'_, SharedState>) -> MusicView {
    state.music.view()
}

/// Выбор приложения-источника: `auto` или `app` + идентификатор из списка.
#[tauri::command]
pub fn music_set_source(
    state: tauri::State<'_, SharedState>,
    mode: String,
    app_id: Option<String>,
) -> Result<MusicView, String> {
    state.music.set_source(&mode, app_id)
}

/// Окно программы сообщает, что предпросмотр виджета «Плеер» с живым визуализатором открыт (`on`) или закрыт.
#[tauri::command]
pub fn music_levels_watch(state: tauri::State<'_, SharedState>, on: bool) {
    state.music.inner.set_watch(on);
}

/// Для диагностики: снимок запущенных процессов.
#[cfg(windows)]
pub fn procs_list() -> Vec<pick::Proc> {
    procs::list()
}
