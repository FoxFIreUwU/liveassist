//! Аватарки зрителей Twitch для виджета «Чат» (фон карточки сообщения).
//!
//! Анонимный чат Twitch (IRC) аватарок не отдаёт, их знает только Helix (`GET /users?id=…`, поле
//! `profile_image_url`). Helix требует токен, поэтому аватарки Twitch появляются, когда стример вошёл через Twitch
//! (раздел «Подключения»). Без входа запросов нет вообще — виджет рисует заглушку. У YouTube аватарка приходит
//! вместе с сообщением (`youtube.rs`), здесь она не нужна.
//!
//! Правила (чтобы чат никогда не страдал из-за аватарок):
//! * Память ограничена: не больше `CAP` зрителей, самые старые вытесняются.
//! * Неудача (сеть, отказ, таймаут) помнится `MISS_TTL`, чтобы не повторять запрос на каждое сообщение того же человека.
//! * Одновременных запросов не больше `MAX_INFLIGHT`; лишние сообщения идут дальше без аватарки.
//! * Сообщение ждёт ответ не дольше `WAIT_MS` (см. `ChatCtx::deliver_twitch`).
//! * Любой адрес проходит `super::clean_avatar`; токен и адрес запроса никуда не попадают.
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::state::SharedState;

/// Сколько зрителей помним.
const CAP: usize = 2000;
/// Как долго не повторяем запрос после неудачи.
const MISS_TTL: Duration = Duration::from_secs(60);
/// Сколько запросов к Helix может идти одновременно.
pub const MAX_INFLIGHT: usize = 12;
/// Сколько сообщение ждёт ответ Helix, миллисекунды.
pub const WAIT_MS: u64 = 1500;

/// Что известно про зрителя.
#[derive(Debug, PartialEq)]
pub enum Cached {
    /// Аватарка известна.
    Hit(String),
    /// Недавно не получилось — сейчас не спрашиваем.
    Skip,
    /// Ничего не известно — надо спросить.
    Miss,
}

struct Entry {
    url: Option<String>,
    at: Instant,
}

struct Inner {
    map: HashMap<String, Entry>,
    order: VecDeque<String>,
}

pub struct Avatars {
    inner: Mutex<Inner>,
    inflight: AtomicUsize,
}

impl Avatars {
    pub fn new() -> Avatars {
        Avatars {
            inner: Mutex::new(Inner { map: HashMap::new(), order: VecDeque::new() }),
            inflight: AtomicUsize::new(0),
        }
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Что известно про зрителя с номером `id` на момент `now`.
    pub fn lookup(&self, id: &str, now: Instant) -> Cached {
        let g = self.guard();
        match g.map.get(id) {
            Some(e) => match &e.url {
                Some(u) => Cached::Hit(u.clone()),
                None if now.saturating_duration_since(e.at) < MISS_TTL => Cached::Skip,
                None => Cached::Miss,
            },
            None => Cached::Miss,
        }
    }

    /// Запоминает итог запроса: адрес или «не получилось» (`None`).
    pub fn store(&self, id: &str, url: Option<String>, now: Instant) {
        let mut g = self.guard();
        // удачный адрес не затираем неудачей (два запроса одного зрителя могли идти одновременно)
        if url.is_none() {
            if let Some(e) = g.map.get(id) {
                if e.url.is_some() {
                    return;
                }
            }
        }
        if !g.map.contains_key(id) {
            g.order.push_back(id.to_string());
        }
        g.map.insert(id.to_string(), Entry { url, at: now });
        while g.order.len() > CAP {
            if let Some(old) = g.order.pop_front() {
                g.map.remove(&old);
            }
        }
    }

    /// Занимает место для запроса. `false` — запросов уже слишком много, спрашивать не надо.
    pub fn begin(&self) -> bool {
        if self.inflight.fetch_add(1, Ordering::SeqCst) >= MAX_INFLIGHT {
            self.inflight.fetch_sub(1, Ordering::SeqCst);
            return false;
        }
        true
    }

    /// Освобождает место, занятое `begin`.
    pub fn end(&self) {
        self.inflight.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Номер зрителя Twitch — только цифры (он попадает в адрес запроса).
pub fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit())
}

/// Ответ Helix `GET /users?id=…` → адрес аватарки этого зрителя.
pub fn parse_user(body: &str, id: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let list = v["data"].as_array()?;
    let user = list.iter().find(|u| u["id"].as_str() == Some(id))?;
    super::clean_avatar(user["profile_image_url"].as_str()?)
}

/// Спрашивает у Helix аватарку зрителя (токен стримера, один повтор при просроченном токене — внутри `helix_get`).
/// `None` — нет входа, нет сети, отказ или у ответа непонятный вид.
pub async fn fetch(state: &SharedState, id: &str) -> Option<String> {
    if !id_ok(id) {
        return None;
    }
    let path = format!("users?id={}", id);
    let (status, body) = crate::connections::twitch_rewards::helix_get(state, &path).await?;
    if !(200..300).contains(&status) {
        return None;
    }
    parse_user(&body, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_check_accepts_only_digits() {
        assert!(id_ok("42"));
        assert!(id_ok("123456789012345678"));
        assert!(!id_ok(""));
        assert!(!id_ok("4a2"));
        assert!(!id_ok("42&x=1"));
        assert!(!id_ok("../users"));
        assert!(!id_ok("123456789012345678901"));
    }

    #[test]
    fn parses_helix_users_reply() {
        let body = r#"{"data":[{"id":"141981764","login":"twitchdev","display_name":"TwitchDev",
            "profile_image_url":"https://static-cdn.jtvnw.net/jtv_user_pictures/abc-profile_image-300x300.png"}]}"#;
        assert_eq!(
            parse_user(body, "141981764").as_deref(),
            Some("https://static-cdn.jtvnw.net/jtv_user_pictures/abc-profile_image-300x300.png")
        );
    }

    #[test]
    fn rejects_wrong_user_empty_list_and_garbage() {
        let body = r#"{"data":[{"id":"1","profile_image_url":"https://static-cdn.jtvnw.net/a.png"}]}"#;
        assert_eq!(parse_user(body, "2"), None);
        assert_eq!(parse_user(r#"{"data":[]}"#, "1"), None);
        assert_eq!(parse_user("<html>", "1"), None);
        assert_eq!(parse_user(r#"{"data":[{"id":"1"}]}"#, "1"), None);
        assert_eq!(parse_user(r#"{"error":"Unauthorized","status":401}"#, "1"), None);
        // небезопасный адрес отбрасывается
        let evil = r#"{"data":[{"id":"1","profile_image_url":"javascript:alert(1)"}]}"#;
        assert_eq!(parse_user(evil, "1"), None);
        let http = r#"{"data":[{"id":"1","profile_image_url":"http://static-cdn.jtvnw.net/a.png"}]}"#;
        assert_eq!(parse_user(http, "1"), None);
    }

    #[test]
    fn cache_hit_miss_and_negative_ttl() {
        let a = Avatars::new();
        let t0 = Instant::now();
        assert_eq!(a.lookup("1", t0), Cached::Miss);
        a.store("1", Some("https://x.example/a.png".to_string()), t0);
        assert_eq!(a.lookup("1", t0), Cached::Hit("https://x.example/a.png".to_string()));
        // неудача: сначала «пропустить», по истечении срока — спросить снова
        a.store("2", None, t0);
        assert_eq!(a.lookup("2", t0), Cached::Skip);
        assert_eq!(a.lookup("2", t0 + Duration::from_secs(59)), Cached::Skip);
        assert_eq!(a.lookup("2", t0 + Duration::from_secs(61)), Cached::Miss);
    }

    #[test]
    fn failure_does_not_overwrite_known_avatar() {
        let a = Avatars::new();
        let t0 = Instant::now();
        a.store("1", Some("https://x.example/a.png".to_string()), t0);
        a.store("1", None, t0);
        assert_eq!(a.lookup("1", t0), Cached::Hit("https://x.example/a.png".to_string()));
        // а удачный ответ заменяет прежнюю неудачу
        a.store("2", None, t0);
        a.store("2", Some("https://x.example/b.png".to_string()), t0);
        assert_eq!(a.lookup("2", t0), Cached::Hit("https://x.example/b.png".to_string()));
    }

    #[test]
    fn cache_is_bounded_and_oldest_are_forgotten() {
        let a = Avatars::new();
        let t0 = Instant::now();
        for i in 0..(CAP + 25) {
            a.store(&i.to_string(), Some(format!("https://x.example/{}.png", i)), t0);
        }
        assert_eq!(a.lookup("0", t0), Cached::Miss);
        assert_eq!(a.lookup("24", t0), Cached::Miss);
        assert_eq!(a.lookup("25", t0), Cached::Hit("https://x.example/25.png".to_string()));
        assert!(matches!(a.lookup(&(CAP + 24).to_string(), t0), Cached::Hit(_)));
        let g = a.guard();
        assert_eq!(g.map.len(), CAP);
        assert_eq!(g.order.len(), CAP);
    }

    #[test]
    fn repeated_store_of_same_viewer_does_not_grow_order() {
        let a = Avatars::new();
        let t0 = Instant::now();
        for _ in 0..10 {
            a.store("7", None, t0);
            a.store("7", Some("https://x.example/a.png".to_string()), t0);
        }
        assert_eq!(a.guard().order.len(), 1);
    }

    #[test]
    fn inflight_slots_are_limited_and_released() {
        let a = Avatars::new();
        for _ in 0..MAX_INFLIGHT {
            assert!(a.begin());
        }
        assert!(!a.begin());
        assert!(!a.begin());
        a.end();
        assert!(a.begin());
        for _ in 0..MAX_INFLIGHT {
            a.end();
        }
        // после освобождения всех мест снова можно занять все
        for _ in 0..MAX_INFLIGHT {
            assert!(a.begin());
        }
    }
}
