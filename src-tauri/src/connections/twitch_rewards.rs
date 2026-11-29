//! Награды за баллы канала: список, действия, создание / изменение / удаление, статус выкупа.
//!
//! * Список наград — Helix «Get Custom Reward». Второй запрос с `only_manageable_rewards=true` показывает,
//!   какими наградами может управлять ИМЕННО ЭТО приложение: Twitch разрешает менять статус выкупа
//!   (выполнено / вернуть баллы) только у наград, созданных нашим же Client ID.
//! * Действие награды хранится в настройках (`reward_actions`): `alert` — алерт в оверлее OBS (готово),
//!   `track` добавляет ссылку или название из комментария выкупа в очередь YouTube; `auction` — ставка в аукцион
//!   (событие `auction-bid` окну программы, см. interactive.js).
//! * Чужую награду (создана на сайте Twitch) программа не трогает: показывает подсказку, а не шлёт запрос.
//! * Токен берётся из `twitch_auth` только для запроса; наружу, в окно и в журнал он не попадает.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, State};

use super::twitch_auth::{self, Refreshed, TWITCH_CLIENT_ID};
use super::{http_client_secs, net_err, persist};
use crate::events::{self, points_word, EventItem, RedemptionInfo};
use crate::state::SharedState;

const HELIX: &str = "https://api.twitch.tv/helix/";
/// Действия наград. Заказ трека добавляет выкуп в очередь YouTube.
pub const ACTIONS: [&str; 3] = ["alert", "track", "auction"];
/// Столько привязок хватит любому каналу (у Twitch на канале не больше 50 наград).
const MAX_BINDINGS: usize = 200;
// Правила названия и цены — в одном месте, в ядре черновика (`rewards_draft::engine`).
pub const TITLE_MAX: usize = crate::rewards_draft::engine::TITLE_MAX;
pub const COST_MAX: u64 = crate::rewards_draft::engine::COST_MAX;

const NOT_SIGNED_IN: &str = "Сначала войдите в Twitch.";
const NO_POINTS: &str = "У канала нет наград за баллы: они доступны только аффилиатам и партнёрам Twitch.";
const FOREIGN_REWARD: &str = "Эта награда создана не в StreamAssist, поэтому Twitch не разрешает программе менять статус её выкупов. \
     Закройте выкуп на сайте Twitch (панель управления → награды за баллы → очередь). \
     Чтобы программа могла выполнять выкупы и возвращать баллы, создайте награду кнопкой «Создать награду».";

const FOREIGN_EDIT: &str = "Эта награда создана не в StreamAssist, поэтому Twitch не разрешает программе её менять или удалять. \
     Сделайте это на сайте Twitch.";

pub fn action_ok(a: &str) -> bool {
    ACTIONS.contains(&a)
}

/// Id награды или выкупа (у Twitch это UUID): подставляется в адрес запроса, поэтому проверяется строго.
pub fn id_ok(s: &str) -> bool {
    crate::rewards_draft::engine::id_ok(s)
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// Награды и их память
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Reward {
    pub id: String,
    pub title: String,
    pub cost: u64,
    pub enabled: bool,
    /// Создана этим приложением — можно менять статус выкупов.
    pub manageable: bool,
}

/// Список наград, который программа получила от Twitch в этом сеансе.
pub struct Cache {
    inner: Mutex<(bool, Vec<Reward>)>,
}

impl Cache {
    pub fn new() -> Self {
        Cache { inner: Mutex::new((false, Vec::new())) }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, (bool, Vec<Reward>)> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Забыть всё (выход из аккаунта).
    pub fn clear(&self) {
        *self.lock() = (false, Vec::new());
    }
    fn set(&self, list: Vec<Reward>) {
        *self.lock() = (true, list);
    }
    fn add(&self, reward: Reward) {
        let mut g = self.lock();
        g.1.retain(|r| r.id != reward.id);
        g.1.push(reward);
        g.0 = true;
    }
    /// Меняет в памяти только то, что реально изменили на Twitch.
    fn patch(&self, id: &str, title: Option<&str>, cost: Option<u64>, enabled: Option<bool>) {
        let mut g = self.lock();
        if let Some(r) = g.1.iter_mut().find(|r| r.id == id) {
            if let Some(t) = title {
                r.title = t.to_string();
            }
            if let Some(c) = cost {
                r.cost = c;
            }
            if let Some(e) = enabled {
                r.enabled = e;
            }
        }
    }
    /// Награду удалили на Twitch.
    fn remove(&self, id: &str) {
        self.lock().1.retain(|r| r.id != id);
    }
    fn list(&self) -> Vec<Reward> {
        self.lock().1.clone()
    }
    fn loaded(&self) -> bool {
        self.lock().0
    }
    /// `Some(true)` — наша награда; `Some(false)` — чужая; `None` — такой награды в списке нет.
    pub fn manageable(&self, reward_id: &str) -> Option<bool> {
        self.lock().1.iter().find(|r| r.id == reward_id).map(|r| r.manageable)
    }
}

fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

pub fn parse_rewards(body: &str) -> Result<Vec<Reward>, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "Twitch прислал непонятный ответ. Попробуйте позже.".to_string())?;
    let items = v["data"].as_array().ok_or_else(|| "Twitch прислал непонятный ответ. Попробуйте позже.".to_string())?;
    Ok(items
        .iter()
        .filter_map(|r| {
            let id = r["id"].as_str()?.trim();
            if !id_ok(id) {
                return None;
            }
            let mut title = clean(r["title"].as_str().unwrap_or(""), 100);
            if title.is_empty() {
                title = "Без названия".to_string();
            }
            Some(Reward {
                id: id.to_string(),
                title,
                cost: r["cost"].as_u64().unwrap_or(0),
                enabled: r["is_enabled"].as_bool().unwrap_or(true),
                manageable: false,
            })
        })
        .collect())
}

pub fn mark_manageable(list: &mut [Reward], ids: &HashSet<String>) {
    for r in list.iter_mut() {
        r.manageable = ids.contains(&r.id);
    }
}

// ---------------------------------------------------------------------------------------------
// Запросы к Helix
// ---------------------------------------------------------------------------------------------

pub enum HelixErr {
    /// Нет сети или вход не завершён — готовый текст для стримера.
    Net(String),
    /// Токен не подошёл и обновить его не вышло.
    Unauthorized,
    Status(u16, String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ctx {
    List,
    Create,
    Update,
    Delete,
    Status,
}

/// Текст для стримера по ответу Twitch. Без технических слов.
pub fn explain_status(ctx: Ctx, status: u16, body: &str) -> String {
    let msg: String = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["message"].as_str().map(|s| s.to_lowercase()))
        .unwrap_or_default();
    match (ctx, status) {
        (Ctx::List, 403) | (Ctx::Create, 403) => NO_POINTS.to_string(),
        (Ctx::Status, 403) => FOREIGN_REWARD.to_string(),
        (Ctx::Status, 404) => "Twitch не нашёл этот выкуп: возможно, он уже закрыт.".to_string(),
        (Ctx::Status, 400) => "Twitch не принял изменение: выкуп, скорее всего, уже закрыт.".to_string(),
        (Ctx::Create, 400) if msg.contains("duplicate") => "Награда с таким названием уже есть. Выберите другое название.".to_string(),
        (Ctx::Create, 400) if msg.contains("too_many") || msg.contains("too many") || msg.contains("maximum") => {
            "На канале уже максимальное число наград за баллы.".to_string()
        }
        (Ctx::Create, 400) => "Twitch не принял награду. Проверьте название и цену.".to_string(),
        (Ctx::Update, 403) | (Ctx::Delete, 403) => FOREIGN_EDIT.to_string(),
        (Ctx::Update, 404) | (Ctx::Delete, 404) => "Twitch не нашёл эту награду: возможно, её уже удалили. Обновите список наград.".to_string(),
        (Ctx::Update, 400) if msg.contains("duplicate") => "Название уже занято другой наградой. Выберите другое.".to_string(),
        (Ctx::Update, 400) => "Twitch не принял изменение. Проверьте название и цену.".to_string(),
        (Ctx::Delete, 400) => "Twitch не разрешил удалить эту награду.".to_string(),
        (_, 429) => "Twitch просит немного подождать. Повторите через минуту.".to_string(),
        _ => "Twitch сейчас не ответил как нужно. Попробуйте позже.".to_string(),
    }
}

fn fail(app: &AppHandle, state: &SharedState, e: HelixErr, ctx: Ctx) -> String {
    match e {
        HelixErr::Net(m) => m,
        HelixErr::Unauthorized => {
            // Пусть вход проверит сам себя и покажет «Нужно войти снова».
            let (a, s) = (app.clone(), state.clone());
            tauri::async_runtime::spawn(async move { twitch_auth::check_now(a, s).await });
            "Нужно войти в Twitch снова.".to_string()
        }
        HelixErr::Status(s, b) => explain_status(ctx, s, &b),
    }
}

fn broadcaster(state: &SharedState) -> Result<String, HelixErr> {
    state
        .lock_conn()
        .settings
        .twitch_user_id
        .clone()
        .filter(|u| !u.is_empty() && u.chars().all(|c| c.is_ascii_digit()))
        .ok_or_else(|| HelixErr::Net(NOT_SIGNED_IN.to_string()))
}

async fn send(
    client: &reqwest::Client,
    method: &reqwest::Method,
    url: &str,
    body: &Option<String>,
    access: &str,
) -> Result<(u16, String), String> {
    let mut rb = client
        .request(method.clone(), url)
        .header("Authorization", format!("Bearer {}", access))
        .header("Client-Id", TWITCH_CLIENT_ID);
    if let Some(b) = body {
        rb = rb.header("Content-Type", "application/json").body(b.clone());
    }
    let r = rb.send().await.map_err(|e| net_err(&e))?;
    let status = r.status().as_u16();
    let text = r.text().await.map_err(|e| net_err(&e))?;
    Ok((status, text))
}

/// Запрос к Helix токеном стримера. Токен просрочен (401) — обновляем и повторяем один раз.
async fn helix(
    state: &SharedState,
    method: reqwest::Method,
    path_and_query: &str,
    body: Option<String>,
) -> Result<(u16, String), HelixErr> {
    let url = format!("{}{}", HELIX, path_and_query);
    let client = http_client_secs(15).map_err(HelixErr::Net)?;
    let access = state.twitch_auth.access().ok_or_else(|| HelixErr::Net(NOT_SIGNED_IN.to_string()))?;
    let mut reply = send(&client, &method, &url, &body, &access).await.map_err(HelixErr::Net)?;
    if reply.0 == 401 {
        match twitch_auth::refresh(state, &access).await {
            Refreshed::Ok(fresh) => reply = send(&client, &method, &url, &body, &fresh).await.map_err(HelixErr::Net)?,
            Refreshed::Revoked => return Err(HelixErr::Unauthorized),
            Refreshed::Net(m) => return Err(HelixErr::Net(m)),
        }
        if reply.0 == 401 {
            return Err(HelixErr::Unauthorized);
        }
    }
    Ok(reply)
}

/// Простой GET к Helix токеном стримера для других модулей (аватарки зрителей в чате). Просроченный токен обновляется
/// так же, как у остальных запросов. `None` — вход не выполнен, нет сети или токен отозван (причина здесь не нужна).
pub(crate) async fn helix_get(state: &SharedState, path_and_query: &str) -> Option<(u16, String)> {
    helix(state, reqwest::Method::GET, path_and_query, None).await.ok()
}

/// Написать в чат своего канала от имени стримера (Helix `chat/messages`). Нужно право `user:write:chat`:
/// у входа, сделанного раньше, его нет — тогда понятная ошибка «войдите заново». Сообщение режется до 400 знаков.
pub(crate) async fn say(state: &SharedState, text: &str) -> Result<(), String> {
    let uid = broadcaster(state).map_err(|_| NOT_SIGNED_IN.to_string())?;
    let msg: String = text.chars().filter(|c| !c.is_control()).take(400).collect();
    if msg.trim().is_empty() {
        return Ok(());
    }
    let body = json!({ "broadcaster_id": uid, "sender_id": uid, "message": msg }).to_string();
    match helix(state, reqwest::Method::POST, "chat/messages", Some(body)).await {
        Ok((s, _)) if is_ok(s) => Ok(()),
        Ok((401, _)) | Ok((403, _)) | Err(HelixErr::Unauthorized) => {
            Err("Не удалось написать в чат: войдите в Twitch заново (нужно право писать в чат).".to_string())
        }
        Ok((s, _)) => Err(format!("Не удалось написать в чат (ответ Twitch {}).", s)),
        Err(HelixErr::Net(m)) => Err(m),
        Err(_) => Err("Не удалось написать в чат.".to_string()),
    }
}

fn is_ok(status: u16) -> bool {
    (200..300).contains(&status)
}

async fn fetch_all(state: &SharedState) -> Result<Vec<Reward>, HelixErr> {
    let uid = broadcaster(state)?;
    let (s, b) = helix(state, reqwest::Method::GET, &format!("channel_points/custom_rewards?broadcaster_id={}", uid), None).await?;
    if !is_ok(s) {
        return Err(HelixErr::Status(s, b));
    }
    let mut list = parse_rewards(&b).map_err(HelixErr::Net)?;
    let (s2, b2) = helix(
        state,
        reqwest::Method::GET,
        &format!("channel_points/custom_rewards?broadcaster_id={}&only_manageable_rewards=true", uid),
        None,
    )
    .await?;
    if is_ok(s2) {
        if let Ok(mine) = parse_rewards(&b2) {
            let ids: HashSet<String> = mine.into_iter().map(|r| r.id).collect();
            mark_manageable(&mut list, &ids);
        }
    }
    Ok(list)
}

async fn ensure_loaded(app: &AppHandle, state: &SharedState) -> Result<(), String> {
    if state.twitch_auth.rewards.loaded() {
        return Ok(());
    }
    match fetch_all(state).await {
        Ok(list) => {
            state.twitch_auth.rewards.set(list);
            Ok(())
        }
        Err(e) => Err(fail(app, state, e, Ctx::List)),
    }
}

/// Свежий список наград из Twitch в память программы (перед отправкой черновика, чтобы видеть правки, сделанные на сайте).
pub(crate) async fn refresh(app: &AppHandle, state: &SharedState) -> Result<(), String> {
    match fetch_all(state).await {
        Ok(list) => {
            state.twitch_auth.rewards.set(list);
            Ok(())
        }
        Err(e) => Err(fail(app, state, e, Ctx::List)),
    }
}

// ---------------------------------------------------------------------------------------------
// Что видит окно
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewardView {
    pub id: String,
    pub title: String,
    pub cost: u64,
    pub enabled: bool,
    /// Награда создана в StreamAssist: выкупы можно выполнять и возвращать баллы.
    pub manageable: bool,
    /// `alert` / `track` / `auction` или `None` («без действия»).
    pub action: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RewardsReply {
    pub rewards: Vec<RewardView>,
    pub note: Option<String>,
}

pub(crate) fn reply(state: &SharedState) -> RewardsReply {
    let actions = state.lock_conn().settings.reward_actions.clone();
    let list = state.twitch_auth.rewards.list();
    let note = if list.is_empty() {
        Some("На канале пока нет наград за баллы. Создайте первую кнопкой «Создать награду».".to_string())
    } else {
        None
    };
    RewardsReply {
        rewards: list
            .into_iter()
            .map(|r| RewardView {
                action: actions.get(&r.id).cloned(),
                id: r.id,
                title: r.title,
                cost: r.cost,
                enabled: r.enabled,
                manageable: r.manageable,
            })
            .collect(),
        note,
    }
}

/// Награды канала из памяти программы, без запроса к Twitch. `None` — список в этом сеансе ещё не загружали
/// (или был выход из аккаунта). Нужна черновику наград: ему нельзя трогать `Cache` напрямую.
pub fn cached(state: &SharedState) -> Option<Vec<Reward>> {
    if state.twitch_auth.rewards.loaded() {
        Some(state.twitch_auth.rewards.list())
    } else {
        None
    }
}

/// Награда создана в StreamAssist? Если список наград ещё не загружен, сначала загружает его. `None` — награды нет в списке
/// (или список получить не удалось). Нужна вкладке «Мемкоины»: выдавать монеты можно только за награды, выкуп которых программа умеет закрыть.
pub(crate) async fn manageable_now(app: &AppHandle, state: &SharedState, reward_id: &str) -> Option<bool> {
    if ensure_loaded(app, state).await.is_err() {
        return None;
    }
    state.twitch_auth.rewards.manageable(reward_id)
}

pub(crate) fn require_login(state: &SharedState) -> Result<(), String> {
    if state.twitch_auth.has_tokens() {
        Ok(())
    } else {
        Err(NOT_SIGNED_IN.to_string())
    }
}

// ---------------------------------------------------------------------------------------------
// Команды окна
// ---------------------------------------------------------------------------------------------

/// «Обновить список»: награды канала из Twitch.
#[tauri::command]
pub async fn twitch_rewards_list(app: AppHandle, state: State<'_, SharedState>) -> Result<RewardsReply, String> {
    let shared: SharedState = state.inner().clone();
    require_login(&shared)?;
    match fetch_all(&shared).await {
        Ok(list) => {
            shared.twitch_auth.rewards.set(list);
            Ok(reply(&shared))
        }
        Err(e) => Err(fail(&app, &shared, e, Ctx::List)),
    }
}

/// Выбор действия для награды (`None` или пустая строка — «без действия»).
#[tauri::command]
pub fn twitch_reward_set_action(
    state: State<'_, SharedState>,
    reward_id: String,
    action: Option<String>,
) -> Result<RewardsReply, String> {
    let shared: SharedState = state.inner().clone();
    if !id_ok(&reward_id) {
        return Err("Не удалось определить награду. Обновите список.".to_string());
    }
    let action = action.map(|a| a.trim().to_string()).filter(|a| !a.is_empty() && a != "none");
    if let Some(a) = &action {
        if !action_ok(a) {
            return Err("Такого действия нет.".to_string());
        }
    }
    {
        let mut c = shared.lock_conn();
        match action {
            Some(a) => {
                if !c.settings.reward_actions.contains_key(&reward_id) && c.settings.reward_actions.len() >= MAX_BINDINGS {
                    return Err("Слишком много привязок. Уберите действия у ненужных наград.".to_string());
                }
                c.settings.reward_actions.insert(reward_id, a);
            }
            None => {
                c.settings.reward_actions.remove(&reward_id);
            }
        }
    }
    persist(&shared)?;
    Ok(reply(&shared))
}

/// Проверка названия и цены новой награды. Возвращает очищенное название.
pub fn validate_new_reward(title: &str, cost: u64) -> Result<String, String> {
    crate::rewards_draft::engine::validate_new(title, cost)
}

/// Создаёт награду на Twitch (через Helix: так программа потом сможет менять статус выкупов).
/// Окно этого напрямую не вызывает: награды создаются только отправкой черновика (`rewards_draft::draft_apply`).
pub(crate) async fn create_reward(
    app: &AppHandle,
    state: &SharedState,
    title: &str,
    cost: u64,
    ask_input: bool,
    action: Option<String>,
) -> Result<(), String> {
    require_login(state)?;
    let title = validate_new_reward(title, cost)?;
    let action = action.map(|a| a.trim().to_string()).filter(|a| !a.is_empty() && a != "none");
    if let Some(a) = &action {
        if !action_ok(a) {
            return Err("Такого действия нет.".to_string());
        }
    }
    let uid = broadcaster(state).map_err(|e| fail(app, state, e, Ctx::Create))?;
    let mut body = json!({ "title": title, "cost": cost, "is_enabled": true, "is_user_input_required": ask_input });
    if ask_input {
        body["prompt"] = json!("Напишите комментарий");
    }
    let (s, b) = helix(
        state,
        reqwest::Method::POST,
        &format!("channel_points/custom_rewards?broadcaster_id={}", uid),
        Some(body.to_string()),
    )
    .await
    .map_err(|e| fail(app, state, e, Ctx::Create))?;
    if !is_ok(s) {
        return Err(explain_status(Ctx::Create, s, &b));
    }
    let mut created = parse_rewards(&b)?;
    let Some(mut r) = created.pop() else {
        return Err("Twitch создал награду, но не прислал её. Обновите список.".to_string());
    };
    r.manageable = true; // создана нашим Client ID
    let id = r.id.clone();
    state.twitch_auth.rewards.add(r);
    if let Some(a) = action {
        state.lock_conn().settings.reward_actions.insert(id, a);
        persist(state)?;
    }
    Ok(())
}

/// Меняет награду на Twitch: название, цену и/или включённость. Только награды, созданные этим приложением.
pub(crate) async fn update_reward(
    app: &AppHandle,
    state: &SharedState,
    reward_id: &str,
    title: Option<&str>,
    cost: Option<u64>,
    enabled: Option<bool>,
) -> Result<(), String> {
    require_login(state)?;
    if !id_ok(reward_id) {
        return Err("Не удалось определить награду. Обновите список наград.".to_string());
    }
    ensure_loaded(app, state).await?;
    match state.twitch_auth.rewards.manageable(reward_id) {
        Some(true) => {}
        Some(false) => return Err(FOREIGN_EDIT.to_string()),
        None => return Err("Такой награды нет в списке канала. Обновите список наград.".to_string()),
    }
    let mut body = serde_json::Map::new();
    let clean_title = match title {
        Some(t) => Some(crate::rewards_draft::engine::validate_title(t)?),
        None => None,
    };
    if let Some(t) = &clean_title {
        body.insert("title".to_string(), json!(t));
    }
    if let Some(c) = cost {
        crate::rewards_draft::engine::validate_cost(c)?;
        body.insert("cost".to_string(), json!(c));
    }
    if let Some(e) = enabled {
        body.insert("is_enabled".to_string(), json!(e));
    }
    if body.is_empty() {
        return Err("В правке нет изменений.".to_string());
    }
    let uid = broadcaster(state).map_err(|e| fail(app, state, e, Ctx::Update))?;
    let path = format!("channel_points/custom_rewards?broadcaster_id={}&id={}", uid, reward_id);
    let (s, b) = helix(state, reqwest::Method::PATCH, &path, Some(Value::Object(body).to_string()))
        .await
        .map_err(|e| fail(app, state, e, Ctx::Update))?;
    if !is_ok(s) {
        return Err(explain_status(Ctx::Update, s, &b));
    }
    state.twitch_auth.rewards.patch(reward_id, clean_title.as_deref(), cost, enabled);
    Ok(())
}

/// Удаляет награду на Twitch. Только награды, созданные этим приложением. Привязка действия к ней тоже убирается.
pub(crate) async fn delete_reward(app: &AppHandle, state: &SharedState, reward_id: &str) -> Result<(), String> {
    require_login(state)?;
    if !id_ok(reward_id) {
        return Err("Не удалось определить награду. Обновите список наград.".to_string());
    }
    ensure_loaded(app, state).await?;
    match state.twitch_auth.rewards.manageable(reward_id) {
        Some(true) => {}
        Some(false) => return Err(FOREIGN_EDIT.to_string()),
        None => return Err("Такой награды нет в списке канала. Обновите список наград.".to_string()),
    }
    let uid = broadcaster(state).map_err(|e| fail(app, state, e, Ctx::Delete))?;
    let path = format!("channel_points/custom_rewards?broadcaster_id={}&id={}", uid, reward_id);
    let (s, b) = helix(state, reqwest::Method::DELETE, &path, None)
        .await
        .map_err(|e| fail(app, state, e, Ctx::Delete))?;
    if !is_ok(s) {
        return Err(explain_status(Ctx::Delete, s, &b));
    }
    state.twitch_auth.rewards.remove(reward_id);
    let had_action = state.lock_conn().settings.reward_actions.remove(reward_id).is_some();
    if had_action {
        persist(state)?;
    }
    // Награды больше нет: строка таблицы «Мемкоины» ей не нужна (не удалось записать — строка останется, окно покажет «награды нет на канале»).
    let _ = state.memecoins.forget(&state.data_dir, reward_id);
    Ok(())
}

pub fn status_word(s: &str) -> Option<&'static str> {
    match s {
        "fulfilled" => Some("FULFILLED"),
        "canceled" => Some("CANCELED"),
        _ => None,
    }
}

/// «Выполнено» / «Вернуть баллы» для выкупа.
#[tauri::command]
pub async fn twitch_redemption_status(
    app: AppHandle,
    state: State<'_, SharedState>,
    redemption_id: String,
    status: String,
) -> Result<(), String> {
    let shared: SharedState = state.inner().clone();
    let api = status_word(&status).ok_or_else(|| "Такого статуса нет.".to_string())?;
    require_login(&shared)?;
    change_status(&app, &shared, &redemption_id, api, &status).await
}

/// Меняет статус выкупа в Twitch. Чужую награду не трогает — возвращает подсказку.
pub(crate) async fn change_status(app: &AppHandle, state: &SharedState, redemption_id: &str, api: &str, local: &str) -> Result<(), String> {
    if !id_ok(redemption_id) {
        return Err("Не удалось определить выкуп.".to_string());
    }
    let info = state
        .events
        .find_redemption(redemption_id)
        .ok_or_else(|| "Этого выкупа уже нет в журнале программы. Закройте его на сайте Twitch.".to_string())?;
    if info.status == "fulfilled" || info.status == "canceled" {
        return Err("Этот выкуп уже закрыт.".to_string());
    }
    ensure_loaded(app, state).await?;
    if state.twitch_auth.rewards.manageable(&info.reward_id) != Some(true) || !id_ok(&info.reward_id) {
        return Err(FOREIGN_REWARD.to_string());
    }
    let uid = broadcaster(state).map_err(|e| fail(app, state, e, Ctx::Status))?;
    let path = format!(
        "channel_points/custom_rewards/redemptions?broadcaster_id={}&reward_id={}&id={}",
        uid, info.reward_id, info.id
    );
    let (s, b) = helix(state, reqwest::Method::PATCH, &path, Some(json!({ "status": api }).to_string()))
        .await
        .map_err(|e| fail(app, state, e, Ctx::Status))?;
    if !is_ok(s) {
        return Err(explain_status(Ctx::Status, s, &b));
    }
    state.events.set_redemption_status(redemption_id, local);
    events::announce_status(app, redemption_id, local);
    Ok(())
}

/// Последние выкупы для карточки «Награды за баллы».
#[tauri::command]
pub fn twitch_redemptions_recent(state: State<'_, SharedState>) -> Vec<EventItem> {
    state.events.recent_redemptions(20)
}

/// «Тест алерта»: показывает алерт в оверлее без настоящего выкупа.
#[tauri::command]
pub fn twitch_alert_test(state: State<'_, SharedState>) -> Result<(), String> {
    state.overlay.publish_alert(
        json!({ "label": "Тестовый алерт", "title": "Фоксяндрия Неозможная", "text": "«Награда» · 500 баллов", "note": "" }).to_string(),
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Действия наград
// ---------------------------------------------------------------------------------------------

/// Данные алерта для оверлея. Текст зрителя уже очищен при разборе выкупа; страница дополнительно
/// выводит его только как текст.
pub fn alert_json(info: &RedemptionInfo) -> String {
    json!({
        "label": "Награда за баллы",
        "title": info.user_name,
        "text": format!("«{}» · {} {}", info.title, info.cost, points_word(info.cost)),
        "note": info.user_input,
    })
    .to_string()
}

fn note(app: &AppHandle, state: &SharedState, text: String) {
    let (item, totals) = state.events.note(text, now_ms());
    events::announce(app, item, totals);
}

/// Пришёл выкуп: если у награды выбрано действие — выполнить его.
pub fn on_redemption(app: &AppHandle, state: &SharedState, info: RedemptionInfo) {
    // Награда из таблицы «Мемкоины»: монеты выдаёт и выкуп закрывает вкладка, а сценарии раздела «Баллы» (алерт, звук, картинка…)
    // для неё тоже работают. Их ноды «Выдать мемкоины», «Выполнено» и «Вернуть баллы» у такой награды ничего не делают (см. flows::run).
    let owned = crate::memecoins::handle_redemption(app, state, &info);
    // Есть подходящий сценарий из раздела «Баллы» — работает он, а старое «действие награды» пропускаем (иначе алерт показался бы дважды).
    if crate::flows::on_redemption(app, state, &info) || owned {
        return;
    }
    let action = state.lock_conn().settings.reward_actions.get(&info.reward_id).cloned();
    let Some(action) = action else {
        return; // у награды нет действия: выкуп виден в ленте, больше ничего не происходит
    };
    let (a, s) = (app.clone(), state.clone());
    tauri::async_runtime::spawn(async move { run_action(a, s, info, action).await });
}

async fn run_action(app: AppHandle, state: SharedState, info: RedemptionInfo, action: String) {
    match action.as_str() {
        "alert" => {
            state.overlay.publish_alert(alert_json(&info));
            // Алерт показан — закрываем выкуп в Twitch, но только у наших наград (у чужих Twitch не даст).
            if info.status == "unfulfilled" && state.twitch_auth.rewards.manageable(&info.reward_id).unwrap_or(false) {
                let _ = change_status(&app, &state, &info.id, "FULFILLED", "fulfilled").await;
            }
        }
        "track" => {
            match crate::songreq::on_redemption(&app, &state, &info) {
                Ok(()) => {
                    // Повторная обработка безопасна: redemption_id хранится вместе с треком.
                    if info.status == "unfulfilled" {
                        if state.twitch_auth.rewards.manageable(&info.reward_id).unwrap_or(false) {
                            if let Err(e) = change_status(&app, &state, &info.id, "FULFILLED", "fulfilled").await {
                                note(&app, &state, format!("Трек от {} добавлен в очередь, но Twitch не подтвердил выполнение награды: {}. Повторная обработка не создаст дубль.", info.user_name, e));
                            }
                        } else {
                            note(&app, &state, format!("Трек от {} добавлен в очередь, но эту награду нельзя закрыть из программы. Закройте выкуп вручную на Twitch.", info.user_name));
                        }
                    }
                }
                Err(why) => {
                    // Заказ не принят: у наших наград баллы возвращаем зрителю сразу, иначе они зависают в очереди выкупов.
                    let mut tail = "Выкуп остался в очереди Twitch.".to_string();
                    if info.status == "unfulfilled" && state.twitch_auth.rewards.manageable(&info.reward_id).unwrap_or(false) {
                        tail = match change_status(&app, &state, &info.id, "CANCELED", "canceled").await {
                            Ok(()) => "Баллы возвращены зрителю.".to_string(),
                            Err(e) => format!("Вернуть баллы не получилось: {}", e),
                        };
                    }
                    note(&app, &state, format!("Не удалось добавить заказ трека от {} («{}»): {} {}", info.user_name, info.title, why, tail));
                }
            }
        },
        // Ставка в аукцион: аукцион живёт в окне программы. Ставка = цена награды, номер лота — в комментарии зрителя.
        // Окно принимает ставку и само закрывает выкуп (выполнить или вернуть баллы), если эту награду можно закрыть отсюда.
        "auction" => {
            let close = info.status == "unfulfilled" && state.twitch_auth.rewards.manageable(&info.reward_id).unwrap_or(false);
            let _ = app.emit_all(
                "auction-bid",
                json!({ "id": info.id, "who": info.user_name, "cost": info.cost, "text": info.user_input, "close": close }),
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"{"data":[
        {"id":"aaa-111","title":"Алерт","cost":500,"is_enabled":true,"is_user_input_required":false},
        {"id":"bbb-222","title":"Трек\u0007","cost":1000,"is_enabled":false},
        {"id":"../evil","title":"плохой id","cost":1},
        {"title":"без id","cost":1}]}"#;

    fn info() -> RedemptionInfo {
        RedemptionInfo {
            id: "r1".into(),
            reward_id: "aaa-111".into(),
            title: "Алерт".into(),
            cost: 500,
            user_name: "Viewer".into(),
            user_login: "viewer".into(),
            user_input: "привет \"всем\" <b>".into(),
            status: "unfulfilled".into(),
        }
    }

    #[test]
    fn rewards_are_parsed_and_bad_ids_dropped() {
        let l = parse_rewards(LIST).unwrap();
        assert_eq!(l.len(), 2, "id со слэшами и без id отброшены");
        assert_eq!(l[0], Reward { id: "aaa-111".into(), title: "Алерт".into(), cost: 500, enabled: true, manageable: false });
        assert_eq!(l[1].title, "Трек", "управляющие символы вырезаны");
        assert!(!l[1].enabled);
        assert!(parse_rewards("не json").is_err());
        assert!(parse_rewards(r#"{"x":1}"#).is_err());
    }

    #[test]
    fn manageable_rewards_are_marked() {
        let mut l = parse_rewards(LIST).unwrap();
        mark_manageable(&mut l, &HashSet::from(["bbb-222".to_string()]));
        assert!(!l[0].manageable && l[1].manageable);
        let c = Cache::new();
        assert!(!c.loaded());
        c.set(l);
        assert!(c.loaded());
        assert_eq!(c.manageable("bbb-222"), Some(true));
        assert_eq!(c.manageable("aaa-111"), Some(false));
        assert_eq!(c.manageable("нет"), None);
        c.add(Reward { id: "new-1".into(), title: "н".into(), cost: 1, enabled: true, manageable: true });
        assert_eq!(c.manageable("new-1"), Some(true));
        c.patch("new-1", Some("новое"), Some(7), Some(false));
        let got = c.list().into_iter().find(|r| r.id == "new-1").unwrap();
        assert_eq!((got.title.as_str(), got.cost, got.enabled, got.manageable), ("новое", 7, false, true));
        c.patch("new-1", None, None, None);
        c.patch("нет-такой", Some("x"), None, None);
        c.remove("new-1");
        assert_eq!(c.manageable("new-1"), None);
        c.clear();
        assert!(!c.loaded() && c.list().is_empty());
    }

    #[test]
    fn errors_are_explained_in_plain_words() {
        assert!(explain_status(Ctx::List, 403, "").contains("нет наград за баллы"));
        assert!(explain_status(Ctx::Create, 403, "").contains("аффилиатам"));
        assert!(explain_status(Ctx::Status, 403, "").contains("создана не в StreamAssist"));
        assert!(explain_status(Ctx::Create, 400, r#"{"message":"CREATE_CUSTOM_REWARD_DUPLICATE_REWARD"}"#).contains("уже есть"));
        assert!(explain_status(Ctx::Create, 400, r#"{"message":"CREATE_CUSTOM_REWARD_TOO_MANY_REWARDS"}"#).contains("максимальное"));
        assert!(explain_status(Ctx::Create, 400, "").contains("название и цену"));
        assert!(explain_status(Ctx::Status, 404, "").contains("уже закрыт"));
        assert!(explain_status(Ctx::Update, 403, "").contains("создана не в StreamAssist"));
        assert!(explain_status(Ctx::Delete, 403, "").contains("создана не в StreamAssist"));
        assert!(explain_status(Ctx::Update, 404, "").contains("уже удалили"));
        assert!(explain_status(Ctx::Delete, 404, "").contains("уже удалили"));
        assert!(explain_status(Ctx::Update, 400, r#"{"message":"UPDATE_CUSTOM_REWARD_DUPLICATE_REWARD"}"#).contains("занято"));
        assert!(explain_status(Ctx::Update, 400, "").contains("название и цену"));
        assert!(explain_status(Ctx::Delete, 400, "").contains("не разрешил"));
        assert!(explain_status(Ctx::List, 429, "").contains("подождать"));
        assert!(explain_status(Ctx::List, 500, "").contains("позже"));
        for s in [400, 403, 404, 429, 500] {
            for c in [Ctx::List, Ctx::Create, Ctx::Update, Ctx::Delete, Ctx::Status] {
                let m = explain_status(c, s, r#"{"message":"x"}"#);
                assert!(!m.contains("HTTP") && !m.contains("403") && !m.contains("token"), "без технических слов: {}", m);
            }
        }
    }

    #[test]
    fn new_reward_is_validated() {
        assert_eq!(validate_new_reward("  Алерт \u{7} ", 100).unwrap(), "Алерт");
        assert!(validate_new_reward("", 100).is_err());
        assert!(validate_new_reward(&"я".repeat(46), 100).is_err());
        assert!(validate_new_reward(&"я".repeat(45), 100).is_ok());
        assert!(validate_new_reward("ок", 0).is_err());
        assert!(validate_new_reward("ок", COST_MAX + 1).is_err());
    }

    #[test]
    fn ids_actions_and_statuses_are_strict() {
        assert!(id_ok("92af127c-7326-4483-a52b-b0da0be61c01"));
        assert!(!id_ok("") && !id_ok("a/b") && !id_ok("a b") && !id_ok("a&id=1") && !id_ok(&"a".repeat(65)));
        assert!(action_ok("alert") && action_ok("track") && action_ok("auction"));
        assert!(!action_ok("") && !action_ok("rm -rf") && !action_ok("ALERT"));
        assert_eq!(status_word("fulfilled"), Some("FULFILLED"));
        assert_eq!(status_word("canceled"), Some("CANCELED"));
        assert_eq!(status_word("unfulfilled"), None);
    }

    #[test]
    fn alert_json_is_valid_json_with_escaped_text_and_no_ids() {
        let text = alert_json(&info());
        let v: Value = serde_json::from_str(&text).expect("корректный JSON");
        assert_eq!(v["title"], "Viewer");
        assert_eq!(v["text"], "«Алерт» · 500 баллов");
        assert_eq!(v["note"], "привет \"всем\" <b>", "текст передан как данные, не как разметка");
        assert!(!text.contains("aaa-111") && !text.contains("r1"), "служебные id оверлею не нужны");
    }
}
