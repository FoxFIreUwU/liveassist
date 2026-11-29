//! События за баллы канала: Twitch EventSub по WebSocket (этап 2).
//!
//! Работает только пока стример вошёл (`twitch_auth`): вход подтвердился → `ensure` запускает одну
//! фоновую задачу; выход или отзыв доступа → `stop`. Задача:
//!   1. подключается к `wss://eventsub.wss.twitch.tv/ws`, ждёт `session_welcome` (в нём `session_id`);
//!   2. в течение 10 секунд подписывается через Helix на
//!      `channel.channel_points_custom_reward_redemption.add` токеном стримера;
//!   3. слушает: `session_keepalive` (связь жива), `notification` (выкуп), `session_reconnect`
//!      (переход на новый адрес БЕЗ потери подписок — старое соединение закрывается только после
//!      приветствия на новом), `revocation` (Twitch отозвал подписку);
//!   4. при обрыве переподключается с нарастающей паузой (2 → 4 → 8 → 15 → 30 → 60 секунд) и подписывается заново:
//!      события за время обрыва Twitch не повторяет.
//!
//! Тем же соединением приходят новые фоллоу (`channel.follow`, версия 2): нужно право `moderator:read:followers`
//! (стример — модератор своего канала). Подписка на фоллоу НЕ связана с баллами: если у канала нет наград (не
//! аффилиат) или у старого входа нет нового права, второе продолжает работать, а вторая сторона честно
//! показывает причину в окне (`PointsStatus` у баллов и у фоллоу — один и тот же тип).
//!
//! Каждый выкуп превращается в событие приложения (`events::EventItem`, вид `reward`) и уходит окну
//! и оверлею тем же путём, что донат. Один и тот же `id` выкупа второй раз не обрабатывается.
//! Токены сюда не попадают в журнал и в окно: токен берётся из `twitch_auth` только для запроса к Helix.

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

use super::twitch_auth::{self, Refreshed, TWITCH_CLIENT_ID};
use super::twitch_rewards;
use super::{http_client_secs, net_err, publish};
use crate::events::{self, RedemptionInfo};
use crate::state::SharedState;

const WS_URL: &str = "wss://eventsub.wss.twitch.tv/ws?keepalive_timeout_seconds=30";
const WS_HOST_PREFIX: &str = "wss://eventsub.wss.twitch.tv";
const SUB_URL: &str = "https://api.twitch.tv/helix/eventsub/subscriptions";
pub const SUB_TYPE: &str = "channel.channel_points_custom_reward_redemption.add";
pub const FOLLOW_TYPE: &str = "channel.follow";
/// Сколько последних id выкупов помним для защиты от повторов.
pub const SEEN_KEEP: usize = 500;
/// Больше этого одно сообщение от сервера быть не может (обычное — меньше килобайта).
const MAX_FRAME: usize = 256 * 1024;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

// ---------------------------------------------------------------------------------------------
// Что видит окно
// ---------------------------------------------------------------------------------------------

/// Состояния: `off` не работает · `connecting` подключаемся · `on` принимаем выкупы (фоллоу) ·
/// `retry` связь потеряна, переподключаемся · `error` включить не удалось (причина в `message`) ·
/// `relogin` (только у фоллоу) нужно выйти и войти в Twitch заново, чтобы выдать новое право.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointsStatus {
    pub state: &'static str,
    pub message: Option<String>,
}

impl PointsStatus {
    pub fn off() -> Self {
        PointsStatus { state: "off", message: None }
    }
    fn connecting() -> Self {
        PointsStatus { state: "connecting", message: None }
    }
    fn on() -> Self {
        PointsStatus { state: "on", message: None }
    }
    fn retry(secs: u64) -> Self {
        PointsStatus {
            state: "retry",
            message: Some(format!("Связь с Twitch потеряна. Переподключение через {} с.", secs)),
        }
    }
    fn error(message: &str) -> Self {
        PointsStatus { state: "error", message: Some(message.to_string()) }
    }
    /// Для фоллоу: вход выдан до появления права на фоллоу — нужно выйти и войти заново.
    fn relogin() -> Self {
        PointsStatus { state: "relogin", message: Some(FOLLOW_RELOGIN.to_string()) }
    }
}

// ---------------------------------------------------------------------------------------------
// Чистая логика (проверяется без сети)
// ---------------------------------------------------------------------------------------------

/// Пауза перед переподключением по номеру попытки: нарастает и упирается в минуту.
pub fn retry_delay_secs(attempt: u32) -> u64 {
    match attempt {
        0 | 1 => 2,
        2 => 4,
        3 => 8,
        4 => 15,
        5 => 30,
        _ => 60,
    }
}

/// Адрес для `session_reconnect` берём «как есть», но только если он ведёт на сервер Twitch EventSub.
pub fn is_eventsub_url(u: &str) -> bool {
    if u.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    match u.strip_prefix(WS_HOST_PREFIX) {
        Some(rest) => rest.is_empty() || rest.starts_with('/') || rest.starts_with('?'),
        None => false,
    }
}

/// Убирает управляющие символы, обрезает по числу знаков.
fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

/// Одно сообщение EventSub.
#[derive(Debug, PartialEq)]
pub enum Msg {
    Welcome { session_id: String, keepalive: u64 },
    Keepalive,
    Notification { event: Value },
    /// Новый фоллоу (`channel.follow`).
    Follow { event: Value },
    Reconnect { url: String },
    /// Twitch отозвал подписку: `kind` — какую (`SUB_TYPE`, `FOLLOW_TYPE` или пусто), `status` — причина.
    Revocation { status: String, kind: String },
    Other,
}

pub fn parse_message(text: &str) -> Msg {
    let v: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Msg::Other,
    };
    match v["metadata"]["message_type"].as_str().unwrap_or("") {
        "session_welcome" => {
            let id = v["payload"]["session"]["id"].as_str().unwrap_or("");
            if id.is_empty() || id.len() > 200 {
                return Msg::Other;
            }
            Msg::Welcome {
                session_id: id.to_string(),
                keepalive: v["payload"]["session"]["keepalive_timeout_seconds"].as_u64().unwrap_or(10),
            }
        }
        "session_keepalive" => Msg::Keepalive,
        "notification" => match v["metadata"]["subscription_type"].as_str() {
            Some(SUB_TYPE) => Msg::Notification { event: v["payload"]["event"].clone() },
            Some(FOLLOW_TYPE) => Msg::Follow { event: v["payload"]["event"].clone() },
            _ => Msg::Other,
        },
        "session_reconnect" => match v["payload"]["session"]["reconnect_url"].as_str() {
            Some(u) if is_eventsub_url(u) => Msg::Reconnect { url: u.to_string() },
            _ => Msg::Other,
        },
        "revocation" => Msg::Revocation {
            status: v["payload"]["subscription"]["status"].as_str().unwrap_or("").to_string(),
            kind: v["payload"]["subscription"]["type"].as_str().unwrap_or("").to_string(),
        },
        _ => Msg::Other,
    }
}

/// Выкуп из поля `event`. Текст зрителей (ник, комментарий) очищается и обрезается: он показывается в окне.
pub fn parse_redemption(event: &Value) -> Option<RedemptionInfo> {
    let id = event["id"].as_str()?.trim();
    if id.is_empty() || id.len() > 100 {
        return None;
    }
    let reward = &event["reward"];
    let reward_id = reward["id"].as_str()?.trim();
    if reward_id.is_empty() || reward_id.len() > 100 {
        return None;
    }
    let user_login = clean(event["user_login"].as_str().unwrap_or(""), 40);
    let mut user_name = clean(event["user_name"].as_str().unwrap_or(""), 40);
    if user_name.is_empty() {
        user_name = user_login.clone();
    }
    if user_name.is_empty() {
        user_name = "Зритель".to_string();
    }
    let mut title = clean(reward["title"].as_str().unwrap_or(""), 100);
    if title.is_empty() {
        title = "Награда".to_string();
    }
    Some(RedemptionInfo {
        id: id.to_string(),
        reward_id: reward_id.to_string(),
        title,
        cost: reward["cost"].as_u64().unwrap_or(0),
        user_name,
        user_login,
        user_input: clean(event["user_input"].as_str().unwrap_or(""), 200),
        status: clean(event["status"].as_str().unwrap_or(""), 30),
    })
}

/// Новый фоллоу из поля `event`.
#[derive(Debug, Clone, PartialEq)]
pub struct FollowInfo {
    /// Ключ для защиты от повторов: зритель + время фоллоу (отписался и снова подписался — это новый фоллоу).
    pub key: String,
    /// Как показать в ленте (ник, очищенный и обрезанный).
    pub name: String,
}

pub fn parse_follow(event: &Value) -> Option<FollowInfo> {
    let user_id = event["user_id"].as_str()?.trim();
    if user_id.is_empty() || user_id.len() > 100 {
        return None;
    }
    let login = clean(event["user_login"].as_str().unwrap_or(""), 40);
    let mut name = clean(event["user_name"].as_str().unwrap_or(""), 40);
    if name.is_empty() {
        name = login;
    }
    if name.is_empty() {
        name = "Зритель".to_string();
    }
    let at = clean(event["followed_at"].as_str().unwrap_or(""), 40);
    Some(FollowInfo { key: format!("{}|{}", user_id, at), name })
}

/// Ограниченная память о выкупах, которые уже обработаны (`id` второй раз не пропускаем).
pub struct Seen {
    order: VecDeque<String>,
    set: HashSet<String>,
    cap: usize,
}

impl Seen {
    pub fn new(cap: usize) -> Self {
        Seen { order: VecDeque::new(), set: HashSet::new(), cap: cap.max(1) }
    }

    /// `true` — такого id ещё не было (и теперь он запомнен).
    pub fn first_time(&mut self, id: &str) -> bool {
        if self.set.contains(id) {
            return false;
        }
        self.set.insert(id.to_string());
        self.order.push_back(id.to_string());
        while self.order.len() > self.cap {
            if let Some(old) = self.order.pop_front() {
                self.set.remove(&old);
            }
        }
        true
    }
}

/// Что ответил Twitch на создание подписки.
#[derive(Debug, PartialEq)]
pub enum SubErr {
    /// Временная неполадка: пробуем ещё раз с паузой.
    Net(String),
    /// Токен не подошёл и обновить его не вышло: нужен новый вход.
    Unauthorized,
    /// Twitch отказал — повторять бесполезно (причина для стримера).
    Rejected(String),
}

const NO_POINTS: &str = "Не удалось включить события за баллы. Возможно, у канала нет наград за баллы: \
                         они доступны только аффилиатам и партнёрам Twitch.";
const NO_RIGHTS: &str = "Twitch не разрешил подписку на баллы канала. Выйдите и войдите снова.";

pub fn classify_subscribe(status: u16) -> Result<(), SubErr> {
    match status {
        200..=299 | 409 => Ok(()),
        401 => Err(SubErr::Unauthorized),
        403 => Err(SubErr::Rejected(NO_RIGHTS.to_string())),
        400 | 404 => Err(SubErr::Rejected(NO_POINTS.to_string())),
        _ => Err(SubErr::Net("Twitch сейчас не принял подписку.".to_string())),
    }
}

const NO_FOLLOW_RIGHT: &str = "Для счётчика фоллоу нужно новое право Twitch. Выйдите и войдите снова.";
const FOLLOW_RELOGIN: &str = NO_FOLLOW_RIGHT;
const NO_FOLLOW: &str = "Twitch не принял подписку на фоллоу.";

/// Ответ Twitch на подписку `channel.follow`. 403 — у входа нет права `moderator:read:followers`.
pub fn classify_follow(status: u16) -> Result<(), SubErr> {
    match status {
        200..=299 | 409 => Ok(()),
        401 => Err(SubErr::Unauthorized),
        403 => Err(SubErr::Rejected(NO_FOLLOW_RIGHT.to_string())),
        400 | 404 => Err(SubErr::Rejected(NO_FOLLOW.to_string())),
        _ => Err(SubErr::Net("Twitch сейчас не принял подписку.".to_string())),
    }
}

// ---------------------------------------------------------------------------------------------
// Состояние задачи
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Inner {
    /// Номер задачи: `stop` и новый запуск его увеличивают, старые задачи замолкают.
    gen: u64,
    /// Есть ли живая задача для текущего номера.
    active: bool,
}

pub struct Runtime {
    inner: Mutex<Inner>,
    seen: Mutex<Seen>,
    /// Те же защиты от повторов, но для фоллоу (после переподключения Twitch иногда присылает событие дважды).
    seen_follows: Mutex<Seen>,
}

impl Runtime {
    pub fn new() -> Self {
        Runtime {
            inner: Mutex::new(Inner::default()),
            seen: Mutex::new(Seen::new(SEEN_KEEP)),
            seen_follows: Mutex::new(Seen::new(SEEN_KEEP)),
        }
    }

    fn alive(&self, gen: u64) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).gen == gen
    }

    /// Номер новой задачи, если живой ещё нет.
    fn begin_if_idle(&self) -> Option<u64> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.active {
            return None;
        }
        g.gen += 1;
        g.active = true;
        Some(g.gen)
    }

    /// Задача закончилась сама (не по `stop`): позволяем запустить новую.
    fn finish(&self, gen: u64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.gen == gen {
            g.active = false;
        }
    }

    pub fn stop(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.gen += 1;
        g.active = false;
    }

    fn first_time(&self, id: &str) -> bool {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).first_time(id)
    }

    fn first_follow(&self, key: &str) -> bool {
        self.seen_follows.lock().unwrap_or_else(|e| e.into_inner()).first_time(key)
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn set_points(app: &AppHandle, state: &SharedState, status: PointsStatus) {
    let changed = {
        let mut c = state.lock_conn();
        if c.twitch_points == status {
            false
        } else {
            c.twitch_points = status;
            true
        }
    };
    if changed {
        publish(app, state);
    }
}

fn set_follows(app: &AppHandle, state: &SharedState, status: PointsStatus) {
    let changed = {
        let mut c = state.lock_conn();
        if c.twitch_follows == status {
            false
        } else {
            c.twitch_follows = status;
            true
        }
    };
    if changed {
        publish(app, state);
    }
}

fn set_follows_if(app: &AppHandle, state: &SharedState, gen: u64, status: PointsStatus) {
    if state.twitch_auth.es.alive(gen) {
        set_follows(app, state, status);
    }
}

fn set_points_if(app: &AppHandle, state: &SharedState, gen: u64, status: PointsStatus) {
    if state.twitch_auth.es.alive(gen) {
        set_points(app, state, status);
    }
}

/// Вход подтверждён — запустить приём выкупов (если уже идёт, ничего не делает).
pub fn ensure(app: &AppHandle, state: &SharedState) {
    let Some(gen) = state.twitch_auth.es.begin_if_idle() else {
        return;
    };
    set_points(app, state, PointsStatus::connecting());
    set_follows(app, state, PointsStatus::connecting());
    let (app2, st2) = (app.clone(), state.clone());
    tauri::async_runtime::spawn(async move { run(app2, st2, gen).await });
}

/// Выход или отзыв доступа — остановить приём выкупов.
pub fn stop(app: &AppHandle, state: &SharedState) {
    state.twitch_auth.es.stop();
    set_points(app, state, PointsStatus::off());
    set_follows(app, state, PointsStatus::off());
}

// ---------------------------------------------------------------------------------------------
// Сеть
// ---------------------------------------------------------------------------------------------

async fn connect(url: &str) -> Result<Ws, String> {
    let mut cfg = WebSocketConfig::default();
    cfg.max_message_size = Some(MAX_FRAME);
    cfg.max_frame_size = Some(MAX_FRAME);
    match tokio::time::timeout(
        Duration::from_secs(15),
        tokio_tungstenite::connect_async_with_config(url, Some(cfg), false),
    )
    .await
    {
        Ok(Ok((ws, _))) => Ok(ws),
        _ => Err("Нет соединения с Twitch.".to_string()),
    }
}

/// Ждёт `session_welcome` (до 15 секунд).
async fn wait_welcome(ws: &mut Ws) -> Result<(String, u64), String> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("Twitch не прислал приветствие.".to_string());
        }
        match tokio::time::timeout(left, ws.next()).await {
            Err(_) => return Err("Twitch не прислал приветствие.".to_string()),
            Ok(None) | Ok(Some(Err(_))) => return Err("Соединение закрыто.".to_string()),
            Ok(Some(Ok(Message::Text(t)))) => {
                if let Msg::Welcome { session_id, keepalive } = parse_message(&t) {
                    return Ok((session_id, keepalive));
                }
            }
            Ok(Some(Ok(Message::Ping(d)))) => {
                let _ = ws.send(Message::Pong(d)).await;
            }
            Ok(Some(Ok(Message::Close(_)))) => return Err("Соединение закрыто.".to_string()),
            Ok(Some(Ok(_))) => {}
        }
    }
}

async fn post_subscription(client: &reqwest::Client, access: &str, body: &str) -> Result<u16, String> {
    let r = client
        .post(SUB_URL)
        .header("Authorization", format!("Bearer {}", access))
        .header("Client-Id", TWITCH_CLIENT_ID)
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| net_err(&e))?;
    Ok(r.status().as_u16())
}

/// Отправляет тело подписки токеном стримера. Токен просрочен (401) — обновляем и пробуем ещё раз.
/// Возвращает код ответа Twitch; как его понимать — решает вызывающий (`classify_*`).
async fn post_with_refresh(state: &SharedState, body: &str) -> Result<u16, SubErr> {
    let client = http_client_secs(15).map_err(SubErr::Net)?;
    let access = state.twitch_auth.access().ok_or(SubErr::Unauthorized)?;
    let mut status = post_subscription(&client, &access, body).await.map_err(SubErr::Net)?;
    if status == 401 {
        match twitch_auth::refresh(state, &access).await {
            Refreshed::Ok(fresh) => {
                status = post_subscription(&client, &fresh, body).await.map_err(SubErr::Net)?;
            }
            Refreshed::Revoked => return Err(SubErr::Unauthorized),
            Refreshed::Net(m) => return Err(SubErr::Net(m)),
        }
    }
    Ok(status)
}

fn streamer_id(state: &SharedState) -> Result<String, SubErr> {
    state
        .lock_conn()
        .settings
        .twitch_user_id
        .clone()
        .ok_or_else(|| SubErr::Rejected(NO_RIGHTS.to_string()))
}

/// Подписка на выкупы токеном стримера.
async fn subscribe(state: &SharedState, session_id: &str) -> Result<(), SubErr> {
    let user_id = streamer_id(state)?;
    let body = json!({
        "type": SUB_TYPE,
        "version": "1",
        "condition": { "broadcaster_user_id": user_id },
        "transport": { "method": "websocket", "session_id": session_id }
    })
    .to_string();
    classify_subscribe(post_with_refresh(state, &body).await?)
}

/// Подписка на новые фоллоу: версия 2, «модератор» — сам стример.
async fn subscribe_follows(state: &SharedState, session_id: &str) -> Result<(), SubErr> {
    let user_id = streamer_id(state)?;
    let body = json!({
        "type": FOLLOW_TYPE,
        "version": "2",
        "condition": { "broadcaster_user_id": user_id, "moderator_user_id": user_id },
        "transport": { "method": "websocket", "session_id": session_id }
    })
    .to_string();
    classify_follow(post_with_refresh(state, &body).await?)
}

// ---------------------------------------------------------------------------------------------
// Сессия и цикл переподключений
// ---------------------------------------------------------------------------------------------

enum End {
    /// Нас остановили (выход) — ничего не показываем.
    Stopped,
    /// Связь потеряна: подключиться заново и подписаться снова.
    Lost,
    /// Повторять бесполезно (причина показана стримеру).
    Fatal(String),
}

/// Выкуп → событие приложения (журнал + окно + оверлей) с защитой от повторов.
/// После записи в ленту запускается действие награды (алерт в оверлее; трек и лот — пока заглушки).
fn handle_redemption(app: &AppHandle, state: &SharedState, event: &Value) {
    let Some(info) = parse_redemption(event) else {
        return;
    };
    if !state.twitch_auth.es.first_time(&info.id) {
        return;
    }
    let (item, totals) = state.events.redemption(info.clone(), now_ms());
    events::announce(app, item, totals);
    twitch_rewards::on_redemption(app, state, info);
}

/// Новый фоллоу → событие приложения (журнал + счётчик + окно) с защитой от повторов.
fn handle_follow(app: &AppHandle, state: &SharedState, event: &Value) {
    let Some(info) = parse_follow(event) else {
        return;
    };
    if !state.twitch_auth.es.first_follow(&info.key) {
        return;
    }
    let (item, totals) = state.events.follow(&info.name, now_ms());
    events::announce(app, item, totals);
    crate::flows::on_event(app, state, crate::flows::engine::Ev::Follow, &info.name, 1, "");
}

/// Что делать с сообщением-уведомлением (выкуп или фоллоу).
fn dispatch(app: &AppHandle, state: &SharedState, m: Msg) {
    match m {
        Msg::Notification { event } => handle_redemption(app, state, &event),
        Msg::Follow { event } => handle_follow(app, state, &event),
        _ => {}
    }
}

async fn session(app: &AppHandle, state: &SharedState, gen: u64, on_since: &mut Option<Instant>) -> End {
    let mut ws = match connect(WS_URL).await {
        Ok(w) => w,
        Err(_) => return End::Lost,
    };
    let (session_id, keepalive) = match wait_welcome(&mut ws).await {
        Ok(x) => x,
        Err(_) => return End::Lost,
    };
    if !state.twitch_auth.es.alive(gen) {
        let _ = ws.close(None).await;
        return End::Stopped;
    }
    let unauthorized = || {
        // Токен больше не действует: пусть вход проверит себя и покажет «Войдите снова».
        let (a, s) = (app.clone(), state.clone());
        tauri::async_runtime::spawn(async move { twitch_auth::check_now(a, s).await });
        End::Fatal("Twitch не принял вход. Нужно войти снова.".to_string())
    };
    // Баллы и фоллоу независимы: у канала может не быть наград (не аффилиат), а у старого входа — права на фоллоу.
    let mut points_err: Option<String> = None;
    match subscribe(state, &session_id).await {
        Ok(()) => {}
        Err(SubErr::Net(_)) => return End::Lost,
        Err(SubErr::Rejected(m)) => points_err = Some(m),
        Err(SubErr::Unauthorized) => return unauthorized(),
    }
    let follows_ok = match subscribe_follows(state, &session_id).await {
        Ok(()) => {
            set_follows_if(app, state, gen, PointsStatus::on());
            true
        }
        Err(SubErr::Net(_)) => return End::Lost,
        Err(SubErr::Unauthorized) => return unauthorized(),
        Err(SubErr::Rejected(m)) => {
            let st = if m == NO_FOLLOW_RIGHT { PointsStatus::relogin() } else { PointsStatus::error(&m) };
            set_follows_if(app, state, gen, st);
            false
        }
    };
    match &points_err {
        None => set_points_if(app, state, gen, PointsStatus::on()),
        // Баллы недоступны, но фоллоу идут — работаем дальше, а причину по баллам показываем как раньше.
        Some(m) if follows_ok => set_points_if(app, state, gen, PointsStatus::error(m)),
        Some(m) => return End::Fatal(m.clone()),
    }
    *on_since = Some(Instant::now());
    let mut points_on = points_err.is_none();
    let mut follows_on = follows_ok;
    let mut limit = Duration::from_secs(keepalive.max(10) + 5);
    let mut last = Instant::now();
    loop {
        if !state.twitch_auth.es.alive(gen) {
            let _ = ws.close(None).await;
            return End::Stopped;
        }
        // Короткие «срезы» ожидания нужны, чтобы выход из аккаунта обрывал связь сразу, а не через полминуты.
        let msg = match tokio::time::timeout(Duration::from_secs(2), ws.next()).await {
            Err(_) => {
                if last.elapsed() > limit {
                    return End::Lost; // ни события, ни keepalive дольше срока — связь считаем потерянной
                }
                continue;
            }
            Ok(None) | Ok(Some(Err(_))) => return End::Lost,
            Ok(Some(Ok(m))) => m,
        };
        match msg {
            Message::Text(t) => {
                last = Instant::now();
                match parse_message(&t) {
                    m @ (Msg::Notification { .. } | Msg::Follow { .. }) => dispatch(app, state, m),
                    Msg::Reconnect { url } => {
                        // Подписки переезжают сами: старое соединение закрываем только после приветствия на новом.
                        let mut fresh = match connect(&url).await {
                            Ok(w) => w,
                            Err(_) => return End::Lost,
                        };
                        let ka = match wait_welcome(&mut fresh).await {
                            Ok((_, ka)) => ka,
                            Err(_) => return End::Lost,
                        };
                        // Всё, что успело прийти на старое соединение, дочитываем (повторы отсечёт `Seen`).
                        while let Ok(Some(Ok(Message::Text(t)))) =
                            tokio::time::timeout(Duration::from_millis(300), ws.next()).await
                        {
                            dispatch(app, state, parse_message(&t));
                        }
                        let _ = ws.close(None).await;
                        ws = fresh;
                        limit = Duration::from_secs(ka.max(10) + 5);
                        last = Instant::now();
                    }
                    Msg::Revocation { status, kind } => {
                        if status == "authorization_revoked" || status == "user_removed" {
                            let (a, s) = (app.clone(), state.clone());
                            tauri::async_runtime::spawn(async move { twitch_auth::check_now(a, s).await });
                            return End::Fatal("Twitch отозвал доступ. Нужно войти снова.".to_string());
                        }
                        // Отозвана одна из двух подписок: вторая продолжает работать, а причину показываем у той, что отключилась.
                        if kind == FOLLOW_TYPE {
                            follows_on = false;
                            set_follows_if(app, state, gen, PointsStatus::error("Twitch отключил события фоллоу. Попробуйте войти снова."));
                        } else {
                            points_on = false;
                            set_points_if(app, state, gen, PointsStatus::error("Twitch отключил события за баллы. Попробуйте войти снова."));
                        }
                        if !points_on && !follows_on {
                            return End::Fatal("Twitch отключил события. Попробуйте войти снова.".to_string());
                        }
                    }
                    Msg::Welcome { .. } | Msg::Keepalive | Msg::Other => {}
                }
            }
            Message::Ping(d) => {
                let _ = ws.send(Message::Pong(d)).await;
            }
            Message::Close(_) => return End::Lost,
            _ => {}
        }
    }
}

async fn run(app: AppHandle, state: SharedState, gen: u64) {
    let mut attempt: u32 = 0;
    loop {
        if !state.twitch_auth.es.alive(gen) {
            return;
        }
        let mut on_since: Option<Instant> = None;
        let end = session(&app, &state, gen, &mut on_since).await;
        if !state.twitch_auth.es.alive(gen) {
            return; // остановил `stop`, статус уже выставлен им
        }
        // Если связь продержалась минуту, считаем, что это новая «жизнь» и паузу начинаем с малой.
        if on_since.map_or(false, |t| t.elapsed() >= Duration::from_secs(60)) {
            attempt = 0;
        }
        match end {
            End::Stopped => return,
            End::Fatal(m) => {
                set_points_if(&app, &state, gen, PointsStatus::error(&m));
                // Фоллоу остаётся со своей причиной (`relogin` / `error`); если она ещё не выставлена — просто выключаем.
                if matches!(state.lock_conn().twitch_follows.state, "on" | "retry" | "connecting") {
                    set_follows_if(&app, &state, gen, PointsStatus::off());
                }
                state.twitch_auth.es.finish(gen);
                return;
            }
            End::Lost => {
                attempt = attempt.saturating_add(1);
                let wait = retry_delay_secs(attempt);
                set_points_if(&app, &state, gen, PointsStatus::retry(wait));
                set_follows_if(&app, &state, gen, PointsStatus::retry(wait));
                for _ in 0..wait {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if !state.twitch_auth.es.alive(gen) {
                        return;
                    }
                }
                set_points_if(&app, &state, gen, PointsStatus::connecting());
                set_follows_if(&app, &state, gen, PointsStatus::connecting());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WELCOME: &str = r#"{"metadata":{"message_id":"1","message_type":"session_welcome","message_timestamp":"t"},
        "payload":{"session":{"id":"AQoQILE98gtq","status":"connected","keepalive_timeout_seconds":30,"reconnect_url":null}}}"#;

    fn redemption_msg(id: &str) -> String {
        format!(
            r#"{{"metadata":{{"message_id":"m","message_type":"notification","subscription_type":"{}","subscription_version":"1"}},
            "payload":{{"subscription":{{"id":"s"}},"event":{{"id":"{}","broadcaster_user_id":"1","user_id":"2",
            "user_login":"viewer_1","user_name":"Viewer_1","user_input":"привет\u0007 всем","status":"unfulfilled",
            "reward":{{"id":"rw-1","title":"Алерт","cost":500,"prompt":"p"}},"redeemed_at":"t"}}}}}}"#,
            SUB_TYPE, id
        )
    }

    #[test]
    fn welcome_keepalive_and_other_messages() {
        assert_eq!(parse_message(WELCOME), Msg::Welcome { session_id: "AQoQILE98gtq".to_string(), keepalive: 30 });
        assert_eq!(parse_message(r#"{"metadata":{"message_type":"session_keepalive"},"payload":{}}"#), Msg::Keepalive);
        assert_eq!(parse_message("не json"), Msg::Other);
        assert_eq!(parse_message(r#"{"metadata":{"message_type":"что-то новое"}}"#), Msg::Other);
        assert_eq!(parse_message(r#"{"metadata":{"message_type":"session_welcome"},"payload":{"session":{}}}"#), Msg::Other);
    }

    #[test]
    fn reconnect_only_to_twitch_eventsub() {
        let ok = r#"{"metadata":{"message_type":"session_reconnect"},"payload":{"session":{"reconnect_url":"wss://eventsub.wss.twitch.tv?abc=1"}}}"#;
        assert_eq!(parse_message(ok), Msg::Reconnect { url: "wss://eventsub.wss.twitch.tv?abc=1".to_string() });
        let evil = ok.replace("eventsub.wss.twitch.tv?", "eventsub.wss.twitch.tv.evil.example/?");
        assert_eq!(parse_message(&evil), Msg::Other);
        assert!(is_eventsub_url("wss://eventsub.wss.twitch.tv/ws?x=1"));
        assert!(!is_eventsub_url("ws://eventsub.wss.twitch.tv/ws"));
        assert!(!is_eventsub_url("wss://eventsub.wss.twitch.tv/ws x"));
    }

    #[test]
    fn notification_of_other_type_is_ignored() {
        let other = redemption_msg("r1").replace(SUB_TYPE, "channel.raid");
        assert_eq!(parse_message(&other), Msg::Other);
    }

    #[test]
    fn redemption_is_parsed_and_cleaned() {
        let Msg::Notification { event } = parse_message(&redemption_msg("r1")) else {
            panic!("ожидали notification");
        };
        let r = parse_redemption(&event).unwrap();
        assert_eq!(r.id, "r1");
        assert_eq!(r.reward_id, "rw-1");
        assert_eq!(r.title, "Алерт");
        assert_eq!(r.cost, 500);
        assert_eq!(r.user_name, "Viewer_1");
        assert_eq!(r.user_input, "привет всем", "управляющие символы вырезаны");
        assert_eq!(r.status, "unfulfilled");
    }

    #[test]
    fn broken_redemption_is_dropped() {
        assert!(parse_redemption(&json!({})).is_none());
        assert!(parse_redemption(&json!({"id":"","reward":{"id":"x"}})).is_none());
        assert!(parse_redemption(&json!({"id":"a","reward":{}})).is_none());
        let long = "я".repeat(500);
        let r = parse_redemption(&json!({"id":"a","user_input":long,"reward":{"id":"x","title":"t","cost":1}})).unwrap();
        assert_eq!(r.user_input.chars().count(), 200);
        assert_eq!(r.user_name, "Зритель");
    }

    #[test]
    fn revocation_carries_reason() {
        let m = r#"{"metadata":{"message_type":"revocation"},"payload":{"subscription":{"status":"authorization_revoked"}}}"#;
        assert_eq!(
            parse_message(m),
            Msg::Revocation { status: "authorization_revoked".to_string(), kind: String::new() }
        );
        let f = r#"{"metadata":{"message_type":"revocation"},"payload":{"subscription":{"status":"version_removed","type":"channel.follow"}}}"#;
        assert_eq!(
            parse_message(f),
            Msg::Revocation { status: "version_removed".to_string(), kind: FOLLOW_TYPE.to_string() }
        );
    }

    #[test]
    fn same_redemption_is_not_processed_twice_and_memory_is_bounded() {
        let mut s = Seen::new(3);
        assert!(s.first_time("a"));
        assert!(!s.first_time("a"));
        assert!(s.first_time("b") && s.first_time("c") && s.first_time("d"));
        assert!(s.first_time("a"), "самый старый id вытеснен — память ограничена");
        assert!(s.set.len() <= 3 && s.order.len() <= 3);
        let rt = Runtime::new();
        assert!(rt.first_time("x"));
        assert!(!rt.first_time("x"));
    }

    fn follow_msg(user_id: &str, followed_at: &str) -> String {
        format!(
            r#"{{"metadata":{{"message_id":"m","message_type":"notification","subscription_type":"channel.follow","subscription_version":"2"}},
            "payload":{{"subscription":{{"id":"s"}},"event":{{"user_id":"{}","user_login":"new_fan","user_name":"New_Fan\u0007",
            "broadcaster_user_id":"1","broadcaster_user_login":"me","broadcaster_user_name":"Me","followed_at":"{}"}}}}}}"#,
            user_id, followed_at
        )
    }

    #[test]
    fn follow_notification_is_recognized_and_cleaned() {
        let Msg::Follow { event } = parse_message(&follow_msg("77", "2026-10-26T19:00:00Z")) else {
            panic!("ожидали Follow");
        };
        let f = parse_follow(&event).unwrap();
        assert_eq!(f.name, "New_Fan", "управляющие символы вырезаны");
        assert_eq!(f.key, "77|2026-10-26T19:00:00Z");
        // выкуп с тем же «id» фоллоу не путается
        assert!(matches!(parse_message(&redemption_msg("r1")), Msg::Notification { .. }));
    }

    #[test]
    fn broken_follow_is_dropped_and_name_falls_back() {
        assert!(parse_follow(&json!({})).is_none());
        assert!(parse_follow(&json!({"user_id":""})).is_none());
        assert_eq!(parse_follow(&json!({"user_id":"5","user_login":"fox"})).unwrap().name, "fox");
        assert_eq!(parse_follow(&json!({"user_id":"5"})).unwrap().name, "Зритель");
        let long = "я".repeat(300);
        assert_eq!(parse_follow(&json!({"user_id":"5","user_name":long})).unwrap().name.chars().count(), 40);
    }

    #[test]
    fn same_follow_is_counted_once_but_refollow_counts_again() {
        let rt = Runtime::new();
        let a = parse_follow(&json!({"user_id":"5","user_name":"a","followed_at":"t1"})).unwrap();
        let again = a.clone();
        let refollow = parse_follow(&json!({"user_id":"5","user_name":"a","followed_at":"t2"})).unwrap();
        assert!(rt.first_follow(&a.key));
        assert!(!rt.first_follow(&again.key), "повторная доставка не считается");
        assert!(rt.first_follow(&refollow.key), "отписался и подписался снова — новый фоллоу");
        assert!(rt.first_time(&a.key), "выкупы и фоллоу помнятся раздельно");
    }

    #[test]
    fn follow_subscribe_answers_are_sorted() {
        assert_eq!(classify_follow(202), Ok(()));
        assert_eq!(classify_follow(409), Ok(()));
        assert_eq!(classify_follow(401), Err(SubErr::Unauthorized));
        assert_eq!(classify_follow(403), Err(SubErr::Rejected(NO_FOLLOW_RIGHT.to_string())), "нет права — просим войти заново");
        assert!(matches!(classify_follow(400), Err(SubErr::Rejected(_))));
        assert!(matches!(classify_follow(429), Err(SubErr::Net(_))));
    }

    #[test]
    fn follow_status_relogin_is_plain() {
        let shown = serde_json::to_string(&PointsStatus::relogin()).unwrap();
        assert!(shown.contains("\"state\":\"relogin\"") && shown.contains("войдите"));
    }

    #[test]
    fn retry_pause_grows_and_is_capped() {
        let seq: Vec<u64> = (1..=8).map(retry_delay_secs).collect();
        assert_eq!(seq, vec![2, 4, 8, 15, 30, 60, 60, 60]);
        assert!(seq.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn subscribe_answers_are_sorted() {
        assert_eq!(classify_subscribe(202), Ok(()));
        assert_eq!(classify_subscribe(409), Ok(()));
        assert_eq!(classify_subscribe(401), Err(SubErr::Unauthorized));
        assert!(matches!(classify_subscribe(403), Err(SubErr::Rejected(_))));
        match classify_subscribe(400) {
            Err(SubErr::Rejected(m)) => assert!(m.contains("аффилиат")),
            other => panic!("ожидали Rejected, получили {:?}", other),
        }
        assert!(matches!(classify_subscribe(429), Err(SubErr::Net(_))));
        assert!(matches!(classify_subscribe(503), Err(SubErr::Net(_))));
    }

    #[test]
    fn runtime_starts_one_task_and_restarts_after_stop() {
        let rt = Runtime::new();
        let g1 = rt.begin_if_idle().unwrap();
        assert!(rt.begin_if_idle().is_none(), "вторая задача не запускается");
        assert!(rt.alive(g1));
        rt.stop();
        assert!(!rt.alive(g1));
        let g2 = rt.begin_if_idle().unwrap();
        assert!(g2 > g1);
        rt.finish(g2);
        assert!(rt.begin_if_idle().is_some(), "после самостоятельного завершения можно запустить заново");
    }

    #[test]
    fn status_sent_to_window_is_plain() {
        let shown = serde_json::to_string(&PointsStatus::retry(4)).unwrap();
        assert!(shown.contains("\"state\":\"retry\"") && shown.contains("4 с"));
    }
}
