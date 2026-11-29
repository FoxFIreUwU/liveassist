//! Логика заказа музыки без Tauri и без сети (поэтому проверяется обычными тестами).
//!
//! Что здесь решается:
//! - `parse_input`: что ввёл человек — ссылка на ОДНО видео YouTube или название трека. Чужие сайты, плейлисты и ссылки без видео отклоняются.
//!   Окно проверяет то же самое для подсказки, но верить нужно только этой проверке.
//! - `command_arg`: достаёт то, что идёт после `!song` в сообщении чата.
//! - `Book`: очередь. Один трек «играет» (`now`), остальные ждут (`queue`). Правила заказа и их проверка для зрителя из чата.
//!
//! Названия и длительность треков здесь НЕ известны: для ссылки есть только номер видео, для названия — текст заказа.
//! Поэтому правило «самый длинный трек» сохраняется, но пока не применяется (понадобится запрос к YouTube).

/// Самая длинная строка заказа (знаков).
pub const INPUT_MAX: usize = 200;
/// Пределы правил: окно и файл не могут задать больше.
pub const PER_VIEWER_MAX: u32 = 10;
pub const LEN_MAX_MIN: u32 = 30;
pub const QUEUE_MAX: u32 = 100;

const HOSTS: [&str; 5] = ["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtu.be"];

/// Откуда брать трек.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// Номер видео YouTube (ровно 11 знаков).
    Video(String),
    /// Название трека: найдём на YouTube позже.
    Query(String),
}

/// Кому разрешено заказывать.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Who {
    All,
    Subs,
    Mods,
}

impl Who {
    pub fn as_str(self) -> &'static str {
        match self {
            Who::All => "all",
            Who::Subs => "subs",
            Who::Mods => "mods",
        }
    }

    pub fn parse(s: &str) -> Option<Who> {
        match s {
            "all" => Some(Who::All),
            "subs" => Some(Who::Subs),
            "mods" => Some(Who::Mods),
            _ => None,
        }
    }
}

/// Роль автора сообщения в чате (владелец канала считается и модератором, и подписчиком).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Role {
    pub moderator: bool,
    pub subscriber: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    /// Приём заказов из чата открыт. Ручное добавление стримером работает всегда.
    pub open: bool,
    pub per_viewer: u32,
    pub max_len_min: u32,
    pub max_queue: u32,
    pub who: Who,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules { open: true, per_viewer: 2, max_len_min: 7, max_queue: 30, who: Who::All }
    }
}

impl Rules {
    /// Приводит числа к допустимым пределам (минимум 1).
    pub fn clamped(mut self) -> Rules {
        self.per_viewer = self.per_viewer.clamp(1, PER_VIEWER_MAX);
        self.max_len_min = self.max_len_min.clamp(1, LEN_MAX_MIN);
        self.max_queue = self.max_queue.clamp(1, QUEUE_MAX);
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: u64,
    pub source: Source,
    /// Кто заказал (ник из чата или «Стример»).
    pub who: String,
    pub added_ms: u64,
}

impl Track {
    /// Что показывать как название, пока настоящего названия нет.
    pub fn title(&self) -> String {
        match &self.source {
            Source::Video(id) => format!("Видео YouTube {}", id),
            Source::Query(q) => q.clone(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Разбор ввода
// ---------------------------------------------------------------------------------------------

pub fn is_video_id(s: &str) -> bool {
    s.len() == 11 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn strip_ci<'a>(t: &'a str, prefix: &str) -> Option<&'a str> {
    if t.len() >= prefix.len() && t.is_char_boundary(prefix.len()) && t[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&t[prefix.len()..])
    } else {
        None
    }
}

fn looks_like_link(t: &str) -> bool {
    let l = t.to_lowercase();
    if l.starts_with("http://") || l.starts_with("https://") || l.starts_with("www.") {
        return true;
    }
    match l.find('/') {
        Some(i) => {
            let head = &l[..i];
            head.contains('.') && head.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        }
        None => false,
    }
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let mut it = pair.splitn(2, '=');
        let k = it.next()?;
        let v = it.next()?;
        if k == key {
            Some(v)
        } else {
            None
        }
    })
}

fn parse_link(t: &str) -> Result<Source, String> {
    let rest = strip_ci(t, "https://").or_else(|| strip_ci(t, "http://")).unwrap_or(t);
    let host_end = rest.find(|c: char| c == '/' || c == '?' || c == '#').unwrap_or(rest.len());
    let host = rest[..host_end].to_ascii_lowercase();
    if !HOSTS.iter().any(|h| *h == host) {
        return Err("Принимаем только YouTube. Вставьте ссылку с youtube.com или youtu.be.".to_string());
    }
    let tail = rest[host_end..].split('#').next().unwrap_or("");
    let (path, query) = match tail.find('?') {
        Some(i) => (&tail[..i], &tail[i + 1..]),
        None => (tail, ""),
    };
    let id: &str = if host == "youtu.be" {
        path.trim_matches('/').split('/').next().unwrap_or("")
    } else if let Some(v) = query_param(query, "v") {
        v
    } else {
        let mut seg = path.trim_matches('/').split('/');
        match (seg.next(), seg.next()) {
            (Some(kind), Some(id)) if kind == "shorts" || kind == "embed" || kind == "live" => id,
            _ => "",
        }
    };
    if is_video_id(id) {
        return Ok(Source::Video(id.to_string()));
    }
    if query_param(query, "list").is_some() {
        Err("Это плейлист. Нужна ссылка на одно видео.".to_string())
    } else {
        Err("В ссылке нет видео. Откройте нужный ролик и скопируйте адрес оттуда.".to_string())
    }
}

/// Ссылка на видео YouTube или название трека. Ошибка — готовый русский текст для стримера или зрителя.
pub fn parse_input(raw: &str) -> Result<Source, String> {
    let text: String = raw.split_whitespace().collect::<Vec<&str>>().join(" ");
    if text.is_empty() {
        return Err("Вставьте ссылку на YouTube или название трека.".to_string());
    }
    if text.chars().count() > INPUT_MAX {
        return Err(format!("Слишком длинно: не больше {} знаков.", INPUT_MAX));
    }
    if text.chars().any(|c| c.is_control()) {
        return Err("В тексте есть недопустимые символы.".to_string());
    }
    if looks_like_link(&text) {
        return parse_link(&text);
    }
    if text.chars().count() < 2 {
        return Err("Название слишком короткое.".to_string());
    }
    Ok(Source::Query(text))
}

/// Если сообщение начинается с команды `!song`, возвращает остаток (может быть пустым). Иначе `None`.
pub fn command_arg(text: &str) -> Option<&str> {
    let t = text.trim_start();
    let (head, rest) = match t.find(char::is_whitespace) {
        Some(i) => (&t[..i], &t[i..]),
        None => (t, ""),
    };
    if head.eq_ignore_ascii_case("!song") {
        Some(rest.trim())
    } else {
        None
    }
}

// ---------------------------------------------------------------------------------------------
// Очередь
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Book {
    pub rules: Rules,
    pub now: Option<Track>,
    pub queue: Vec<Track>,
    pub next_id: u64,
    /// Последние обработанные выкупы: защита от дублей, даже если трек уже удалён из очереди.
    pub redemptions: Vec<String>,
}

impl Book {
    pub fn total(&self) -> usize {
        self.queue.len() + usize::from(self.now.is_some())
    }

    fn all(&self) -> impl Iterator<Item = &Track> {
        self.now.iter().chain(self.queue.iter())
    }

    fn count_by(&self, who: &str) -> u32 {
        self.all().filter(|t| t.who.to_lowercase() == who.to_lowercase()).count() as u32
    }

    /// Можно ли зрителю из чата заказать трек сейчас (открыт ли приём, роль, лимит на человека).
    pub fn admit_chat(&self, who: &str, role: Role) -> Result<(), String> {
        if !self.rules.open {
            return Err("Заказы сейчас закрыты.".to_string());
        }
        let allowed = match self.rules.who {
            Who::All => true,
            Who::Subs => role.moderator || role.subscriber,
            Who::Mods => role.moderator,
        };
        if !allowed {
            return Err(match self.rules.who {
                Who::Mods => "Заказывать могут только модераторы.".to_string(),
                _ => "Заказывать могут только подписчики и модераторы.".to_string(),
            });
        }
        if self.count_by(who) >= self.rules.per_viewer {
            return Err(format!("Вы достигли предела заказов: {}.", self.rules.per_viewer));
        }
        Ok(())
    }

    /// Добавляет трек в конец (одну и ту же ссылку дважды не принимаем). Если ничего не играет — он становится текущим.
    pub fn add(&mut self, source: Source, who: &str, added_ms: u64) -> Result<u64, String> {
        self.add_inner(source, who, added_ms)
    }

    /// Добавляет заказ из выкупа. Повторный вызов с тем же ID возвращает исходный номер трека.
    pub fn add_redemption(&mut self, source: Source, who: &str, added_ms: u64, redemption_id: &str) -> Result<u64, String> {
        if redemption_id.is_empty() || redemption_id.len() > 128 || !redemption_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("Не удалось проверить номер выкупа Twitch.".to_string());
        }
        if self.redemptions.iter().any(|id| id == redemption_id) {
            return Ok(0); // уже принят; повторно в очередь не добавляем
        }
        let id = self.add_inner(source, who, added_ms)?;
        self.redemptions.push(redemption_id.to_string());
        if self.redemptions.len() > 500 {
            self.redemptions.drain(..self.redemptions.len() - 500);
        }
        Ok(id)
    }

    fn add_inner(&mut self, source: Source, who: &str, added_ms: u64) -> Result<u64, String> {
        if self.total() >= self.rules.max_queue as usize {
            return Err("Очередь заполнена.".to_string());
        }
        if let Source::Video(id) = &source {
            if self.all().any(|t| t.source == Source::Video(id.clone())) {
                return Err("Этот трек уже в очереди.".to_string());
            }
        }
        self.next_id += 1;
        let id = self.next_id;
        self.queue.push(Track { id, source, who: who.to_string(), added_ms });
        self.promote();
        Ok(id)
    }

    fn promote(&mut self) {
        if self.now.is_none() && !self.queue.is_empty() {
            self.now = Some(self.queue.remove(0));
        }
    }

    /// Убирает трек (из очереди или текущий). `false` — такого номера нет.
    pub fn remove(&mut self, id: u64) -> bool {
        if let Some(i) = self.queue.iter().position(|t| t.id == id) {
            self.queue.remove(i);
            return true;
        }
        if self.now.as_ref().map(|t| t.id) == Some(id) {
            self.now = None;
            self.promote();
            return true;
        }
        false
    }

    /// Текущий трек заканчивается, начинается следующий (если он есть).
    pub fn skip(&mut self) {
        self.now = None;
        self.promote();
    }

    /// Очищает ожидающих; текущий трек остаётся.
    pub fn clear(&mut self) {
        self.queue.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "dQw4w9WgXcQ";

    fn video(s: &str) -> Source {
        Source::Video(s.to_string())
    }

    #[test]
    fn links_youtube() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?feature=share&v=dQw4w9WgXcQ&t=10s",
            "http://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RDAMVM",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "youtu.be/dQw4w9WgXcQ",
            "www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://youtube.com/live/dQw4w9WgXcQ#t=5",
            "  HTTPS://WWW.YOUTUBE.COM/watch?v=dQw4w9WgXcQ  ",
        ] {
            assert_eq!(parse_input(url), Ok(video(ID)), "{}", url);
        }
    }

    #[test]
    fn links_rejected() {
        assert!(parse_input("https://vimeo.com/123456").unwrap_err().contains("только YouTube"));
        assert!(parse_input("https://youtube.com.evil.com/watch?v=dQw4w9WgXcQ").unwrap_err().contains("только YouTube"));
        assert!(parse_input("https://user@youtube.com/watch?v=dQw4w9WgXcQ").unwrap_err().contains("только YouTube"));
        assert!(parse_input("https://www.youtube.com/playlist?list=PL123").unwrap_err().contains("плейлист"));
        assert!(parse_input("https://www.youtube.com/").unwrap_err().contains("нет видео"));
        assert!(parse_input("https://youtu.be/short").unwrap_err().contains("нет видео"));
    }

    #[test]
    fn names() {
        assert_eq!(parse_input("  Daft   Punk  Get Lucky "), Ok(Source::Query("Daft Punk Get Lucky".to_string())));
        assert_eq!(parse_input("AC/DC Thunderstruck"), Ok(Source::Query("AC/DC Thunderstruck".to_string())));
        assert!(parse_input("").is_err());
        assert!(parse_input("a").is_err());
        assert!(parse_input(&"я".repeat(INPUT_MAX + 1)).unwrap_err().contains("длинно"));
    }

    #[test]
    fn command() {
        assert_eq!(command_arg("!song Nightcall"), Some("Nightcall"));
        assert_eq!(command_arg("  !SONG   https://youtu.be/dQw4w9WgXcQ "), Some("https://youtu.be/dQw4w9WgXcQ"));
        assert_eq!(command_arg("!song"), Some(""));
        assert_eq!(command_arg("!songs x"), None);
        assert_eq!(command_arg("привет !song x"), None);
    }

    fn book() -> Book {
        Book::default()
    }

    #[test]
    fn first_track_plays_then_queue() {
        let mut b = book();
        let a = b.add(video(ID), "Стример", 1).unwrap();
        assert_eq!(b.now.as_ref().map(|t| t.id), Some(a));
        let c = b.add(Source::Query("Nightcall".into()), "mint", 2).unwrap();
        assert_eq!(b.queue.len(), 1);
        b.skip();
        assert_eq!(b.now.as_ref().map(|t| t.id), Some(c));
        b.skip();
        assert!(b.now.is_none() && b.queue.is_empty());
    }

    #[test]
    fn redemption_is_idempotent_even_after_track_is_removed() {
        let mut b = book();
        let id = b.add_redemption(video(ID), "viewer", 1, "redemption-123").unwrap();
        assert_ne!(id, 0);
        assert_eq!(b.add_redemption(video(ID), "viewer", 2, "redemption-123").unwrap(), 0);
        assert_eq!(b.total(), 1);
        assert!(b.remove(id));
        assert_eq!(b.add_redemption(video(ID), "viewer", 3, "redemption-123").unwrap(), 0);
        assert_eq!(b.total(), 0);
    }

    #[test]
    fn remove_clear() {
        let mut b = book();
        b.add(Source::Query("one".into()), "a", 1).unwrap();
        let two = b.add(Source::Query("two".into()), "b", 2).unwrap();
        b.add(Source::Query("three".into()), "c", 3).unwrap();
        assert!(b.remove(two));
        assert!(!b.remove(two));
        b.clear();
        assert!(b.queue.is_empty() && b.now.is_some());
        let now_id = b.now.as_ref().unwrap().id;
        assert!(b.remove(now_id) && b.now.is_none());
    }

    #[test]
    fn limits_and_duplicates() {
        let mut b = book();
        b.rules.per_viewer = 2;
        b.rules.max_queue = 3;
        assert!(b.add(video(ID), "x", 1).is_ok());
        assert!(b.add(video(ID), "y", 2).unwrap_err().contains("уже в очереди"));
        b.add(Source::Query("q1".into()), "Mint", 3).unwrap();
        b.add(Source::Query("q2".into()), "mint", 4).unwrap();
        assert!(b.add(Source::Query("q3".into()), "z", 5).unwrap_err().contains("заполнена"));
        assert!(b.admit_chat("MINT", Role::default()).unwrap_err().contains("предел"));
        assert!(b.admit_chat("newbie", Role::default()).is_ok());
    }

    #[test]
    fn who_and_open() {
        let mut b = book();
        b.rules.who = Who::Subs;
        assert!(b.admit_chat("a", Role::default()).is_err());
        assert!(b.admit_chat("a", Role { moderator: false, subscriber: true }).is_ok());
        b.rules.who = Who::Mods;
        assert!(b.admit_chat("a", Role { moderator: false, subscriber: true }).unwrap_err().contains("модераторы"));
        assert!(b.admit_chat("a", Role { moderator: true, subscriber: false }).is_ok());
        b.rules.open = false;
        assert!(b.admit_chat("a", Role { moderator: true, subscriber: true }).unwrap_err().contains("закрыты"));
    }

    #[test]
    fn rules_clamped() {
        let r = Rules { open: true, per_viewer: 0, max_len_min: 999, max_queue: 1000, who: Who::All }.clamped();
        assert_eq!((r.per_viewer, r.max_len_min, r.max_queue), (1, LEN_MAX_MIN, QUEUE_MAX));
    }
}
