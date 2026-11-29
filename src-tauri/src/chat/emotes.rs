//! Сторонние эмоуты Twitch: 7TV, BetterTTV и FrankerFaceZ — глобальные и каналовые.
//!
//! Глобальные наборы грузятся один раз при запуске. Каналовым нужен числовой ID канала: анонимный
//! вход в чат его присылает сам (тег `room-id` в `ROOMSTATE` при входе), поэтому вход через Twitch и
//! ключи приложения не нужны. Все адреса картинок проходят `super::clean_image` (только известные серверы).
//!
//! Приоритет: эмоуты самого Twitch (их ставит разбор тегов, раньше этого модуля) → каналовые → глобальные.
//! Внутри одного уровня порядок 7TV → BTTV → FFZ. Для слова берётся первый найденный эмоут, остальные
//! (из других источников) прикладываются запасными: если стример выключит источник в настройках чата,
//! виджет возьмёт запасной вместо картинки, которую выключили.
use serde_json::Value;
use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};

use super::{clean_image, Alt};

/// Три набора одного уровня (глобальный или каналовый): слово → адрес картинки.
#[derive(Debug, Clone, Default)]
pub struct Sets {
    pub seven: HashMap<String, String>,
    pub bttv: HashMap<String, String>,
    pub ffz: HashMap<String, String>,
}

impl Sets {
    pub fn is_empty(&self) -> bool {
        self.seven.is_empty() && self.bttv.is_empty() && self.ffz.is_empty()
    }
}

/// Найденный эмоут: основной источник и запасные (по одному на каждый другой источник).
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub src: &'static str,
    pub url: String,
    pub alts: Vec<Alt>,
}

#[derive(Debug, Clone, PartialEq)]
enum Load {
    Idle,
    Loading,
    Done,
    /// Не получилось: повторить не раньше этого момента (чтобы не стучаться на каждое сообщение).
    Failed(Instant),
}

struct Channel {
    room: String,
    sets: Sets,
    load: Load,
}

/// Эмоуты: глобальные + набор текущего канала.
pub struct Emotes {
    global: RwLock<Sets>,
    channel: RwLock<Channel>,
}

/// Через сколько пробовать снова после неудачной загрузки каналовых эмоутов.
const RETRY_AFTER: Duration = Duration::from_secs(300);

impl Emotes {
    pub fn new() -> Emotes {
        Emotes {
            global: RwLock::new(Sets::default()),
            channel: RwLock::new(Channel { room: String::new(), sets: Sets::default(), load: Load::Idle }),
        }
    }

    pub fn set_global(&self, sets: Sets) {
        if let Ok(mut g) = self.global.write() {
            *g = sets;
        }
    }

    /// Старый вызов (для тестов и совместимости): кладёт слова в глобальный набор 7TV.
    pub fn set_all(&self, all: HashMap<String, String>) {
        self.set_global(Sets { seven: all, ..Sets::default() });
    }

    /// Нужно ли загружать каналовые эмоуты для `room`? `true` — да, вызывающий обязан загрузить и позвать
    /// `finish_channel` / `fail_channel`. Для уже загруженного, загружаемого сейчас или недавно упавшего канала — `false`.
    pub fn begin_channel(&self, room: &str, now: Instant) -> bool {
        let mut c = match self.channel.write() {
            Ok(c) => c,
            Err(_) => return false,
        };
        if c.room == room {
            match c.load {
                Load::Loading | Load::Done => return false,
                Load::Failed(until) if now < until => return false,
                _ => {}
            }
        } else {
            c.room = room.to_string();
            c.sets = Sets::default();
        }
        c.load = Load::Loading;
        true
    }

    pub fn finish_channel(&self, room: &str, sets: Sets) {
        if let Ok(mut c) = self.channel.write() {
            if c.room == room {
                c.sets = sets;
                c.load = Load::Done;
            }
        }
    }

    pub fn fail_channel(&self, room: &str, now: Instant) {
        if let Ok(mut c) = self.channel.write() {
            if c.room == room {
                c.load = Load::Failed(now + RETRY_AFTER);
            }
        }
    }

    /// Первый подходящий эмоут (каналовый раньше глобального) и запасные из других источников.
    pub fn lookup(&self, word: &str) -> Option<Hit> {
        let mut found: Vec<(&'static str, String)> = Vec::new();
        if let Ok(c) = self.channel.read() {
            collect(&c.sets, word, &mut found);
        }
        if let Ok(g) = self.global.read() {
            collect(&g, word, &mut found);
        }
        let mut it = found.into_iter();
        let (src, url) = it.next()?;
        let mut alts: Vec<Alt> = Vec::new();
        for (s, u) in it {
            if s != src && !alts.iter().any(|a| a.src == s) {
                alts.push(Alt { src: s, image: u });
            }
        }
        Some(Hit { src, url, alts })
    }

    /// Старый вызов: только адрес основной картинки.
    pub fn get(&self, word: &str) -> Option<String> {
        self.lookup(word).map(|h| h.url)
    }
}

fn collect(s: &Sets, word: &str, out: &mut Vec<(&'static str, String)>) {
    if let Some(u) = s.seven.get(word) {
        out.push(("7tv", u.clone()));
    }
    if let Some(u) = s.bttv.get(word) {
        out.push(("bttv", u.clone()));
    }
    if let Some(u) = s.ffz.get(word) {
        out.push(("ffz", u.clone()));
    }
}

fn good_name(name: &str) -> bool {
    let n = name.chars().count();
    (2..=30).contains(&n) && !name.chars().any(|c: char| c.is_whitespace())
}

/// ID канала Twitch — только цифры (он попадает в адрес запроса).
pub fn room_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 12 && id.chars().all(|c: char| c.is_ascii_digit())
}

/// Набор 7TV: `{"emotes": [...]}` — так выглядит глобальный набор и поле `emote_set` в ответе по каналу.
pub fn parse_7tv(v: &Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let list = match v["emotes"].as_array() {
        Some(l) => l,
        None => return out,
    };
    for e in list {
        let name = match e["name"].as_str() {
            Some(n) if good_name(n) => n,
            _ => continue,
        };
        let host = &e["data"]["host"];
        let base = match host["url"].as_str() {
            Some(u) => u,
            None => continue,
        };
        let files = match host["files"].as_array() {
            Some(f) if !f.is_empty() => f,
            _ => continue,
        };
        let file_name = |f: &Value| f["name"].as_str().unwrap_or("").to_string();
        let chosen = files
            .iter()
            .find(|f| {
                let n = file_name(f);
                n.starts_with("2x") && n.ends_with(".webp")
            })
            .or_else(|| files.iter().find(|f| file_name(f).starts_with("2x")))
            .or_else(|| files.last());
        let chosen = match chosen {
            Some(c) => file_name(c),
            None => continue,
        };
        if chosen.is_empty() {
            continue;
        }
        let url = format!("https:{}/{}", base, chosen);
        if let Some(ok) = clean_image(&url) {
            out.insert(name.to_string(), ok);
        }
    }
    out
}

/// Ответ `https://7tv.io/v3/users/twitch/{id}`: набор лежит в поле `emote_set`.
pub fn parse_7tv_channel(v: &Value) -> HashMap<String, String> {
    parse_7tv(&v["emote_set"])
}

fn bttv_list(v: &Value, out: &mut HashMap<String, String>) {
    if let Some(list) = v.as_array() {
        for e in list {
            let (code, id) = match (e["code"].as_str(), e["id"].as_str()) {
                (Some(c), Some(i)) => (c, i),
                _ => continue,
            };
            if good_name(code) && !id.is_empty() && id.chars().all(|c: char| c.is_ascii_alphanumeric()) {
                if let Some(ok) = clean_image(&format!("https://cdn.betterttv.net/emote/{}/2x", id)) {
                    out.insert(code.to_string(), ok);
                }
            }
        }
    }
}

/// Ответ `https://api.betterttv.net/3/cached/emotes/global` — просто массив эмоутов.
pub fn parse_bttv(v: &Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    bttv_list(v, &mut out);
    out
}

/// Ответ `https://api.betterttv.net/3/cached/users/twitch/{id}`: `channelEmotes` и `sharedEmotes`.
pub fn parse_bttv_channel(v: &Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    bttv_list(&v["channelEmotes"], &mut out);
    bttv_list(&v["sharedEmotes"], &mut out);
    out
}

/// FrankerFaceZ: ответы `/v1/set/global` и `/v1/room/id/{id}` — `sets` → `{номер}` → `emoticons` → `name` + `urls`.
pub fn parse_ffz(v: &Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let sets = match v["sets"].as_object() {
        Some(s) => s,
        None => return out,
    };
    for set in sets.values() {
        let list = match set["emoticons"].as_array() {
            Some(l) => l,
            None => continue,
        };
        for e in list {
            let name = match e["name"].as_str() {
                Some(n) if good_name(n) => n,
                _ => continue,
            };
            let urls = &e["urls"];
            let raw = urls["2"].as_str().or_else(|| urls["1"].as_str()).or_else(|| urls["4"].as_str());
            let raw = match raw {
                Some(r) => r,
                None => continue,
            };
            let url = if raw.starts_with("//") { format!("https:{}", raw) } else { raw.to_string() };
            if let Some(ok) = clean_image(&url) {
                out.insert(name.to_string(), ok);
            }
        }
    }
    out
}

async fn fetch_json(client: &reqwest::Client, url: &str) -> Result<Value, ()> {
    let resp = client.get(url).send().await.map_err(|_| ())?;
    if !resp.status().is_success() {
        return Err(());
    }
    let text = resp.text().await.map_err(|_| ())?;
    serde_json::from_str(&text).map_err(|_| ())
}

/// Загружает глобальные наборы всех трёх источников. Что не загрузилось, того просто нет.
pub async fn load_global(client: &reqwest::Client) -> Sets {
    let mut s = Sets::default();
    if let Ok(v) = fetch_json(client, "https://7tv.io/v3/emote-sets/global").await {
        s.seven = parse_7tv(&v);
    }
    if let Ok(v) = fetch_json(client, "https://api.betterttv.net/3/cached/emotes/global").await {
        s.bttv = parse_bttv(&v);
    }
    if let Ok(v) = fetch_json(client, "https://api.frankerfacez.com/v1/set/global").await {
        s.ffz = parse_ffz(&v);
    }
    s
}

/// Загружает наборы канала по его числовому ID (проверяется `room_id_ok`). Возвращает `None`, если не загрузился ни один источник
/// (тогда стоит повторить позже); у канала без своих эмоутов ответ придёт, и набор будет пустым — это не ошибка.
pub async fn load_channel(client: &reqwest::Client, room: &str) -> Option<Sets> {
    if !room_id_ok(room) {
        return None;
    }
    let mut s = Sets::default();
    let mut answered = false;
    if let Ok(v) = fetch_json(client, &format!("https://7tv.io/v3/users/twitch/{}", room)).await {
        s.seven = parse_7tv_channel(&v);
        answered = true;
    }
    if let Ok(v) = fetch_json(client, &format!("https://api.betterttv.net/3/cached/users/twitch/{}", room)).await {
        s.bttv = parse_bttv_channel(&v);
        answered = true;
    }
    if let Ok(v) = fetch_json(client, &format!("https://api.frankerfacez.com/v1/room/id/{}", room)).await {
        s.ffz = parse_ffz(&v);
        answered = true;
    }
    if answered {
        Some(s)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_7tv_and_prefers_2x_webp() {
        let v = json!({"emotes": [
            {"name": "EZ", "data": {"host": {"url": "//cdn.7tv.app/emote/abc", "files": [
                {"name": "1x.webp"}, {"name": "2x.avif"}, {"name": "2x.webp"}, {"name": "4x.webp"}]}}},
            {"name": "OnlyLast", "data": {"host": {"url": "//cdn.7tv.app/emote/def", "files": [{"name": "1x.webp"}, {"name": "4x.webp"}]}}},
            {"name": "x", "data": {"host": {"url": "//cdn.7tv.app/a", "files": [{"name": "2x.webp"}]}}},
            {"name": "NoHost", "data": {}},
            {"name": "Evil", "data": {"host": {"url": "//evil.example/e", "files": [{"name": "2x.webp"}]}}}
        ]});
        let m = parse_7tv(&v);
        assert_eq!(m.get("EZ").unwrap(), "https://cdn.7tv.app/emote/abc/2x.webp");
        assert_eq!(m.get("OnlyLast").unwrap(), "https://cdn.7tv.app/emote/def/4x.webp");
        assert!(!m.contains_key("x") && !m.contains_key("NoHost"));
        // чужой сервер картинок не проходит
        assert!(!m.contains_key("Evil"));
    }

    #[test]
    fn parses_7tv_channel_from_emote_set_field() {
        let v = json!({"emote_set": {"emotes": [
            {"name": "ChanEmote", "data": {"host": {"url": "//cdn.7tv.app/emote/zzz", "files": [{"name": "2x.webp"}]}}}]}});
        assert_eq!(parse_7tv_channel(&v).get("ChanEmote").unwrap(), "https://cdn.7tv.app/emote/zzz/2x.webp");
        assert!(parse_7tv_channel(&json!({"user": 1})).is_empty());
    }

    #[test]
    fn parses_bttv_global_and_channel() {
        let v = json!([{"id": "54fa925e01e468494b85b54d", "code": "OMEGALUL", "imageType": "png"},
                       {"id": "bad/id", "code": "Evil"}, {"id": "1", "code": "a b"}]);
        let m = parse_bttv(&v);
        assert_eq!(m.get("OMEGALUL").unwrap(), "https://cdn.betterttv.net/emote/54fa925e01e468494b85b54d/2x");
        assert_eq!(m.len(), 1);
        let ch = json!({"channelEmotes": [{"id": "aaa111", "code": "ChanBttv"}], "sharedEmotes": [{"id": "bbb222", "code": "SharedBttv"}]});
        let c = parse_bttv_channel(&ch);
        assert_eq!(c.len(), 2);
        assert!(c.get("SharedBttv").unwrap().ends_with("/bbb222/2x"));
    }

    #[test]
    fn parses_ffz_global_and_room() {
        let v = json!({"default_sets": [3], "sets": {"3": {"emoticons": [
            {"name": "ZrehplarZ", "urls": {"1": "//cdn.frankerfacez.com/emote/1/1", "2": "//cdn.frankerfacez.com/emote/1/2", "4": "//cdn.frankerfacez.com/emote/1/4"}},
            {"name": "OnlyOne", "urls": {"1": "https://cdn.frankerfacez.com/emote/2/1"}},
            {"name": "Evil", "urls": {"1": "//evil.example/e"}},
            {"name": "a", "urls": {"1": "//cdn.frankerfacez.com/emote/3/1"}},
            {"name": "NoUrls", "urls": {}}]}}});
        let m = parse_ffz(&v);
        assert_eq!(m.get("ZrehplarZ").unwrap(), "https://cdn.frankerfacez.com/emote/1/2");
        assert_eq!(m.get("OnlyOne").unwrap(), "https://cdn.frankerfacez.com/emote/2/1");
        assert_eq!(m.len(), 2);
        assert!(parse_ffz(&json!({"room": {}})).is_empty());
    }

    #[test]
    fn broken_input_gives_empty_maps() {
        assert!(parse_7tv(&json!({})).is_empty());
        assert!(parse_bttv(&json!({"a": 1})).is_empty());
        assert!(parse_ffz(&json!([])).is_empty());
    }

    #[test]
    fn lookup_priority_channel_before_global_and_alts_from_other_sources() {
        let e = Emotes::new();
        let mut g = Sets::default();
        g.seven.insert("Same".to_string(), "https://cdn.7tv.app/g7".to_string());
        g.bttv.insert("Same".to_string(), "https://cdn.betterttv.net/emote/gb/2x".to_string());
        g.ffz.insert("OnlyGlobal".to_string(), "https://cdn.frankerfacez.com/emote/9/2".to_string());
        e.set_global(g);
        let now = Instant::now();
        assert!(e.begin_channel("42", now));
        let mut c = Sets::default();
        c.bttv.insert("Same".to_string(), "https://cdn.betterttv.net/emote/cb/2x".to_string());
        e.finish_channel("42", c);
        let hit = e.lookup("Same").unwrap();
        // каналовый BTTV выше глобального 7TV
        assert_eq!((hit.src, hit.url.as_str()), ("bttv", "https://cdn.betterttv.net/emote/cb/2x"));
        // запасной — глобальный 7TV (источник bttv во второй раз не повторяется)
        assert_eq!(hit.alts, vec![Alt { src: "7tv", image: "https://cdn.7tv.app/g7".to_string() }]);
        assert_eq!(e.lookup("OnlyGlobal").unwrap().src, "ffz");
        assert!(e.lookup("Nothing").is_none());
    }

    #[test]
    fn channel_loading_state_machine() {
        let e = Emotes::new();
        let t0 = Instant::now();
        assert!(e.begin_channel("1", t0));
        assert!(!e.begin_channel("1", t0), "уже грузится");
        e.fail_channel("1", t0);
        assert!(!e.begin_channel("1", t0 + Duration::from_secs(10)), "рано повторять");
        assert!(e.begin_channel("1", t0 + RETRY_AFTER + Duration::from_secs(1)));
        e.finish_channel("1", Sets::default());
        assert!(!e.begin_channel("1", t0 + Duration::from_secs(9999)), "уже загружен");
        // другой канал — загружаем заново, прежний набор сброшен
        let mut s = Sets::default();
        s.seven.insert("Old".to_string(), "https://cdn.7tv.app/o".to_string());
        assert!(e.begin_channel("2", t0));
        e.finish_channel("2", s);
        assert!(e.begin_channel("3", t0));
        assert!(e.lookup("Old").is_none());
        // ответ о прежнем канале (опоздавший) не затирает текущий
        e.finish_channel("2", Sets::default());
        assert!(!e.begin_channel("3", t0));
    }

    #[test]
    fn room_id_must_be_digits() {
        assert!(room_id_ok("71092938"));
        for bad in ["", "abc", "12/34", "1234567890123", "-5", "1 2"] {
            assert!(!room_id_ok(bad), "{:?}", bad);
        }
    }

    #[test]
    fn old_api_still_works() {
        let e = Emotes::new();
        assert!(e.get("EZ").is_none());
        let mut m = HashMap::new();
        m.insert("EZ".to_string(), "https://x/ez".to_string());
        e.set_all(m);
        assert_eq!(e.get("EZ").unwrap(), "https://x/ez");
    }
}
