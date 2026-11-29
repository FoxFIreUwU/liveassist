//! Подключения: Twitch, YouTube, сервис донатов (DonateX), MemeAlerts (неофициальный способ, код в `memealerts/`).
//!
//! Rust — единственный источник правды: здесь лежат настройки, секреты и РЕАЛЬНЫЕ статусы.
//! Интерфейс получает их командой `connections_get` и событием `connections-changed`
//! (в нём всегда полное состояние и номер `rev` — по нему интерфейс отбрасывает устаревшее).
//!
//! Секреты (API-ключ YouTube, токен DonateX) лежат в Windows Credential Manager (запасное место — `secrets.json`) и в
//! интерфейс не отдаются: он видит только «есть ли» и маску из 4 последних символов.
//!
//! Статусы: `off` — не подключено; `checking` — идёт проверка; `ok` — проверка прошла;
//! `error` — не прошла (причина в `message`).
//!
//! Twitch и YouTube: статус отражает ЖИВОЕ чтение чата (`chat/`): читатель сам сообщает «подключаюсь»,
//! «подключено» или «ошибка, повтор через N с» (`report_twitch`, `report_youtube`) и сам
//! переподключается. Донаты: разовая проверка токена при нажатии «Подключить» и при запуске.
pub mod donatex;
pub mod token_store;
pub mod twitch_auth;
pub mod twitch_eventsub;
pub mod twitch_rewards;
pub mod twitch;
pub mod youtube;

use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Manager, State};

use crate::chat::ChatCtx;
use crate::config::{self, Secrets, Settings};
use crate::memealerts;
use crate::state::SharedState;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

// ---------------------------------------------------------------------------
// Данные
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// `"off" | "checking" | "ok" | "error"`.
    pub state: &'static str,
    /// Для `error` — причина по-русски.
    pub message: Option<String>,
    /// Для `ok` — подробности («Эфир идёт», ник стримера, …).
    pub detail: Option<String>,
}

impl Status {
    pub fn off() -> Self {
        Status { state: "off", message: None, detail: None }
    }
    pub fn checking() -> Self {
        Status { state: "checking", message: None, detail: None }
    }
    /// Идёт подключение; `detail` — что именно происходит («Подключение к чату #name…»).
    pub fn checking_with(detail: String) -> Self {
        Status { state: "checking", message: None, detail: Some(detail) }
    }
    pub fn ok(detail: Option<String>) -> Self {
        Status { state: "ok", message: None, detail }
    }
    pub fn error(message: String) -> Self {
        Status { state: "error", message: Some(message), detail: None }
    }
}

/// Настройки, секреты и статусы подключений. Лежит под одним замком, чтобы не было
/// гонок между проверкой при запуске и нажатием кнопки пользователем.
pub struct ConnData {
    pub rev: u64,
    pub settings: Settings,
    pub secrets: Secrets,
    pub twitch: Status,
    pub youtube: Status,
    pub donations: Status,
    /// MemeAlerts: проверка токена (ID стримера без выдачи монет проверить нельзя).
    pub memealerts: Status,
    /// MemeAlerts: ход «Войти через MemeAlerts» (окно входа открыто / нужен ID / вставьте вручную).
    pub ma_login: memealerts::login::Phase,
    /// MemeAlerts: токен не приняли (401/403) — окну показать «Войти заново».
    pub ma_reauth: bool,
    /// Вход стримера через Twitch (отдельно от анонимного чата `twitch`).
    pub twitch_auth: twitch_auth::AuthStatus,
    /// Приём выкупов за баллы канала (EventSub).
    pub twitch_points: twitch_eventsub::PointsStatus,
    /// Приём новых фоллоу (EventSub `channel.follow`). Состояния те же, что у баллов, плюс `relogin` — нужно новое право.
    pub twitch_follows: twitch_eventsub::PointsStatus,
}

impl ConnData {
    pub fn new(settings: Settings, secrets: Secrets) -> Self {
        let pick = |configured: bool| if configured { Status::checking() } else { Status::off() };
        let twitch_auth = match settings.twitch_login.clone() {
            Some(login) => twitch_auth::AuthStatus::checking(Some(login)),
            None => twitch_auth::AuthStatus::out(),
        };
        ConnData {
            rev: 0,
            twitch_auth,
            twitch_points: twitch_eventsub::PointsStatus::off(),
            twitch_follows: twitch_eventsub::PointsStatus::off(),
            twitch: pick(settings.twitch_channel.is_some()),
            youtube: pick(settings.youtube_channel.is_some()),
            donations: pick(secrets.donatex_token.is_some()),
            memealerts: memealerts::initial_status(&secrets),
            ma_login: memealerts::login::Phase::Idle,
            ma_reauth: false,
            settings,
            secrets,
        }
    }

    pub fn view(&self) -> ConnectionsView {
        ConnectionsView {
            rev: self.rev,
            twitch: TwitchView {
                channel: self.settings.twitch_channel.clone(),
                status: self.twitch.clone(),
            },
            youtube: YoutubeView {
                channel: self.settings.youtube_channel.clone(),
                mode: self.settings.youtube_mode.clone(),
                has_key: self.secrets.youtube_api_key.is_some(),
                key_hint: self.secrets.youtube_api_key.as_deref().map(hint),
                status: self.youtube.clone(),
            },
            donations: DonationsView {
                service: "DonateX",
                has_token: self.secrets.donatex_token.is_some(),
                token_hint: self.secrets.donatex_token.as_deref().map(hint),
                status: self.donations.clone(),
            },
            memealerts: memealerts::view(&self.secrets, &self.memealerts, self.ma_login, self.ma_reauth),
            twitch_auth: self.twitch_auth.clone(),
            twitch_points: self.twitch_points.clone(),
            twitch_follows: self.twitch_follows.clone(),
        }
    }
}

/// Маска секрета для интерфейса: «••••1234». Короткие секреты не раскрываем вообще.
pub fn hint(secret: &str) -> String {
    let count = secret.chars().count();
    if count < 8 {
        return "••••".to_string();
    }
    let tail: String = secret.chars().skip(count - 4).collect();
    format!("••••{}", tail)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TwitchView {
    pub channel: Option<String>,
    pub status: Status,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YoutubeView {
    pub channel: Option<String>,
    pub mode: String,
    pub has_key: bool,
    pub key_hint: Option<String>,
    pub status: Status,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DonationsView {
    pub service: &'static str,
    pub has_token: bool,
    pub token_hint: Option<String>,
    pub status: Status,
}

/// Всё, что интерфейс знает о подключениях. Секретов здесь нет.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionsView {
    pub rev: u64,
    pub twitch: TwitchView,
    pub youtube: YoutubeView,
    pub donations: DonationsView,
    pub memealerts: memealerts::MemealertsView,
    pub twitch_auth: twitch_auth::AuthStatus,
    pub twitch_points: twitch_eventsub::PointsStatus,
    pub twitch_follows: twitch_eventsub::PointsStatus,
}

// ---------------------------------------------------------------------------
// Вспомогательное
// ---------------------------------------------------------------------------

/// Понятный текст сетевой ошибки. Сам `reqwest::Error` в текст НЕ идёт: он содержит адрес
/// запроса, а в нём — ключ или токен.
pub(crate) fn net_err(e: &reqwest::Error) -> String {
    crate::netwatch::report(e); // при обрыве связи покажет уведомление Windows (см. netwatch.rs)
    if e.is_timeout() {
        "Сервер не ответил вовремя.".to_string()
    } else if e.is_connect() {
        "Нет соединения с сервером. Проверьте интернет.".to_string()
    } else {
        "Ошибка сети при запросе.".to_string()
    }
}

pub(crate) fn http_client_secs(secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(UA)
        .timeout(Duration::from_secs(secs))
        .build()
        .map_err(|_| "Не удалось подготовить сетевой клиент.".to_string())
}

fn http_client() -> Result<reqwest::Client, String> {
    http_client_secs(15)
}

/// Записывает на диск текущее состояние. Замок на время записи не держим.
pub(crate) fn persist(state: &SharedState) -> Result<(), String> {
    let (settings, secrets) = {
        let c = state.lock_conn();
        let pair = (c.settings.clone(), c.secrets.clone());
        pair
    };
    config::save(&state.data_dir, &settings)?;
    config::save_secrets(&state.data_dir, &secrets)
}

/// Увеличивает `rev`, шлёт интерфейсу событие с полным состоянием и возвращает его.
pub(crate) fn publish(app: &AppHandle, state: &SharedState) -> ConnectionsView {
    let view = {
        let mut c = state.lock_conn();
        c.rev += 1;
        let view = c.view();
        view
    };
    let _ = app.emit_all("connections-changed", view.clone());
    view
}

// ---------------------------------------------------------------------------
// Проверки (выполняются в фоне, результат применяется, только если настройки не менялись)
// ---------------------------------------------------------------------------

/// Читатель Twitch сообщает о состоянии. Игнорируется, если канал за это время сменили.
pub fn report_twitch(app: &AppHandle, state: &SharedState, channel: &str, status: Status) {
    {
        let mut c = state.lock_conn();
        if c.settings.twitch_channel.as_deref() != Some(channel) || c.twitch == status {
            return;
        }
        c.twitch = status;
    }
    publish(app, state);
}

/// Читатель YouTube сообщает о состоянии. Игнорируется, если канал или режим сменили.
pub fn report_youtube(app: &AppHandle, state: &SharedState, channel: &str, mode: &str, status: Status) {
    {
        let mut c = state.lock_conn();
        let same = c.settings.youtube_channel.as_deref() == Some(channel) && c.settings.youtube_mode == mode;
        if !same || c.youtube == status {
            return;
        }
        c.youtube = status;
    }
    publish(app, state);
}

fn chat_ctx(app: &AppHandle, state: &SharedState) -> ChatCtx {
    ChatCtx { app: app.clone(), state: state.clone() }
}

async fn check_donatex(app: &AppHandle, state: &SharedState, token: String) {
    let result = match http_client() {
        Err(message) => Err(message),
        Ok(client) => donatex::probe(&client, &token).await,
    };
    let accepted = result.is_ok();
    let status = match result {
        Ok(detail) => Status::ok(Some(detail)),
        Err(message) => Status::error(message),
    };
    {
        let mut c = state.lock_conn();
        if c.secrets.donatex_token.as_deref() != Some(token.as_str()) {
            return;
        }
        c.donations = status;
    }
    publish(app, state);
    if accepted {
        let note = refresh_goal(state, &token).await;
        {
            // результат виден в карточке «Донаты»: «цель «…»: … из … ₽», «активной цели нет» или причина ошибки
            let mut c = state.lock_conn();
            if c.secrets.donatex_token.as_deref() != Some(token.as_str()) {
                return;
            }
            if c.donations.state == "ok" {
                let base = c.donations.detail.clone().unwrap_or_default();
                c.donations.detail = Some(if base.is_empty() { note } else { format!("{} · {}", base, note) });
            }
        }
        publish(app, state);
        // дальше цель обновляется сама: переименование/правка сбора в DonateX доходит до оверлея без переподключения
        spawn_goal_poll(state.clone(), token);
    } else {
        // токен не принят — старая цель на экране не должна висеть
        GOAL_POLL_GEN.fetch_add(1, Ordering::SeqCst);
        state.overlay.set_goal("null".to_string());
    }
}

/// Поколение опроса цели: новый запуск (или отключение) увеличивает его, и старый цикл сам завершается.
static GOAL_POLL_GEN: AtomicU64 = AtomicU64::new(0);

/// Как часто спрашивать DonateX об активной цели (пока SignalR `GoalUpdated` не подключён).
const GOAL_POLL_SECS: u64 = 30;
/// Пауза после «слишком много запросов».
const GOAL_POLL_BACKOFF_SECS: u64 = 120;

/// Фоновый опрос активной цели: название, сумма и завершение сбора обновляются на оверлее сами.
/// Оверлею отправляется только изменившаяся цель; ошибки сети и токена молча пропускаются (прежняя цель остаётся).
/// Цикл заканчивается, когда токен сменили или отключили, либо запущен новый опрос.
fn spawn_goal_poll(state: SharedState, token: String) {
    let generation = GOAL_POLL_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn(async move {
        let client = match http_client() {
            Ok(c) => c,
            Err(_) => return,
        };
        let mut last: Option<String> = None;
        let mut wait = GOAL_POLL_SECS;
        loop {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            wait = GOAL_POLL_SECS;
            if GOAL_POLL_GEN.load(Ordering::SeqCst) != generation
                || state.lock_conn().secrets.donatex_token.as_deref() != Some(token.as_str())
            {
                return;
            }
            let json = match donatex::fetch_goal(&client, &token).await {
                Ok(Some(json)) => json,
                Ok(None) => "null".to_string(),
                Err(e) => {
                    if e.contains("слишком много") {
                        wait = GOAL_POLL_BACKOFF_SECS;
                    }
                    continue;
                }
            };
            // за время запроса токен могли сменить или отключить
            if GOAL_POLL_GEN.load(Ordering::SeqCst) != generation
                || state.lock_conn().secrets.donatex_token.as_deref() != Some(token.as_str())
            {
                return;
            }
            if last.as_deref() != Some(json.as_str()) {
                last = Some(json.clone());
                state.overlay.set_goal(json);
            }
        }
    });
}

/// Активная цель сбора из DonateX → оверлей. Первый раз после успешной проверки токена (при запуске и по «Подключить»);
/// дальше цель держит свежей `spawn_goal_poll`. Мгновенные обновления придут с подключением SignalR (событие `GoalUpdated`, пункт 3.6):
/// там нужно вызвать `donatex::goal_json` и `state.overlay.set_goal`. Не получилось узнать — предыдущая цель остаётся как была.
async fn refresh_goal(state: &SharedState, token: &str) -> String {
    let client = match http_client() {
        Ok(c) => c,
        Err(e) => return format!("цель не получена: {}", e),
    };
    let json = match donatex::fetch_goal(&client, token).await {
        Ok(Some(json)) => json,
        Ok(None) => "null".to_string(),
        Err(e) => return format!("цель не получена: {}", e),
    };
    // за время запроса токен могли сменить или отключить
    if state.lock_conn().secrets.donatex_token.as_deref() != Some(token) {
        return String::new();
    }
    let note = match serde_json::from_str::<serde_json::Value>(&json) {
        Ok(v) if v.is_object() => format!(
            "цель «{}»: {} из {} ₽",
            v["name"].as_str().unwrap_or(""),
            v["currentAmount"].as_f64().unwrap_or(0.0).round() as i64,
            v["goalAmount"].as_f64().unwrap_or(0.0).round() as i64
        ),
        _ => "активной цели нет".to_string(),
    };
    state.overlay.set_goal(json);
    note
}

/// Один раз при запуске: запускает чтение чатов и проверку токена для всего, что было
/// подключено раньше. Окно не ждёт.
pub fn spawn_startup_checks(app: AppHandle, state: SharedState) {
    let (twitch, youtube, token) = {
        let c = state.lock_conn();
        let youtube = match c.settings.youtube_channel.clone() {
            Some(ch) => Some((ch, c.settings.youtube_mode.clone(), c.secrets.youtube_api_key.clone())),
            None => None,
        };
        let all = (c.settings.twitch_channel.clone(), youtube, c.secrets.donatex_token.clone());
        all
    };
    if let Some(channel) = twitch {
        state.chat.start_twitch(chat_ctx(&app, &state), channel);
    }
    if let Some((channel, mode, key)) = youtube {
        state.chat.start_youtube(chat_ctx(&app, &state), channel, mode, key);
    }
    if let Some(token) = token {
        let (app, state) = (app.clone(), state.clone());
        tauri::async_runtime::spawn(async move { check_donatex(&app, &state, token).await });
    }
    // MemeAlerts: одна проверка токена, если он сохранён.
    memealerts::spawn_startup_check(&app, &state);
    // Вход стримера через Twitch: проверка сохранённого входа и проверка раз в час.
    twitch_auth::spawn_startup(app, state);
}

// ---------------------------------------------------------------------------
// Команды для интерфейса
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn connections_get(state: State<'_, SharedState>) -> ConnectionsView {
    state.lock_conn().view()
}

#[tauri::command]
pub fn twitch_connect(
    app: AppHandle,
    state: State<'_, SharedState>,
    channel: String,
) -> Result<ConnectionsView, String> {
    let channel = twitch::normalize_channel(&channel)?;
    let shared: SharedState = state.inner().clone();
    {
        let mut c = shared.lock_conn();
        c.settings.twitch_channel = Some(channel.clone());
        c.twitch = Status::checking_with(format!("Подключение к чату #{}…", channel));
    }
    if let Err(e) = persist(&shared) {
        shared.lock_conn().twitch = Status::error(e.clone());
        publish(&app, &shared);
        return Err(e);
    }
    shared.chat.start_twitch(chat_ctx(&app, &shared), channel);
    Ok(publish(&app, &shared))
}

/// Какой канал подставить в чат после входа в Twitch: ник вошедшего аккаунта, но только если канал чата ещё не задан
/// (уже вписанный канал не трогаем — стример мог смотреть чужой). `None` — ничего не менять.
pub(crate) fn chat_channel_after_login(current: Option<&str>, login: &str) -> Option<String> {
    if current.map_or(false, |c| !c.trim().is_empty()) {
        return None;
    }
    twitch::normalize_channel(login).ok()
}

/// После нового входа в Twitch: если чат ещё не подключён ни к какому каналу — подключает чат канала вошедшего аккаунта.
pub(crate) fn autofill_chat_channel(app: &AppHandle, state: &SharedState, login: &str) {
    let channel = {
        let mut c = state.lock_conn();
        let channel = match chat_channel_after_login(c.settings.twitch_channel.as_deref(), login) {
            Some(ch) => ch,
            None => return,
        };
        c.settings.twitch_channel = Some(channel.clone());
        c.twitch = Status::checking_with(format!("Подключение к чату #{}…", channel));
        channel
    };
    if let Err(e) = persist(state) {
        state.lock_conn().twitch = Status::error(e);
        publish(app, state);
        return;
    }
    state.chat.start_twitch(chat_ctx(app, state), channel);
    publish(app, state);
}

#[tauri::command]
pub fn twitch_disconnect(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<ConnectionsView, String> {
    let shared: SharedState = state.inner().clone();
    shared.chat.stop_twitch();
    crate::chat::live::clear(&chat_ctx(&app, &shared), "twitch");   // зрители и время эфира Twitch гаснут
    {
        let mut c = shared.lock_conn();
        c.settings.twitch_channel = None;
        c.twitch = Status::off();
    }
    persist(&shared)?;
    Ok(publish(&app, &shared))
}

#[tauri::command]
pub fn youtube_connect(
    app: AppHandle,
    state: State<'_, SharedState>,
    channel: String,
    mode: String,
    api_key: Option<String>,
) -> Result<ConnectionsView, String> {
    let channel = youtube::normalize_channel(&channel)?;
    if mode != "nokey" && mode != "apikey" {
        return Err("Неизвестный режим YouTube.".to_string());
    }
    let shared: SharedState = state.inner().clone();
    let new_key = match api_key.as_deref().map(str::trim) {
        Some(k) if !k.is_empty() => Some(youtube::validate_key(k)?),
        _ => None,
    };
    if mode == "apikey" && new_key.is_none() && shared.lock_conn().secrets.youtube_api_key.is_none() {
        return Err("Укажите API-ключ YouTube.".to_string());
    }
    let key_for_reader = {
        let mut c = shared.lock_conn();
        c.settings.youtube_channel = Some(channel.clone());
        c.settings.youtube_mode = mode.clone();
        if let Some(k) = new_key {
            c.secrets.youtube_api_key = Some(k);
        }
        c.youtube = Status::checking_with("Ищу трансляцию…".to_string());
        let key = c.secrets.youtube_api_key.clone();
        key
    };
    if let Err(e) = persist(&shared) {
        shared.lock_conn().youtube = Status::error(e.clone());
        publish(&app, &shared);
        return Err(e);
    }
    shared.chat.start_youtube(chat_ctx(&app, &shared), channel, mode, key_for_reader);
    Ok(publish(&app, &shared))
}

/// «Выйти»: останавливаем чтение, забываем канал И API-ключ.
#[tauri::command]
pub fn youtube_disconnect(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<ConnectionsView, String> {
    let shared: SharedState = state.inner().clone();
    shared.chat.stop_youtube();
    crate::chat::live::clear(&chat_ctx(&app, &shared), "youtube");   // зрители и время эфира YouTube гаснут
    {
        let mut c = shared.lock_conn();
        c.settings.youtube_channel = None;
        c.secrets.youtube_api_key = None;
        c.youtube = Status::off();
    }
    persist(&shared)?;
    Ok(publish(&app, &shared))
}

#[tauri::command]
pub async fn donatex_connect(
    app: AppHandle,
    state: State<'_, SharedState>,
    token: String,
) -> Result<ConnectionsView, String> {
    let token = donatex::validate_token(&token)?;
    let shared: SharedState = state.inner().clone();
    {
        let mut c = shared.lock_conn();
        c.secrets.donatex_token = Some(token.clone());
        c.donations = Status::checking();
    }
    if let Err(e) = persist(&shared) {
        shared.lock_conn().donations = Status::error(e.clone());
        publish(&app, &shared);
        return Err(e);
    }
    publish(&app, &shared);
    check_donatex(&app, &shared, token).await;
    let view = shared.lock_conn().view();
    Ok(view)
}

/// «Отключить»: токен удаляется с диска.
#[tauri::command]
pub fn donatex_disconnect(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<ConnectionsView, String> {
    let shared: SharedState = state.inner().clone();
    {
        let mut c = shared.lock_conn();
        c.secrets.donatex_token = None;
        c.donations = Status::off();
    }
    GOAL_POLL_GEN.fetch_add(1, Ordering::SeqCst);
    persist(&shared)?;
    shared.overlay.set_goal("null".to_string());
    Ok(publish(&app, &shared))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_channel_after_login_fills_only_empty_channel() {
        assert_eq!(chat_channel_after_login(None, "ProgDy_").as_deref(), Some("progdy_"));
        assert_eq!(chat_channel_after_login(Some(""), "progdy_").as_deref(), Some("progdy_"));
        assert_eq!(chat_channel_after_login(Some("  "), "progdy_").as_deref(), Some("progdy_"));
        // уже вписанный канал не меняется
        assert_eq!(chat_channel_after_login(Some("ericmyval"), "progdy_"), None);
        // непригодный ник — ничего не подставляем
        assert_eq!(chat_channel_after_login(None, ""), None);
        assert_eq!(chat_channel_after_login(None, "a b"), None);
    }

    #[test]
    fn hint_hides_secret() {
        assert_eq!(hint("short"), "••••");
        assert_eq!(hint("12345678"), "••••5678");
        assert_eq!(hint("токен-секрет-абвг"), "••••абвг");
    }

    #[test]
    fn view_never_contains_secrets() {
        let secrets = Secrets {
            youtube_api_key: Some("AIzaSECRETKEY-1111".to_string()),
            donatex_token: Some("SECRETTOKEN-2222".to_string()),
            memealerts_token: Some("SECRETMEME-3333".to_string()),
            memealerts_streamer_id: Some("SECRETSTREAMER-4444".to_string()),
        };
        let data = ConnData::new(Settings::default(), secrets);
        let json = serde_json::to_string(&data.view()).unwrap();
        assert!(!json.contains("SECRET"));
        assert!(json.contains("••••1111") && json.contains("••••2222"));
        assert!(json.contains("••••3333") && json.contains("••••4444"));
        assert!(json.contains("\"hasKey\":true") && json.contains("\"hasToken\":true"));
    }

    #[test]
    fn fresh_install_everything_is_off() {
        let data = ConnData::new(Settings::default(), Secrets::default());
        for s in [&data.twitch, &data.youtube, &data.donations, &data.memealerts] {
            assert_eq!(s.state, "off");
        }
    }

    #[test]
    fn configured_connections_start_as_checking() {
        let settings = Settings {
            twitch_channel: Some("shroud".to_string()),
            ..Settings::default()
        };
        let secrets = Secrets {
            donatex_token: Some("tok-12345678".to_string()),
            ..Secrets::default()
        };
        let data = ConnData::new(settings, secrets);
        assert_eq!(data.twitch.state, "checking");
        assert_eq!(data.youtube.state, "off");
        assert_eq!(data.donations.state, "checking");
        assert_eq!(data.memealerts.state, "off");
    }

    #[test]
    fn saved_memealerts_data_starts_as_checking() {
        let secrets = Secrets {
            memealerts_token: Some("ma-token-12345678".to_string()),
            memealerts_streamer_id: Some("streamer-1".to_string()),
            ..Secrets::default()
        };
        let data = ConnData::new(Settings::default(), secrets);
        assert_eq!(data.memealerts.state, "checking");
        let json = serde_json::to_string(&data.view()).unwrap();
        assert!(json.contains("\"memealerts\":{") && json.contains("\"hasStreamerId\":true"));
    }

    #[test]
    fn view_uses_camel_case_for_interface() {
        let data = ConnData::new(Settings::default(), Secrets::default());
        let json = serde_json::to_string(&data.view()).unwrap();
        assert!(json.contains("\"keyHint\":null") && json.contains("\"tokenHint\":null"));
        assert!(json.contains("\"state\":\"off\""));
    }
}
