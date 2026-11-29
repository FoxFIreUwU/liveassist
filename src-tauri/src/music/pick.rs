//! Выбор приложения, из которого берётся музыка. Чистая логика: ни Windows, ни потоков, ни Tauri —
//! поэтому она проверяется обычными тестами на любом компьютере (`cargo test`).
//!
//! Откуда берутся данные: Windows сам знает, какие приложения сейчас «играют» (то, что показывается
//! в окошке громкости). Каждое приложение там называется своим системным идентификатором
//! (AUMID), например `Spotify.exe`, `chrome.exe` или `SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify`.
//!
//! Автопоиск приложения. Идентификатор не всегда постоянный: программа обновилась и переехала в
//! папку с другой версией, из магазинной стала обычной, браузер сменил профиль. Поэтому выбранное
//! приложение запоминается и по идентификатору, и по имени, а при поиске сравнивается «по смыслу»
//! (`match_score`): точное совпадение лучше, потом совпадение основного слова, потом имя, потом
//! «одно слово содержится в другом». Нашли под новым идентификатором — запоминаем новый (`healed`).
use serde::{Deserialize, Serialize};

/// Состояние воспроизведения в приложении.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Playing,
    Paused,
    Stopped,
}

/// Одно приложение, которое Windows считает источником музыки, в момент опроса.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// Системный идентификатор приложения.
    pub id: String,
    /// Имя для людей (`display_name`).
    pub name: String,
    pub status: Status,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Позиция в треке, миллисекунды (уже с поправкой на время, прошедшее с последнего обновления).
    pub pos: u64,
    /// Длина трека, миллисекунды (0 — неизвестна).
    pub dur: u64,
    /// Это «текущая» сессия по мнению самой Windows (последняя, с которой работал пользователь).
    pub current: bool,
}

impl Session {
    /// Есть ли в приложении трек, который стоит показывать.
    pub fn has_track(&self) -> bool {
        matches!(self.status, Status::Playing | Status::Paused) && !self.title.trim().is_empty()
    }
}

/// Что пользователь выбрал в разделе «Подключения».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Source {
    /// `"auto"` — любое приложение, где играет музыка; `"app"` — только выбранное.
    pub mode: String,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
}

impl Default for Source {
    fn default() -> Self {
        Source { mode: "auto".to_string(), app_id: None, app_name: None }
    }
}

/// Строка без управляющих символов и не длиннее `max` символов.
fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

impl Source {
    /// Приводит что угодно (файл с диска, запрос из интерфейса) к допустимому виду.
    /// Режим `"app"` без идентификатора превращается в `"auto"`.
    pub fn sanitize(self) -> Source {
        let id = self.app_id.as_deref().map(|s| clean(s, 300)).filter(|s| !s.is_empty());
        let name = self.app_name.as_deref().map(|s| clean(s, 80)).filter(|s| !s.is_empty());
        if self.mode == "app" && id.is_some() {
            Source { mode: "app".to_string(), app_id: id, app_name: name }
        } else {
            Source::default()
        }
    }
}

/// Приложение в выпадающем списке интерфейса.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SourceItem {
    pub id: String,
    pub name: String,
    pub playing: bool,
    /// Выбранное пользователем приложение, которого сейчас нет среди запущенных.
    pub missing: bool,
}

/// Состояние плеера для виджета (формат, который читает `wplayer.js`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrackState {
    /// `"playing"`, `"paused"` или `"none"` (ничего не играет).
    pub status: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    /// Обложка в виде `data:image/…;base64,…` или `None`.
    pub cover: Option<String>,
    /// Позиция в момент отправки и длина, миллисекунды.
    pub pos: u64,
    pub dur: u64,
}

impl TrackState {
    pub fn none() -> TrackState {
        TrackState {
            status: "none".to_string(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            app: String::new(),
            cover: None,
            pos: 0,
            dur: 0,
        }
    }

    pub fn from_session(s: &Session, cover: Option<String>) -> TrackState {
        if !s.has_track() {
            return TrackState::none();
        }
        TrackState {
            status: if s.status == Status::Playing { "playing" } else { "paused" }.to_string(),
            title: s.title.clone(),
            artist: s.artist.clone(),
            album: s.album.clone(),
            app: s.name.clone(),
            cover,
            pos: s.pos,
            dur: s.dur,
        }
    }
}

// ——— Имена и «ключи» приложений ————————————————————————————————————————

fn alnum_lower(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Имя файла без папки и без `.exe`, в нижнем регистре.
fn file_part(id: &str) -> String {
    let s = id.trim();
    let s = s.rsplit(|c| c == '\\' || c == '/').next().unwrap_or(s);
    let lower = s.to_lowercase();
    match lower.strip_suffix(".exe") {
        Some(rest) => rest.to_string(),
        None => lower,
    }
}

/// Для упакованных (магазинных) приложений `Семейство_хэш!Приложение` — отдельно семейство и приложение.
fn packaged_parts(id: &str) -> (String, Option<String>) {
    let f = file_part(id);
    let mut it = f.splitn(2, '!');
    let family_raw = it.next().unwrap_or("");
    let app = it.next().map(|s| s.to_string()).filter(|s| !s.is_empty());
    let family = family_raw.split('_').next().unwrap_or("").to_string();
    (family, app)
}

/// Все «ключи» приложения: короткие слова из букв и цифр, по которым его узнают после переименования.
/// У `Spotify.exe` — `spotify`; у `SpotifyAB.SpotifyMusic_…!Spotify` — `spotifyabspotifymusic` и `spotify`.
pub fn keys(id: &str) -> Vec<String> {
    let (family, app) = packaged_parts(id);
    let mut out: Vec<String> = Vec::new();
    for raw in [Some(family), app].into_iter().flatten() {
        // у вложенных имён вида «Microsoft.ZuneMusic» берём ещё и последнее слово
        let k = alnum_lower(&raw);
        if !k.is_empty() && !out.contains(&k) {
            out.push(k);
        }
        if let Some(last) = raw.rsplit('.').next() {
            let l = alnum_lower(last);
            if l.len() >= 4 && !out.contains(&l) {
                out.push(l);
            }
        }
    }
    out
}

/// Известные приложения: основное слово → имя для людей.
const KNOWN: &[(&str, &str)] = &[
    ("spotify", "Spotify"),
    ("chrome", "Google Chrome"),
    ("msedge", "Microsoft Edge"),
    ("firefox", "Firefox"),
    ("opera", "Opera"),
    ("operagx", "Opera GX"),
    ("brave", "Brave"),
    ("vivaldi", "Vivaldi"),
    ("yandex", "Яндекс Браузер"),
    ("yandexmusic", "Яндекс Музыка"),
    ("яндексмузыка", "Яндекс Музыка"),
    ("ruyandexdesktopmusic", "Яндекс Музыка"),
    ("vlc", "VLC"),
    ("aimp", "AIMP"),
    ("foobar2000", "foobar2000"),
    ("itunes", "iTunes"),
    ("tidal", "TIDAL"),
    ("deezer", "Deezer"),
    ("zunemusic", "Медиаплеер Windows"),
    ("mediaplayer", "Медиаплеер Windows"),
    ("telegram", "Telegram"),
    ("potplayer", "PotPlayer"),
    ("potplayermini64", "PotPlayer"),
    ("musicbee", "MusicBee"),
    ("winamp", "Winamp"),
];

/// Название приложения для людей. Неизвестное — просто имя файла с заглавной буквы.
pub fn display_name(id: &str) -> String {
    let trimmed = id.trim();
    // Firefox называет себя случайным набором символов
    if alnum_lower(trimmed) == "308046b0af4a39cb" {
        return "Firefox".to_string();
    }
    let (family, app) = packaged_parts(trimmed);
    for raw in [app.clone(), Some(family.clone())].into_iter().flatten() {
        let last = raw.rsplit('.').next().unwrap_or("").to_string();
        for cand in [alnum_lower(&raw), alnum_lower(&last)] {
            if let Some((_, name)) = KNOWN.iter().find(|(k, _)| *k == cand) {
                return (*name).to_string();
            }
        }
    }
    let base = app
        .as_deref()
        .and_then(|a| a.rsplit('.').next())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| family.rsplit('.').next().unwrap_or("").to_string());
    let base = clean(&base, 60);
    let mut chars = base.chars();
    match chars.next() {
        Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Неизвестное приложение".to_string(),
    }
}

/// Насколько приложение `cand_id` похоже на запомненное (`saved_id`, `saved_name`).
/// 0 — не похоже; 1 — одно слово содержится в другом; 2 — то же основное слово или то же имя; 3 — тот же идентификатор.
pub fn match_score(saved_id: &str, saved_name: Option<&str>, cand_id: &str) -> u8 {
    if saved_id.eq_ignore_ascii_case(cand_id) {
        return 3;
    }
    let a = keys(saved_id);
    let b = keys(cand_id);
    if a.iter().any(|x| b.contains(x)) {
        return 2;
    }
    if let Some(n) = saved_name {
        let n = alnum_lower(n);
        if !n.is_empty() && n == alnum_lower(&display_name(cand_id)) {
            return 2;
        }
    }
    let contains = a.iter().any(|x| {
        b.iter().any(|y| {
            let (short, long) = if x.len() <= y.len() { (x, y) } else { (y, x) };
            short.len() >= 4 && long.contains(short.as_str())
        })
    });
    if contains {
        1
    } else {
        0
    }
}

// ——— Выбор сессии ———————————————————————————————————————————————————————

/// Лучшее совпадение с выбранным приложением: индекс и оценка. Равные по оценке — играющее, потом «текущее».
pub fn find_app(sessions: &[Session], saved_id: &str, saved_name: Option<&str>) -> Option<(usize, u8)> {
    let mut best: Option<(usize, u8)> = None;
    for (i, s) in sessions.iter().enumerate() {
        let sc = match_score(saved_id, saved_name, &s.id);
        if sc == 0 {
            continue;
        }
        let better = match best {
            None => true,
            Some((j, bs)) => {
                let o = &sessions[j];
                let rank = |x: &Session| (x.has_track() as u8, (x.status == Status::Playing) as u8, x.current as u8);
                sc > bs || (sc == bs && rank(s) > rank(o))
            }
        };
        if better {
            best = Some((i, sc));
        }
    }
    best
}

/// Какую сессию показывать. `last` — идентификатор, который показывали в прошлый раз: пока он подходит,
/// переключения туда-сюда между двумя играющими приложениями не будет.
pub fn choose(sessions: &[Session], source: &Source, last: Option<&str>) -> Option<usize> {
    if source.mode == "app" {
        let id = source.app_id.as_deref()?;
        return find_app(sessions, id, source.app_name.as_deref()).map(|(i, _)| i);
    }
    for want in [Status::Playing, Status::Paused] {
        let ok: Vec<usize> = (0..sessions.len()).filter(|&i| sessions[i].has_track() && sessions[i].status == want).collect();
        if ok.is_empty() {
            continue;
        }
        if let Some(l) = last {
            if let Some(&i) = ok.iter().find(|&&i| sessions[i].id == l) {
                return Some(i);
            }
        }
        if let Some(&i) = ok.iter().find(|&&i| sessions[i].current) {
            return Some(i);
        }
        return Some(ok[0]);
    }
    None
}

/// Если выбранное приложение нашлось под другим идентификатором или именем — новый выбор для сохранения.
pub fn healed(source: &Source, found: &Session) -> Option<Source> {
    if source.mode != "app" {
        return None;
    }
    let same_id = source.app_id.as_deref().map_or(false, |x| x == found.id);
    let same_name = source.app_name.as_deref().map_or(false, |x| x == found.name);
    if same_id && same_name {
        return None;
    }
    Some(Source { mode: "app".to_string(), app_id: Some(found.id.clone()), app_name: Some(found.name.clone()) })
}

/// Список для выпадающего меню: все найденные приложения (играющие первыми) и, если выбранного
/// сейчас нет среди запущенных, оно тоже — с пометкой «не запущено».
pub fn sources_list(sessions: &[Session], source: &Source) -> Vec<SourceItem> {
    let mut items: Vec<SourceItem> = Vec::new();
    for s in sessions {
        if items.iter().any(|x| x.id == s.id) {
            continue;
        }
        items.push(SourceItem { id: s.id.clone(), name: s.name.clone(), playing: s.status == Status::Playing, missing: false });
    }
    items.sort_by(|a, b| b.playing.cmp(&a.playing).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    if source.mode == "app" {
        if let Some(id) = source.app_id.as_deref() {
            if find_app(sessions, id, source.app_name.as_deref()).is_none() {
                items.push(SourceItem {
                    id: id.to_string(),
                    name: source.app_name.clone().unwrap_or_else(|| display_name(id)),
                    playing: false,
                    missing: true,
                });
            }
        }
    }
    items
}

// ——— Процессы (для захвата звука одного приложения) ————————————————————

/// Запущенный процесс Windows.
#[derive(Debug, Clone, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    /// Имя исполняемого файла, например `Яндекс Музыка.exe`.
    pub exe: String,
}

/// Главный процесс выбранного приложения: тот, у которого нет «родителя» среди процессов этого же приложения.
/// Приложения на Electron (в том числе Яндекс Музыка) играют звук из дочернего процесса, поэтому захватывается
/// всё дерево процессов от главного. Берутся только уверенные совпадения (оценка не ниже 2): лучше не найти,
/// чем начать слушать не то приложение. Несколько запущенных копий — берётся та, что с меньшим номером.
pub fn find_process(procs: &[Proc], saved_id: &str, saved_name: Option<&str>) -> Option<u32> {
    let hits: Vec<&Proc> = procs.iter().filter(|p| match_score(saved_id, saved_name, &p.exe) >= 2).collect();
    hits.iter()
        .filter(|p| !hits.iter().any(|q| q.pid == p.parent && q.pid != p.pid))
        .map(|p| p.pid)
        .min()
}

// ——— Время ————————————————————————————————————————————————————————————

/// Сдвиг между отсчётом Windows (с 1601 года) и Unix (с 1970), в тиках по 100 нс.
pub const WIN_TO_UNIX_TICKS: i64 = 116_444_736_000_000_000;

/// Позиция и длина в миллисекундах по данным Windows (тики по 100 нс).
/// Пока трек играет, к позиции добавляется время, прошедшее с момента, когда приложение её сообщило.
/// Если приложение вообще не сообщает время (все нули) или данные неправдоподобны — длина 0.
pub fn timeline_ms(start: i64, end: i64, pos: i64, last_updated: i64, now: i64, playing: bool) -> (u64, u64) {
    let to_ms = |t: i64| -> u64 { if t <= 0 { 0 } else { (t / 10_000) as u64 } };
    let dur = to_ms(end.saturating_sub(start));
    let mut p = to_ms(pos.saturating_sub(start));
    if playing && last_updated > 0 && now > last_updated {
        let extra = to_ms(now - last_updated);
        // слишком давнее «последнее обновление» — приложение его не ведёт, доверяем только позиции
        if extra <= 6 * 3_600_000 {
            p = p.saturating_add(extra);
        }
    }
    if dur > 0 && p > dur {
        p = dur;
    }
    (p, dur)
}

/// Перемотал ли пользователь трек: позиция ушла от ожидаемой больше чем на `slack` мс.
/// `elapsed` — сколько мс прошло с прошлого сообщения.
pub fn pos_jumped(prev_pos: u64, prev_playing: bool, elapsed: u64, new_pos: u64, slack: u64) -> bool {
    let expected = if prev_playing { prev_pos.saturating_add(elapsed) } else { prev_pos };
    expected.abs_diff(new_pos) > slack
}

/// Тип картинки по первым байтам. Только то, что понимает виджет (png, jpeg, webp, gif).
pub fn sniff_image(b: &[u8]) -> Option<&'static str> {
    if b.len() >= 8 && b[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        Some("image/png")
    } else if b.len() >= 3 && b[..3] == [0xFF, 0xD8, 0xFF] {
        Some("image/jpeg")
    } else if b.len() >= 6 && (&b[..6] == b"GIF87a" || &b[..6] == b"GIF89a") {
        Some("image/gif")
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sess(id: &str, status: Status, title: &str) -> Session {
        Session {
            id: id.to_string(),
            name: display_name(id),
            status,
            title: title.to_string(),
            artist: "A".to_string(),
            album: String::new(),
            pos: 0,
            dur: 0,
            current: false,
        }
    }
    fn app(id: &str, name: &str) -> Source {
        Source { mode: "app".into(), app_id: Some(id.into()), app_name: Some(name.into()) }
    }

    #[test]
    fn names_for_people() {
        assert_eq!(display_name("Spotify.exe"), "Spotify");
        assert_eq!(display_name("chrome.exe"), "Google Chrome");
        assert_eq!(display_name("MSEdge"), "Microsoft Edge");
        assert_eq!(display_name("308046B0AF4A39CB"), "Firefox");
        assert_eq!(display_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(display_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Медиаплеер Windows");
        assert_eq!(display_name(r"C:\Users\me\AppData\Local\Programs\app-1.2.3\MyPlayer.exe"), "Myplayer");
        assert_eq!(display_name(""), "Неизвестное приложение");
    }

    #[test]
    fn keys_cover_store_and_desktop_versions() {
        assert_eq!(keys("Spotify.exe"), vec!["spotify".to_string()]);
        let k = keys("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify");
        assert!(k.contains(&"spotify".to_string()) && k.contains(&"spotifyabspotifymusic".to_string()));
    }

    #[test]
    fn same_app_is_recognised_after_rename() {
        // тот же идентификатор
        assert_eq!(match_score("Spotify.exe", None, "spotify.EXE"), 3);
        // из обычной программы стала магазинной
        assert!(match_score("Spotify.exe", Some("Spotify"), "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify") >= 2);
        // программа переехала в папку с другой версией
        assert_eq!(match_score(r"C:\Apps\app-1.0\Player.exe", None, r"C:\Apps\app-2.0\Player.exe"), 2);
        // слово содержится в другом
        assert_eq!(match_score("YandexMusic.exe", None, "YandexMusicBeta.exe"), 1);
        // разные приложения
        assert_eq!(match_score("Spotify.exe", Some("Spotify"), "chrome.exe"), 0);
        // слишком короткие слова по частичному совпадению не сравниваются
        assert_eq!(match_score("vk.exe", None, "vkplay.exe"), 0);
    }

    #[test]
    fn app_mode_follows_the_app_even_when_its_id_changed() {
        let list = vec![sess("chrome.exe", Status::Playing, "Видео"), sess("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", Status::Paused, "Песня")];
        let src = app("Spotify.exe", "Spotify");
        let i = choose(&list, &src, None).unwrap();
        assert_eq!(i, 1, "берём Spotify, хотя в Chrome что-то играет");
        let h = healed(&src, &list[i]).unwrap();
        assert_eq!(h.app_id.as_deref(), Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(healed(&h, &list[i]).is_none(), "после обновления выбора менять больше нечего");
    }

    #[test]
    fn app_mode_without_the_app_shows_nothing_and_lists_it_as_missing() {
        let list = vec![sess("chrome.exe", Status::Playing, "Видео")];
        let src = app("Spotify.exe", "Spotify");
        assert_eq!(choose(&list, &src, None), None);
        let items = sources_list(&list, &src);
        assert_eq!(items.len(), 2);
        assert!(items[1].missing && items[1].name == "Spotify");
        assert!(!sources_list(&list, &Source::default()).iter().any(|x| x.missing));
    }

    #[test]
    fn auto_prefers_playing_then_sticks_to_the_last_one() {
        let mut a = sess("a.exe", Status::Playing, "A");
        let b = sess("b.exe", Status::Playing, "B");
        let c = sess("c.exe", Status::Paused, "C");
        let list = vec![c.clone(), a.clone(), b.clone()];
        assert_eq!(choose(&list, &Source::default(), None), Some(1), "играющее раньше паузы, первое по списку");
        assert_eq!(choose(&list, &Source::default(), Some("b.exe")), Some(2), "не переключаемся с того, что уже показывали");
        a.current = true;
        let list2 = vec![b.clone(), a.clone()];
        assert_eq!(choose(&list2, &Source::default(), None), Some(1), "«текущее» по мнению Windows выигрывает");
        // пауза показывается, если больше ничего нет
        assert_eq!(choose(&[c.clone()], &Source::default(), None), Some(0));
        // остановленное и без названия — не показываем
        assert_eq!(choose(&[sess("s.exe", Status::Stopped, "X"), sess("e.exe", Status::Playing, "")], &Source::default(), None), None);
    }

    #[test]
    fn process_of_the_app_is_its_root_and_only_a_confident_match() {
        let p = |pid, parent, exe: &str| Proc { pid, parent, exe: exe.to_string() };
        let procs = vec![
            p(4, 0, "System"),
            p(100, 4, "Яндекс Музыка.exe"),
            p(101, 100, "Яндекс Музыка.exe"),
            p(102, 100, "Яндекс Музыка.exe"),
            p(200, 4, "chrome.exe"),
            p(201, 200, "chrome.exe"),
        ];
        // Яндекс Музыка: идентификатор у системного плеера может быть любым, но имя совпадает
        assert_eq!(find_process(&procs, "ru.yandex.desktop.music", Some("Яндекс Музыка")), Some(100));
        assert_eq!(find_process(&procs, "chrome.exe", Some("Google Chrome")), Some(200));
        // приложения нет среди процессов
        assert_eq!(find_process(&procs, "Spotify.exe", Some("Spotify")), None);
        // слишком слабое сходство (одно слово внутри другого) не берём
        assert_eq!(find_process(&[p(7, 4, "YandexMusicBeta.exe")], "YandexMusic.exe", None), None);
        // две отдельные копии — берётся главная с меньшим номером
        let mut two = procs.clone();
        two.push(p(300, 4, "Яндекс Музыка.exe"));
        assert_eq!(find_process(&two, "ru.yandex.desktop.music", Some("Яндекс Музыка")), Some(100));
        // процесс не ссылается сам на себя
        assert_eq!(find_process(&[p(9, 9, "chrome.exe")], "chrome.exe", None), Some(9));
        assert_eq!(find_process(&[], "chrome.exe", None), None);
    }

    #[test]
    fn yandex_music_names_are_recognised() {
        assert_eq!(display_name("Яндекс Музыка.exe"), "Яндекс Музыка");
        assert_eq!(display_name("YandexMusic.exe"), "Яндекс Музыка");
        assert_eq!(display_name("ru.yandex.desktop.music"), "Яндекс Музыка");
        assert!(match_score("ru.yandex.desktop.music", Some("Яндекс Музыка"), "Яндекс Музыка.exe") >= 2);
    }

    #[test]
    fn source_is_sanitized() {
        assert_eq!(Source { mode: "app".into(), app_id: None, app_name: None }.sanitize(), Source::default());
        assert_eq!(Source { mode: "что-то".into(), app_id: Some("x".into()), app_name: None }.sanitize(), Source::default());
        let s = Source { mode: "app".into(), app_id: Some("a\u{0}b".repeat(400)), app_name: Some("  ".into()) }.sanitize();
        assert_eq!(s.mode, "app");
        assert!(s.app_id.unwrap().chars().count() <= 300 && s.app_name.is_none());
    }

    #[test]
    fn track_state_hides_stopped_and_untitled() {
        assert_eq!(TrackState::from_session(&sess("a.exe", Status::Stopped, "X"), None).status, "none");
        assert_eq!(TrackState::from_session(&sess("a.exe", Status::Playing, "  "), None).status, "none");
        let t = TrackState::from_session(&sess("a.exe", Status::Paused, "X"), Some("data:image/png;base64,AA".into()));
        assert_eq!((t.status.as_str(), t.title.as_str(), t.app.as_str()), ("paused", "X", "A"));
        assert!(t.cover.is_some());
    }

    #[test]
    fn timeline_math() {
        let ms = 10_000i64; // тиков в миллисекунде
        // трек 3:00, позиция 1:00, играет, обновлялось 5 с назад
        let (p, d) = timeline_ms(0, 180_000 * ms, 60_000 * ms, 1_000_000, 1_000_000 + 5_000 * ms, true);
        assert_eq!((p, d), (65_000, 180_000));
        // на паузе не растёт
        assert_eq!(timeline_ms(0, 180_000 * ms, 60_000 * ms, 1_000_000, 1_000_000 + 5_000 * ms, false).0, 60_000);
        // не дальше конца
        assert_eq!(timeline_ms(0, 10_000 * ms, 9_000 * ms, 1_000_000, 1_000_000 + 50_000 * ms, true).0, 10_000);
        // давнее обновление не учитываем
        assert_eq!(timeline_ms(0, 0, 4_000 * ms, 1_000_000, 1_000_000 + 7 * 3_600_000 * ms, true), (4_000, 0));
        // приложение времени не сообщает
        assert_eq!(timeline_ms(0, 0, 0, 0, 5, true), (0, 0));
        // начало не с нуля
        assert_eq!(timeline_ms(100 * ms, 1_100 * ms, 600 * ms, 0, 0, false), (500, 1_000));
    }

    #[test]
    fn seek_detection() {
        assert!(!pos_jumped(10_000, true, 1_000, 11_200, 2_000), "обычный ход времени");
        assert!(pos_jumped(10_000, true, 1_000, 60_000, 2_000), "перемотка вперёд");
        assert!(pos_jumped(10_000, false, 5_000, 20_000, 2_000), "на паузе позиция не должна уходить");
        assert!(!pos_jumped(10_000, false, 5_000, 10_500, 2_000));
    }

    #[test]
    fn image_types_by_first_bytes() {
        assert_eq!(sniff_image(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0]), Some("image/png"));
        assert_eq!(sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(sniff_image(b"GIF89a.."), Some("image/gif"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff_image(b"BM\0\0\0\0"), None, "bmp виджет не принимает");
        assert_eq!(sniff_image(b"<svg"), None);
        assert_eq!(sniff_image(&[]), None);
    }
}
