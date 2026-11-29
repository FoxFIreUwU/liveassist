//! Проверка подключения к YouTube: два режима.
//!
//! «Без ключа» — как в виджете `unified-chat`: открываем страницу `youtube.com/<канал>/live`
//! и смотрим, идёт ли эфир (поиск эфира). Это НЕОФИЦИАЛЬНЫЙ способ: YouTube может изменить страницу.
//! «API-ключ» — официальный YouTube Data API v3 (`channels.list`, стоит 1 единицу квоты):
//! проверяем, что ключ принят и канал существует. Идёт ли эфир, в этом режиме проверит
//! чтение чата (`chat/youtube.rs`): поиск эфира через API стоит 100 единиц квоты за запрос,
//! поэтому эфир ищется по странице `/live` (режим «без ключа» для этого шага), а API читает сообщения.
//!
//! Ключ уходит только на googleapis.com и никогда не попадает в тексты ошибок.
use serde_json::Value;

const COOKIE: &str = "CONSENT=YES+1; SOCS=CAI";

fn is_channel_id(s: &str) -> bool {
    s.len() == 24
        && s.starts_with("UC")
        && s.chars().all(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn clean_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 100
        && !s
            .chars()
            .any(|c: char| c.is_whitespace() || c.is_control() || "/\\\"<>?#&".contains(c))
}

/// `@имя`, ссылка на канал, `UC…` → путь `@имя` / `channel/UC…` / `c/имя` / `user/имя`.
pub fn normalize_channel(input: &str) -> Result<String, String> {
    let wrong = "Укажите канал YouTube: @имя, ссылку на канал или его ID (UC…).".to_string();
    let t = input.trim();
    if t.is_empty() {
        return Err(wrong);
    }
    let t = t
        .split(|c: char| c == '?' || c == '#')
        .next()
        .unwrap_or(t)
        .trim_end_matches('/');
    let rest = match t.find("youtube.com/") {
        Some(i) => &t[i + "youtube.com/".len()..],
        None => t,
    };
    let mut rest = rest.trim_matches('/').to_string();
    for suffix in ["/live", "/streams", "/featured", "/videos"] {
        let stripped = rest.strip_suffix(suffix).map(|s| s.to_string());
        if let Some(s) = stripped {
            rest = s;
        }
    }
    if let Some(id) = rest.strip_prefix("channel/") {
        return if is_channel_id(id) { Ok(rest.clone()) } else { Err(wrong) };
    }
    if let Some(name) = rest.strip_prefix("c/").or_else(|| rest.strip_prefix("user/")) {
        return if clean_name(name) { Ok(rest.clone()) } else { Err(wrong) };
    }
    if let Some(name) = rest.strip_prefix('@') {
        return if clean_name(name) { Ok(rest.clone()) } else { Err(wrong) };
    }
    if is_channel_id(&rest) {
        return Ok(format!("channel/{}", rest));
    }
    if clean_name(&rest) {
        return Ok(format!("@{}", rest));
    }
    Err(wrong)
}

/// Ключ API: без пробелов и служебных символов, разумной длины.
pub fn validate_key(key: &str) -> Result<String, String> {
    let k = key.trim();
    if k.is_empty() {
        return Err("Укажите API-ключ YouTube.".to_string());
    }
    if k.len() > 200 || k.chars().any(|c: char| c.is_whitespace() || c.is_control()) {
        return Err("API-ключ выглядит неверно: в нём не должно быть пробелов.".to_string());
    }
    Ok(k.to_string())
}

/// Страница `/live` содержит признак идущего эфира.
pub fn page_says_live(html: &str) -> bool {
    html.contains("\"isLiveNow\":true")
}

fn id_after(s: &str, marker: &str) -> Option<String> {
    let i = s.find(marker)?;
    let id: String = s[i + marker.len()..].chars().take(11).collect();
    let ok = id.chars().count() == 11
        && id.chars().all(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if ok {
        Some(id)
    } else {
        None
    }
}

/// ID видео из адреса вида `…watch?v=XXXXXXXXXXX`.
pub fn video_id_from_url(url: &str) -> Option<String> {
    id_after(url, "?v=").or_else(|| id_after(url, "&v="))
}

/// ID видео из `<link rel="canonical" …>` страницы трансляции.
pub fn canonical_video_id(html: &str) -> Option<String> {
    id_after(html, "<link rel=\"canonical\" href=\"https://www.youtube.com/watch?v=")
}

/// Ищет идущую сейчас трансляцию канала (режим «без ключа», без квоты API).
/// `Ok(None)` — эфира сейчас нет.
pub async fn resolve_live(client: &reqwest::Client, path: &str) -> Result<Option<String>, String> {
    let url = format!("https://www.youtube.com/{}/live", path);
    let resp = client
        .get(&url)
        .header("Cookie", COOKIE)
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .map_err(|e| super::net_err(&e))?;
    let status = resp.status();
    if status.as_u16() == 404 {
        return Err("Канал не найден — проверьте @имя или ссылку.".to_string());
    }
    if !status.is_success() {
        return Err(format!("YouTube ответил кодом {}.", status.as_u16()));
    }
    let final_url = resp.url().to_string();
    if final_url.contains("consent.youtube.com") {
        return Err(
            "YouTube показал страницу согласия на cookies вместо канала. Попробуйте позже или режим «API-ключ»."
                .to_string(),
        );
    }
    let html = resp.text().await.map_err(|e| super::net_err(&e))?;
    if !page_says_live(&html) {
        return Ok(None);
    }
    match video_id_from_url(&final_url).or_else(|| canonical_video_id(&html)) {
        Some(id) => Ok(Some(id)),
        None => Err("Эфир идёт, но не удалось определить его адрес — YouTube изменил страницу.".to_string()),
    }
}

fn api_lookup(path: &str) -> Result<(&'static str, String), String> {
    if let Some(id) = path.strip_prefix("channel/") {
        Ok(("id", id.to_string()))
    } else if path.starts_with('@') {
        Ok(("forHandle", path.to_string()))
    } else if let Some(name) = path.strip_prefix("user/") {
        Ok(("forUsername", name.to_string()))
    } else {
        Err("В режиме API-ключа укажите @имя или ID канала (UC…): ссылки вида /c/… не поддерживаются."
            .to_string())
    }
}

fn title_from_response(body: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(body)
        .map_err(|_| "YouTube API вернул непонятный ответ.".to_string())?;
    match v["items"].as_array().and_then(|a| a.first()) {
        Some(item) => {
            let title = item["snippet"]["title"].as_str().unwrap_or("без названия");
            Ok(format!("Ключ работает, канал «{}»", title))
        }
        None => Err("Канал не найден — проверьте @имя или ID канала.".to_string()),
    }
}

/// Переводит ошибку YouTube Data API в понятный текст. Ключ в текст не попадает.
pub fn api_error_message(body: &str, code: u16) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let reason = v["error"]["errors"][0]["reason"].as_str().unwrap_or("");
    match reason {
        "keyInvalid" => "YouTube не принял API-ключ. Проверьте, что он скопирован целиком.".to_string(),
        "quotaExceeded" | "dailyLimitExceeded" | "rateLimitExceeded" => {
            "Исчерпана квота YouTube API на сегодня. Попробуйте завтра или режим «Без ключа».".to_string()
        }
        "accessNotConfigured" | "forbidden" | "ipRefererBlocked" => {
            "Для этого ключа не включён YouTube Data API v3 (или ключ ограничен).".to_string()
        }
        _ => match code {
            400 => "YouTube API не принял запрос: проверьте ключ и канал.".to_string(),
            403 => "YouTube API отказал в доступе: проверьте ключ.".to_string(),
            _ => format!("YouTube API вернул ошибку {}.", code),
        },
    }
}

/// Режим «API-ключ». Возвращает описание для интерфейса.
pub async fn probe_apikey(client: &reqwest::Client, path: &str, key: &str) -> Result<String, String> {
    let key = validate_key(key)?;
    let (param, value) = api_lookup(path)?;
    let resp = client
        .get("https://www.googleapis.com/youtube/v3/channels")
        .query(&[("part", "snippet"), (param, value.as_str()), ("key", key.as_str())])
        .send()
        .await
        .map_err(|e| super::net_err(&e))?;
    let status = resp.status();
    let body = resp.text().await.map_err(|e| super::net_err(&e))?;
    if status.is_success() {
        title_from_response(&body)
    } else {
        Err(api_error_message(&body, status.as_u16()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UC: &str = "UC1234567890abcdefghijkl";

    #[test]
    fn normalizes_channel_inputs() {
        assert_eq!(normalize_channel("@Name").unwrap(), "@Name");
        assert_eq!(normalize_channel("name").unwrap(), "@name");
        assert_eq!(normalize_channel("https://www.youtube.com/@Name/live").unwrap(), "@Name");
        assert_eq!(normalize_channel("youtube.com/@Name/streams?x=1").unwrap(), "@Name");
        assert_eq!(normalize_channel(UC).unwrap(), format!("channel/{}", UC));
        assert_eq!(
            normalize_channel(&format!("https://youtube.com/channel/{}/", UC)).unwrap(),
            format!("channel/{}", UC)
        );
        assert_eq!(normalize_channel("https://www.youtube.com/c/Foo").unwrap(), "c/Foo");
        assert_eq!(normalize_channel("@имя_канала").unwrap(), "@имя_канала");
    }

    #[test]
    fn rejects_bad_channels() {
        assert!(normalize_channel("").is_err());
        assert!(normalize_channel("   ").is_err());
        assert!(normalize_channel("@").is_err());
        assert!(normalize_channel("channel/short").is_err());
        assert!(normalize_channel("a b").is_err());
        assert!(normalize_channel("@a\"b").is_err());
    }

    #[test]
    fn validates_api_key() {
        assert!(validate_key("").is_err());
        assert!(validate_key("abc def").is_err());
        assert_eq!(validate_key("  AIzaSyExample-key_1 ").unwrap(), "AIzaSyExample-key_1");
    }

    #[test]
    fn api_lookup_modes() {
        assert_eq!(api_lookup("@Name").unwrap(), ("forHandle", "@Name".to_string()));
        assert_eq!(api_lookup(&format!("channel/{}", UC)).unwrap(), ("id", UC.to_string()));
        assert_eq!(api_lookup("user/Foo").unwrap(), ("forUsername", "Foo".to_string()));
        assert!(api_lookup("c/Foo").is_err());
    }

    #[test]
    fn live_marker() {
        assert!(page_says_live("... \"isLiveNow\":true ..."));
        assert!(!page_says_live("... \"isLiveNow\":false ..."));
    }

    #[test]
    fn video_ids() {
        assert_eq!(
            video_id_from_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ").unwrap(),
            "dQw4w9WgXcQ"
        );
        assert_eq!(
            video_id_from_url("https://www.youtube.com/watch?feature=x&v=dQw4w9WgXcQ&t=1").unwrap(),
            "dQw4w9WgXcQ"
        );
        assert!(video_id_from_url("https://www.youtube.com/@name/live").is_none());
        assert!(video_id_from_url("https://www.youtube.com/watch?v=short").is_none());
        let html = "<head><link rel=\"canonical\" href=\"https://www.youtube.com/watch?v=abcDEF_-123\"></head>";
        assert_eq!(canonical_video_id(html).unwrap(), "abcDEF_-123");
        assert!(canonical_video_id("<html></html>").is_none());
    }

    #[test]
    fn api_responses() {
        assert_eq!(
            title_from_response(r#"{"items":[{"snippet":{"title":"Мой канал"}}]}"#).unwrap(),
            "Ключ работает, канал «Мой канал»"
        );
        assert!(title_from_response(r#"{"items":[]}"#).is_err());
        assert!(title_from_response("не json").is_err());
        let invalid = r#"{"error":{"code":400,"errors":[{"reason":"keyInvalid"}]}}"#;
        assert!(api_error_message(invalid, 400).contains("не принял API-ключ"));
        let quota = r#"{"error":{"code":403,"errors":[{"reason":"quotaExceeded"}]}}"#;
        assert!(api_error_message(quota, 403).contains("квота"));
        assert!(api_error_message("", 500).contains("500"));
    }
}
