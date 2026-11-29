//! Чтение чата Twitch: анонимный IRC поверх TLS (irc.chat.twitch.tv:6697).
//!
//! Вход не нужен: достаточно ника `justinfanNNNNN`. Запрашиваем расширения `tags` (бейджи,
//! цвет ника, эмоуты, время) и `commands` (действия модераторов: бан, таймаут, удаление).
//!
//! Один читатель на канал — отдельный поток. Он сам переподключается с нарастающей паузой
//! (2 → 3 → 4,5 … до 30 секунд) и сообщает статус в раздел «Подключения». Остановка: флаг +
//! закрытие сокета (чтение сразу прерывается) + сигнал прерывает ожидание перед повтором.
use native_tls::TlsConnector;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::emotes::Emotes;
use super::{clean_image, now_ms, valid_hex, Badge, ChatCtx, ChatMessage, Event, Part, Reply};
use crate::connections::Status;

const HOST: &str = "irc.chat.twitch.tv";
const PORT: u16 = 6697;
/// Twitch шлёт PING примерно раз в 5 минут; молчание дольше — признак мёртвого соединения.
const SILENCE_LIMIT: Duration = Duration::from_secs(6 * 60);

// ---------------------------------------------------------------------------
// Разбор строк IRC (чистые функции)
// ---------------------------------------------------------------------------

/// Что означает одна строка от Twitch.
#[derive(Debug, PartialEq)]
pub enum Incoming {
    Chat(ChatMessage),
    /// Вход в канал подтверждён.
    Joined,
    /// Нужно ответить `PONG <payload>`.
    Ping(String),
    Notice(String),
    /// `ROOMSTATE`: числовой ID канала (по нему грузятся каналовые эмоуты) и, если изменился один режим чата, служебная строка о нём.
    Room(String, Option<ChatMessage>),
    /// Twitch просит переподключиться.
    Reconnect,
    Ignore,
}

fn unescape_tag(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('s') => out.push(' '),
                Some(':') => out.push(';'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_tags(raw: &str) -> HashMap<String, String> {
    raw.split(';')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            Some((k.to_string(), unescape_tag(v)))
        })
        .collect()
}

fn badge_info(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "broadcaster" => Some(("broadcaster", "Стример")),
        "moderator" => Some(("moderator", "Модератор")),
        "lead_moderator" => Some(("lead_moderator", "Ведущий модератор")),
        "vip" => Some(("vip", "VIP")),
        "subscriber" => Some(("subscriber", "Подписчик")),
        "founder" => Some(("subscriber", "Фаундер")),
        "partner" => Some(("partner", "Партнёр")),
        "staff" => Some(("staff", "Staff")),
        "admin" => Some(("staff", "Admin")),
        _ => None,
    }
}

fn parse_badges(raw: &str) -> Vec<Badge> {
    let mut out: Vec<Badge> = Vec::new();
    for entry in raw.split(',') {
        let name = entry.split('/').next().unwrap_or("");
        if let Some((role, label)) = badge_info(name) {
            if !out.iter().any(|b| b.label == label) {
                out.push(Badge { role, label: label.to_string() });
            }
        }
    }
    out
}

/// Цвет ника допускаем только вида `#RRGGBB` — он попадает в стиль элемента.
fn valid_color(c: &str) -> bool {
    valid_hex(c)
}

/// Что приложено к тексту сообщения кроме эмоутов Twitch: теги `gifs` и `bits`, пометка «гигантский эмоут».
#[derive(Default)]
pub struct Extras<'a> {
    /// Значение тега `gifs`: `начало-конец|id|адрес`, через запятую (позиции — в символах, как у `emotes`).
    pub gifs: &'a str,
    /// Сколько битов отправлено: при `> 0` слова вида `Cheer100` становятся cheermote.
    pub bits: u64,
    /// Последний эмоут сообщения показывать гигантским.
    pub big: bool,
}

enum Span {
    Emote(String),
    Gif(String),
}

/// Тег `gifs`: `0-33|joSN…|https://…`, несколько записей через запятую. Запятая может быть и внутри адреса, поэтому запись
/// начинается только там, где после запятой стоит «число-число|».
pub fn parse_gifs(raw: &str) -> Vec<(usize, usize, String)> {
    let chars: Vec<char> = raw.chars().collect();
    // длина заголовка «a-b|» и числа в нём, если с позиции i он есть
    fn header(c: &[char]) -> Option<(usize, usize, usize)> {
        let mut i = 0;
        let mut a = String::new();
        while i < c.len() && c[i].is_ascii_digit() && a.len() < 9 {
            a.push(c[i]);
            i += 1;
        }
        if a.is_empty() || i >= c.len() || c[i] != '-' {
            return None;
        }
        i += 1;
        let mut b = String::new();
        while i < c.len() && c[i].is_ascii_digit() && b.len() < 9 {
            b.push(c[i]);
            i += 1;
        }
        if b.is_empty() || i >= c.len() || c[i] != '|' {
            return None;
        }
        Some((a.parse().ok()?, b.parse().ok()?, i + 1))
    }
    let mut starts: Vec<usize> = Vec::new();
    for i in 0..chars.len() {
        if (i == 0 || chars[i - 1] == ',') && header(&chars[i..]).is_some() {
            starts.push(i);
        }
    }
    let mut out = Vec::new();
    for (n, &s) in starts.iter().enumerate() {
        let end = if n + 1 < starts.len() { starts[n + 1] - 1 } else { chars.len() };
        let entry = &chars[s..end];
        if let Some((a, b, hl)) = header(entry) {
            // после заголовка: «id|адрес»
            let rest: String = entry[hl..].iter().collect();
            if let Some((_, url)) = rest.split_once('|') {
                out.push((a, b, url.to_string()));
            }
        }
    }
    out
}

/// Слово вида `Cheer100`: буквы, потом цифры. Возвращает (приставка, число битов).
fn cheer_word(word: &str) -> Option<(String, u64)> {
    let digits_at = word.find(|c: char| c.is_ascii_digit())?;
    let (prefix, num) = word.split_at(digits_at);
    if prefix.chars().count() < 2 || prefix.chars().count() > 25 || !prefix.chars().all(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    if num.is_empty() || num.len() > 7 || !num.chars().all(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let n: u64 = num.parse().ok()?;
    if n == 0 {
        None
    } else {
        Some((prefix.to_string(), n))
    }
}

/// Ступень cheermote: 1, 100, 1000, 5000, 10000, 100000.
fn cheer_tier(n: u64) -> u64 {
    for t in [100_000u64, 10_000, 5_000, 1_000, 100] {
        if n >= t {
            return t;
        }
    }
    1
}

/// Режет текст на части. Позиции эмоутов Twitch считаются в СИМВОЛАХ (code points), поэтому
/// работаем с `Vec<char>`; «голые» слова из `third` (7TV / BTTV / FFZ) заменяются картинками.
pub fn render_parts(text: &str, emotes_tag: &str, third: &Emotes) -> Vec<Part> {
    render_parts_with(text, emotes_tag, &Extras::default(), third)
}

pub fn render_parts_with(text: &str, emotes_tag: &str, ex: &Extras, third: &Emotes) -> Vec<Part> {
    let chars: Vec<char> = text.chars().collect();
    let mut ranges: Vec<(usize, usize, Span)> = Vec::new();
    // гифки кладём первыми: сортировка устойчивая, при равном начале гифка выигрывает
    for (s, e, url) in parse_gifs(ex.gifs) {
        ranges.push((s, e, Span::Gif(url)));
    }
    for entry in emotes_tag.split('/') {
        let (id, list) = match entry.split_once(':') {
            Some(p) => p,
            None => continue,
        };
        if id.is_empty() || !id.chars().all(|c: char| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        for pos in list.split(',') {
            if let Some((a, b)) = pos.split_once('-') {
                if let (Ok(s), Ok(e)) = (a.parse::<usize>(), b.parse::<usize>()) {
                    ranges.push((s, e, Span::Emote(id.to_string())));
                }
            }
        }
    }
    ranges.sort_by_key(|r| r.0);

    let mut cheer = Cheer { left: ex.bits };
    let mut parts: Vec<Part> = Vec::new();
    let mut cursor = 0usize;
    for (s, e, span) in ranges {
        if s < cursor || e < s || e >= chars.len() {
            continue;
        }
        let before: String = chars[cursor..s].iter().collect();
        push_text(&mut parts, &before, third, &mut cheer);
        let alt: String = chars[s..=e].iter().collect();
        match span {
            Span::Emote(id) => parts.push(Part::emote(
                &alt,
                format!("https://static-cdn.jtvnw.net/emoticons/v2/{}/default/dark/2.0", id),
                "twitch",
            )),
            Span::Gif(url) => match clean_image(&url) {
                Some(ok) => {
                    let mut p = Part::of("gif", &alt);
                    p.image = Some(ok);
                    p.src = Some("twitch");
                    parts.push(p);
                }
                None => parts.push(Part::text(&alt)),
            },
        }
        cursor = e + 1;
    }
    if cursor < chars.len() {
        let rest: String = chars[cursor..].iter().collect();
        push_text(&mut parts, &rest, third, &mut cheer);
    }
    if ex.big {
        if let Some(last) = parts.iter_mut().rev().find(|p| p.kind == Some("emote") && p.image.is_some()) {
            last.big = true;
        }
    }
    parts
}

/// Сколько битов из сообщения ещё не «разобрано» на cheermote.
struct Cheer {
    left: u64,
}

fn flush(parts: &mut Vec<Part>, buf: &mut String) {
    if !buf.is_empty() {
        parts.push(Part::text(buf));
        buf.clear();
    }
}

/// `@имя` в начале слова: возвращает длину упоминания в байтах (имя — буквы, цифры, `_`, от 2 до 25 знаков).
fn mention_len(word: &str) -> Option<usize> {
    let rest = word.strip_prefix('@')?;
    let mut n = 0usize;
    let mut bytes = 1usize;
    for c in rest.chars() {
        if c.is_alphanumeric() || c == '_' {
            n += 1;
            bytes += c.len_utf8();
            if n > 25 {
                return None;
            }
        } else {
            break;
        }
    }
    if n >= 2 {
        Some(bytes)
    } else {
        None
    }
}

fn push_text(parts: &mut Vec<Part>, segment: &str, third: &Emotes, cheer: &mut Cheer) {
    let mut buf = String::new();
    for (i, word) in segment.split(' ').enumerate() {
        if i > 0 {
            buf.push(' ');
        }
        if word.is_empty() {
            continue;
        }
        // 1) cheermote (только если с сообщением отправлены биты)
        if cheer.left > 0 {
            if let Some((prefix, n)) = cheer_word(word) {
                if n <= cheer.left {
                    cheer.left -= n;
                    flush(parts, &mut buf);
                    let mut p = Part::of("cheer", word);
                    p.amount = Some(n);
                    if prefix.chars().all(|c: char| c.is_ascii_alphanumeric()) {
                        let url = format!(
                            "https://d3aqoihi2n8ty8.cloudfront.net/actions/{}/dark/animated/{}/2.gif",
                            prefix.to_lowercase(),
                            cheer_tier(n)
                        );
                        if let Some(ok) = clean_image(&url) {
                            p.image = Some(ok);
                            p.src = Some("twitch");
                        }
                    }
                    parts.push(p);
                    continue;
                }
            }
        }
        // 2) сторонний эмоут
        if let Some(hit) = third.lookup(word) {
            flush(parts, &mut buf);
            let mut p = Part::emote(word, hit.url, hit.src);
            p.alts = hit.alts;
            parts.push(p);
            continue;
        }
        // 3) ссылка (только показ: в оверлее она не кликается)
        if (word.starts_with("http://") || word.starts_with("https://") || word.starts_with("www.")) && word.len() > 8 {
            flush(parts, &mut buf);
            parts.push(Part::of("link", word));
            continue;
        }
        // 4) упоминание @имя
        if let Some(len) = mention_len(word) {
            flush(parts, &mut buf);
            parts.push(Part::of("mention", &word[..len]));
            buf.push_str(&word[len..]);
            continue;
        }
        buf.push_str(word);
    }
    flush(parts, &mut buf);
}

fn strip_action(text: &str) -> &str {
    match text.strip_prefix("\u{1}ACTION ") {
        Some(t) => t.trim_end_matches('\u{1}'),
        None => text,
    }
}

/// «бит / бита / бит» по-русски.
fn bits_word(n: u64) -> &'static str {
    let (m10, m100) = (n % 10, n % 100);
    if m10 == 1 && m100 != 11 {
        "бит"
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        "бита"
    } else {
        "бит"
    }
}

/// У ответа текст начинается с «@имя » — убираем его (имя показывается в строке «в ответ на…»).
fn strip_reply_prefix(parts: &mut Vec<Part>, name: &str) {
    let mention = format!("@{}", name);
    let first_is_mention = parts
        .first()
        .map(|p| p.kind == Some("mention") && p.text.eq_ignore_ascii_case(&mention))
        .unwrap_or(false);
    if first_is_mention {
        parts.remove(0);
        if let Some(p) = parts.first_mut() {
            if p.kind.is_none() && p.image.is_none() && p.text.starts_with(' ') {
                p.text = p.text[1..].to_string();
            }
        }
    } else if let Some(p) = parts.first_mut() {
        let prefix = format!("{} ", mention);
        if p.kind.is_none() && p.image.is_none() && p.text.starts_with(&prefix) {
            p.text = p.text[prefix.len()..].to_string();
        }
    }
    if parts.first().map(|p| p.text.is_empty() && p.image.is_none()).unwrap_or(false) {
        parts.remove(0);
    }
}

fn tag_ts(tags: &HashMap<String, String>) -> i64 {
    tags.get("tmi-sent-ts")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or_else(now_ms)
}

fn author_of(prefix: &str, tags: &HashMap<String, String>) -> String {
    let nick = prefix.trim_start_matches(':').split('!').next().unwrap_or("");
    tags.get("display-name")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| nick.to_string())
}

fn privmsg(prefix: &str, params: &str, tags: &HashMap<String, String>, third: &Emotes) -> Incoming {
    let raw = match params.split_once(" :") {
        Some((_, t)) => t,
        None => return Incoming::Ignore,
    };
    let action = raw.starts_with("\u{1}ACTION ");
    let text = strip_action(raw);
    let nick = prefix.trim_start_matches(':').split('!').next().unwrap_or("");
    let author = author_of(prefix, tags);
    if author.is_empty() {
        return Incoming::Ignore;
    }
    let color = tags.get("color").filter(|c| valid_color(c)).cloned();
    let ts = tag_ts(tags);
    let id = tags
        .get("id")
        .cloned()
        .unwrap_or_else(|| format!("{}-{}-{}", nick, ts, text.len()));
    let badges = parse_badges(tags.get("badges").map(String::as_str).unwrap_or(""));

    let msg_id = tags.get("msg-id").map(String::as_str).unwrap_or("");
    let mut flags: Vec<&'static str> = Vec::new();
    if tags.get("first-msg").map(String::as_str) == Some("1") {
        flags.push("first");
    }
    if msg_id == "highlighted-message" {
        flags.push("highlighted");
    }
    let big = msg_id == "gigantified-emote-message";
    if big {
        flags.push("gigantified");
    }
    if msg_id == "animated-message" {
        flags.push("animated");
    }
    let bits = tags.get("bits").and_then(|b| b.parse::<u64>().ok()).filter(|b| *b > 0);
    let ex = Extras {
        gifs: tags.get("gifs").map(String::as_str).unwrap_or(""),
        bits: bits.unwrap_or(0),
        big,
    };
    let mut parts = render_parts_with(text, tags.get("emotes").map(String::as_str).unwrap_or(""), &ex, third);

    let mut reply = None;
    if tags.contains_key("reply-parent-msg-id") {
        let parent = tags
            .get("reply-parent-display-name")
            .filter(|s| !s.is_empty())
            .or_else(|| tags.get("reply-parent-user-login"))
            .cloned()
            .unwrap_or_default();
        let body = tags.get("reply-parent-msg-body").cloned().unwrap_or_default();
        if !parent.is_empty() {
            strip_reply_prefix(&mut parts, &parent);
        }
        reply = Some(Reply { author: parent, text: body });
    }

    let mut m = ChatMessage::base("twitch", "message", id, author, ts);
    m.color = color;
    m.badges = badges;
    m.parts = parts;
    m.author_id = tags.get("user-id").cloned();
    m.action = action;
    m.reply = reply;
    m.flags = flags;
    m.bits = bits;
    m.amount = bits.map(|b| format!("{} {}", b, bits_word(b)));
    Incoming::Chat(m)
}

/// Подпись уровня подписки: `Prime`, `1000` → «1», `2000` → «2», `3000` → «3».
fn tier_label(plan: &str) -> String {
    match plan {
        "Prime" => "Prime".to_string(),
        "1000" => "1".to_string(),
        "2000" => "2".to_string(),
        "3000" => "3".to_string(),
        other => other.to_string(),
    }
}

/// Цвет объявления (`msg-param-color`). `PRIMARY` — цвет канала, отдельного цвета нет. Оттенки приблизительные.
fn announcement_color(name: &str) -> Option<String> {
    match name {
        "BLUE" => Some("#00a1ff".to_string()),
        "GREEN" => Some("#00ad03".to_string()),
        "ORANGE" => Some("#ff9d00".to_string()),
        "PURPLE" => Some("#9146ff".to_string()),
        _ => None,
    }
}

/// `USERNOTICE`: подписки, подарки, рейды, объявления и прочие события. Приложенный текст зрителя (если есть) — в `parts`.
fn usernotice(params: &str, tags: &HashMap<String, String>, third: &Emotes) -> Incoming {
    let kind = match tags.get("msg-id") {
        Some(k) => k.as_str(),
        None => return Incoming::Ignore,
    };
    let nm = |k: &str| tags.get(k).map(String::as_str).unwrap_or("");
    let num = |k: &str| tags.get(k).and_then(|v| v.parse::<u64>().ok());
    let user_text = params.split_once(" :").map(|(_, t)| strip_action(t)).unwrap_or("");
    let ts = tag_ts(tags);
    let mut author = if !nm("display-name").is_empty() {
        nm("display-name").to_string()
    } else if !nm("login").is_empty() {
        nm("login").to_string()
    } else {
        "Twitch".to_string()
    };
    let plan = nm("msg-param-sub-plan");
    let tier = tier_label(plan);
    let tier_text = if plan == "Prime" { "Prime".to_string() } else { format!("уровня {}", tier) };
    let mut tint: Option<String> = None;
    let ev: Event = match kind {
        "sub" => {
            let text = if plan == "Prime" { "подписался(-ась) с Twitch Prime".to_string() } else { format!("подписался(-ась) на подписку {}", tier_text) };
            let mut e = Event::new("sub", "Подписка", text, true);
            e.tier = Some(tier);
            e.months = num("msg-param-cumulative-months");
            e
        }
        "resub" => {
            let months = num("msg-param-cumulative-months").unwrap_or(0);
            let mut text = format!("продлил(а) подписку ({}), всего {} мес.", if plan == "Prime" { "Prime".to_string() } else { tier_text.clone() }, months);
            if nm("msg-param-should-share-streak") == "1" {
                if let Some(s) = num("msg-param-streak-months") {
                    if s > 1 {
                        text.push_str(&format!(", подряд {} мес.", s));
                    }
                }
            }
            let mut e = Event::new("resub", "Продление подписки", text, true);
            e.tier = Some(tier);
            e.months = Some(months);
            e.streak = num("msg-param-streak-months");
            e
        }
        "subgift" | "anonsubgift" => {
            // подарки из «раздачи» приходят и отдельными строками — их не показываем: итог уже в событии «Подарки подписок»
            if tags.contains_key("msg-param-community-gift-id") {
                return Incoming::Ignore;
            }
            if kind == "anonsubgift" {
                author = "Аноним".to_string();
            }
            let to = nm("msg-param-recipient-display-name").to_string();
            let mut e = Event::new("subgift", "Подарочная подписка", format!("подарил(а) подписку {} пользователю {}", tier_text, to), true);
            e.tier = Some(tier);
            e.months = num("msg-param-months");
            e.to = if to.is_empty() { None } else { Some(to) };
            e
        }
        "submysterygift" | "anonsubmysterygift" => {
            if kind == "anonsubmysterygift" {
                author = "Аноним".to_string();
            }
            let count = num("msg-param-mass-gift-count").unwrap_or(0);
            let mut e = Event::new("submysterygift", "Подарки подписок", format!("раздал(а) подписок: {} ({})", count, tier_text), true);
            e.tier = Some(tier);
            e.count = Some(count);
            e
        }
        "giftpaidupgrade" | "anongiftpaidupgrade" => {
            let from = if kind == "anongiftpaidupgrade" || nm("msg-param-sender-name").is_empty() { "анонимным дарителем" } else { nm("msg-param-sender-name") };
            Event::new("giftpaidupgrade", "Продолжил подарочную подписку", format!("продолжает подписку, подаренную {}", from), true)
        }
        "primepaidupgrade" => {
            let mut e = Event::new("primepaidupgrade", "Prime → платная подписка", format!("перешёл(ла) с Twitch Prime на подписку {}", tier_text), true);
            e.tier = Some(tier);
            e
        }
        "raid" => {
            let name = if !nm("msg-param-displayName").is_empty() { nm("msg-param-displayName") } else { nm("msg-param-login") };
            if !name.is_empty() {
                author = name.to_string();
            }
            let v = num("msg-param-viewerCount").unwrap_or(0);
            let mut e = Event::new("raid", "Рейд", format!("пришёл(ла) с рейдом: {} зрителей", v), false);
            e.viewers = Some(v);
            e
        }
        "unraid" => {
            let id = tags.get("id").cloned().unwrap_or_else(|| format!("unraid-{}", ts));
            return Incoming::Chat(ChatMessage::system("twitch", id, "рейд отменён".to_string(), ts));
        }
        "ritual" => {
            if nm("msg-param-ritual-name") == "new_chatter" {
                Event::new("ritual", "Новый зритель", "впервые пишет в чате".to_string(), false)
            } else {
                Event::new("ritual", "Ритуал", nm("system-msg").to_string(), false)
            }
        }
        "bitsbadgetier" => {
            let th = num("msg-param-threshold").unwrap_or(0);
            let mut e = Event::new("bitsbadgetier", "Значок за биты", format!("получил(а) значок за {} {}", th, bits_word(th)), true);
            e.count = Some(th);
            e
        }
        "announcement" => {
            tint = announcement_color(nm("msg-param-color"));
            Event::new("announcement", "Объявление", String::new(), false)
        }
        "viewermilestone" => {
            let v = nm("msg-param-value");
            let text = if nm("msg-param-category") == "watch-streak" {
                format!("смотрит стримы подряд: {}", v)
            } else {
                nm("system-msg").to_string()
            };
            Event::new("milestone", "Достижение зрителя", text, false)
        }
        other => {
            // неизвестный вид события не теряем: показываем подпись самого Twitch
            let text = nm("system-msg").to_string();
            if text.is_empty() && user_text.is_empty() {
                return Incoming::Ignore;
            }
            let ok = !other.is_empty() && other.chars().all(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            Event::new(if ok { other } else { "event" }, "Событие", text, false)
        }
    };
    let id = tags.get("id").cloned().unwrap_or_else(|| format!("usernotice-{}-{}-{}", kind, author, ts));
    let mut m = ChatMessage::base("twitch", "event", id, author, ts);
    m.color = tags.get("color").filter(|c| valid_color(c)).cloned();
    m.badges = parse_badges(nm("badges"));
    if !user_text.is_empty() {
        m.parts = render_parts(user_text, nm("emotes"), third);
    }
    m.author_id = tags.get("user-id").cloned();
    m.tint = tint;
    m.event = Some(ev);
    Incoming::Chat(m)
}

/// `ROOMSTATE`: при входе приходит полный набор режимов, позже — только изменившийся. О полном наборе молчим, об одном изменении — строка.
fn roomstate(tags: &HashMap<String, String>) -> Incoming {
    let room = tags.get("room-id").cloned().unwrap_or_default();
    let modes = ["emote-only", "followers-only", "r9k", "slow", "subs-only"];
    let present: Vec<&str> = modes.iter().copied().filter(|k| tags.contains_key(*k)).collect();
    let mut note = None;
    if present.len() == 1 {
        let key = present[0];
        let val = tags.get(key).map(String::as_str).unwrap_or("");
        let on = val != "0" && val != "-1";
        let onoff = |name: &str| if on { format!("включён режим «{}»", name) } else { format!("режим «{}» выключен", name) };
        let text = match key {
            "emote-only" => onoff("только эмоуты"),
            "r9k" => onoff("уникальные сообщения"),
            "subs-only" => onoff("только для подписчиков"),
            "followers-only" => {
                if val == "-1" {
                    "режим «только для фолловеров» выключен".to_string()
                } else if val == "0" {
                    "включён режим «только для фолловеров»".to_string()
                } else {
                    format!("включён режим «только для фолловеров» ({} мин)", val)
                }
            }
            _ => {
                if val == "0" {
                    "медленный режим выключен".to_string()
                } else {
                    format!("включён медленный режим ({} сек)", val)
                }
            }
        };
        let ts = now_ms();
        note = Some(ChatMessage::system("twitch", format!("roomstate-{}-{}-{}", key, val, ts), text, ts));
    }
    Incoming::Room(room, note)
}

/// `NOTICE`. Отказ во входе — как раньше (`Notice`). Переключения режимов уже показывает `ROOMSTATE`, их пропускаем;
/// остальное с известным `msg-id` — служебная строка.
fn notice(params: &str, tags: &HashMap<String, String>) -> Incoming {
    let text = params.split_once(" :").map(|(_, t)| t.to_string()).unwrap_or_default();
    if text.contains("Login unsuccessful") || text.contains("Improperly formatted auth") {
        return Incoming::Notice(text);
    }
    let id = match tags.get("msg-id") {
        Some(i) => i.as_str(),
        None => return Incoming::Notice(text),
    };
    let mode_toggle = matches!(
        id,
        "slow_on" | "slow_off" | "subs_on" | "subs_off" | "emote_only_on" | "emote_only_off" | "followers_on" | "followers_on_zero" | "followers_off" | "r9k_on" | "r9k_off"
    );
    if mode_toggle || text.is_empty() {
        return Incoming::Ignore;
    }
    let ts = now_ms();
    Incoming::Chat(ChatMessage::system("twitch", format!("notice-{}-{}", id, ts), text, ts))
}

fn clearchat(params: &str, tags: &HashMap<String, String>) -> Incoming {
    let target = params
        .split_once(" :")
        .map(|(_, t)| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let text = match (&target, tags.get("ban-duration")) {
        (None, _) => "чат полностью очищен модератором".to_string(),
        (Some(t), Some(d)) => format!("{} получил(а) таймаут ({} сек)", t, d),
        (Some(t), None) => format!("{} забанен(а)", t),
    };
    let ts = tag_ts(tags);
    let id = format!("clearchat-{}-{}", ts, target.as_deref().unwrap_or(""));
    Incoming::Chat(ChatMessage::system("twitch", id, text, ts))
}

fn clearmsg(tags: &HashMap<String, String>) -> Incoming {
    let login = tags.get("login").map(String::as_str).unwrap_or("пользователь");
    let ts = tag_ts(tags);
    let id = match tags.get("target-msg-id") {
        Some(t) => format!("clearmsg-{}", t),
        None => format!("clearmsg-{}-{}", login, ts),
    };
    Incoming::Chat(ChatMessage::system(
        "twitch",
        id,
        format!("сообщение от {} удалено модератором", login),
        ts,
    ))
}

/// Разбирает одну строку IRC от Twitch.
pub fn parse_line(line: &str, third: &Emotes) -> Incoming {
    let line = line.trim_end_matches(|c: char| c == '\r' || c == '\n');
    if let Some(rest) = line.strip_prefix("PING") {
        let payload = rest.trim();
        return Incoming::Ping(if payload.is_empty() {
            ":tmi.twitch.tv".to_string()
        } else {
            payload.to_string()
        });
    }
    let (tags, rest) = match line.strip_prefix('@') {
        Some(r) => match r.split_once(' ') {
            Some((t, rest)) => (parse_tags(t), rest),
            None => return Incoming::Ignore,
        },
        None => (HashMap::new(), line),
    };
    let mut it = rest.splitn(3, ' ');
    let prefix = it.next().unwrap_or("");
    let command = it.next().unwrap_or("");
    let params = it.next().unwrap_or("");
    match command {
        "366" => Incoming::Joined,
        "RECONNECT" => Incoming::Reconnect,
        "NOTICE" => notice(params, &tags),
        "PRIVMSG" => privmsg(prefix, params, &tags, third),
        "USERNOTICE" => usernotice(params, &tags, third),
        "ROOMSTATE" => roomstate(&tags),
        "CLEARCHAT" => clearchat(params, &tags),
        "CLEARMSG" => clearmsg(&tags),
        _ => Incoming::Ignore,
    }
}

// ---------------------------------------------------------------------------
// Читатель (поток)
// ---------------------------------------------------------------------------

type SharedSocket = Arc<Mutex<Option<TcpStream>>>;

/// Запущенный читатель одного канала.
pub struct TwitchReader {
    stop: Arc<AtomicBool>,
    wake: Sender<()>,
    sock: SharedSocket,
}

impl TwitchReader {
    pub fn start(ctx: ChatCtx, channel: String) -> TwitchReader {
        let stop = Arc::new(AtomicBool::new(false));
        let (wake, rx) = mpsc::channel::<()>();
        let sock: SharedSocket = Arc::new(Mutex::new(None));
        let spawn_ctx = ctx.clone();
        let spawn_channel = channel.clone();
        let (stop_for_thread, sock_for_thread) = (Arc::clone(&stop), Arc::clone(&sock));
        let spawned = thread::Builder::new()
            .name("streamassist-twitch".to_string())
            .spawn(move || run(spawn_ctx, spawn_channel, stop_for_thread, rx, sock_for_thread));
        if spawned.is_err() {
            report(
                &ctx,
                &channel,
                &stop,
                Status::error("Не удалось запустить поток чтения чата Twitch.".to_string()),
            );
        }
        TwitchReader { stop, wake, sock }
    }

    /// Закрывает соединение, не останавливая читателя (он переподключится сам).
    pub fn kick(&self) {
        let guard = self.sock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = guard.as_ref() {
            let _ = s.shutdown(Shutdown::Both);
        }
    }

    /// Просит читателя остановиться и закрывает его соединение. Не ждёт завершения потока.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.wake.send(());
        let guard = self.sock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = guard.as_ref() {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}

fn report(ctx: &ChatCtx, channel: &str, stop: &AtomicBool, status: Status) {
    if stop.load(Ordering::SeqCst) {
        return;
    }
    crate::connections::report_twitch(&ctx.app, &ctx.state, channel, status);
}

fn run(ctx: ChatCtx, channel: String, stop: Arc<AtomicBool>, rx: Receiver<()>, sock: SharedSocket) {
    let mut delay = Duration::from_secs(2);
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        report(
            &ctx,
            &channel,
            &stop,
            Status::checking_with(format!("Подключение к чату #{}…", channel)),
        );
        let outcome = session(&ctx, &channel, &stop, &sock);
        {
            let mut g = sock.lock().unwrap_or_else(|e| e.into_inner());
            *g = None;
        }
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let reason = match outcome {
            Ok(true) => {
                delay = Duration::from_secs(2); // сеанс был удачным — начинаем паузы заново
                "Соединение с чатом Twitch закрыто.".to_string()
            }
            Ok(false) => "Соединение с чатом Twitch закрыто.".to_string(),
            Err(message) => message,
        };
        ctx.link_down("twitch");
        report(
            &ctx,
            &channel,
            &stop,
            Status::error(format!("{} Повтор через {} с.", reason, delay.as_secs())),
        );
        match rx.recv_timeout(delay) {
            Err(RecvTimeoutError::Timeout) => {}
            _ => return, // сигнал остановки или читатель удалён
        }
        delay = (delay * 3 / 2).min(Duration::from_secs(30));
    }
}

/// Подтягивает сообщения, пришедшие, пока связи не было. Twitch по IRC прошлое не отдаёт, поэтому берём
/// публичный сервис «Recent Messages» (recent-messages.robotty.de): он сам сидит в чате и хранит последние сообщения.
/// Дубли отсекает `ChatHub` по id сообщения, а всё, что старше обрыва, отбрасываем здесь.
/// Сервис начинает хранить канал после первого запроса, поэтому при первом входе делается «прогрев» (ответ не нужен).
/// Не ответил сервис — молча пропускаем: чат от этого не ломается.
fn backfill(ctx: ChatCtx, channel: String, lost_at: u64) {
    tauri::async_runtime::spawn(async move {
        let client = match crate::connections::http_client_secs(10) {
            Ok(c) => c,
            Err(_) => return,
        };
        let from = lost_at.saturating_sub(15_000);
        let url = format!(
            "https://recent-messages.robotty.de/api/v2/recent-messages/{}?limit=300&hide_moderation_messages=true&after={}",
            channel, from
        );
        let text = match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => match r.text().await {
                Ok(t) => t,
                Err(_) => return,
            },
            _ => return,
        };
        let v: serde_json::Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => return,
        };
        let list = match v["messages"].as_array() {
            Some(l) => l,
            None => return,
        };
        let before = ctx.state.chat.hub.last_seq();
        for line in list.iter().filter_map(|x| x.as_str()).take(300) {
            if let Incoming::Chat(m) = parse_line(&format!("{}\r\n", line), &ctx.state.chat.emotes) {
                if m.ts >= from as i64 {
                    ctx.deliver(m);
                }
            }
        }
        ctx.link_recovered("twitch", ctx.state.chat.hub.last_seq().saturating_sub(before));
    });
}

fn anonymous_number() -> u32 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    nanos % 80_000 + 10_000
}

/// Одно соединение. `Ok(true)` — вход в канал был подтверждён, `Ok(false)` — не успели.
fn session(ctx: &ChatCtx, channel: &str, stop: &AtomicBool, sock: &SharedSocket) -> Result<bool, String> {
    let addr = (HOST, PORT)
        .to_socket_addrs()
        .map_err(|_| "Не удалось найти сервер Twitch. Проверьте интернет.".to_string())?
        .next()
        .ok_or_else(|| "Не удалось найти сервер Twitch. Проверьте интернет.".to_string())?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(8)).map_err(|_| {
        "Не удалось подключиться к чату Twitch. Проверьте интернет или брандмауэр.".to_string()
    })?;
    let clone = tcp
        .try_clone()
        .map_err(|_| "Не удалось подготовить соединение с Twitch.".to_string())?;
    {
        let mut g = sock.lock().unwrap_or_else(|e| e.into_inner());
        *g = Some(clone);
    }
    if stop.load(Ordering::SeqCst) {
        return Ok(false); // остановили, пока соединялись
    }
    let _ = tcp.set_read_timeout(Some(SILENCE_LIMIT));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));

    let connector = TlsConnector::new()
        .map_err(|_| "Не удалось подготовить защищённое соединение.".to_string())?;
    let mut tls = connector
        .connect(HOST, tcp)
        .map_err(|_| "Не удалось установить защищённое соединение с Twitch.".to_string())?;

    let hello = format!(
        "CAP REQ :twitch.tv/tags twitch.tv/commands\r\nPASS SCHMOOPIIE\r\nNICK justinfan{}\r\nJOIN #{}\r\n",
        anonymous_number(),
        channel
    );
    tls.write_all(hello.as_bytes())
        .and_then(|_| tls.flush())
        .map_err(|_| "Не удалось отправить запрос в чат Twitch.".to_string())?;

    let mut reader = BufReader::new(tls);
    let mut joined = false;
    let mut buf: Vec<u8> = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) => return Ok(joined),
            Ok(_) => {}
            Err(_) => {
                if stop.load(Ordering::SeqCst) {
                    return Ok(joined);
                }
                return Err("Нет связи с чатом Twitch: соединение прервано или Twitch долго молчит.".to_string());
            }
        }
        if stop.load(Ordering::SeqCst) {
            return Ok(joined);
        }
        let line = String::from_utf8_lossy(&buf);
        match parse_line(&line, &ctx.state.chat.emotes) {
            Incoming::Chat(message) => ctx.deliver_twitch(message),
            Incoming::Joined => {
                joined = true;
                // был обрыв — подтягиваем пропущенное; первый вход за запуск — «прогрев» сервиса истории (см. `backfill`)
                static WARMED: AtomicBool = AtomicBool::new(false);
                match ctx.link_up("twitch", 0) {
                    Some(lost_at) => backfill(ctx.clone(), channel.to_string(), lost_at),
                    None => {
                        if !WARMED.swap(true, Ordering::SeqCst) {
                            backfill(ctx.clone(), channel.to_string(), now_ms().max(0) as u64);
                        }
                    }
                }
                report(
                    ctx,
                    channel,
                    stop,
                    Status::ok(Some(format!("Канал #{} — чат подключён (только чтение)", channel))),
                );
            }
            Incoming::Ping(payload) => {
                let _ = reader.get_mut().write_all(format!("PONG {}\r\n", payload).as_bytes());
            }
            Incoming::Notice(text) => {
                if text.contains("Login unsuccessful") || text.contains("Improperly formatted auth") {
                    return Err("Twitch отклонил анонимный вход в чат.".to_string());
                }
            }
            Incoming::Room(room, note) => {
                if !room.is_empty() {
                    ctx.ensure_channel_emotes(&room);
                }
                if let Some(m) = note {
                    ctx.deliver(m);
                }
            }
            Incoming::Reconnect => return Ok(joined),
            Incoming::Ignore => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> Emotes {
        Emotes::new()
    }

    fn chat(line: &str, third: &Emotes) -> ChatMessage {
        match parse_line(line, third) {
            Incoming::Chat(m) => m,
            other => panic!("ожидалось сообщение, получено {:?}", other),
        }
    }

    const PRIV: &str = "@badge-info=subscriber/8;badges=broadcaster/1,subscriber/6;color=#FF4500;display-name=Fox\\sFan;emotes=25:0-4,12-16;id=msg-1;tmi-sent-ts=1700000000123;user-id=42 :foxfan!foxfan@foxfan.tmi.twitch.tv PRIVMSG #channel :Kappa hello Kappa\r\n";

    #[test]
    fn parses_chat_message_with_tags() {
        let m = chat(PRIV, &none());
        assert_eq!(m.platform, "twitch");
        assert_eq!(m.kind, "message");
        assert_eq!(m.author, "Fox Fan");
        assert_eq!(m.color.as_deref(), Some("#FF4500"));
        assert_eq!(m.id, "msg-1");
        assert_eq!(m.ts, 1_700_000_000_123);
        assert_eq!(m.author_id.as_deref(), Some("42"));
        assert_eq!(
            m.badges.iter().map(|b| b.label.as_str()).collect::<Vec<_>>(),
            vec!["Стример", "Подписчик"]
        );
        assert_eq!(m.parts.len(), 3);
        assert_eq!(m.parts[0].text, "Kappa");
        assert!(m.parts[0].image.as_deref().unwrap().contains("/emoticons/v2/25/"));
        assert_eq!(m.parts[1], Part::text(" hello "));
        assert!(m.parts[2].image.is_some());
    }

    #[test]
    fn emote_positions_count_characters_not_bytes() {
        // «привет» — 6 символов (12 байт); эмоут стоит на позициях 7-11 после русского слова
        let line = "@emotes=555:7-11;id=m;tmi-sent-ts=1 :u!u@u.tmi.twitch.tv PRIVMSG #c :привет Kappa\r\n";
        let m = chat(line, &none());
        assert_eq!(m.parts[0], Part::text("привет "));
        assert_eq!(m.parts[1].text, "Kappa");
        assert!(m.parts[1].image.is_some());
    }

    #[test]
    fn emote_after_astral_emoji_stays_aligned() {
        // 😀 — один символ (4 байта, 2 единицы UTF-16): Twitch считает позиции в символах
        let line = "@emotes=25:2-6;id=m;tmi-sent-ts=1 :u!u@u.tmi.twitch.tv PRIVMSG #c :😀 Kappa\r\n";
        let m = chat(line, &none());
        assert_eq!(m.parts[0], Part::text("😀 "));
        assert_eq!(m.parts[1].text, "Kappa");
    }

    #[test]
    fn bad_emote_ranges_are_ignored() {
        let line = "@emotes=25:50-60/x!:1-2;id=m;tmi-sent-ts=1 :u!u@u.tmi.twitch.tv PRIVMSG #c :hello\r\n";
        let m = chat(line, &none());
        assert_eq!(m.parts, vec![Part::text("hello")]);
    }

    #[test]
    fn third_party_emotes_replace_whole_words_only() {
        let third = Emotes::new();
        let mut map = HashMap::new();
        map.insert("EZ".to_string(), "https://cdn/ez".to_string());
        third.set_all(map);
        let line = "@id=m;tmi-sent-ts=1 :u!u@u.tmi.twitch.tv PRIVMSG #c :ez EZ EZEZ EZ\r\n";
        let m = chat(line, &third);
        let shape: Vec<(String, bool)> = m.parts.iter().map(|p| (p.text.clone(), p.image.is_some())).collect();
        assert_eq!(
            shape,
            vec![
                ("ez ".to_string(), false),
                ("EZ".to_string(), true),
                (" EZEZ ".to_string(), false),
                ("EZ".to_string(), true)
            ]
        );
    }

    #[test]
    fn falls_back_when_tags_are_missing_or_bad() {
        let line = "@color=red;display-name=;id=x :Nick!nick@nick.tmi.twitch.tv PRIVMSG #c :hi\r\n";
        let m = chat(line, &none());
        assert_eq!(m.author, "Nick");
        assert_eq!(m.color, None); // «red» не годится для стиля
        let no_id = "@display-name=A;tmi-sent-ts=5 :a!a@a.tmi.twitch.tv PRIVMSG #c :hi\r\n";
        assert!(!chat(no_id, &none()).id.is_empty());
    }

    #[test]
    fn strips_action_markers() {
        let line = "@id=m;tmi-sent-ts=1 :u!u@u.tmi.twitch.tv PRIVMSG #c :\u{1}ACTION машет рукой\u{1}\r\n";
        assert_eq!(chat(line, &none()).parts, vec![Part::text("машет рукой")]);
    }

    #[test]
    fn markup_in_text_stays_plain_text() {
        let line = "@id=m;tmi-sent-ts=1 :u!u@u.tmi.twitch.tv PRIVMSG #c :<img src=x onerror=alert(1)>\r\n";
        let m = chat(line, &none());
        assert_eq!(m.parts, vec![Part::text("<img src=x onerror=alert(1)>")]);
        assert!(m.parts.iter().all(|p| p.image.is_none()));
    }

    #[test]
    fn moderator_actions_become_system_lines() {
        let timeout = chat("@ban-duration=600;tmi-sent-ts=10 :tmi.twitch.tv CLEARCHAT #c :badguy\r\n", &none());
        assert_eq!(timeout.kind, "system");
        assert_eq!(timeout.parts[0].text, "badguy получил(а) таймаут (600 сек)");
        let ban = chat("@tmi-sent-ts=11 :tmi.twitch.tv CLEARCHAT #c :badguy\r\n", &none());
        assert_eq!(ban.parts[0].text, "badguy забанен(а)");
        let all = chat("@tmi-sent-ts=12 :tmi.twitch.tv CLEARCHAT #c\r\n", &none());
        assert_eq!(all.parts[0].text, "чат полностью очищен модератором");
        let del = chat("@login=spammer;target-msg-id=abc-1;tmi-sent-ts=13 :tmi.twitch.tv CLEARMSG #c :text\r\n", &none());
        assert_eq!(del.parts[0].text, "сообщение от spammer удалено модератором");
        assert_eq!(del.id, "clearmsg-abc-1");
    }

    #[test]
    fn service_lines() {
        assert_eq!(
            parse_line(":justinfan1.tmi.twitch.tv 366 justinfan1 #c :End of /NAMES list\r\n", &none()),
            Incoming::Joined
        );
        assert_eq!(
            parse_line("PING :tmi.twitch.tv\r\n", &none()),
            Incoming::Ping(":tmi.twitch.tv".to_string())
        );
        assert_eq!(parse_line(":tmi.twitch.tv RECONNECT\r\n", &none()), Incoming::Reconnect);
        assert_eq!(
            parse_line(":tmi.twitch.tv NOTICE * :Login unsuccessful\r\n", &none()),
            Incoming::Notice("Login unsuccessful".to_string())
        );
        assert_eq!(parse_line(":tmi.twitch.tv 001 justinfan1 :Welcome, GLHF!\r\n", &none()), Incoming::Ignore);
        assert_eq!(parse_line("@a=b\r\n", &none()), Incoming::Ignore);
        assert_eq!(parse_line("", &none()), Incoming::Ignore);
    }

    #[test]
    fn tag_values_are_unescaped() {
        let tags = parse_tags("a=x\\sy;b=1\\:2;c=back\\\\slash;d=");
        assert_eq!(tags["a"], "x y");
        assert_eq!(tags["b"], "1;2");
        assert_eq!(tags["c"], "back\\slash");
        assert_eq!(tags["d"], "");
    }

    // ——— Формат v2: все виды сообщений ———

    fn parse(line: &str) -> Incoming {
        parse_line(line, &none())
    }

    fn ev(line: &str) -> ChatMessage {
        let m = chat(line, &none());
        assert_eq!(m.kind, "event", "{:?}", m);
        m
    }

    #[test]
    fn action_reply_flags_and_mentions() {
        let m = chat("@display-name=Fox;id=m;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :\u{1}ACTION машет @Anna рукой\u{1}\r\n", &none());
        assert!(m.action);
        let shape: Vec<(Option<&str>, String)> = m.parts.iter().map(|p| (p.kind, p.text.clone())).collect();
        assert_eq!(
            shape,
            vec![(None, "машет ".to_string()), (Some("mention"), "@Anna".to_string()), (None, " рукой".to_string())]
        );

        let r = chat("@display-name=Fox;id=m;reply-parent-msg-id=p;reply-parent-display-name=Anna;reply-parent-msg-body=как\\sдела;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :@Anna отлично\r\n", &none());
        assert_eq!(r.reply, Some(Reply { author: "Anna".to_string(), text: "как дела".to_string() }));
        assert_eq!(r.parts, vec![Part::text("отлично")]);

        let f = chat("@first-msg=1;id=m;msg-id=highlighted-message;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :hi\r\n", &none());
        assert_eq!(f.flags, vec!["first", "highlighted"]);
        let plain = chat("@id=m;first-msg=0;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :hi\r\n", &none());
        assert!(plain.flags.is_empty() && !plain.action && plain.reply.is_none() && plain.bits.is_none());
    }

    #[test]
    fn mention_needs_a_name_and_keeps_punctuation() {
        let m = chat("@id=m;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :@a и @Фокс, и @ ещё\r\n", &none());
        let mentions: Vec<String> = m.parts.iter().filter(|p| p.kind == Some("mention")).map(|p| p.text.clone()).collect();
        // «@a» слишком короткое, «@» — не имя
        assert_eq!(mentions, vec!["@Фокс".to_string()]);
        assert!(m.parts.iter().any(|p| p.kind.is_none() && p.text.starts_with(", и")));
    }

    #[test]
    fn links_are_marked_but_stay_text() {
        let m = chat("@id=m;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :смотри https://example.com/a?b=1 тут\r\n", &none());
        let link = m.parts.iter().find(|p| p.kind == Some("link")).unwrap();
        assert_eq!(link.text, "https://example.com/a?b=1");
        assert!(link.image.is_none());
    }

    #[test]
    fn cheermotes_use_bits_only() {
        let m = chat("@bits=250;display-name=F;id=m;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :Cheer100 и Cheer150 бонус\r\n", &none());
        assert_eq!(m.bits, Some(250));
        assert_eq!(m.amount.as_deref(), Some("250 бит"));
        let cheers: Vec<&Part> = m.parts.iter().filter(|p| p.kind == Some("cheer")).collect();
        assert_eq!(cheers.len(), 2);
        assert_eq!(cheers[0].amount, Some(100));
        assert!(cheers[0].image.as_deref().unwrap().ends_with("/actions/cheer/dark/animated/100/2.gif"));
        assert!(cheers[1].image.as_deref().unwrap().contains("/animated/100/"));
        // без битов то же слово — обычный текст
        let plain = chat("@id=m;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :Cheer100\r\n", &none());
        assert_eq!(plain.parts, vec![Part::text("Cheer100")]);
        // больше, чем отправлено — тоже текст
        let over = chat("@bits=50;id=m;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :Cheer100\r\n", &none());
        assert_eq!(over.parts, vec![Part::text("Cheer100")]);
    }

    #[test]
    fn bits_word_follows_russian_rules() {
        let v: Vec<&str> = [1u64, 2, 5, 11, 12, 21, 100].iter().map(|n| bits_word(*n)).collect();
        assert_eq!(v, vec!["бит", "бита", "бит", "бит", "бит", "бит", "бит"]);
    }

    #[test]
    fn gifs_tag_is_parsed_with_commas_inside_urls() {
        let g = parse_gifs("0-3|id|https://media.tenor.com/a,b/x.gif,5-6|id2|https://i.giphy.com/y.gif");
        assert_eq!(
            g,
            vec![
                (0, 3, "https://media.tenor.com/a,b/x.gif".to_string()),
                (5, 6, "https://i.giphy.com/y.gif".to_string())
            ]
        );
        assert!(parse_gifs("").is_empty());
        assert!(parse_gifs("мусор").is_empty());
        assert!(parse_gifs("a-b|c|d").is_empty());
    }

    #[test]
    fn gif_becomes_image_part_and_unknown_host_stays_text() {
        let m = chat("@gifs=0-7|g1|https://media0.giphy.com/media/a/giphy.gif;id=m;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :cool gif ok\r\n", &none());
        assert_eq!(m.parts[0].kind, Some("gif"));
        assert_eq!(m.parts[0].text, "cool gif");
        assert_eq!(m.parts[0].image.as_deref(), Some("https://media0.giphy.com/media/a/giphy.gif"));
        assert_eq!(m.parts[1], Part::text(" ok"));
        let bad = chat("@gifs=0-7|g1|https://evil.example/a.gif;id=m;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :cool gif ok\r\n", &none());
        assert_eq!(bad.parts[0], Part::text("cool gif"));
    }

    #[test]
    fn gif_wins_over_emote_on_same_start() {
        let m = chat("@emotes=25:0-4;gifs=0-4|g|https://i.giphy.com/a.gif;id=m;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :Kappa\r\n", &none());
        assert_eq!(m.parts.len(), 1);
        assert_eq!(m.parts[0].kind, Some("gif"));
    }

    #[test]
    fn gigantified_marks_last_emote_big() {
        let m = chat("@emotes=25:0-4,6-10;id=m;msg-id=gigantified-emote-message;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :Kappa Kappa\r\n", &none());
        assert_eq!(m.flags, vec!["gigantified"]);
        let big: Vec<bool> = m.parts.iter().filter(|p| p.image.is_some()).map(|p| p.big).collect();
        assert_eq!(big, vec![false, true]);
    }

    #[test]
    fn third_party_emote_carries_source_and_alts() {
        let third = Emotes::new();
        let mut s = super::super::emotes::Sets::default();
        s.seven.insert("EZ".to_string(), "https://cdn.7tv.app/e/2x.webp".to_string());
        s.bttv.insert("EZ".to_string(), "https://cdn.betterttv.net/emote/a/2x".to_string());
        third.set_global(s);
        let m = chat("@id=m;tmi-sent-ts=1 :f!f@f.tmi.twitch.tv PRIVMSG #c :EZ\r\n", &third);
        assert_eq!(m.parts[0].src, Some("7tv"));
        assert_eq!(m.parts[0].alts.len(), 1);
        assert_eq!(m.parts[0].alts[0].src, "bttv");
    }

    #[test]
    fn usernotice_sub_and_resub() {
        let s = ev("@badges=subscriber/0;color=#FF4500;display-name=Fox;emotes=;id=n1;login=fox;msg-id=sub;msg-param-cumulative-months=1;msg-param-sub-plan=1000;room-id=1;tmi-sent-ts=5;user-id=7 :tmi.twitch.tv USERNOTICE #c\r\n");
        let e = s.event.unwrap();
        assert_eq!((e.kind.as_str(), e.title.as_str(), e.paid), ("sub", "Подписка", true));
        assert_eq!(e.tier.as_deref(), Some("1"));
        assert_eq!(s.author, "Fox");
        assert_eq!(s.color.as_deref(), Some("#FF4500"));
        assert!(s.parts.is_empty());

        let r = ev("@display-name=Fox;emotes=25:8-12;id=n2;msg-id=resub;msg-param-cumulative-months=12;msg-param-should-share-streak=1;msg-param-streak-months=6;msg-param-sub-plan=2000;tmi-sent-ts=6;user-id=7 :tmi.twitch.tv USERNOTICE #c :Спасибо Kappa\r\n");
        let e = r.event.clone().unwrap();
        assert_eq!((e.kind.as_str(), e.months, e.streak), ("resub", Some(12), Some(6)));
        assert!(e.text.contains("12 мес.") && e.text.contains("подряд 6 мес."));
        assert_eq!(r.parts.len(), 2);
        assert!(r.parts[1].image.is_some());
    }

    #[test]
    fn usernotice_gifts() {
        let g = ev("@display-name=Gifter;id=n3;msg-id=subgift;msg-param-recipient-display-name=Lucky;msg-param-sub-plan=1000;tmi-sent-ts=7;user-id=8 :tmi.twitch.tv USERNOTICE #c\r\n");
        let e = g.event.unwrap();
        assert_eq!((e.kind.as_str(), e.to.as_deref()), ("subgift", Some("Lucky")));
        let anon = ev("@id=n4;msg-id=anonsubgift;msg-param-recipient-display-name=Lucky;msg-param-sub-plan=1000;tmi-sent-ts=7 :tmi.twitch.tv USERNOTICE #c\r\n");
        assert_eq!(anon.author, "Аноним");
        let mass = ev("@display-name=Gifter;id=n5;msg-id=submysterygift;msg-param-mass-gift-count=5;msg-param-sub-plan=1000;tmi-sent-ts=8 :tmi.twitch.tv USERNOTICE #c\r\n");
        assert_eq!(mass.event.unwrap().count, Some(5));
        // отдельные подарки из раздачи не повторяем
        assert_eq!(
            parse("@display-name=G;id=n6;msg-id=subgift;msg-param-community-gift-id=1;msg-param-recipient-display-name=L;tmi-sent-ts=9 :tmi.twitch.tv USERNOTICE #c\r\n"),
            Incoming::Ignore
        );
    }

    #[test]
    fn usernotice_raid_announcement_ritual_unknown() {
        let raid = ev("@display-name=;id=n7;login=raider;msg-id=raid;msg-param-displayName=Raider;msg-param-login=raider;msg-param-viewerCount=42;tmi-sent-ts=10 :tmi.twitch.tv USERNOTICE #c\r\n");
        assert_eq!(raid.author, "Raider");
        assert_eq!(raid.event.unwrap().viewers, Some(42));
        let ann = ev("@display-name=Mod;id=n8;msg-id=announcement;msg-param-color=BLUE;tmi-sent-ts=11 :tmi.twitch.tv USERNOTICE #c :Важно!\r\n");
        assert_eq!(ann.tint.as_deref(), Some("#00a1ff"));
        assert_eq!(ann.parts, vec![Part::text("Важно!")]);
        let primary = ev("@display-name=Mod;id=n9;msg-id=announcement;msg-param-color=PRIMARY;tmi-sent-ts=11 :tmi.twitch.tv USERNOTICE #c :Эй\r\n");
        assert_eq!(primary.tint, None);
        let rit = ev("@display-name=New;id=n10;msg-id=ritual;msg-param-ritual-name=new_chatter;tmi-sent-ts=12 :tmi.twitch.tv USERNOTICE #c :Привет\r\n");
        assert_eq!(rit.event.unwrap().title, "Новый зритель");
        let unk = ev("@display-name=Fox;id=n11;msg-id=somethingnew;system-msg=Fox\\sdid\\ssomething;tmi-sent-ts=13 :tmi.twitch.tv USERNOTICE #c\r\n");
        let e = unk.event.unwrap();
        assert_eq!((e.kind.as_str(), e.text.as_str()), ("somethingnew", "Fox did something"));
        // событие без подписи и без текста пропускаем, а не рисуем пустую карточку
        assert_eq!(parse("@id=n12;msg-id=weird;tmi-sent-ts=14 :tmi.twitch.tv USERNOTICE #c\r\n"), Incoming::Ignore);
        let un = chat("@id=n13;msg-id=unraid;tmi-sent-ts=15 :tmi.twitch.tv USERNOTICE #c\r\n", &none());
        assert_eq!(un.kind, "system");
    }

    #[test]
    fn roomstate_full_is_silent_and_single_change_is_a_line() {
        match parse("@emote-only=0;followers-only=-1;r9k=0;room-id=71092938;slow=0;subs-only=0 :tmi.twitch.tv ROOMSTATE #c\r\n") {
            Incoming::Room(room, note) => assert_eq!((room.as_str(), note), ("71092938", None)),
            other => panic!("{:?}", other),
        }
        match parse("@emote-only=1;room-id=9 :tmi.twitch.tv ROOMSTATE #c\r\n") {
            Incoming::Room(room, Some(note)) => {
                assert_eq!(room, "9");
                assert_eq!(note.kind, "system");
                assert!(note.parts[0].text.contains("только эмоуты") && note.parts[0].text.contains("включён"));
            }
            other => panic!("{:?}", other),
        }
        match parse("@room-id=9;slow=30 :tmi.twitch.tv ROOMSTATE #c\r\n") {
            Incoming::Room(_, Some(note)) => assert!(note.parts[0].text.contains("30 сек")),
            other => panic!("{:?}", other),
        }
        match parse("@followers-only=-1;room-id=9 :tmi.twitch.tv ROOMSTATE #c\r\n") {
            Incoming::Room(_, Some(note)) => assert!(note.parts[0].text.contains("выключен")),
            other => panic!("{:?}", other),
        }
    }

    #[test]
    fn notices_become_lines_except_mode_toggles_and_login_errors() {
        let n = chat("@msg-id=msg_channel_suspended :tmi.twitch.tv NOTICE #c :This channel does not exist or has been suspended.\r\n", &none());
        assert_eq!(n.kind, "system");
        assert_eq!(parse("@msg-id=slow_on :tmi.twitch.tv NOTICE #c :This room is now in slow mode.\r\n"), Incoming::Ignore);
        assert_eq!(
            parse(":tmi.twitch.tv NOTICE * :Login unsuccessful\r\n"),
            Incoming::Notice("Login unsuccessful".to_string())
        );
    }

    /// Образцы из tests/chat-samples/twitch-irc.txt: каждая строка разбирается так, как написано в файле.
    #[test]
    fn sample_file_lines_parse_as_expected() {
        let samples = include_str!("../../../tests/chat-samples/twitch-irc.txt");
        let mut checked = 0;
        for raw in samples.lines() {
            let raw = raw.trim_end();
            if raw.is_empty() || raw.starts_with('#') {
                continue;
            }
            let (expect, line) = raw.split_once('|').expect("строка образца: «ожидание|строка»");
            let line = format!("{}\r\n", line.replace("\\u0001", "\u{1}"));
            let got = match parse_line(&line, &none()) {
                Incoming::Chat(m) => m.kind,
                Incoming::Room(..) => "room",
                Incoming::Notice(_) => "notice",
                Incoming::Ignore => "ignore",
                _ => "other",
            };
            assert_eq!(got, expect, "образец: {}", raw);
            checked += 1;
        }
        assert!(checked >= 20, "образцов слишком мало: {}", checked);
    }
}
