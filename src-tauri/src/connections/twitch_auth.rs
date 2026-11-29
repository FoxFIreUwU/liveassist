//! Вход стримера через Twitch (Device Code Flow, публичное приложение, БЕЗ Client Secret).
//!
//! Порядок: Rust просит у Twitch код → окно показывает код и кнопку «Открыть Twitch» → Rust раз в
//! `interval` секунд спрашивает Twitch, подтвердил ли стример → получает access и refresh токены →
//! кладёт их в Windows Credential Manager (`token_store.rs`) → вызывает `/validate` и берёт `user_id`
//! и `login` ОТ TWITCH (из окна ничего не принимается).
//!
//! Правила, которые здесь держатся:
//! * токены не попадают ни в журнал, ни в `ConnectionsView`, ни в события окна, ни в WebSocket для OBS
//!   (в окно уходит только `AuthStatus`: состояние, ник и код для ввода на twitch.tv);
//! * refresh-токен Twitch ОДНОРАЗОВЫЙ: после обновления новая пара сохраняется сразу, а обновления
//!   идут по одному (`refresh_lock`), иначе второй запрос получил бы «Invalid refresh token»;
//! * «потеряли сеть» и «доступ отозван» — разные вещи: сеть не стирает вход, отзыв — стирает;
//! * чат Twitch (`chat/twitch.rs`) этот модуль не трогает: анонимный чат работает как раньше.

use serde::Serialize;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, State};

use super::token_store::{SystemStore, TokenStore, Tokens};
use super::{twitch_eventsub, twitch_rewards};
use super::{http_client_secs, net_err, persist, publish, ConnectionsView};
use crate::state::SharedState;

// ---------------------------------------------------------------------------------------------
// Настройки приложения Twitch
// ---------------------------------------------------------------------------------------------

/// Client ID приложения Twitch — ЕДИНСТВЕННОЕ место, где он задаётся. Это не секрет.
/// В консоли разработчика Twitch приложение должно быть создано с типом клиента «Public».
pub const TWITCH_CLIENT_ID: &str = "5fcle4qfuycugfnczhuh7sf7xfnt22";

/// Права, о которых просим при входе. Ничего лишнего не просим.
/// `moderator:read:followers` — только чтение списка подписчиков канала: нужно для счётчика «Новые фоллоу».
pub const SCOPES: [&str; 4] =
    ["channel:read:redemptions", "channel:manage:redemptions", "moderator:read:followers", "user:write:chat"];

/// Без этих прав вход считается негодным. Право на фоллоу сюда НЕ входит нарочно: у тех, кто вошёл раньше,
/// баллы продолжают работать, а счётчик фоллоу честно просит войти заново (см. `twitch_eventsub`).
pub const REQUIRED_SCOPES: [&str; 2] = ["channel:read:redemptions", "channel:manage:redemptions"];

const DEVICE_URL: &str = "https://id.twitch.tv/oauth2/device";
const TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
const VALIDATE_URL: &str = "https://id.twitch.tv/oauth2/validate";
const REVOKE_URL: &str = "https://id.twitch.tv/oauth2/revoke";
const GRANT_DEVICE: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// Twitch требует проверять токен (`/validate`) не реже раза в час.
const VALIDATE_EVERY: Duration = Duration::from_secs(55 * 60);

const BAD_REPLY: &str = "Twitch прислал непонятный ответ. Попробуйте позже.";
const REJECTED_APP: &str =
    "Twitch не принял приложение. Проверьте Client ID и что приложение в консоли Twitch создано с типом «Public».";

/// Client ID — 30 латинских букв и цифр. Заглушка из репозитория этому не соответствует.
pub fn client_id_ok(id: &str) -> bool {
    id.len() >= 20 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

fn scopes_string() -> String {
    SCOPES.join(" ")
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// Что видит окно (токенов здесь нет и быть не должно)
// ---------------------------------------------------------------------------------------------

/// Состояния: `out` не вошли · `requesting` просим код · `waiting` ждём подтверждения на twitch.tv ·
/// `checking` проверяем вход · `in` вошли · `relogin` нужно войти снова · `offline` вход есть, но
/// проверить не удалось (нет сети) · `error` вход не получился.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    pub state: &'static str,
    pub login: Option<String>,
    /// Код, который стример вводит на twitch.tv/activate (не секрет: живёт минуты и привязан к экрану).
    pub user_code: Option<String>,
    /// До какого момента (мс, Unix) код действует.
    pub expires_at: Option<u64>,
    pub message: Option<String>,
}

impl AuthStatus {
    fn base(state: &'static str) -> Self {
        AuthStatus { state, login: None, user_code: None, expires_at: None, message: None }
    }
    pub fn out() -> Self {
        Self::base("out")
    }
    fn out_with(message: &str) -> Self {
        AuthStatus { message: Some(message.to_string()), ..Self::base("out") }
    }
    fn requesting() -> Self {
        Self::base("requesting")
    }
    fn waiting(user_code: &str, expires_at: u64) -> Self {
        AuthStatus {
            user_code: Some(user_code.to_string()),
            expires_at: Some(expires_at),
            ..Self::base("waiting")
        }
    }
    pub fn checking(login: Option<String>) -> Self {
        AuthStatus { login, ..Self::base("checking") }
    }
    fn signed_in(login: String) -> Self {
        AuthStatus { login: Some(login), ..Self::base("in") }
    }
    fn relogin(login: Option<String>) -> Self {
        AuthStatus { login, ..Self::base("relogin") }
    }
    fn offline(login: Option<String>, message: String) -> Self {
        AuthStatus { login, message: Some(message), ..Self::base("offline") }
    }
    fn error(message: &str) -> Self {
        AuthStatus { message: Some(message.to_string()), ..Self::base("error") }
    }
}

// ---------------------------------------------------------------------------------------------
// Разбор ответов Twitch (чистые функции — их можно проверять без сети)
// ---------------------------------------------------------------------------------------------

/// Ответ на запрос кода. `device_code` — секрет этого входа, в окно не отдаётся.
#[derive(Clone, PartialEq)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

impl std::fmt::Debug for DeviceCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DeviceCode(код {}, <скрыто>)", self.user_code)
    }
}

/// Системный браузер открывается только на страницах Twitch.
pub fn is_twitch_url(u: &str) -> bool {
    (u.starts_with("https://www.twitch.tv/") || u.starts_with("https://twitch.tv/"))
        && !u.chars().any(|c| c.is_whitespace() || c.is_control())
}

pub fn parse_device(body: &str) -> Result<DeviceCode, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| BAD_REPLY.to_string())?;
    let text = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let device_code = text("device_code");
    let user_code = text("user_code");
    let verification_uri = text("verification_uri");
    if device_code.is_empty() || device_code.len() > 256 {
        return Err(BAD_REPLY.to_string());
    }
    if user_code.is_empty()
        || user_code.len() > 32
        || !user_code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(BAD_REPLY.to_string());
    }
    if !is_twitch_url(&verification_uri) {
        return Err(BAD_REPLY.to_string());
    }
    Ok(DeviceCode {
        device_code,
        user_code,
        verification_uri,
        expires_in: v["expires_in"].as_u64().unwrap_or(1800).clamp(60, 3600),
        interval: v["interval"].as_u64().unwrap_or(5).clamp(1, 60),
    })
}

/// Сообщение, если Twitch не дал код.
pub fn device_error(status: u16, body: &str) -> String {
    let msg = error_text(body);
    if status == 400 || status == 401 || status == 403 || status == 404 || msg.contains("client") {
        REJECTED_APP.to_string()
    } else {
        "Twitch сейчас не отвечает как нужно. Попробуйте позже.".to_string()
    }
}

/// Текст ошибки из тела ответа Twitch (поле `message` или `error`), в нижнем регистре.
fn error_text(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    v["message"]
        .as_str()
        .or_else(|| v["error"].as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase()
}

/// Новая пара токенов от Twitch.
#[derive(Clone, PartialEq)]
pub struct TokenSet {
    pub access: String,
    pub refresh: String,
}

impl std::fmt::Debug for TokenSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TokenSet(<скрыто>)")
    }
}

pub fn parse_tokens(body: &str) -> Result<TokenSet, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| BAD_REPLY.to_string())?;
    let access = v["access_token"].as_str().unwrap_or("").trim().to_string();
    let refresh = v["refresh_token"].as_str().unwrap_or("").trim().to_string();
    if access.is_empty() || refresh.is_empty() || access.len() > 512 || refresh.len() > 512 {
        return Err(BAD_REPLY.to_string());
    }
    Ok(TokenSet { access, refresh })
}

/// Итог одного опроса «подтвердил ли стример».
#[derive(Debug, PartialEq)]
pub enum Poll {
    Pending,
    SlowDown,
    Expired,
    Denied,
    Done(TokenSet),
    Failed(String),
}

pub fn classify_poll(status: u16, body: &str) -> Poll {
    if (200..300).contains(&status) {
        return match parse_tokens(body) {
            Ok(t) => Poll::Done(t),
            Err(e) => Poll::Failed(e),
        };
    }
    let msg = error_text(body);
    if msg.contains("authorization_pending") {
        Poll::Pending
    } else if msg.contains("slow_down") {
        Poll::SlowDown
    } else if msg.contains("access_denied") {
        Poll::Denied
    } else if msg.contains("expired") || msg.contains("invalid device code") {
        Poll::Expired
    } else if msg.contains("client") {
        Poll::Failed(REJECTED_APP.to_string())
    } else {
        Poll::Failed("Twitch не подтвердил вход. Попробуйте ещё раз.".to_string())
    }
}

/// Итог обновления токена.
#[derive(Debug, PartialEq)]
pub enum RefreshReply {
    Done(TokenSet),
    /// Refresh-токен недействителен (отозван, использован, не использовался 30 дней) — нужен новый вход.
    Revoked,
    /// Что-то временное: вход стирать нельзя.
    Failed,
}

pub fn classify_refresh(status: u16, body: &str) -> RefreshReply {
    if (200..300).contains(&status) {
        return match parse_tokens(body) {
            Ok(t) => RefreshReply::Done(t),
            Err(_) => RefreshReply::Failed,
        };
    }
    if (status == 400 || status == 401) && error_text(body).contains("invalid") {
        RefreshReply::Revoked
    } else {
        RefreshReply::Failed
    }
}

/// Кто вошёл — по данным Twitch (`/validate`).
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    pub user_id: String,
    pub login: String,
    pub client_id: String,
    pub scopes: Vec<String>,
}

pub fn parse_validate(body: &str) -> Result<Identity, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| BAD_REPLY.to_string())?;
    let user_id = v["user_id"].as_str().unwrap_or("").trim().to_string();
    let login = v["login"].as_str().unwrap_or("").trim().to_lowercase();
    let client_id = v["client_id"].as_str().unwrap_or("").trim().to_string();
    let scopes: Vec<String> = v["scopes"]
        .as_array()
        .map(|a| a.iter().filter_map(|s| s.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    let id_ok = !user_id.is_empty() && user_id.len() <= 20 && user_id.chars().all(|c| c.is_ascii_digit());
    let login_ok = !login.is_empty()
        && login.len() <= 25
        && login.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !id_ok || !login_ok {
        return Err(BAD_REPLY.to_string());
    }
    Ok(Identity { user_id, login, client_id, scopes })
}

/// Выданный вход — от нашего приложения и со всеми нужными правами? Иначе — текст проблемы.
pub fn identity_problem(id: &Identity, client_id: &str) -> Option<String> {
    if id.client_id != client_id {
        return Some("Этот вход выдан другому приложению. Выйдите и войдите снова.".to_string());
    }
    if REQUIRED_SCOPES.iter().any(|s| !id.scopes.iter().any(|g| g == s)) {
        return Some("Twitch выдал не все нужные права. Выйдите и войдите снова.".to_string());
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Состояние входа внутри программы
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Flow {
    /// Номер попытки входа: новая попытка, «Отмена» и «Выйти» его увеличивают, старые задачи замолкают.
    gen: u64,
    /// Адрес для кнопки «Открыть Twitch» (хранится только здесь, окну не отдаётся).
    uri: Option<String>,
}

pub struct TwitchAuth {
    store: Box<dyn TokenStore>,
    /// Копия токенов в памяти (чтобы не ходить в хранилище на каждый запрос).
    tokens: Mutex<Option<Tokens>>,
    flow: Mutex<Flow>,
    /// Обновления токена идут по одному.
    refresh_lock: tauri::async_runtime::Mutex<()>,
    closed: AtomicBool,
    /// Приём выкупов за баллы (запускается, когда вход подтверждён).
    pub(super) es: twitch_eventsub::Runtime,
    /// Награды за баллы, полученные от Twitch в этом сеансе (и какими из них управляет программа).
    pub(super) rewards: twitch_rewards::Cache,
}

impl TwitchAuth {
    pub fn new() -> Self {
        Self::with_store(Box::new(SystemStore))
    }

    pub fn with_store(store: Box<dyn TokenStore>) -> Self {
        TwitchAuth {
            store,
            tokens: Mutex::new(None),
            flow: Mutex::new(Flow::default()),
            refresh_lock: tauri::async_runtime::Mutex::new(()),
            closed: AtomicBool::new(false),
            es: twitch_eventsub::Runtime::new(),
            rewards: twitch_rewards::Cache::new(),
        }
    }

    fn lock_tokens(&self) -> MutexGuard<'_, Option<Tokens>> {
        self.tokens.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_flow(&self) -> MutexGuard<'_, Flow> {
        self.flow.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Новая попытка: все прежние фоновые задачи входа перестают считаться актуальными.
    fn begin(&self) -> u64 {
        let mut f = self.lock_flow();
        f.gen += 1;
        f.uri = None;
        f.gen
    }

    fn current(&self, gen: u64) -> bool {
        !self.closed.load(Ordering::SeqCst) && self.lock_flow().gen == gen
    }

    fn set_uri(&self, gen: u64, uri: String) {
        let mut f = self.lock_flow();
        if f.gen == gen {
            f.uri = Some(uri);
        }
    }

    fn uri(&self) -> Option<String> {
        self.lock_flow().uri.clone()
    }

    pub(super) fn has_tokens(&self) -> bool {
        self.lock_tokens().is_some()
    }

    pub(super) fn access(&self) -> Option<String> {
        self.lock_tokens().as_ref().map(|t| t.access.clone())
    }

    /// Токен стримера для запросов к Twitch (этапы 2–3). Наружу — только внутри Rust.
    #[allow(dead_code)]
    pub fn access_token(&self) -> Option<String> {
        self.access()
    }

    /// Останавливает фоновую работу (вызывается из `AppState::shutdown`).
    pub fn shutdown(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.lock_flow().gen += 1;
        self.es.stop();
    }
}

/// Стирает токены и в памяти, и в хранилище Windows.
fn drop_tokens(state: &SharedState) {
    let _ = state.twitch_auth.store.clear();
    *state.twitch_auth.lock_tokens() = None;
    state.twitch_auth.rewards.clear();
    // Черновик наград относился к тому каналу: при выходе (и при отозванном доступе) он не нужен.
    let _ = state.drafts.reset(&state.data_dir);
}

/// Запоминает ник и id, которые вернул Twitch (не секреты), в обычных настройках.
fn remember_identity(state: &SharedState, id: Option<&Identity>) {
    let changed = {
        let mut c = state.lock_conn();
        let user_id = id.map(|i| i.user_id.clone());
        let login = id.map(|i| i.login.clone());
        let changed = c.settings.twitch_user_id != user_id || c.settings.twitch_login != login;
        c.settings.twitch_user_id = user_id;
        c.settings.twitch_login = login;
        changed
    };
    if changed {
        let _ = persist(state);
    }
}

fn saved_login(state: &SharedState) -> Option<String> {
    state.lock_conn().settings.twitch_login.clone()
}

/// Меняет состояние входа и сообщает окну. Если ничего не изменилось — молчит.
fn set_status(app: &AppHandle, state: &SharedState, status: AuthStatus) {
    let changed = {
        let mut c = state.lock_conn();
        if c.twitch_auth == status {
            false
        } else {
            c.twitch_auth = status;
            true
        }
    };
    if changed {
        publish(app, state);
    }
}

fn set_status_if(app: &AppHandle, state: &SharedState, gen: u64, status: AuthStatus) {
    if state.twitch_auth.current(gen) {
        set_status(app, state, status);
    }
}

// ---------------------------------------------------------------------------------------------
// Запросы к Twitch
// ---------------------------------------------------------------------------------------------

enum ValidateReply {
    Ok(Identity),
    Unauthorized,
    Other,
}

async fn call_validate(client: &reqwest::Client, access: &str) -> Result<ValidateReply, String> {
    let r = client
        .get(VALIDATE_URL)
        .header("Authorization", format!("OAuth {}", access))
        .send()
        .await
        .map_err(|e| net_err(&e))?;
    let status = r.status().as_u16();
    if status == 401 {
        return Ok(ValidateReply::Unauthorized);
    }
    if !(200..300).contains(&status) {
        return Ok(ValidateReply::Other);
    }
    let body = r.text().await.map_err(|e| net_err(&e))?;
    Ok(match parse_validate(&body) {
        Ok(id) => ValidateReply::Ok(id),
        Err(_) => ValidateReply::Other,
    })
}

pub enum Refreshed {
    Ok(String),
    Revoked,
    Net(String),
}

/// Обновляет токены. `stale` — access, который только что не подошёл: если за время ожидания очереди
/// его уже обновил другой вызов, повторно refresh-токен не тратим.
pub async fn refresh(state: &SharedState, stale: &str) -> Refreshed {
    let auth = &state.twitch_auth;
    let _one_at_a_time = auth.refresh_lock.lock().await;
    let (refresh_token, current_access) = match auth.lock_tokens().as_ref() {
        Some(t) => (t.refresh.clone(), t.access.clone()),
        None => return Refreshed::Revoked,
    };
    if current_access != stale {
        return Refreshed::Ok(current_access);
    }
    let client = match http_client_secs(15) {
        Ok(c) => c,
        Err(e) => return Refreshed::Net(e),
    };
    let reply = client
        .post(TOKEN_URL)
        .form(&[
            ("client_id", TWITCH_CLIENT_ID),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.as_str()),
        ])
        .send()
        .await;
    let (status, body) = match reply {
        Ok(r) => {
            let s = r.status().as_u16();
            match r.text().await {
                Ok(t) => (s, t),
                Err(e) => return Refreshed::Net(net_err(&e)),
            }
        }
        Err(e) => return Refreshed::Net(net_err(&e)),
    };
    match classify_refresh(status, &body) {
        RefreshReply::Done(set) => {
            let fresh = Tokens { access: set.access.clone(), refresh: set.refresh };
            // Старый refresh-токен уже недействителен, поэтому новую пару кладём в память в любом случае;
            // если хранилище Windows вдруг не приняло запись, на следующем запуске попросит войти снова.
            let _ = auth.store.save(&fresh);
            *auth.lock_tokens() = Some(fresh);
            Refreshed::Ok(set.access)
        }
        RefreshReply::Revoked => {
            drop_tokens(state);
            Refreshed::Revoked
        }
        RefreshReply::Failed => Refreshed::Net("Twitch сейчас не обновил вход. Попробуйте позже.".to_string()),
    }
}

enum Verified {
    Yes(Identity),
    Revoked,
    Offline(String),
    Failed(String),
}

/// Проверяет вход у Twitch (`/validate`); если токен просрочен — обновляет и проверяет ещё раз.
async fn verify(state: &SharedState) -> Verified {
    let Some(access) = state.twitch_auth.access() else {
        return Verified::Revoked;
    };
    let client = match http_client_secs(15) {
        Ok(c) => c,
        Err(e) => return Verified::Failed(e),
    };
    let first = match call_validate(&client, &access).await {
        Ok(r) => r,
        Err(e) => return Verified::Offline(e),
    };
    let reply = match first {
        ValidateReply::Unauthorized => match refresh(state, &access).await {
            Refreshed::Revoked => return Verified::Revoked,
            Refreshed::Net(e) => return Verified::Offline(e),
            Refreshed::Ok(new_access) => match call_validate(&client, &new_access).await {
                Ok(r) => r,
                Err(e) => return Verified::Offline(e),
            },
        },
        other => other,
    };
    match reply {
        ValidateReply::Ok(id) => match identity_problem(&id, TWITCH_CLIENT_ID) {
            None => Verified::Yes(id),
            Some(problem) => Verified::Failed(problem),
        },
        ValidateReply::Unauthorized => Verified::Revoked,
        ValidateReply::Other => Verified::Failed("Twitch сейчас не подтвердил вход. Попробуйте позже.".to_string()),
    }
}

/// Проверка входа «прямо сейчас» из других модулей (например, когда Twitch отозвал подписку).
pub(super) async fn check_now(app: AppHandle, state: SharedState) {
    let v = verify(&state).await;
    apply(&app, &state, v, false);
}

/// Переводит результат проверки в состояние для окна. `quiet` — фоновая проверка раз в час:
/// о временных неполадках сети она молчит.
fn apply(app: &AppHandle, state: &SharedState, v: Verified, quiet: bool) {
    match v {
        Verified::Yes(id) => {
            remember_identity(state, Some(&id));
            set_status(app, state, AuthStatus::signed_in(id.login));
            twitch_eventsub::ensure(app, state);
        }
        Verified::Revoked => {
            let login = saved_login(state);
            drop_tokens(state);
            twitch_eventsub::stop(app, state);
            set_status(app, state, AuthStatus::relogin(login));
        }
        Verified::Offline(m) | Verified::Failed(m) => {
            if !quiet {
                set_status(app, state, AuthStatus::offline(saved_login(state), m));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Вход
// ---------------------------------------------------------------------------------------------

async fn poll_loop(app: AppHandle, state: SharedState, gen: u64, dev: DeviceCode) {
    let client = match http_client_secs(15) {
        Ok(c) => c,
        Err(e) => {
            set_status_if(&app, &state, gen, AuthStatus::error(&e));
            return;
        }
    };
    let scopes = scopes_string();
    let started = Instant::now();
    let lifetime = Duration::from_secs(dev.expires_in);
    let mut interval = dev.interval;
    loop {
        tokio::time::sleep(Duration::from_secs(interval)).await;
        if !state.twitch_auth.current(gen) {
            return;
        }
        if started.elapsed() >= lifetime {
            set_status_if(
                &app,
                &state,
                gen,
                AuthStatus::error("Код истёк. Нажмите «Войти», чтобы получить новый."),
            );
            return;
        }
        let reply = client
            .post(TOKEN_URL)
            .form(&[
                ("client_id", TWITCH_CLIENT_ID),
                ("scopes", scopes.as_str()),
                ("scope", scopes.as_str()),
                ("device_code", dev.device_code.as_str()),
                ("grant_type", GRANT_DEVICE),
            ])
            .send()
            .await;
        let (status, body) = match reply {
            Ok(r) => {
                let s = r.status().as_u16();
                match r.text().await {
                    Ok(t) => (s, t),
                    Err(_) => continue,
                }
            }
            // Сеть мигнула — спокойно спрашиваем дальше, пока код не истечёт.
            Err(_) => continue,
        };
        match classify_poll(status, &body) {
            Poll::Pending => {}
            Poll::SlowDown => interval = (interval + 5).min(60),
            Poll::Expired => {
                set_status_if(
                    &app,
                    &state,
                    gen,
                    AuthStatus::error("Код истёк. Нажмите «Войти», чтобы получить новый."),
                );
                return;
            }
            Poll::Denied => {
                set_status_if(
                    &app,
                    &state,
                    gen,
                    AuthStatus::error("Вы отклонили доступ на странице Twitch. Нажмите «Войти», чтобы попробовать снова."),
                );
                return;
            }
            Poll::Failed(m) => {
                set_status_if(&app, &state, gen, AuthStatus::error(&m));
                return;
            }
            Poll::Done(set) => {
                finish_login(&app, &state, gen, set).await;
                return;
            }
        }
    }
}

async fn finish_login(app: &AppHandle, state: &SharedState, gen: u64, set: TokenSet) {
    if !state.twitch_auth.current(gen) {
        return;
    }
    let tokens = Tokens { access: set.access, refresh: set.refresh };
    if let Err(e) = state.twitch_auth.store.save(&tokens) {
        set_status_if(app, state, gen, AuthStatus::error(&e));
        return;
    }
    *state.twitch_auth.lock_tokens() = Some(tokens);
    set_status_if(app, state, gen, AuthStatus::checking(None));
    let v = verify(state).await;
    if !state.twitch_auth.current(gen) {
        return;
    }
    if let Verified::Revoked = v {
        drop_tokens(state);
        set_status(app, state, AuthStatus::error("Twitch не принял выданный вход. Попробуйте ещё раз."));
    } else {
        // Канал для чата подставляем только сразу после нового входа (не при каждой часовой проверке),
        // иначе «Выйти» в карточке чата отменялось бы само.
        let fresh_login = match &v {
            Verified::Yes(id) => Some(id.login.clone()),
            _ => None,
        };
        apply(app, state, v, false);
        if let Some(login) = fresh_login {
            super::autofill_chat_channel(app, state, &login);
        }
    }
}

/// Кнопка «Войти»: просит у Twitch код и запускает ожидание подтверждения.
#[tauri::command]
pub async fn twitch_login_start(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<ConnectionsView, String> {
    let shared: SharedState = state.inner().clone();
    if !client_id_ok(TWITCH_CLIENT_ID) {
        return Err("Вход через Twitch ещё не настроен: в программу не вписан Client ID приложения.".to_string());
    }
    if shared.twitch_auth.has_tokens() {
        return Err("Вы уже вошли в Twitch. Сначала нажмите «Выйти».".to_string());
    }
    let gen = shared.twitch_auth.begin();
    set_status(&app, &shared, AuthStatus::requesting());

    let client = http_client_secs(15)?;
    let scopes = scopes_string();
    let reply = client
        .post(DEVICE_URL)
        .form(&[("client_id", TWITCH_CLIENT_ID), ("scopes", scopes.as_str())])
        .send()
        .await;
    let (status, body) = match reply {
        Ok(r) => {
            let s = r.status().as_u16();
            match r.text().await {
                Ok(t) => (s, t),
                Err(e) => {
                    set_status_if(&app, &shared, gen, AuthStatus::error(&net_err(&e)));
                    return Ok(publish(&app, &shared));
                }
            }
        }
        Err(e) => {
            set_status_if(&app, &shared, gen, AuthStatus::error(&net_err(&e)));
            return Ok(publish(&app, &shared));
        }
    };
    let dev = if (200..300).contains(&status) {
        parse_device(&body)
    } else {
        Err(device_error(status, &body))
    };
    match dev {
        Err(m) => {
            set_status_if(&app, &shared, gen, AuthStatus::error(&m));
        }
        Ok(dev) => {
            if shared.twitch_auth.current(gen) {
                shared.twitch_auth.set_uri(gen, dev.verification_uri.clone());
                let until = now_ms() + dev.expires_in * 1000;
                set_status(&app, &shared, AuthStatus::waiting(&dev.user_code, until));
                let (app2, st2) = (app.clone(), shared.clone());
                tauri::async_runtime::spawn(async move { poll_loop(app2, st2, gen, dev).await });
            }
        }
    }
    Ok(publish(&app, &shared))
}

/// Кнопка «Отмена» во время ожидания подтверждения.
#[tauri::command]
pub fn twitch_login_cancel(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<ConnectionsView, String> {
    let shared: SharedState = state.inner().clone();
    let st = shared.lock_conn().twitch_auth.state;
    if st == "waiting" || st == "requesting" {
        shared.twitch_auth.begin();
        set_status(&app, &shared, AuthStatus::out());
    }
    Ok(publish(&app, &shared))
}

/// Кнопка «Открыть Twitch»: открывает в системном браузере страницу подтверждения.
/// Адрес берётся из того, что прислал Twitch и что хранит Rust; из окна адрес не принимается.
#[tauri::command]
pub fn twitch_login_open(state: State<'_, SharedState>) -> Result<(), String> {
    let uri = state.twitch_auth.uri().ok_or("Сначала нажмите «Войти».")?;
    if !is_twitch_url(&uri) {
        return Err("Не удалось открыть страницу Twitch.".to_string());
    }
    open_in_browser(&uri)
}

fn open_in_browser(url: &str) -> Result<(), String> {
    use std::process::Command;
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        // Без оболочки и без окна консоли: адрес передаётся одним аргументом.
        Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).creation_flags(0x0800_0000).spawn()
    };
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(url).spawn();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let result = Command::new("xdg-open").arg(url).spawn();
    result
        .map(|_| ())
        .map_err(|_| "Не удалось открыть браузер. Откройте twitch.tv/activate вручную и введите код.".to_string())
}

/// Кнопка «Повторить» (нет сети при проверке входа).
#[tauri::command]
pub async fn twitch_auth_recheck(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<ConnectionsView, String> {
    let shared: SharedState = state.inner().clone();
    if !shared.twitch_auth.has_tokens() {
        return Ok(publish(&app, &shared));
    }
    set_status(&app, &shared, AuthStatus::checking(saved_login(&shared)));
    let v = verify(&shared).await;
    apply(&app, &shared, v, false);
    Ok(publish(&app, &shared))
}

/// Кнопка «Выйти»: токены удаляются у нас, затем отзываются на стороне Twitch.
#[tauri::command]
pub async fn twitch_logout(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<ConnectionsView, String> {
    let shared: SharedState = state.inner().clone();
    let auth = &shared.twitch_auth;
    auth.begin(); // прерывает вход, который мог идти в этот момент
    let tokens = auth.lock_tokens().clone();
    auth.store.clear()?; // не смогли удалить — не говорим, что вышли
    *auth.lock_tokens() = None;
    auth.rewards.clear();
    let _ = shared.drafts.reset(&shared.data_dir); // черновик прежнего канала не оставляем
    remember_identity(&shared, None);
    twitch_eventsub::stop(&app, &shared);
    set_status(&app, &shared, AuthStatus::out());

    if let Some(t) = tokens {
        if !revoke(&t.access).await {
            set_status(
                &app,
                &shared,
                AuthStatus::out_with(
                    "Вы вышли, но Twitch не подтвердил отзыв доступа (нет интернета?). \
                     Полностью отключить программу можно на twitch.tv/settings/connections.",
                ),
            );
        }
    }
    Ok(publish(&app, &shared))
}

/// Отзывает access-токен на стороне Twitch. `true` — отозван (или уже недействителен).
async fn revoke(access: &str) -> bool {
    let Ok(client) = http_client_secs(10) else {
        return false;
    };
    match client
        .post(REVOKE_URL)
        .form(&[("client_id", TWITCH_CLIENT_ID), ("token", access)])
        .send()
        .await
    {
        // 200 — отозван; 400 «Invalid token» — он и так уже не действовал.
        Ok(r) => matches!(r.status().as_u16(), 200 | 400),
        Err(_) => false,
    }
}

// ---------------------------------------------------------------------------------------------
// Запуск программы и проверка раз в час
// ---------------------------------------------------------------------------------------------

pub fn spawn_startup(app: AppHandle, state: SharedState) {
    let (app2, st2) = (app.clone(), state.clone());
    tauri::async_runtime::spawn(async move { startup(&app2, &st2).await });
    tauri::async_runtime::spawn(async move { hourly_check(app, state).await });
}

async fn startup(app: &AppHandle, state: &SharedState) {
    match state.twitch_auth.store.load() {
        Ok(Some(t)) => {
            *state.twitch_auth.lock_tokens() = Some(t);
            set_status(app, state, AuthStatus::checking(saved_login(state)));
            let v = verify(state).await;
            apply(app, state, v, false);
        }
        Ok(None) => {
            // Записи в хранилище нет (например, удалили вручную) — прежнего ника тоже не должно остаться.
            remember_identity(state, None);
            set_status(app, state, AuthStatus::out());
        }
        Err(m) => set_status(app, state, AuthStatus::error(&m)),
    }
}

/// Одна задача на всю жизнь программы: раз в ~час проверяет токен, если стример вошёл.
async fn hourly_check(app: AppHandle, state: SharedState) {
    loop {
        tokio::time::sleep(VALIDATE_EVERY).await;
        if state.twitch_auth.closed.load(Ordering::SeqCst) {
            return;
        }
        let signed_in = state.lock_conn().twitch_auth.state == "in";
        if signed_in && state.twitch_auth.has_tokens() {
            let v = verify(&state).await;
            apply(&app, &state, v, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE_OK: &str = r#"{"device_code":"dev-SECRET-code","expires_in":1800,"interval":5,
        "user_code":"ABCDEFGH","verification_uri":"https://www.twitch.tv/activate?public=true&device-code=ABCDEFGH"}"#;

    #[test]
    fn client_id_placeholder_is_rejected() {
        assert!(!client_id_ok("ВСТАВЬТЕ_CLIENT_ID_СЮДА"));
        assert!(!client_id_ok(""));
        assert!(client_id_ok("hof5gwx0su6owfnys0yan9c87zr6t"));
    }

    #[test]
    fn only_minimal_scopes_are_requested() {
        assert_eq!(scopes_string(), "channel:read:redemptions channel:manage:redemptions moderator:read:followers user:write:chat");
        assert!(REQUIRED_SCOPES.iter().all(|r| SCOPES.contains(r)), "обязательные права — часть запрошенных");
    }

    #[test]
    fn device_reply_is_parsed_and_clamped() {
        let d = parse_device(DEVICE_OK).unwrap();
        assert_eq!(d.user_code, "ABCDEFGH");
        assert_eq!(d.interval, 5);
        assert_eq!(d.expires_in, 1800);
        let weird = DEVICE_OK.replace("1800", "99999999").replace("\"interval\":5", "\"interval\":0");
        let d = parse_device(&weird).unwrap();
        assert_eq!(d.expires_in, 3600);
        assert_eq!(d.interval, 1);
    }

    #[test]
    fn device_reply_with_foreign_link_or_junk_is_refused() {
        let evil = DEVICE_OK.replace("https://www.twitch.tv/", "https://www.twitch.tv.evil.example/");
        assert!(parse_device(&evil).is_err());
        let http = DEVICE_OK.replace("https://", "http://");
        assert!(parse_device(&http).is_err());
        assert!(parse_device("не json").is_err());
        assert!(parse_device(r#"{"device_code":"x"}"#).is_err());
        assert!(!is_twitch_url("https://www.twitch.tv/a b"));
        assert!(is_twitch_url("https://www.twitch.tv/activate?x=1"));
    }

    #[test]
    fn poll_outcomes() {
        assert_eq!(classify_poll(400, r#"{"status":400,"message":"authorization_pending"}"#), Poll::Pending);
        assert_eq!(classify_poll(400, r#"{"error":"slow_down"}"#), Poll::SlowDown);
        assert_eq!(classify_poll(400, r#"{"error":"access_denied"}"#), Poll::Denied);
        assert_eq!(classify_poll(400, r#"{"status":400,"message":"invalid device code"}"#), Poll::Expired);
        assert_eq!(classify_poll(400, r#"{"error":"expired_token"}"#), Poll::Expired);
        match classify_poll(400, r#"{"message":"invalid client"}"#) {
            Poll::Failed(m) => assert!(m.contains("Public")),
            other => panic!("ожидали Failed, получили {:?}", other),
        }
        let ok = r#"{"access_token":"a1","refresh_token":"r1","expires_in":14000,"scope":["x"],"token_type":"bearer"}"#;
        assert_eq!(
            classify_poll(200, ok),
            Poll::Done(TokenSet { access: "a1".to_string(), refresh: "r1".to_string() })
        );
        assert!(matches!(classify_poll(200, r#"{"access_token":"a1"}"#), Poll::Failed(_)));
    }

    #[test]
    fn refresh_outcomes_keep_login_on_temporary_trouble() {
        assert_eq!(classify_refresh(400, r#"{"status":400,"message":"Invalid refresh token"}"#), RefreshReply::Revoked);
        assert_eq!(classify_refresh(401, r#"{"message":"invalid"}"#), RefreshReply::Revoked);
        assert_eq!(classify_refresh(500, "oops"), RefreshReply::Failed);
        assert_eq!(classify_refresh(503, r#"{"message":"invalid"}"#), RefreshReply::Failed);
        assert_eq!(classify_refresh(200, "не json"), RefreshReply::Failed);
        let ok = r#"{"access_token":"a2","refresh_token":"r2","scope":[],"token_type":"bearer"}"#;
        assert!(matches!(classify_refresh(200, ok), RefreshReply::Done(_)));
    }

    #[test]
    fn validate_takes_identity_from_twitch_reply() {
        let body = r#"{"client_id":"cid","login":"FoxStreamer","scopes":["channel:read:redemptions","channel:manage:redemptions"],"user_id":"12345","expires_in":5000}"#;
        let id = parse_validate(body).unwrap();
        assert_eq!(id.login, "foxstreamer");
        assert_eq!(id.user_id, "12345");
        assert_eq!(identity_problem(&id, "cid"), None);
        assert!(identity_problem(&id, "other").is_some());
        let few = body.replace("\"channel:manage:redemptions\"", "\"chat:read\"");
        assert!(identity_problem(&parse_validate(&few).unwrap(), "cid").is_some());
        assert!(parse_validate(r#"{"login":"a","user_id":"x1"}"#).is_err());
        assert!(parse_validate(r#"{"login":"a b","user_id":"1"}"#).is_err());
    }

    #[test]
    fn status_sent_to_window_has_no_secrets() {
        let dev = parse_device(DEVICE_OK).unwrap();
        assert!(!format!("{:?}", dev).contains("SECRET"));
        let shown = serde_json::to_string(&AuthStatus::waiting(&dev.user_code, 1)).unwrap();
        assert!(!shown.contains("SECRET"));
        assert!(shown.contains("ABCDEFGH"));
        assert!(!format!("{:?}", TokenSet { access: "SECRET".into(), refresh: "SECRET".into() }).contains("SECRET"));
    }
}
