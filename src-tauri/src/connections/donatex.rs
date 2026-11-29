//! Проверка подключения DonateX (https://donatex.gg/api-docs).
//!
//! Используется «external token» — бессрочный токен одного стримера из кабинета DonateX
//! (Настройки → Api); OAuth и ключи приложения не нужны. По документации токен передаётся в
//! адресе запроса как `token=…`, поэтому в тексты ошибок адрес запроса никогда не попадает.
//!
//! Проверка: `GET /v1/user/me` (даёт ник стримера). Если метод токен не принял, пробуем
//! `GET /v1/donations?skip=0&take=1` — именно этот запрос документация показывает в примере
//! для external token. Получение донатов в реальном времени (SignalR) — пункт 3.6.
//!
//! Активная цель сбора: `GET /v1/goals/current` (`fetch_goal`). Тем же видом приходит событие SignalR
//! `GoalUpdated` — когда в пункте 3.6 появится подключение, оно просто вызовет `goal_json` и `Hub::set_goal`.
use serde_json::Value;

const BASE: &str = "https://donatex.gg/api";

/// Что делать дальше по коду ответа DonateX.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    Accepted,
    /// Токен этим методом не принят (401/403/404) — можно попробовать другой метод.
    NotAccepted,
    RateLimited,
    Other(u16),
}

pub fn verdict(status: u16) -> Verdict {
    match status {
        200..=299 => Verdict::Accepted,
        401 | 403 | 404 => Verdict::NotAccepted,
        429 => Verdict::RateLimited,
        other => Verdict::Other(other),
    }
}

/// Токен: без пробелов и служебных символов, разумной длины.
pub fn validate_token(token: &str) -> Result<String, String> {
    let t = token.trim();
    if t.is_empty() {
        return Err("Вставьте токен DonateX.".to_string());
    }
    if t.len() > 4096 || t.chars().any(|c: char| c.is_whitespace() || c.is_control()) {
        return Err("Токен выглядит неверно: в нём не должно быть пробелов и переносов строк.".to_string());
    }
    Ok(t.to_string())
}

pub fn username_from_body(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let name = v["username"].as_str()?.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Активная цель сбора из ответа DonateX (метод `/v1/goals/current` или событие `GoalUpdated`) → короткий JSON
/// `{"name","currentAmount","goalAmount","isCompleted"}` для оверлея. Берутся только нужные поля и приводятся к безопасному
/// виду (название без управляющих символов, до 120 знаков). Нет целевой суммы или тело не JSON (в том числе `null`,
/// то есть «цели больше нет») — `None`. Страница проверяет всё ещё раз (`wgoal.js`, `sanitizeGoal`).
pub fn goal_json(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let goal = v["goalAmount"].as_f64().filter(|n| n.is_finite() && *n > 0.0)?;
    let current = v["currentAmount"].as_f64().filter(|n| n.is_finite() && *n >= 0.0).unwrap_or(0.0);
    let name: String = v["name"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(120).collect();
    let done = v["isCompleted"].as_bool().unwrap_or(false);
    Some(
        serde_json::json!({
            "name": name.trim(),
            "currentAmount": current,
            "goalAmount": goal,
            "isCompleted": done
        })
        .to_string(),
    )
}

const REJECTED: &str = "DonateX не принял токен. Проверьте его или создайте новый (Настройки → Api).";

async fn get(
    client: &reqwest::Client,
    path: &str,
    extra: &[(&str, &str)],
    token: &str,
) -> Result<(u16, String), String> {
    let mut query: Vec<(&str, &str)> = extra.to_vec();
    query.push(("token", token));
    let resp = client
        .get(format!("{}{}", BASE, path))
        .query(&query)
        .send()
        .await
        .map_err(|e| super::net_err(&e))?;
    let status = resp.status().as_u16();
    let body = resp.text().await.map_err(|e| super::net_err(&e))?;
    Ok((status, body))
}

/// Возвращает описание для интерфейса: ник стримера или «токен принят».
pub async fn probe(client: &reqwest::Client, token: &str) -> Result<String, String> {
    let token = validate_token(token)?;
    let (status, body) = get(client, "/v1/user/me", &[], &token).await?;
    match verdict(status) {
        Verdict::Accepted => {
            return Ok(match username_from_body(&body) {
                Some(name) => name,
                None => "токен принят".to_string(),
            })
        }
        Verdict::RateLimited => {
            return Err("DonateX: слишком много запросов, повторите через минуту.".to_string())
        }
        Verdict::Other(code) => return Err(format!("DonateX вернул ошибку {}. Попробуйте позже.", code)),
        Verdict::NotAccepted => {}
    }
    let (status, _) = get(client, "/v1/donations", &[("skip", "0"), ("take", "1")], &token).await?;
    match verdict(status) {
        Verdict::Accepted => Ok("токен принят".to_string()),
        Verdict::NotAccepted => Err(REJECTED.to_string()),
        Verdict::RateLimited => Err("DonateX: слишком много запросов, повторите через минуту.".to_string()),
        Verdict::Other(code) => Err(format!("DonateX вернул ошибку {}. Попробуйте позже.", code)),
    }
}

/// Активная цель сбора: `Ok(Some(json))` — цель есть, `Ok(None)` — активной цели нет (DonateX отвечает 404 — это не
/// ошибка), `Err` — не получилось узнать (токен не принят, лимит запросов, сеть).
pub async fn fetch_goal(client: &reqwest::Client, token: &str) -> Result<Option<String>, String> {
    let token = validate_token(token)?;
    let (status, body) = get(client, "/v1/goals/current", &[], &token).await?;
    match status {
        200..=299 => {
            let t = body.trim();
            if t.is_empty() || t == "null" {
                return Ok(None);
            }
            match goal_json(&body) {
                Some(json) => Ok(Some(json)),
                None => Err("DonateX прислал цель в непонятном виде.".to_string()),
            }
        }
        404 => Ok(None),
        401 | 403 => Err(REJECTED.to_string()),
        429 => Err("DonateX: слишком много запросов, повторите через минуту.".to_string()),
        other => Err(format!("DonateX вернул ошибку {}. Попробуйте позже.", other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_from_docs_example() {
        let body = r#"{"id":"a19b8d6d-2e35-4d74-a28d-0b4f6d8ba5f1","name":"Новый микрофон","currentAmount":12450.00,"goalAmount":20000.00,"currency":"RUB","progressPercent":62.25,"isCompleted":false}"#;
        let v: Value = serde_json::from_str(&goal_json(body).unwrap()).unwrap();
        assert_eq!(v["name"], "Новый микрофон");
        assert_eq!(v["currentAmount"].as_f64(), Some(12450.0));
        assert_eq!(v["goalAmount"].as_f64(), Some(20000.0));
        assert_eq!(v["isCompleted"], false);
        assert!(v.get("id").is_none() && v.get("currency").is_none(), "лишние поля не передаются");
    }

    #[test]
    fn goal_is_none_without_a_target_or_when_removed() {
        assert!(goal_json("null").is_none(), "GoalUpdated с null — цели больше нет");
        assert!(goal_json("").is_none());
        assert!(goal_json("не json").is_none());
        assert!(goal_json(r#"{"name":"x","currentAmount":5}"#).is_none());
        assert!(goal_json(r#"{"goalAmount":0}"#).is_none());
        assert!(goal_json(r#"{"goalAmount":-10}"#).is_none());
        assert!(goal_json(r#"{"goalAmount":"1000"}"#).is_none(), "строка вместо числа не принимается");
    }

    #[test]
    fn goal_fields_are_cleaned() {
        let body = "{\"name\":\"  Мик\\u0007рофон  \",\"currentAmount\":-5,\"goalAmount\":1000,\"isCompleted\":true}";
        let v: Value = serde_json::from_str(&goal_json(body).unwrap()).unwrap();
        assert_eq!(v["name"], "Микрофон", "управляющие символы убираются, пробелы по краям тоже");
        assert_eq!(v["currentAmount"].as_f64(), Some(0.0), "отрицательная сумма → 0");
        assert_eq!(v["isCompleted"], true);
        let long = format!("{{\"name\":\"{}\",\"goalAmount\":1}}", "я".repeat(500));
        let v: Value = serde_json::from_str(&goal_json(&long).unwrap()).unwrap();
        assert_eq!(v["name"].as_str().unwrap().chars().count(), 120);
    }

    #[test]
    fn verdicts() {
        assert_eq!(verdict(200), Verdict::Accepted);
        assert_eq!(verdict(204), Verdict::Accepted);
        assert_eq!(verdict(401), Verdict::NotAccepted);
        assert_eq!(verdict(403), Verdict::NotAccepted);
        assert_eq!(verdict(404), Verdict::NotAccepted);
        assert_eq!(verdict(429), Verdict::RateLimited);
        assert_eq!(verdict(500), Verdict::Other(500));
    }

    #[test]
    fn token_validation() {
        assert!(validate_token("").is_err());
        assert!(validate_token("abc def").is_err());
        assert!(validate_token("abc\ndef").is_err());
        assert_eq!(validate_token("  tok-123  ").unwrap(), "tok-123");
    }

    #[test]
    fn reads_username() {
        let body = r#"{"id":"4c0a","username":"dknos1","avatarUrl":"https://x/y.png"}"#;
        assert_eq!(username_from_body(body).unwrap(), "dknos1");
        assert!(username_from_body("{}").is_none());
        assert!(username_from_body("не json").is_none());
        assert!(username_from_body(r#"{"username":"  "}"#).is_none());
    }
}
