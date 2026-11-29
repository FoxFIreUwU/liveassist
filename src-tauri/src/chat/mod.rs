//! Единый чат: Twitch + YouTube в одной ленте.
//!
//! Rust — единственный источник правды: читатели площадок (`twitch.rs`, `youtube.rs`) приводят
//! сообщения к ОДНОМУ формату [`ChatMessage`], лента [`ChatHub`] отсекает дубли и хранит
//! ограниченную историю, а интерфейс окна и оверлей для OBS только «смотрят»: окно — событием
//! `chat-message` и командой `chat_snapshot` для истории, оверлей — через шину `server::hub`.
//!
//! Текст сообщения — не HTML, а список частей [`Part`] (текст / картинка-эмоут): интерфейс
//! строит их через `textContent`, чужая разметка в окно попасть не может.
pub mod avatars;
pub mod emotes;
pub mod live;
pub mod twitch;
pub mod youtube;

use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, State};

use crate::state::SharedState;

/// Сколько сообщений хранит лента (старые вытесняются).
pub const MAX_HISTORY: usize = 500;
/// Сколько последних идентификаторов помним для защиты от дублей.
const MAX_SEEN: usize = 4000;

/// Метка пользователя (роль определяет цвет чипа, подпись — текст).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Badge {
    /// `broadcaster | moderator | vip | subscriber | partner | staff`.
    pub role: &'static str,
    pub label: String,
}

/// Запасной источник картинки эмоута (см. `emotes.rs`): виджет берёт его, если основной источник выключен в настройках.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alt {
    pub src: &'static str,
    pub image: String,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Кусок сообщения. Формат v2 (см. `docs/CHAT_FORMAT.md`): у обычного текста кроме `text` ничего нет; остальное необязательно:
/// `type` (`emote | cheer | mention | link | sticker | gif`), `image` (только `https://` с известных серверов, `clean_image`),
/// `src` (откуда эмоут: `twitch | 7tv | bttv | ffz | youtube`), `alts`, `amount` (число битов у cheermote), `big` (гигантский эмоут).
/// `text` всегда читаем и без картинки: это подпись или сам текст.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alts: Vec<Alt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<u64>,
    #[serde(skip_serializing_if = "is_false")]
    pub big: bool,
}

impl Part {
    pub fn text(text: &str) -> Part {
        Part { text: text.to_string(), image: None, kind: None, src: None, alts: Vec::new(), amount: None, big: false }
    }
    /// Картинка без пометок (прежний вид; виджет считает её эмоутом Twitch).
    pub fn image(alt: &str, url: String) -> Part {
        let mut p = Part::text(alt);
        p.image = Some(url);
        p
    }
    /// Эмоут с известным источником.
    pub fn emote(alt: &str, url: String, src: &'static str) -> Part {
        let mut p = Part::image(alt, url);
        p.kind = Some("emote");
        p.src = Some(src);
        p
    }
    /// Часть особого вида без картинки (`mention`, `link`, …).
    pub fn of(kind: &'static str, text: &str) -> Part {
        let mut p = Part::text(text);
        p.kind = Some(kind);
        p
    }
}

/// «В ответ на…»: автор и начало исходного сообщения.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reply {
    pub author: String,
    pub text: String,
}

/// Событие площадки: подписка, подарок, рейд, объявление, членство… `title` и `text` — готовые русские подписи,
/// остальное — числа для тех, кто хочет оформить событие по-своему.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Event {
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub text: String,
    /// Событие с деньгами (подписка, подарок, членство): виджет оформляет его как платное сообщение.
    pub paid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub months: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub viewers: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub streak: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// Кому подарили.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl Event {
    pub fn new(kind: &str, title: &str, text: String, paid: bool) -> Event {
        Event { kind: kind.to_string(), title: title.to_string(), text, paid, ..Event::default() }
    }
}

/// Единый формат сообщения для обеих площадок.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    /// Порядковый номер в ленте (ставит `ChatHub`).
    pub seq: u64,
    /// Идентификатор на площадке (для защиты от дублей).
    pub id: String,
    /// `"twitch" | "youtube"`.
    pub platform: &'static str,
    /// `"message" | "superchat" | "member" | "event" | "system"`.
    pub kind: &'static str,
    pub author: String,
    /// Цвет ника `#RRGGBB` (есть только у Twitch).
    pub color: Option<String>,
    pub badges: Vec<Badge>,
    pub parts: Vec<Part>,
    /// Время сообщения на площадке, unix-миллисекунды.
    pub ts: i64,
    /// Сумма суперчата, например «₽500.00».
    pub amount: Option<String>,
    /// Адрес аватарки автора: только `https://` (см. `clean_avatar`). Нет аватарки или она ещё не известна — поля в JSON нет,
    /// виджет рисует заглушку. У YouTube адрес приходит вместе с сообщением, у Twitch — из Helix (`avatars.rs`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    /// Сообщение-действие (`/me`): виджет рисует курсивом цветом ника.
    #[serde(skip_serializing_if = "is_false")]
    pub action: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<Reply>,
    /// Пометки: `first` (первое сообщение), `highlighted`, `gigantified`, `animated`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<&'static str>,
    /// Сколько битов отправлено с сообщением (Twitch).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bits: Option<u64>,
    /// Цвет, который площадка задала сообщению (суперчат YouTube, объявление Twitch): `#RRGGBB`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<Event>,
    /// Идентификатор автора на площадке (в интерфейс не отдаётся).
    #[serde(skip)]
    pub author_id: Option<String>,
}

/// Цвет только вида `#RRGGBB`: он попадает в стиль элемента.
pub fn valid_hex(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch: char| ch.is_ascii_hexdigit())
}

/// Серверы, с которых виджет вообще согласен рисовать картинки сообщений (эмоуты, стикеры, гифки, cheermote).
/// Список общий с `IMG_HOSTS` в `frontend/js/wchat.js` — менять в обоих местах.
const IMG_HOSTS: [&str; 12] = [
    "static-cdn.jtvnw.net",
    "cdn.7tv.app",
    "cdn.betterttv.net",
    "cdn.frankerfacez.com",
    "d3aqoihi2n8ty8.cloudfront.net",
    "yt3.ggpht.com",
    "yt4.ggpht.com",
    "lh3.googleusercontent.com",
    "www.gstatic.com",
    "i.giphy.com",
    "media.tenor.com",
    "c.tenor.com",
];

fn giphy_media_host(h: &str) -> bool {
    match h.strip_prefix("media").and_then(|r| r.strip_suffix(".giphy.com")) {
        Some(d) => d.chars().all(|c: char| c.is_ascii_digit()),
        None => false,
    }
}

/// Проверка адреса картинки сообщения: всё, что требует `clean_avatar` (только `https://`, без пробелов, кавычек, учётных данных),
/// и сервер из списка `IMG_HOSTS` (без порта). У `www.gstatic.com` пускается только папка `/youtube/`.
pub fn clean_image(raw: &str) -> Option<String> {
    let url = clean_avatar(raw)?;
    let rest = &url["https://".len()..];
    let host_end = rest.find(|c: char| c == '/' || c == '?' || c == '#').unwrap_or(rest.len());
    let host = rest[..host_end].to_lowercase();
    if host.contains(':') {
        return None;
    }
    if !IMG_HOSTS.contains(&host.as_str()) && !giphy_media_host(&host) {
        return None;
    }
    if host == "www.gstatic.com" && !rest[host_end..].starts_with("/youtube/") {
        return None;
    }
    Some(url)
}

fn is_bad_char(c: char) -> bool {
    let n = c as u32;
    matches!(n, 0..=8 | 0x0b..=0x1f | 0x7f..=0x9f | 0x61c | 0x200b | 0x200c | 0x200e | 0x200f | 0x202a..=0x202e | 0x2060..=0x2064 | 0x2066..=0x206f | 0xfeff | 0xfff9..=0xfffb)
}

fn is_mark(c: char) -> bool {
    let n = c as u32;
    matches!(n, 0x300..=0x36f | 0x483..=0x489 | 0x591..=0x5bd | 0x610..=0x61a | 0x64b..=0x65f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff | 0xfe20..=0xfe2f)
}

/// Чистит чужой текст (то же, что `cleanText` в `wchat.js`): переводы строк → пробел; управляющие знаки и «перевороты» направления
/// письма убираются; значков над буквой (zalgo) не больше двух; один и тот же знак подряд — не больше 16; слово — не длиннее 100 знаков;
/// всё — не длиннее `max` знаков.
pub fn clean_text(s: &str, max: usize) -> String {
    let mut out = String::new();
    let (mut marks, mut run, mut word, mut count) = (0usize, 0usize, 0usize, 0usize);
    let mut last: Option<char> = None;
    for raw in s.chars() {
        if count >= max {
            break;
        }
        let c = if raw == '\r' || raw == '\n' || raw == '\t' { ' ' } else { raw };
        if is_bad_char(c) {
            continue;
        }
        if is_mark(c) {
            marks += 1;
            if marks > 2 {
                continue;
            }
        } else {
            marks = 0;
        }
        if Some(c) == last {
            run += 1;
            if run > 16 {
                continue;
            }
        } else {
            run = 1;
            last = Some(c);
        }
        if c.is_whitespace() {
            word = 0;
        } else {
            word += 1;
            if word > 100 {
                continue;
            }
        }
        out.push(c);
        count += 1;
    }
    out
}

/// Последняя проверка сообщения перед тем, как оно попадёт в ленту, окно и оверлей: длины, «странный» текст, адреса картинок.
/// Читатели площадок уже строят безопасные части, но это второй замок на случай ошибки в разборе.
pub fn sanitize(m: &mut ChatMessage) {
    m.author = clean_text(&m.author, 40);
    if let Some(a) = m.amount.take() {
        let c = clean_text(&a, 24);
        m.amount = if c.is_empty() { None } else { Some(c) };
    }
    m.badges.truncate(12);
    for b in m.badges.iter_mut() {
        b.label = clean_text(&b.label, 40);
    }
    if let Some(c) = m.color.take() {
        m.color = if valid_hex(&c) { Some(c) } else { None };
    }
    if let Some(c) = m.tint.take() {
        m.tint = if valid_hex(&c) { Some(c) } else { None };
    }
    let mut total = 0usize;
    let mut kept: Vec<Part> = Vec::new();
    for mut p in std::mem::take(&mut m.parts) {
        if kept.len() >= 60 {
            break;
        }
        p.text = clean_text(&p.text, 200);
        p.image = p.image.take().and_then(|u| clean_image(&u));
        p.alts = p
            .alts
            .into_iter()
            .filter_map(|a| clean_image(&a.image).map(|u| Alt { src: a.src, image: u }))
            .take(3)
            .collect();
        if p.image.is_none() {
            p.alts.clear();
            p.big = false;
            if matches!(p.kind, Some("emote") | Some("sticker") | Some("gif")) {
                p.kind = None;
                p.src = None;
            }
        }
        total += p.text.chars().count();
        if total > 800 {
            break;
        }
        kept.push(p);
    }
    m.parts = kept;
    if let Some(r) = m.reply.take() {
        m.reply = Some(Reply { author: clean_text(&r.author, 40), text: clean_text(&r.text, 100) });
    }
    if let Some(e) = m.event.as_mut() {
        e.title = clean_text(&e.title, 40);
        e.text = clean_text(&e.text, 200);
        e.tier = e.tier.take().map(|t| clean_text(&t, 12));
        e.to = e.to.take().map(|t| clean_text(&t, 40));
        e.color = e.color.take().filter(|c| valid_hex(c));
        if e.kind.is_empty() || e.kind.len() > 24 || !e.kind.chars().all(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            e.kind = "event".to_string();
        }
    }
}

/// Проверка адреса аватарки: только `https://` с именем сервера, без пробелов, кавычек, `<>`, `\\`, учётных данных
/// (`user@host`) и длиннее 400 знаков. Адрес вида `//host/…` (так отдаёт YouTube) дополняется до `https://`.
/// Ничего другого в интерфейс и оверлей не попадает.
pub fn clean_avatar(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let url = if trimmed.starts_with("//") { format!("https:{}", trimmed) } else { trimmed.to_string() };
    if !url.starts_with("https://") || url.len() > 400 {
        return None;
    }
    if url.chars().any(|c: char| c.is_whitespace() || c.is_control() || c == '"' || c == '\'' || c == '<' || c == '>' || c == '\\') {
        return None;
    }
    let rest = &url["https://".len()..];
    let host = rest.split(|c: char| c == '/' || c == '?' || c == '#').next().unwrap_or("");
    if host.is_empty() || host.contains('@') {
        return None;
    }
    Some(url)
}

impl ChatMessage {
    /// Пустое сообщение с обязательными полями; остальное читатель площадки дописывает сам.
    pub fn base(platform: &'static str, kind: &'static str, id: String, author: String, ts: i64) -> ChatMessage {
        ChatMessage { platform, kind, id, author, ts, ..ChatMessage::default() }
    }

    /// Служебная строка (таймаут, бан, удаление сообщения, очистка чата).
    pub fn system(platform: &'static str, id: String, text: String, ts: i64) -> ChatMessage {
        ChatMessage { parts: vec![Part::text(&text)], ..ChatMessage::base(platform, "system", id, String::new(), ts) }
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// Лента
// ---------------------------------------------------------------------------

struct HubInner {
    seq: u64,
    buf: VecDeque<ChatMessage>,
    seen: HashSet<String>,
    order: VecDeque<String>,
}

/// Лента сообщений: защита от дублей, ограниченная история, нумерация.
pub struct ChatHub {
    inner: Mutex<HubInner>,
}

impl ChatHub {
    pub fn new() -> ChatHub {
        ChatHub {
            inner: Mutex::new(HubInner {
                seq: 0,
                buf: VecDeque::new(),
                seen: HashSet::new(),
                order: VecDeque::new(),
            }),
        }
    }

    /// Кладёт сообщение в ленту. Повтор (та же площадка и тот же `id`) отбрасывается — `None`.
    pub fn push(&self, mut msg: ChatMessage) -> Option<ChatMessage> {
        sanitize(&mut msg);
        let key = format!("{}:{}", msg.platform, msg.id);
        let mut g = lock(&self.inner);
        if g.seen.contains(&key) {
            return None;
        }
        g.seen.insert(key.clone());
        g.order.push_back(key);
        while g.order.len() > MAX_SEEN {
            if let Some(old) = g.order.pop_front() {
                g.seen.remove(&old);
            }
        }
        g.seq += 1;
        msg.seq = g.seq;
        g.buf.push_back(msg.clone());
        while g.buf.len() > MAX_HISTORY {
            g.buf.pop_front();
        }
        Some(msg)
    }

    /// Номер последнего сообщения (по разнице до/после видно, сколько новых пришло).
    pub fn last_seq(&self) -> u64 {
        lock(&self.inner).seq
    }

    /// Сообщения с `seq > since` (для `since = 0` — вся история).
    pub fn snapshot(&self, since: u64) -> Vec<ChatMessage> {
        let g = lock(&self.inner);
        g.buf.iter().filter(|m| m.seq > since).cloned().collect()
    }

    /// Имя автора по идентификатору сообщения (для строки «сообщение от … удалено»).
    pub fn author_by_message_id(&self, platform: &str, id: &str) -> Option<String> {
        let g = lock(&self.inner);
        g.buf
            .iter()
            .rev()
            .find(|m| m.platform == platform && m.id == id && m.kind != "system")
            .map(|m| m.author.clone())
    }

    /// Имя автора по идентификатору автора на площадке (для банов и таймаутов).
    pub fn author_by_author_id(&self, platform: &str, author_id: &str) -> Option<String> {
        let g = lock(&self.inner);
        g.buf
            .iter()
            .rev()
            .find(|m| m.platform == platform && m.author_id.as_deref() == Some(author_id))
            .map(|m| m.author.clone())
    }
}

// ---------------------------------------------------------------------------
// Читатели площадок
// ---------------------------------------------------------------------------

/// Всё, что нужно читателю: окно приложения (для событий) и общее состояние.
#[derive(Clone)]
pub struct ChatCtx {
    pub app: AppHandle,
    pub state: SharedState,
}

/// Связь с чатом площадки потеряна (мс, когда именно; 0 — не потеряна). Индекс 0 — Twitch, 1 — YouTube.
static LOST_AT: [std::sync::atomic::AtomicU64; 2] = [std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0)];

impl ChatCtx {
    /// Запись в «Ленту событий» окна (в OBS не уходит). Все такие записи начинаются со слов «Связь с чатом».
    fn link_note(&self, text: String) {
        let (item, totals) = self.state.events.note(text, now_ms().max(0) as u64);
        crate::events::announce(&self.app, item, totals);
    }

    fn link_emit(&self, platform: &str, state: &str, since: u64, recovered: u64) {
        let _ = self.app.emit_all(
            "chat-link",
            serde_json::json!({ "platform": platform, "state": state, "since": since, "recovered": recovered }),
        );
    }

    /// Связь с чатом пропала. Сообщает окну один раз за обрыв (повторы молчат).
    pub fn link_down(&self, platform: &str) {
        let i = if platform == "twitch" { 0 } else { 1 };
        let now = now_ms().max(1) as u64;
        if LOST_AT[i].compare_exchange(0, now, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst).is_ok() {
            self.link_emit(platform, "down", now, 0);
            self.link_note(format!("Связь с чатом {} потеряна", if i == 0 { "Twitch" } else { "YouTube" }));
            crate::watchdog::link_alert(&self.app, true);
        }
    }

    /// Связь вернулась. `Some(когда пропала)` — только если перед этим был обрыв (тогда нужно подтянуть пропущенное).
    pub fn link_up(&self, platform: &str, recovered: u64) -> Option<u64> {
        let i = if platform == "twitch" { 0 } else { 1 };
        let was = LOST_AT[i].swap(0, std::sync::atomic::Ordering::SeqCst);
        if was == 0 {
            return None;
        }
        self.link_emit(platform, "up", was, recovered);
        let secs = (now_ms().max(0) as u64).saturating_sub(was) / 1000;
        let mut text = format!(
            "Связь с чатом {} восстановлена (не было {})",
            if i == 0 { "Twitch" } else { "YouTube" },
            if secs >= 60 { format!("{} мин {} с", secs / 60, secs % 60) } else { format!("{} с", secs) }
        );
        if recovered > 0 {
            text.push_str(&format!(", подтянуто сообщений: {}", recovered));
        }
        self.link_note(text);
        // значок перестаёт мигать, только когда связь есть на обеих площадках
        if LOST_AT.iter().all(|a| a.load(std::sync::atomic::Ordering::SeqCst) == 0) {
            crate::watchdog::link_alert(&self.app, false);
        }
        Some(was)
    }

    /// Сообщает, сколько пропущенных сообщений подтянуто после обрыва.
    pub fn link_recovered(&self, platform: &str, n: u64) {
        if n > 0 {
            self.link_emit(platform, "recovered", 0, n);
            self.link_note(format!("Связь с чатом {}: подтянуто пропущенных сообщений — {}", if platform == "twitch" { "Twitch" } else { "YouTube" }, n));
        }
    }
    /// Кладёт сообщение в ленту и, если оно новое, рассылает событие `chat-message`
    /// окну программы и страницам оверлея в OBS.
    pub fn deliver(&self, msg: ChatMessage) {
        if let Some(stored) = self.state.chat.hub.push(msg) {
            if let Ok(json) = serde_json::to_string(&stored) {
                self.state.overlay.publish_chat(json);
            }
            if stored.platform == "twitch" && stored.kind == "message" {
                self.state.history.on_chat(&self.state.data_dir, &stored.author);
                // Заказы !song обрабатываются здесь же, на входе нового сообщения Twitch.
                // YouTube-чат не должен создавать музыкальные заказы.
                crate::songreq::on_chat(
                    &ChatCtx { app: self.app.clone(), state: self.state.clone() },
                    &stored,
                );
            }
            if stored.platform == "twitch" {
                if let Some(e) = &stored.event {
                    crate::flows::on_chat_event(&self.app, &self.state, &stored.author, e);
                }
            }
            let _ = self.app.emit_all("chat-message", stored);
        }
    }

    /// Каналовые эмоуты (7TV, BTTV, FFZ) по числовому ID канала из `ROOMSTATE`. Загрузка идёт в фоне; пока её нет, чат работает с глобальными.
    /// Один и тот же канал повторно не грузится; после неудачи следующая попытка — не раньше чем через 5 минут (см. `emotes.rs`).
    pub fn ensure_channel_emotes(&self, room_id: &str) {
        if !emotes::room_id_ok(room_id) || !self.state.chat.emotes.begin_channel(room_id, Instant::now()) {
            return;
        }
        let st = self.state.clone();
        let room = room_id.to_string();
        tauri::async_runtime::spawn(async move {
            let loaded = match crate::connections::http_client_secs(6) {
                Ok(client) => emotes::load_channel(&client, &room).await,
                Err(_) => None,
            };
            match loaded {
                Some(sets) => st.chat.emotes.finish_channel(&room, sets),
                None => st.chat.emotes.fail_channel(&room, Instant::now()),
            }
        });
    }

    /// Сообщение Twitch с аватаркой автора. У анонимного чата её нет в самом сообщении, поэтому берём из Helix
    /// (нужен вход стримера через Twitch) и держим в памяти (`avatars.rs`).
    /// Известная аватарка — ставится сразу. Новый зритель — сообщение ждёт ответ Helix не дольше `WAIT_MS`, потом
    /// уходит в любом случае (без аватарки — виджет нарисует заглушку); чат не зависает и из-за сбоя сети.
    /// Порядок на экране держит виджет (он сортирует по времени сообщения), поэтому небольшая задержка его не путает.
    pub fn deliver_twitch(&self, mut msg: ChatMessage) {
        let uid = match msg.author_id.as_deref() {
            Some(u) if avatars::id_ok(u) => u.to_string(),
            _ => {
                self.deliver(msg);
                return;
            }
        };
        match self.state.chat.avatars.lookup(&uid, Instant::now()) {
            avatars::Cached::Hit(url) => {
                msg.avatar = Some(url);
                self.deliver(msg);
            }
            avatars::Cached::Skip => self.deliver(msg),
            avatars::Cached::Miss => {
                // не вошли через Twitch или уже идёт много запросов — не ждём
                if self.state.twitch_auth.access_token().is_none() || !self.state.chat.avatars.begin() {
                    self.deliver(msg);
                    return;
                }
                let ctx = self.clone();
                tauri::async_runtime::spawn(async move {
                    let st = ctx.state.clone();
                    let waited = tokio::time::timeout(Duration::from_millis(avatars::WAIT_MS), avatars::fetch(&st, &uid)).await;
                    st.chat.avatars.end();
                    let url: Option<String> = waited.ok().flatten();
                    st.chat.avatars.store(&uid, url.clone(), Instant::now());
                    msg.avatar = url;
                    ctx.deliver(msg);
                });
            }
        }
    }
}

/// Лента, эмоуты и запущенные читатели (по одному на площадку).
pub struct ChatService {
    pub hub: ChatHub,
    pub emotes: emotes::Emotes,
    pub avatars: avatars::Avatars,
    twitch: Mutex<Option<twitch::TwitchReader>>,
    youtube: Mutex<Option<youtube::YoutubeReader>>,
    /// Зрители и время эфира обеих площадок (виджет «Счётчик зрителей», блок «Счётчики» и время эфира в окне).
    pub live: live::LiveStats,
    /// Опрос Twitch о зрителях: работает, пока подключён канал.
    twitch_live: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

impl ChatService {
    pub fn new() -> ChatService {
        ChatService {
            hub: ChatHub::new(),
            emotes: emotes::Emotes::new(),
            avatars: avatars::Avatars::new(),
            twitch: Mutex::new(None),
            youtube: Mutex::new(None),
            live: live::LiveStats::new(),
            twitch_live: Mutex::new(None),
        }
    }

    /// Запускает чтение Twitch (прежний читатель, если был, останавливается).
    pub fn start_twitch(&self, ctx: ChatCtx, channel: String) {
        let poll = live::spawn_twitch(ctx.clone(), channel.clone());
        if let Some(old) = lock(&self.twitch_live).replace(poll) {
            old.abort();
        }
        let reader = twitch::TwitchReader::start(ctx, channel);
        let old = lock(&self.twitch).replace(reader);
        if let Some(old) = old {
            old.stop();
        }
    }

    /// Разрывает соединение с чатом Twitch, не останавливая читателя: он сам переподключится.
    /// Нужно, когда опрос Twitch видит, что интернета нет, а сокет ещё «жив» и молчит до 6 минут.
    pub fn kick_twitch(&self) {
        if let Some(r) = lock(&self.twitch).as_ref() {
            r.kick();
        }
    }

    pub fn stop_twitch(&self) {
        if let Some(poll) = lock(&self.twitch_live).take() {
            poll.abort();
        }
        let old = lock(&self.twitch).take();
        if let Some(old) = old {
            old.stop();
        }
    }

    /// Запускает чтение YouTube (прежний читатель, если был, останавливается).
    pub fn start_youtube(&self, ctx: ChatCtx, channel: String, mode: String, key: Option<String>) {
        let reader = youtube::YoutubeReader::start(ctx, channel, mode, key);
        let old = lock(&self.youtube).replace(reader);
        if let Some(old) = old {
            old.stop();
        }
    }

    pub fn stop_youtube(&self) {
        let old = lock(&self.youtube).take();
        if let Some(old) = old {
            old.stop();
        }
    }

    /// Подаёт сигнал остановки всем читателям. Потоки заканчиваются сами сразу после сигнала
    /// (сокет закрывается, ожидания прерываются), поэтому закрытие программы не зависает.
    pub fn stop_all(&self) {
        self.stop_twitch();
        self.stop_youtube();
    }
}

/// Один раз при запуске подгружает глобальные эмоуты 7TV, BetterTTV и FrankerFaceZ (в фоне, окно не ждёт).
/// Не получилось — чат работает без сторонних эмоутов. Каналовые грузятся отдельно, когда Twitch назовёт ID канала (`ensure_channel_emotes`).
pub fn spawn_emote_loader(state: SharedState) {
    tauri::async_runtime::spawn(async move {
        let client = match crate::connections::http_client_secs(5) {
            Ok(c) => c,
            Err(_) => return,
        };
        let sets = emotes::load_global(&client).await;
        if !sets.is_empty() {
            state.chat.emotes.set_global(sets);
        }
    });
}

// ---------------------------------------------------------------------------
// Команды для интерфейса
// ---------------------------------------------------------------------------

/// История ленты (для `since = 0` — всё, до `MAX_HISTORY` сообщений).
#[tauri::command]
pub fn chat_snapshot(state: State<'_, SharedState>, since: Option<u64>) -> Vec<ChatMessage> {
    state.chat.hub.snapshot(since.unwrap_or(0))
}

/// Пауза перед повторной попыткой при ошибке: 5, 10, 20, 40, 80, затем не больше 120 секунд.
pub fn backoff_secs(fails: u32) -> u64 {
    let step = fails.saturating_sub(1).min(5);
    (5u64 << step).min(120)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(platform: &'static str, id: &str, author: &str) -> ChatMessage {
        ChatMessage {
            parts: vec![Part::text("привет")],
            author_id: Some(format!("uid-{}", author)),
            ..ChatMessage::base(platform, "message", id.to_string(), author.to_string(), 1)
        }
    }

    #[test]
    fn push_numbers_messages_and_drops_duplicates() {
        let hub = ChatHub::new();
        assert_eq!(hub.push(msg("twitch", "a", "x")).unwrap().seq, 1);
        assert_eq!(hub.push(msg("twitch", "b", "x")).unwrap().seq, 2);
        assert!(hub.push(msg("twitch", "a", "x")).is_none());
        // тот же id на другой площадке — не дубль
        assert_eq!(hub.push(msg("youtube", "a", "y")).unwrap().seq, 3);
        assert_eq!(hub.snapshot(0).len(), 3);
    }

    #[test]
    fn history_is_bounded_and_oldest_are_dropped() {
        let hub = ChatHub::new();
        for i in 0..(MAX_HISTORY + 50) {
            hub.push(msg("twitch", &format!("id{}", i), "x"));
        }
        let all = hub.snapshot(0);
        assert_eq!(all.len(), MAX_HISTORY);
        assert_eq!(all.first().unwrap().id, "id50");
        assert_eq!(all.last().unwrap().id, format!("id{}", MAX_HISTORY + 49));
    }

    #[test]
    fn snapshot_since_returns_only_newer() {
        let hub = ChatHub::new();
        for i in 0..5 {
            hub.push(msg("twitch", &format!("id{}", i), "x"));
        }
        let newer = hub.snapshot(3);
        assert_eq!(newer.iter().map(|m| m.seq).collect::<Vec<_>>(), vec![4, 5]);
        assert!(hub.snapshot(5).is_empty());
    }

    #[test]
    fn seen_ids_are_forgotten_after_limit() {
        let hub = ChatHub::new();
        for i in 0..(MAX_SEEN + 10) {
            hub.push(msg("twitch", &format!("id{}", i), "x"));
        }
        // самый старый id уже «забыт», его можно принять снова
        assert!(hub.push(msg("twitch", "id0", "x")).is_some());
        // свежий — всё ещё помнится
        assert!(hub.push(msg("twitch", &format!("id{}", MAX_SEEN + 5), "x")).is_none());
    }

    #[test]
    fn author_lookups_ignore_system_lines() {
        let hub = ChatHub::new();
        hub.push(msg("youtube", "m1", "Зритель"));
        hub.push(ChatMessage::system("youtube", "m1-sys".into(), "служебное".into(), 1));
        assert_eq!(hub.author_by_message_id("youtube", "m1").unwrap(), "Зритель");
        assert!(hub.author_by_message_id("twitch", "m1").is_none());
        assert_eq!(hub.author_by_author_id("youtube", "uid-Зритель").unwrap(), "Зритель");
        assert!(hub.author_by_author_id("youtube", "нет такого").is_none());
    }

    #[test]
    fn serialized_message_has_no_author_id_and_uses_camel_case() {
        let json = serde_json::to_string(&msg("twitch", "a", "x")).unwrap();
        assert!(!json.contains("uid-x") && !json.contains("authorId"));
        assert!(json.contains("\"platform\":\"twitch\"") && json.contains("\"parts\""));
        // у текстовой части нет поля image
        assert!(!json.contains("\"image\""));
    }

    #[test]
    fn avatar_is_serialized_only_when_present() {
        let mut m = msg("youtube", "a", "x");
        assert!(!serde_json::to_string(&m).unwrap().contains("avatar"));
        m.avatar = Some("https://yt3.ggpht.com/abc=s64".to_string());
        let json = serde_json::to_string(&m).unwrap();
        assert!(json.contains("\"avatar\":\"https://yt3.ggpht.com/abc=s64\""));
    }

    #[test]
    fn clean_avatar_accepts_only_safe_https() {
        assert_eq!(clean_avatar("https://static-cdn.jtvnw.net/a-300x300.png").as_deref(), Some("https://static-cdn.jtvnw.net/a-300x300.png"));
        // YouTube иногда отдаёт адрес без схемы
        assert_eq!(clean_avatar("//yt3.ggpht.com/a=s64-c-k").as_deref(), Some("https://yt3.ggpht.com/a=s64-c-k"));
        assert_eq!(clean_avatar("  https://yt3.ggpht.com/a  ").as_deref(), Some("https://yt3.ggpht.com/a"));
        for bad in [
            "",
            "http://yt3.ggpht.com/a",
            "javascript:alert(1)",
            "data:image/png;base64,AAAA",
            "https://",
            "https:///path",
            "https://user@evil.example/a.png",
            "https://host.example/a b.png",
            "https://host.example/a\"b.png",
            "https://host.example/a'b.png",
            "https://host.example/<x>.png",
            "https://host.example/a\\b.png",
            "https://host.example/a\nb.png",
        ] {
            assert_eq!(clean_avatar(bad), None, "должен отклониться: {:?}", bad);
        }
        let long = format!("https://host.example/{}", "x".repeat(400));
        assert_eq!(clean_avatar(&long), None);
    }

    #[test]
    fn v2_fields_are_absent_for_plain_messages() {
        let json = serde_json::to_string(&msg("twitch", "a", "x")).unwrap();
        for key in ["action", "reply", "flags", "bits", "tint", "event", "\"type\"", "alts", "big"] {
            assert!(!json.contains(key), "в обычном сообщении не должно быть поля {}: {}", key, json);
        }
    }

    #[test]
    fn v2_fields_are_serialized_when_set() {
        let mut m = msg("twitch", "a", "x");
        m.action = true;
        m.flags = vec!["first", "highlighted"];
        m.bits = Some(100);
        m.tint = Some("#00a1ff".to_string());
        m.reply = Some(Reply { author: "Фокс".to_string(), text: "привет".to_string() });
        let mut e = Event::new("sub", "Подписка", "подписался(-ась)".to_string(), true);
        e.months = Some(3);
        m.event = Some(e);
        let mut p = Part::emote("Kappa", "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/2.0".to_string(), "twitch");
        p.big = true;
        p.alts.push(Alt { src: "7tv", image: "https://cdn.7tv.app/emote/a/2x.webp".to_string() });
        m.parts = vec![p, Part::of("mention", "@fox")];
        let json = serde_json::to_string(&m).unwrap();
        assert!(json.contains("\"action\":true") && json.contains("\"flags\":[\"first\",\"highlighted\"]"));
        assert!(json.contains("\"bits\":100") && json.contains("\"tint\":\"#00a1ff\""));
        assert!(json.contains("\"reply\":{\"author\":\"Фокс\"") && json.contains("\"event\":{\"type\":\"sub\""));
        assert!(json.contains("\"months\":3") && !json.contains("viewers"));
        assert!(json.contains("\"type\":\"emote\"") && json.contains("\"src\":\"twitch\"") && json.contains("\"big\":true"));
        assert!(json.contains("\"alts\":[{\"src\":\"7tv\"") && json.contains("\"type\":\"mention\""));
    }

    #[test]
    fn clean_image_allows_only_known_https_hosts() {
        for ok in [
            "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/2.0",
            "https://cdn.7tv.app/emote/abc/2x.webp",
            "https://cdn.betterttv.net/emote/abc/2x",
            "https://cdn.frankerfacez.com/emote/1/2",
            "https://media2.giphy.com/media/x/giphy.gif",
            "https://media.tenor.com/abc/tenor.gif",
            "https://www.gstatic.com/youtube/img/emojis/x.png",
            "//yt3.ggpht.com/a=s64",
        ] {
            assert!(clean_image(ok).is_some(), "должен пройти: {}", ok);
        }
        for bad in [
            "http://static-cdn.jtvnw.net/a.png",
            "https://evil.example/a.png",
            "https://static-cdn.jtvnw.net.evil.example/a.png",
            "https://static-cdn.jtvnw.net:8443/a.png",
            "https://user@static-cdn.jtvnw.net/a.png",
            "https://www.gstatic.com/other/a.png",
            "https://mediax.giphy.com/a.gif",
            "https://media.giphy.com.evil.example/a.gif",
            "javascript:alert(1)",
            "data:image/png;base64,AAAA",
            "https://static-cdn.jtvnw.net/a b.png",
        ] {
            assert_eq!(clean_image(bad), None, "должен отклониться: {}", bad);
        }
    }

    #[test]
    fn clean_text_strips_control_bidi_zalgo_and_floods() {
        assert_eq!(clean_text("a\u{202e}b\u{200b}c\u{0}d", 50), "abcd");
        assert_eq!(clean_text("раз\nдва\tтри", 50), "раз два три");
        // «горы» значков над буквой — не больше двух
        assert_eq!(clean_text("a\u{300}\u{301}\u{302}\u{303}\u{304}b", 50), "a\u{300}\u{301}b");
        // повтор одного знака — не больше 16
        assert_eq!(clean_text(&"!".repeat(100), 200).chars().count(), 16);
        // слишком длинное слово обрезается до 100, текст — до max
        assert_eq!(clean_text(&"ab".repeat(75), 500).chars().count(), 100);
        assert_eq!(clean_text("abcdef", 3), "abc");
        // обычный текст и эмодзи остаются как есть
        assert_eq!(clean_text("Привет, мир! 😀👍🏽", 50), "Привет, мир! 😀👍🏽");
    }

    #[test]
    fn sanitize_drops_bad_images_and_limits_sizes() {
        let mut m = msg("twitch", "a", &"Nk".repeat(50));
        m.amount = Some("500 ₽".repeat(20));
        m.color = Some("red".to_string());
        m.tint = Some("#GGGGGG".to_string());
        let good = "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/2.0".to_string();
        let mut bad_gif = Part::of("gif", "alt");
        bad_gif.image = Some("https://evil.example/x.gif".to_string());
        bad_gif.src = Some("twitch");
        m.parts = vec![Part::emote("Kappa", good.clone(), "twitch"), Part::emote("Evil", "https://evil.example/e.png".to_string(), "7tv"), bad_gif];
        for i in 0..80 {
            m.parts.push(Part::text(&format!("w{}", i)));
        }
        sanitize(&mut m);
        assert_eq!(m.author.chars().count(), 40);
        assert!(m.amount.as_ref().unwrap().chars().count() <= 24);
        assert!(m.color.is_none() && m.tint.is_none());
        assert_eq!(m.parts[0].image.as_deref(), Some(good.as_str()));
        // чужая картинка → обычный текст без пометок
        assert_eq!((m.parts[1].image.is_none(), m.parts[1].kind, m.parts[1].src), (true, None, None));
        assert_eq!((m.parts[2].image.is_none(), m.parts[2].kind), (true, None));
        assert_eq!(m.parts[2].text, "alt");
        assert!(m.parts.len() <= 60);
    }

    #[test]
    fn sanitize_fixes_event_fields() {
        let mut m = msg("twitch", "a", "x");
        let mut e = Event::new("Bad Type!", &"T".repeat(80), "x".repeat(400), false);
        e.color = Some("blue".to_string());
        e.tier = Some("1234567890123456".to_string());
        m.event = Some(e);
        sanitize(&mut m);
        let e = m.event.unwrap();
        assert_eq!(e.kind, "event");
        assert!(e.title.chars().count() <= 40 && e.text.chars().count() <= 200 && e.color.is_none());
        assert!(e.tier.unwrap().chars().count() <= 12);
    }

    #[test]
    fn hub_sanitizes_before_storing() {
        let hub = ChatHub::new();
        let mut m = msg("twitch", "a", "x");
        m.parts = vec![Part::text("a\u{202e}b")];
        let stored = hub.push(m).unwrap();
        assert_eq!(stored.parts[0].text, "ab");
        assert_eq!(hub.snapshot(0)[0].parts[0].text, "ab");
    }

    #[test]
    fn backoff_grows_and_is_capped() {
        let v: Vec<u64> = (1..=8).map(backoff_secs).collect();
        assert_eq!(v, vec![5, 10, 20, 40, 80, 120, 120, 120]);
        assert_eq!(backoff_secs(0), 5);
    }
}
