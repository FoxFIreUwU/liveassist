//! Живые числа эфира: сколько людей смотрит и когда началась трансляция — отдельно для Twitch и YouTube.
//!
//! Откуда берутся данные:
//! * **Twitch** — официальный Helix `GET /streams?user_login=…` токеном стримера (`twitch_rewards::helix_get`).
//!   Если вход в Twitch не выполнен или Helix не ответил, запасной путь — публичный запрос к `gql.twitch.tv`
//!   (тот же, что делает сайт Twitch; неофициальный, поэтому только запасной).
//! * **YouTube, режим «без ключа»** — `youtubei/v1/updated_metadata` (число «смотрят сейчас») и страница `watch?v=…`
//!   (время начала эфира). Неофициальный интерфейс: изменится он — правится только этот файл.
//! * **YouTube, режим «API-ключ»** — `videos.list?part=liveStreamingDetails` (`concurrentViewers`, `actualStartTime`);
//!   один запрос в минуту, это ~60 единиц квоты в час.
//!
//! Что получается: две «стороны» ([`Side`]) — `live` (идёт ли эфир), `viewers` (число или `None`, если площадка его не отдаёт)
//! и `since` (когда начался эфир, мс Unix). Склеивать их «вместе» или показывать по отдельности решает интерфейс
//! (окно и виджет «Счётчик зрителей»): Rust отдаёт обе стороны как есть.
//!
//! Нагрузка: один запрос в 45 с на Twitch и один в 30 с (ключ — в 60 с) на YouTube, только пока подключена площадка
//! (для YouTube — пока идёт эфир). Изменилось значение — событие окну (`live-stats`) и страницам оверлея; не изменилось — тишина.
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tauri::{Manager, State};

use super::youtube::{between, parse_rfc3339_ms};
use super::ChatCtx;
use crate::connections::{http_client_secs, net_err};
use crate::state::SharedState;

const COOKIE: &str = "CONSENT=YES+1; SOCS=CAI";
/// Публичный идентификатор веб-клиента Twitch (его же использует сайт). Не секрет.
const TWITCH_WEB_CLIENT_ID: &str = "kimne78kx3ncx6brgo4mv6wki5h1ko";
const TWITCH_POLL_SECS: u64 = 45;
const TWITCH_RETRY_SECS: u64 = 20;
const YT_POLL_SECS: u64 = 30;
const YT_API_POLL_SECS: u64 = 60;
const YT_RETRY_SECS: u64 = 20;
/// Сколько неудач подряд, прежде чем Twitch считается «не в эфире» (одна потерянная секунда сети — не конец эфира).
const TWITCH_FAILS_TO_OFFLINE: u32 = 4;

/// Одна площадка.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Side {
    /// Эфир идёт.
    pub live: bool,
    /// Сколько смотрят. `None` — не идёт эфир или площадка число не отдаёт (YouTube прячет его, если автор выключил).
    pub viewers: Option<u64>,
    /// Когда началась трансляция, мс Unix. `None` — неизвестно.
    pub since: Option<u64>,
    /// Название и категория (только для истории эфиров, в оверлей не уходят).
    #[serde(skip)]
    pub title: Option<String>,
    #[serde(skip)]
    pub game: Option<String>,
}

/// Обе площадки — то, что получают окно и оверлей.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Snapshot {
    pub twitch: Side,
    pub youtube: Side,
}

/// Последние известные значения. Живёт в `ChatService` (там же читатели площадок).
pub struct LiveStats {
    inner: Mutex<Snapshot>,
}

impl LiveStats {
    pub fn new() -> LiveStats {
        LiveStats { inner: Mutex::new(Snapshot::default()) }
    }

    fn lock(&self) -> MutexGuard<'_, Snapshot> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self) -> Snapshot {
        (*self.lock()).clone()
    }

    /// Записывает сторону. `Some(снимок)` — значение изменилось (нужно разослать), `None` — осталось прежним.
    fn set(&self, platform: &str, side: Side) -> Option<Snapshot> {
        let mut g = self.lock();
        let slot = if platform == "twitch" { &mut g.twitch } else { &mut g.youtube };
        if *slot == side {
            return None;
        }
        *slot = side;
        Some((*g).clone())
    }
}

/// Записывает сторону и, если она изменилась, сообщает окну (`live-stats`) и страницам оверлея.
pub fn publish(ctx: &ChatCtx, platform: &str, side: Side) {
    if platform == "twitch" {
        ctx.state.history.on_twitch(&ctx.state.data_dir, &side);
    }
    let twitch_was_live = ctx.state.chat.live.snapshot().twitch.live;
    if let Some(snap) = ctx.state.chat.live.set(platform, side) {
        // Twitch вышел в эфир (был не в эфире) — «Новые фоллоу» считаются с нуля.
        if platform == "twitch" && !twitch_was_live && snap.twitch.live {
            crate::events::announce_totals(&ctx.app, ctx.state.events.new_stream());
        }
        if let Ok(json) = serde_json::to_string(&snap) {
            ctx.state.overlay.set_viewers(json);
        }
        let _ = ctx.app.emit_all("live-stats", snap);
    }
}

/// Площадку отключили: её числа гаснут.
pub fn clear(ctx: &ChatCtx, platform: &str) {
    publish(ctx, platform, Side::default());
}

/// Последние числа (окно спрашивает при открытии, дальше слушает событие `live-stats`).
#[tauri::command]
pub fn live_stats_get(state: State<'_, SharedState>) -> Snapshot {
    state.chat.live.snapshot()
}

// ---------------------------------------------------------------------------
// Разбор ответов (чистые функции)
// ---------------------------------------------------------------------------

/// Логин Twitch: латинские буквы, цифры и «_», до 25 знаков (в запрос попадает только такой).
pub fn login_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 25 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Идентификатор видео YouTube: буквы, цифры, «-» и «_».
fn video_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn ms(t: Option<&str>) -> Option<u64> {
    t.and_then(parse_rfc3339_ms).filter(|v| *v > 0).map(|v| v as u64)
}

/// Ответ Helix `GET /streams`: пустой список — эфира нет; иначе число зрителей и время начала.
/// `None` — ответ не похож на ответ Helix.
pub fn parse_helix_stream(body: &str) -> Option<Side> {
    let v: Value = serde_json::from_str(body).ok()?;
    let list = v["data"].as_array()?;
    let item = match list.first() {
        Some(i) => i,
        None => return Some(Side::default()),
    };
    if item["type"].as_str().map_or(false, |t| t != "live") {
        return Some(Side::default());
    }
    Some(Side {
        live: true,
        viewers: item["viewer_count"].as_u64(),
        since: ms(item["started_at"].as_str()),
        title: item["title"].as_str().map(|t| t.to_string()),
        game: item["game_name"].as_str().map(|t| t.to_string()),
    })
}

/// Ответ `gql.twitch.tv`: `data.user.stream` — `null`, если эфира нет. `None` — канал не найден или ответ непонятный.
pub fn parse_gql_stream(body: &str) -> Option<Side> {
    let v: Value = serde_json::from_str(body).ok()?;
    let user = &v["data"]["user"];
    if !user.is_object() {
        return None;
    }
    let stream = &user["stream"];
    if !stream.is_object() {
        return Some(Side::default());
    }
    Some(Side {
        live: true,
        viewers: stream["viewersCount"].as_u64(),
        since: ms(stream["createdAt"].as_str()),
        title: stream["title"].as_str().map(|t| t.to_string()),
        game: stream["game"]["name"].as_str().map(|t| t.to_string()),
    })
}

/// Весь текст из `simpleText` / `runs` одной строкой.
fn text_of(v: &Value) -> String {
    if let Some(s) = v["simpleText"].as_str() {
        return s.to_string();
    }
    let mut out = String::new();
    if let Some(runs) = v["runs"].as_array() {
        for r in runs {
            if let Some(t) = r["text"].as_str() {
                out.push_str(t);
            }
        }
    }
    out
}

/// Число в начале строки («1 234 watching now» → 1234). Сокращения вида «1.2K» не угадываем: `None`.
pub fn leading_number(s: &str) -> Option<u64> {
    let mut digits = String::new();
    let mut end = 0usize;
    for (i, c) in s.char_indices() {
        if c.is_ascii_digit() {
            digits.push(c);
            end = i + c.len_utf8();
        } else if (c == ' ' || c == ',' || c == '\u{a0}' || c == '\u{202f}') && !digits.is_empty() {
            continue;
        } else {
            break;
        }
    }
    if digits.is_empty() || digits.len() > 12 {
        return None;
    }
    let rest = s[end..].trim_start_matches(|c: char| c == ' ' || c == '\u{a0}' || c == '\u{202f}');
    if let Some(next) = rest.chars().next() {
        if next == '.' || matches!(next, 'K' | 'k' | 'M' | 'm') {
            return None;
        }
    }
    digits.parse::<u64>().ok()
}

/// Ответ `updated_metadata`: `(эфир идёт, зрители)`. `None` — в ответе нет блока с числом зрителей.
pub fn parse_updated_metadata(v: &Value) -> Option<(bool, Option<u64>)> {
    for a in v["actions"].as_array()? {
        let r = &a["updateViewershipAction"]["viewCount"]["videoViewCountRenderer"];
        if !r.is_object() {
            continue;
        }
        let live = r["isLive"].as_bool().unwrap_or(true);
        let viewers = r["originalViewCount"]
            .as_str()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .or_else(|| leading_number(&text_of(&r["viewCount"])));
        return Some((live, viewers));
    }
    None
}

/// Ответ `videos.list?part=liveStreamingDetails`: эфир идёт, пока нет `actualEndTime`.
pub fn parse_api_details(body: &str) -> Option<Side> {
    let v: Value = serde_json::from_str(body).ok()?;
    let d = &v["items"][0]["liveStreamingDetails"];
    if !d.is_object() {
        return None;
    }
    if d["actualEndTime"].as_str().is_some() {
        return Some(Side::default());
    }
    let viewers = d["concurrentViewers"].as_str().and_then(|s| s.trim().parse::<u64>().ok());
    let since = ms(d["actualStartTime"].as_str());
    Some(Side { live: since.is_some() || viewers.is_some(), viewers, since, ..Default::default() })
}

// ---------------------------------------------------------------------------
// Twitch
// ---------------------------------------------------------------------------

/// Запускает опрос Twitch для канала. Останавливается `abort()` на возвращённой задаче.
pub fn spawn_twitch(ctx: ChatCtx, channel: String) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(twitch_loop(ctx, channel))
}

async fn twitch_loop(ctx: ChatCtx, channel: String) {
    let login = channel.trim().trim_start_matches('#').to_ascii_lowercase();
    if !login_ok(&login) {
        return;
    }
    let client = match http_client_secs(15) {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut fails = 0u32;
    loop {
        match fetch_twitch(&ctx.state, &client, &login).await {
            Some(side) => {
                fails = 0;
                publish(&ctx, "twitch", side);
            }
            None => {
                fails += 1;
                if fails == 2 {
                    // два опроса подряд без ответа — скорее всего пропал интернет; молчащий сокет чата рвём, чтобы он не висел до 6 минут
                    ctx.state.chat.kick_twitch();
                }
                if fails >= TWITCH_FAILS_TO_OFFLINE {
                    clear(&ctx, "twitch");
                }
            }
        }
        let wait = if fails > 0 { TWITCH_RETRY_SECS } else { TWITCH_POLL_SECS };
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}

async fn fetch_twitch(state: &SharedState, client: &reqwest::Client, login: &str) -> Option<Side> {
    let path = format!("streams?user_login={}", login);
    if let Some((status, body)) = crate::connections::twitch_rewards::helix_get(state, &path).await {
        if (200..300).contains(&status) {
            if let Some(side) = parse_helix_stream(&body) {
                return Some(side);
            }
        }
    }
    fetch_twitch_gql(client, login).await
}

async fn fetch_twitch_gql(client: &reqwest::Client, login: &str) -> Option<Side> {
    if !login_ok(login) {
        return None;
    }
    let body = json!({ "query": format!("query{{user(login:\"{}\"){{stream{{viewersCount createdAt}}}}}}", login) }).to_string();
    let r = client
        .post("https://gql.twitch.tv/gql")
        .header("Client-ID", TWITCH_WEB_CLIENT_ID)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .ok()?;
    if !r.status().is_success() {
        return None;
    }
    let text = r.text().await.ok()?;
    parse_gql_stream(&text)
}

// ---------------------------------------------------------------------------
// YouTube
// ---------------------------------------------------------------------------

/// Опрос YouTube на время одного эфира. Пока значение живо — опрос идёт; когда сессия чата закончилась
/// (эфир кончился, читатель остановлен, ошибка) — значение удаляется, опрос останавливается, числа YouTube гаснут.
pub struct YoutubeStats {
    ctx: ChatCtx,
    task: tauri::async_runtime::JoinHandle<()>,
}

impl YoutubeStats {
    /// `key` — только в режиме «API-ключ»; `None` — режим «без ключа».
    pub fn start(ctx: ChatCtx, client: reqwest::Client, video: String, key: Option<String>) -> YoutubeStats {
        let task = tauri::async_runtime::spawn(youtube_loop(ctx.clone(), client, video, key));
        YoutubeStats { ctx, task }
    }
}

impl Drop for YoutubeStats {
    fn drop(&mut self) {
        self.task.abort();
        clear(&self.ctx, "youtube");
    }
}

async fn youtube_loop(ctx: ChatCtx, client: reqwest::Client, video: String, key: Option<String>) {
    if !video_ok(&video) {
        return;
    }
    match key {
        Some(k) => youtube_api_loop(&ctx, &client, &video, &k).await,
        None => youtube_nokey_loop(&ctx, &client, &video).await,
    }
}

async fn youtube_api_loop(ctx: &ChatCtx, client: &reqwest::Client, video: &str, key: &str) {
    let key = match crate::connections::youtube::validate_key(key) {
        Ok(k) => k,
        Err(_) => return,
    };
    loop {
        let sent = client
            .get("https://www.googleapis.com/youtube/v3/videos")
            .query(&[("part", "liveStreamingDetails"), ("id", video), ("key", key.as_str())])
            .send()
            .await;
        let mut wait = YT_API_POLL_SECS;
        match sent {
            Ok(r) if r.status().is_success() => match r.text().await.ok().and_then(|t| parse_api_details(&t)) {
                Some(side) => publish(ctx, "youtube", side),
                None => wait = YT_RETRY_SECS,
            },
            // ключ отклонён или квота кончилась: чат сам покажет причину в «Подключениях», здесь просто ждём дольше
            Ok(_) => wait = YT_API_POLL_SECS * 2,
            Err(_) => wait = YT_RETRY_SECS,
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}

async fn youtube_nokey_loop(ctx: &ChatCtx, client: &reqwest::Client, video: &str) {
    // страница эфира: время начала и служебные ключи для запросов
    let (api_key, version, since) = loop {
        match fetch_watch_page(client, video).await {
            Ok(x) => break x,
            Err(_) => tokio::time::sleep(Duration::from_secs(YT_RETRY_SECS)).await,
        }
    };
    let endpoint = format!("https://www.youtube.com/youtubei/v1/updated_metadata?key={}&prettyPrint=false", api_key);
    loop {
        let body = json!({
            "context": { "client": { "clientName": "WEB", "clientVersion": version, "hl": "en" } },
            "videoId": video,
        })
        .to_string();
        let mut wait = YT_POLL_SECS;
        match fetch_metadata(client, &endpoint, body).await {
            Ok(v) => match parse_updated_metadata(&v) {
                Some((live, viewers)) => {
                    let side = if live { Side { live: true, viewers, since, ..Default::default() } } else { Side::default() };
                    publish(ctx, "youtube", side);
                }
                // в ответе нет числа (бывает в первые секунды эфира): эфир идёт, зрителей пока не знаем
                None => publish(ctx, "youtube", Side { live: true, viewers: None, since, ..Default::default() }),
            },
            Err(_) => wait = YT_RETRY_SECS,
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}

async fn fetch_watch_page(client: &reqwest::Client, video: &str) -> Result<(String, String, Option<u64>), String> {
    let html = client
        .get(format!("https://www.youtube.com/watch?v={}", video))
        .header("Cookie", COOKIE)
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .map_err(|e| net_err(&e))?
        .text()
        .await
        .map_err(|e| net_err(&e))?;
    let api_key = between(&html, "\"INNERTUBE_API_KEY\":\"", "\"").ok_or("Не найден служебный ключ страницы YouTube.")?;
    let version = between(&html, "\"INNERTUBE_CONTEXT_CLIENT_VERSION\":\"", "\"").unwrap_or_else(|| "2.20240101.00.00".to_string());
    let since = ms(between(&html, "\"startTimestamp\":\"", "\"").as_deref());
    Ok((api_key, version, since))
}

async fn fetch_metadata(client: &reqwest::Client, endpoint: &str, body: String) -> Result<Value, String> {
    let r = client
        .post(endpoint)
        .header("Cookie", COOKIE)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| net_err(&e))?;
    if !r.status().is_success() {
        return Err(format!("HTTP {}", r.status().as_u16()));
    }
    let text = r.text().await.map_err(|e| net_err(&e))?;
    serde_json::from_str(&text).map_err(|_| "Непонятный ответ YouTube.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helix_empty_list_means_offline() {
        assert_eq!(parse_helix_stream("{\"data\":[]}"), Some(Side::default()));
        assert_eq!(parse_helix_stream("{\"error\":\"x\"}"), None);
        assert_eq!(parse_helix_stream("не json"), None);
    }

    #[test]
    fn helix_stream_gives_viewers_and_start() {
        let body = "{\"data\":[{\"type\":\"live\",\"viewer_count\":128,\"started_at\":\"2026-10-25T12:00:00Z\"}]}";
        let s = parse_helix_stream(body).unwrap();
        assert!(s.live);
        assert_eq!(s.viewers, Some(128));
        assert_eq!(s.since, Some(1_792_929_600_000));
    }

    #[test]
    fn gql_offline_online_and_unknown_channel() {
        assert_eq!(parse_gql_stream("{\"data\":{\"user\":{\"stream\":null}}}"), Some(Side::default()));
        let on = parse_gql_stream("{\"data\":{\"user\":{\"stream\":{\"viewersCount\":5,\"createdAt\":\"2026-10-25T12:00:00Z\"}}}}").unwrap();
        assert!(on.live && on.viewers == Some(5) && on.since.is_some());
        assert_eq!(parse_gql_stream("{\"data\":{\"user\":null}}"), None);
    }

    #[test]
    fn login_check_blocks_anything_but_plain_names() {
        assert!(login_ok("fox_fire1"));
        assert!(!login_ok("") && !login_ok("a b") && !login_ok("a\"b") && !login_ok("a{b}"));
        assert!(!login_ok(&"a".repeat(26)));
    }

    #[test]
    fn leading_number_reads_spaced_thousands_and_refuses_abbreviations() {
        assert_eq!(leading_number("1 234 watching now"), Some(1234));
        assert_eq!(leading_number("87 смотрят"), Some(87));
        assert_eq!(leading_number("1.2K watching"), None);
        assert_eq!(leading_number("watching"), None);
    }

    #[test]
    fn metadata_prefers_original_count_then_text() {
        let v: Value = serde_json::from_str(
            "{\"actions\":[{\"other\":1},{\"updateViewershipAction\":{\"viewCount\":{\"videoViewCountRenderer\":{\"isLive\":true,\"originalViewCount\":\"42\",\"viewCount\":{\"runs\":[{\"text\":\"7\"}]}}}}}]}",
        )
        .unwrap();
        assert_eq!(parse_updated_metadata(&v), Some((true, Some(42))));
        let t: Value = serde_json::from_str(
            "{\"actions\":[{\"updateViewershipAction\":{\"viewCount\":{\"videoViewCountRenderer\":{\"isLive\":true,\"viewCount\":{\"runs\":[{\"text\":\"1 500\"},{\"text\":\" watching now\"}]}}}}}]}",
        )
        .unwrap();
        assert_eq!(parse_updated_metadata(&t), Some((true, Some(1500))));
        let ended: Value = serde_json::from_str(
            "{\"actions\":[{\"updateViewershipAction\":{\"viewCount\":{\"videoViewCountRenderer\":{\"isLive\":false}}}}]}",
        )
        .unwrap();
        assert_eq!(parse_updated_metadata(&ended), Some((false, None)));
        assert_eq!(parse_updated_metadata(&serde_json::from_str::<Value>("{\"actions\":[]}").unwrap()), None);
    }

    #[test]
    fn api_details_end_time_means_offline() {
        let live = "{\"items\":[{\"liveStreamingDetails\":{\"actualStartTime\":\"2026-10-25T12:00:00Z\",\"concurrentViewers\":\"31\"}}]}";
        let s = parse_api_details(live).unwrap();
        assert!(s.live && s.viewers == Some(31) && s.since.is_some());
        let ended = "{\"items\":[{\"liveStreamingDetails\":{\"actualStartTime\":\"2026-10-25T12:00:00Z\",\"actualEndTime\":\"2026-10-25T14:00:00Z\"}}]}";
        assert_eq!(parse_api_details(ended), Some(Side::default()));
        assert_eq!(parse_api_details("{\"items\":[]}"), None);
    }

    #[test]
    fn store_reports_changes_only() {
        let st = LiveStats::new();
        let a = Side { live: true, viewers: Some(3), since: Some(1), ..Side::default() };
        assert!(st.set("twitch", a.clone()).is_some());
        assert!(st.set("twitch", a.clone()).is_none());
        let snap = st.set("youtube", a).unwrap();
        assert_eq!(snap.twitch.viewers, Some(3));
        assert_eq!(snap.youtube.viewers, Some(3));
    }
}
