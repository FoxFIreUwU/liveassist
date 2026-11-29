//! Счётчик зрителей: сколько людей смотрит трансляцию на Twitch и на YouTube.
//!
//! Раз в `POLL_SECS` секунд программа спрашивает оба сервиса и запоминает два числа отдельно:
//!   • Twitch — Helix `GET /streams` с токеном стримера (нужен вход через Twitch). Есть эфир → `viewer_count`;
//!     нет эфира → пустой список → `None` («эфира нет»).
//!   • YouTube — адрес текущего эфира берём так же, как чат (`yt::resolve_live`), а число:
//!       - режим «API-ключ»: `videos?part=liveStreamingDetails` → `concurrentViewers`;
//!       - режим «без ключа»: страница видео → `"concurrentViewers":"…"`.
//!     Адрес эфира запоминается, пока эфир идёт; когда он кончился — ищем заново.
//!
//! Наружу уходит только изменившееся: окну программы — событие `viewers-changed`, оверлею OBS — сообщение
//! `viewers` через `Hub::set_viewers`. Ошибка сети или токена не сбрасывает прежнее число молча: оно остаётся
//! до следующего удачного ответа. Нет входа в Twitch / нет канала YouTube — соответствующее число `None`.
//! Нагрузка: один запрос на сервис раз в 30 секунд (никаких таймеров «раз в 100 мс»).

use serde::Serialize;
use serde_json::Value;
use std::time::Duration;
use tauri::{AppHandle, Manager};

use crate::connections::youtube as yt;
use crate::state::SharedState;

/// Как часто спрашивать Twitch и YouTube.
pub const POLL_SECS: u64 = 30;
/// Cookie как у чата: без согласия YouTube отдаёт страницу-заглушку.
const COOKIE: &str = "CONSENT=YES+1; SOCS=CAI";

/// Два числа: `None` — эфира нет или данных нет.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize)]
pub struct Counts {
    pub tw: Option<u64>,
    pub yt: Option<u64>,
}

impl Counts {
    /// JSON для оверлея: `{"tw":123,"yt":45}`, пустое место — `null`.
    pub fn to_json(&self) -> String {
        format!("{{\"tw\":{},\"yt\":{}}}", opt_json(self.tw), opt_json(self.yt))
    }
}

fn opt_json(v: Option<u64>) -> String {
    v.map_or_else(|| "null".to_string(), |n| n.to_string())
}

/// Helix `/streams`: `{"data":[{"viewer_count":123,…}]}`. Пустой `data` — эфира нет (`None`).
/// Ошибка разбора тоже `None`: вызывающий код отличает «ответ пришёл» от «ответа не было» по статусу HTTP.
pub fn parse_twitch_streams(body: &str) -> Option<u64> {
    let v: Value = serde_json::from_str(body).ok()?;
    v["data"].get(0)?["viewer_count"].as_u64()
}

/// YouTube Data API `videos?part=liveStreamingDetails`: число приходит строкой, `concurrentViewers`.
pub fn parse_youtube_api(body: &str) -> Option<u64> {
    let v: Value = serde_json::from_str(body).ok()?;
    v["items"].get(0)?["liveStreamingDetails"]["concurrentViewers"].as_str()?.parse().ok()
}

/// Страница видео без ключа: в данных эфира есть `"concurrentViewers":"123"`. Нет такого поля — `None`.
pub fn parse_watch_page(html: &str) -> Option<u64> {
    let key = "\"concurrentViewers\":\"";
    let start = html.find(key)? + key.len();
    let digits: String = html[start..].chars().take_while(|c| c.is_ascii_digit()).take(12).collect();
    digits.parse().ok()
}

/// Что показывать окну: числа Twitch и YouTube.
#[derive(Serialize, Clone)]
struct View {
    tw: Option<u64>,
    yt: Option<u64>,
}

fn view_of(c: Counts) -> View {
    View { tw: c.tw, yt: c.yt }
}

/// Текущие числа для окна (вызывается при открытии, чтобы не ждать следующего опроса).
#[tauri::command]
pub fn viewers_get(state: tauri::State<'_, SharedState>) -> Option<serde_json::Value> {
    let json = state.overlay.viewers()?;
    serde_json::from_str(&json).ok()
}

/// Фоновый опрос. Запускается один раз при старте программы; настройки подключений читает каждый раз заново,
/// поэтому вход в Twitch или новый канал YouTube подхватываются без перезапуска.
pub fn spawn(app: AppHandle, state: SharedState) {
    tauri::async_runtime::spawn(async move {
        let client = match crate::connections::http_client_secs(15) {
            Ok(c) => c,
            Err(_) => return,
        };
        let mut yt_video: Option<String> = None;
        let mut last: Option<Counts> = None;
        loop {
            let now = poll_once(&state, &client, &mut yt_video, last.unwrap_or_default()).await;
            if last != Some(now) {
                last = Some(now);
                state.overlay.set_viewers(now.to_json());
                let _ = app.emit_all("viewers-changed", view_of(now));
            }
            tokio::time::sleep(Duration::from_secs(POLL_SECS)).await;
        }
    });
}

/// Один опрос обоих сервисов. Если сервис не ответил (сеть, токен, лимит), его прежнее число остаётся.
async fn poll_once(
    state: &SharedState,
    client: &reqwest::Client,
    yt_video: &mut Option<String>,
    prev: Counts,
) -> Counts {
    let (twitch_uid, yt_channel, yt_mode, yt_key) = {
        let c = state.lock_conn();
        (
            c.settings.twitch_user_id.clone(),
            c.settings.youtube_channel.clone(),
            c.settings.youtube_mode.clone(),
            c.secrets.youtube_api_key.clone(),
        )
    };

    let tw: Result<Option<u64>, ()> = match twitch_uid {
        None => Ok(None), // вход в Twitch не выполнен
        Some(uid) => match crate::connections::twitch_rewards::helix_get(state, &format!("streams?user_id={}", uid)).await {
            Some((200, body)) => Ok(parse_twitch_streams(&body)),
            _ => Err(()),
        },
    };

    let yt_now: Result<Option<u64>, ()> = match yt_channel {
        None => Ok(None), // канал YouTube не задан
        Some(channel) => yt_count(client, &channel, &yt_mode, yt_key.as_deref(), yt_video).await,
    };

    Counts { tw: tw.unwrap_or(prev.tw), yt: yt_now.unwrap_or(prev.yt) }
}

/// YouTube: `Ok(None)` — эфира нет; `Err(())` — ответа не было, прежнее число остаётся.
async fn yt_count(
    client: &reqwest::Client,
    channel: &str,
    mode: &str,
    key: Option<&str>,
    cached: &mut Option<String>,
) -> Result<Option<u64>, ()> {
    if cached.is_none() {
        match yt::resolve_live(client, channel).await {
            Ok(Some(id)) => *cached = Some(id),
            Ok(None) => return Ok(None),
            Err(_) => return Err(()),
        }
    }
    let video = cached.clone().unwrap_or_default();
    let count = if mode == "apikey" {
        let key = match key.map(yt::validate_key) {
            Some(Ok(k)) => k,
            _ => return Err(()),
        };
        let url = format!(
            "https://www.googleapis.com/youtube/v3/videos?part=liveStreamingDetails&id={}&key={}",
            video, key
        );
        match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => r.text().await.ok().and_then(|b| parse_youtube_api(&b)),
            _ => return Err(()),
        }
    } else {
        let url = format!("https://www.youtube.com/watch?v={}", video);
        match client.get(&url).header("Cookie", COOKIE).header("Accept-Language", "en-US,en;q=0.9").send().await {
            Ok(r) if r.status().is_success() => r.text().await.ok().and_then(|h| parse_watch_page(&h)),
            _ => return Err(()),
        }
    };
    if count.is_none() {
        // эфир закончился или страница изменилась: в следующий раз адрес ищем заново
        *cached = None;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twitch_live_and_offline() {
        assert_eq!(parse_twitch_streams(r#"{"data":[{"viewer_count":128,"type":"live"}],"pagination":{}}"#), Some(128));
        assert_eq!(parse_twitch_streams(r#"{"data":[],"pagination":{}}"#), None);
        assert_eq!(parse_twitch_streams("не json"), None);
    }

    #[test]
    fn youtube_api_reads_string_count() {
        let ok = r#"{"items":[{"liveStreamingDetails":{"concurrentViewers":"46"}}]}"#;
        assert_eq!(parse_youtube_api(ok), Some(46));
        assert_eq!(parse_youtube_api(r#"{"items":[{"liveStreamingDetails":{}}]}"#), None);
        assert_eq!(parse_youtube_api(r#"{"items":[]}"#), None);
    }

    #[test]
    fn watch_page_finds_the_count() {
        let html = r#"...,"liveStreamingDetails":{"concurrentViewers":"1204","isLiveNow":true}..."#;
        assert_eq!(parse_watch_page(html), Some(1204));
        assert_eq!(parse_watch_page("<html>без эфира</html>"), None);
    }

    #[test]
    fn counts_json_keeps_gaps_as_null() {
        assert_eq!(Counts { tw: Some(5), yt: None }.to_json(), r#"{"tw":5,"yt":null}"#);
        assert_eq!(Counts::default().to_json(), r#"{"tw":null,"yt":null}"#);
    }
}
