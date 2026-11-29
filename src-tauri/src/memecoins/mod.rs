//! Вкладка «Мемкоины»: таблица «награда Twitch → N мемкоинов MemeAlerts» и выдача за баллы.
//!
//! Что делает программа, когда зритель выкупает награду из таблицы (`handle_redemption`, вызывается из
//! `twitch_rewards::on_redemption` ПЕРВЫМ):
//! 1. сценарии раздела «Баллы» и старое «действие награды» для этого выкупа НЕ запускаются (одна награда — один способ обработки);
//! 2. выкуп ставится в очередь, выдачи идут строго по одной с паузой (`PAUSE_MS`), один и тот же выкуп дважды не принимается;
//! 3. `memealerts::grant` ищет зрителя (сначала по отображаемому имени, затем по логину) и выдаёт монеты;
//! 4. итог по правилу `memealerts::engine::settle`: успех → выкуп «выполнен»; не найден или любая ошибка → «отменён» (баллы возвращаются).
//!
//! Нода «Выдать мемкоины» из сценариев (`grant_for_flow`) ставит выдачу в ТУ ЖЕ очередь: выдачи из таблицы и из сценариев
//! идут строго по одной, не параллельно. Выкуп для ноды закрывают сами ноды сценария («Выполнено» / «Вернуть баллы»).
//!
//! Ручная выдача стримером (без выкупа награды): `memecoins_viewers_load` читает из MemeAlerts список зрителей (в память, на диск не пишется),
//! `memecoins_viewer_find` добавляет в него одного зрителя по нику, `memecoins_give` выдаёт выбранным по N мемкоинов КАЖДОМУ. Выдача идёт в фоне,
//! строго по одному зрителю (общий «замок» `gate` с выдачами за выкупы: два запроса к MemeAlerts одновременно не уходят), ход приходит в окно
//! событием `memecoins-run`. Одна ручная выдача за раз.
//!
//! Решает логика в `engine.rs` (без Tauri, с тестами); здесь — файл `memecoin_rules.json`, очередь, запросы и команды окна.
//! Секретов в файле нет: только номера наград и числа монет. Токен MemeAlerts хранится в Credential Manager (`config::Secrets`) и сюда не попадает.
//! MemeAlerts — неофициальный способ (официального API нет), на живом сервисе не проверялся.
pub mod engine;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};

use self::engine::{Admit, FlowPlan, Known, Pipeline, Plan, Redeem, Rules};
use crate::config;
use crate::connections::{twitch_rewards, Status};
use crate::events::{self, RedemptionInfo};
use crate::memealerts;
use crate::memealerts::engine::{self as ma, Failure, Outcome, Settle};
use crate::state::SharedState;

const FILE: &str = "memecoin_rules.json";
/// Пауза между выдачами (выкупы обрабатываются строго по одному, без шквала запросов).
const PAUSE_MS: u64 = 600;
/// Пауза между поиском по имени и по логину одного зрителя.
const RETRY_PAUSE_MS: u64 = 300;

// Предел монет в таблице и предел выдачи в MemeAlerts — одно число (иначе таблица принимала бы то, что выдача отвергнет).
const _: () = assert!(engine::COINS_MAX == ma::COINS_MAX);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// Файл на диске
// ---------------------------------------------------------------------------------------------

fn rules_from_value(raw: &Value) -> Rules {
    let rows: Vec<(String, u64)> = raw
        .get("rules")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|v| {
                    let id = v.get("rewardId")?.as_str()?.to_string();
                    let coins = v.get("coins")?.as_u64()?;
                    Some((id, coins))
                })
                .collect()
        })
        .unwrap_or_default();
    Rules::restore(rows).0
}

fn rules_to_value(rules: &Rules) -> Value {
    json!({ "rules": rules.all().iter().map(|r| json!({ "rewardId": r.reward_id, "coins": r.coins })).collect::<Vec<Value>>() })
}

// ---------------------------------------------------------------------------------------------
// Служба
// ---------------------------------------------------------------------------------------------

/// Выдача, ожидающая своей очереди.
struct Job {
    info: RedemptionInfo,
    coins: u64,
    nicks: Vec<String>,
    /// `None` — выдача по таблице (после неё выкуп закрывает эта вкладка). `Some` — выдача из ноды сценария:
    /// итог отправляется ноде, а выкуп закрывает сценарий.
    reply: Option<tokio::sync::oneshot::Sender<Outcome>>,
}

/// Список зрителей MemeAlerts для ручной выдачи: только в памяти (на диск не пишется), с пределом `LIST_MAX`.
#[derive(Default)]
struct Viewers {
    /// (номер в MemeAlerts, имя)
    list: Vec<(String, String)>,
    loaded_at: Option<u64>,
    truncated: bool,
}

pub struct MemecoinsService {
    rules: Mutex<Rules>,
    pipe: Mutex<Pipeline<Job>>,
    viewers: Mutex<Viewers>,
    run: Mutex<engine::Run>,
    /// Идёт загрузка списка зрителей (вторую не запускаем).
    loading: AtomicBool,
    /// «Очередь к MemeAlerts»: выдача за выкуп и ручная выдача берут её по одной, поэтому два запроса выдачи не идут вместе.
    gate: tokio::sync::Mutex<()>,
}

/// Снимает отметку «список загружается», что бы ни случилось с командой (даже если её будущее выбросят).
struct LoadingGuard<'a>(&'a AtomicBool);

impl<'a> Drop for LoadingGuard<'a> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl MemecoinsService {
    /// Читает `memecoin_rules.json` при старте (нет файла — таблица пуста; повреждённый файл откладывается в сторону).
    pub fn load(dir: &Path) -> MemecoinsService {
        let raw: Value = config::load_json(dir, FILE);
        MemecoinsService {
            rules: Mutex::new(rules_from_value(&raw)),
            pipe: Mutex::new(Pipeline::new()),
            viewers: Mutex::new(Viewers::default()),
            run: Mutex::new(engine::Run::default()),
            loading: AtomicBool::new(false),
            gate: tokio::sync::Mutex::new(()),
        }
    }

    fn lock_rules(&self) -> MutexGuard<'_, Rules> {
        self.rules.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_pipe(&self) -> MutexGuard<'_, Pipeline<Job>> {
        self.pipe.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_viewers(&self) -> MutexGuard<'_, Viewers> {
        self.viewers.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_run(&self) -> MutexGuard<'_, engine::Run> {
        self.run.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run_snapshot(&self) -> engine::Run {
        self.lock_run().clone()
    }

    pub fn snapshot(&self) -> Rules {
        self.lock_rules().clone()
    }

    fn pending(&self) -> usize {
        self.lock_pipe().pending()
    }

    /// Правка копии → запись на диск → замена. Ошибка диска не портит таблицу в памяти.
    fn change<R>(&self, dir: &Path, f: impl FnOnce(&mut Rules) -> Result<R, String>) -> Result<R, String> {
        let mut guard = self.lock_rules();
        let mut work: Rules = (*guard).clone();
        let result = f(&mut work)?;
        if work != *guard {
            config::save_json(dir, FILE, &rules_to_value(&work))?;
            *guard = work;
        }
        Ok(result)
    }

    /// Награду удалили на Twitch из программы: убрать её из таблицы.
    pub fn forget(&self, dir: &Path, reward_id: &str) -> Result<(), String> {
        self.change(dir, |r| {
            r.remove(reward_id);
            Ok(())
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Что видит окно
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowDto {
    pub reward_id: String,
    pub title: String,
    pub cost: Option<u64>,
    pub enabled: bool,
    /// Создана в StreamAssist: только такие награды можно выдавать за мемкоины.
    pub manageable: bool,
    /// Награда есть в списке канала (`false` — её удалили на сайте; строку можно только убрать).
    pub present: bool,
    /// Сколько мемкоинов выдаётся (`None` — награда в таблицу не добавлена).
    pub coins: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemecoinsReply {
    pub rows: Vec<RowDto>,
    /// Список наград канала загружен (без него нельзя ни добавлять, ни узнавать об удалённых наградах).
    pub rewards_loaded: bool,
    pub signed_in: bool,
    /// В программе сохранены токен и ID стримера MemeAlerts.
    pub connected: bool,
    pub status: Status,
    /// Пометка «неофициальный способ…» (один текст на все места интерфейса).
    pub note: &'static str,
    pub max_rules: usize,
    pub coins_max: u64,
    /// Сколько выдач ждёт очереди.
    pub pending: usize,
}

fn reply(state: &SharedState) -> MemecoinsReply {
    let rules = state.memecoins.snapshot();
    let cached = twitch_rewards::cached(state);
    let loaded = cached.is_some();
    let list = cached.unwrap_or_default();
    let mut rows: Vec<RowDto> = list
        .iter()
        .map(|r| RowDto {
            reward_id: r.id.clone(),
            title: r.title.clone(),
            cost: Some(r.cost),
            enabled: r.enabled,
            manageable: r.manageable,
            present: true,
            coins: rules.get(&r.id),
        })
        .collect();
    for rule in rules.all() {
        if !list.iter().any(|r| r.id == rule.reward_id) {
            rows.push(RowDto {
                reward_id: rule.reward_id.clone(),
                title: String::new(),
                cost: None,
                enabled: false,
                manageable: false,
                present: false,
                coins: Some(rule.coins),
            });
        }
    }
    let (connected, status) = {
        let c = state.lock_conn();
        (c.secrets.memealerts_token.is_some() && c.secrets.memealerts_streamer_id.is_some(), c.memealerts.clone())
    };
    MemecoinsReply {
        rows,
        rewards_loaded: loaded,
        signed_in: twitch_rewards::require_login(state).is_ok(),
        connected,
        status,
        note: ma::UNOFFICIAL_NOTE,
        max_rules: engine::MAX_RULES,
        coins_max: engine::COINS_MAX,
        pending: state.memecoins.pending(),
    }
}

// ---------------------------------------------------------------------------------------------
// Выкуп
// ---------------------------------------------------------------------------------------------

fn note(app: &AppHandle, state: &SharedState, line: String) {
    let (item, totals) = state.events.note(line, now_ms());
    events::announce(app, item, totals);
}

/// Пришёл выкуп. `true` — награда есть в таблице мемкоинов: выкуп обрабатывает эта вкладка, а сценарии и «действие награды»
/// для него не запускаются. Дальше всё идёт в фоне (окно и поток EventSub не ждут).
pub fn handle_redemption(app: &AppHandle, state: &SharedState, info: &RedemptionInfo) -> bool {
    if state.memecoins.snapshot().get(&info.reward_id).is_none() {
        return false;
    }
    let (a, s, i) = (app.clone(), state.clone(), info.clone());
    tauri::async_runtime::spawn(async move { intake(a, s, i).await });
    true
}

/// Эту награду ведёт вкладка «Мемкоины»: монеты и закрытие выкупа делает она, а не ноды сценариев.
pub fn owns(state: &SharedState, reward_id: &str) -> bool {
    state.memecoins.snapshot().get(reward_id).is_some()
}

/// Решает, что делать с выкупом, и ставит выдачу в очередь (или сразу закрывает выкуп, если выдать нельзя).
async fn intake(app: AppHandle, state: SharedState, info: RedemptionInfo) {
    let manageable = twitch_rewards::manageable_now(&app, &state, &info.reward_id).await;
    let connected = memealerts::credentials(&state).is_some();
    let rules = state.memecoins.snapshot();
    let red = Redeem {
        id: &info.id,
        reward_id: &info.reward_id,
        title: &info.title,
        status: &info.status,
        user_name: &info.user_name,
        user_login: &info.user_login,
        user_input: &info.user_input,
    };
    match engine::plan(&rules, &red, manageable, connected) {
        Plan::NotMine => {} // награду убрали из таблицы за эти секунды: выкуп остаётся в очереди Twitch
        Plan::Leave(text) => note(&app, &state, text),
        Plan::Fail(text) => {
            note(&app, &state, format!("«{}»: {}", info.title, text));
            let closed = finish(&app, &state, &info, Settle::Canceled).await;
            if let Some(extra) = engine::closing_note(false, &closed) {
                note(&app, &state, extra);
            }
        }
        Plan::Grant { coins, nicks } => {
            let job = Job { info: info.clone(), coins, nicks, reply: None };
            let admitted = state.memecoins.lock_pipe().admit(&info.id, job);
            match admitted {
                Admit::Duplicate => {}
                Admit::Full => note(
                    &app,
                    &state,
                    format!(
                        "Мемкоины: слишком много выдач ждут очереди. Выкуп «{}» от {} остался в очереди Twitch нетронутым.",
                        info.title, info.user_name
                    ),
                ),
                Admit::Queued { start } => {
                    if start {
                        let (a, s) = (app.clone(), state.clone());
                        tauri::async_runtime::spawn(async move { worker(a, s).await });
                    }
                }
            }
        }
    }
}

/// Выдаёт по одному выкупу, пока очередь не опустеет.
async fn worker(app: AppHandle, state: SharedState) {
    loop {
        let job = {
            let mut pipe = state.memecoins.lock_pipe();
            pipe.next()
        };
        let Some(job) = job else { break };
        process(&app, &state, job).await;
        tokio::time::sleep(Duration::from_millis(PAUSE_MS)).await;
    }
}

/// Одна выдача: поиск зрителя, выдача. Из таблицы — выкуп закрывается по правилу `settle`; из сценария — итог уходит ноде.
async fn process(app: &AppHandle, state: &SharedState, job: Job) {
    let Job { info, coins, nicks, reply } = job;
    let outcome = match memealerts::credentials(state) {
        Some((token, streamer_id)) => {
            // общая очередь к MemeAlerts: пока идёт ручная выдача одному зрителю, ждём (и наоборот)
            let _turn = state.memecoins.gate.lock().await;
            grant_any(&token, &streamer_id, &nicks, coins).await
        }
        None => Outcome::Failed(Failure::Invalid(if reply.is_some() {
            "MemeAlerts отключили, пока выдача ждала очереди.".to_string()
        } else {
            "MemeAlerts отключили, пока выкуп ждал очереди. Баллы возвращены.".to_string()
        })),
    };
    let nick = nicks.first().map(String::as_str).unwrap_or("");
    let line = ma::outcome_text(&outcome, nick, coins);
    if let Some(tx) = reply {
        // выдача из сценария: выкуп закроет сам сценарий (его ноды), здесь только лента событий и итог ноде
        note(app, state, format!("«{}»: {}", info.title, line));
        let _ = tx.send(outcome); // нода могла исчезнуть вместе с окном программы: тогда слать некому
        return;
    }
    let granted = matches!(outcome, Outcome::Granted);
    let closed = finish(app, state, &info, ma::settle(&outcome)).await;
    note(app, state, format!("«{}»: {}", info.title, line));
    tell_viewer(app, state, &info, &outcome, nick, coins).await;
    if let Some(extra) = engine::closing_note(granted, &closed) {
        note(app, state, extra);
    }
}

/// Итог для зрителя и стримера: алерт в OBS при успехе и ответ в чат с понятной причиной и подсказкой, что делать.
/// Сбой чата (нет права, нет сети) только пишется в ленту событий и выдачу не трогает.
async fn tell_viewer(app: &AppHandle, state: &SharedState, info: &RedemptionInfo, outcome: &Outcome, nick: &str, coins: u64) {
    let who = if info.user_name.is_empty() { info.user_login.as_str() } else { info.user_name.as_str() };
    let msg = match outcome {
        Outcome::Granted => {
            state.overlay.publish_alert(json!({ "label": "", "title": format!("{}: +{} мемкоинов", who, coins), "text": "", "note": "", "sec": 6 }).to_string());
            format!("@{}, ✅ {} мемкоинов выдано на MemeAlerts (ник: {}).", who, coins, nick)
        }
        Outcome::NotFound => format!(
            "@{}, ❌ тебя нет в MemeAlerts под ником «{}». Один раз зайди на memealerts.com через Twitch, затем выкупи награду снова и впиши свой ник с MemeAlerts в сообщение. Баллы вернулись.",
            who, nick
        ),
        Outcome::Failed(_) => format!("@{}, ❌ мемкоины не выданы из-за сбоя, баллы вернулись. Стример в курсе.", who),
    };
    if let Err(e) = twitch_rewards::say(state, &msg).await {
        note(app, state, e);
    }
}

/// Нода «Выдать мемкоины»: ставит выдачу зрителю этого выкупа в общую очередь и ждёт итог.
/// * `Some(true)` — монеты выданы (выход «выдано»);
/// * `Some(false)` — не выданы, и это точно известно: зритель не найден, MemeAlerts не подключён или ответил ошибкой,
///   выдавать нельзя (выход «не выдано»);
/// * `None` — судьбу выдачи точно сказать нельзя (повторное событие того же выкупа, очередь переполнена, итог потерялся):
///   сценарий здесь заканчивается и выкуп не трогает, чтобы не вернуть баллы за монеты, которые, возможно, выданы.
/// Выкуп эта функция не закрывает. Строки в ленту событий пишет сама (токена в них нет).
pub(crate) async fn grant_for_flow(app: &AppHandle, state: &SharedState, info: &RedemptionInfo, key: String, coins: u64) -> Option<bool> {
    let manageable = twitch_rewards::manageable_now(app, state, &info.reward_id).await;
    let connected = memealerts::credentials(state).is_some();
    let plan = {
        let red = Redeem {
            id: &info.id,
            reward_id: &info.reward_id,
            title: &info.title,
            status: &info.status,
            user_name: &info.user_name,
            user_login: &info.user_login,
            user_input: &info.user_input,
        };
        engine::flow_plan(&red, manageable, connected)
    };
    let nicks = match plan {
        FlowPlan::Skip(text) => {
            note(app, state, text);
            return Some(false);
        }
        FlowPlan::Grant { nicks } => nicks,
    };
    let (tx, rx) = tokio::sync::oneshot::channel::<Outcome>();
    let job = Job { info: info.clone(), coins, nicks, reply: Some(tx) };
    let admitted = state.memecoins.lock_pipe().admit(&key, job);
    match admitted {
        Admit::Duplicate => {
            note(
                app,
                state,
                format!("Мемкоины (сценарий): выдача за выкуп «{}» от {} уже ставилась в очередь; второй раз не выдаём, сценарий остановлен.", info.title, info.user_name),
            );
            return None;
        }
        Admit::Full => {
            note(
                app,
                state,
                format!("Мемкоины (сценарий): слишком много выдач ждут очереди; выкуп «{}» от {} не тронут, сценарий остановлен.", info.title, info.user_name),
            );
            return None;
        }
        Admit::Queued { start } => {
            if start {
                let (a, s) = (app.clone(), state.clone());
                tauri::async_runtime::spawn(async move { worker(a, s).await });
            }
        }
    }
    match rx.await {
        Ok(outcome) => Some(matches!(outcome, Outcome::Granted)),
        Err(_) => {
            note(
                app,
                state,
                format!("Мемкоины (сценарий): итог выдачи за выкуп «{}» от {} потерян; проверьте баланс зрителя в MemeAlerts и закройте выкуп вручную.", info.title, info.user_name),
            );
            None
        }
    }
}

/// Пробует ники по очереди; «не найден» — следующий ник, любой другой итог — конец. Монеты выдаются не больше одного раза:
/// выдача происходит только после успешного поиска, а после неё цикл заканчивается.
async fn grant_any(token: &str, streamer_id: &str, nicks: &[String], coins: u64) -> Outcome {
    let mut last = Outcome::NotFound;
    for (i, nick) in nicks.iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(Duration::from_millis(RETRY_PAUSE_MS)).await;
        }
        match memealerts::grant(token, streamer_id, nick, coins).await {
            Outcome::NotFound => last = Outcome::NotFound,
            other => return other,
        }
    }
    last
}

/// Закрывает выкуп в Twitch: «выполнен» или «отменён» (баллы возвращаются).
async fn finish(app: &AppHandle, state: &SharedState, info: &RedemptionInfo, settle: Settle) -> Result<(), String> {
    let (api, local) = match settle {
        Settle::Fulfilled => ("FULFILLED", "fulfilled"),
        Settle::Canceled => ("CANCELED", "canceled"),
    };
    twitch_rewards::change_status(app, state, &info.id, api, local).await
}

// ---------------------------------------------------------------------------------------------
// Команды для окна
// ---------------------------------------------------------------------------------------------

/// Таблица и всё, что нужно вкладке «Мемкоины». Ничего никуда не отправляет.
#[tauri::command]
pub fn memecoins_get(state: State<'_, SharedState>) -> MemecoinsReply {
    reply(state.inner())
}

/// Выдавать за награду `coins` мемкоинов (новая строка или замена). На Twitch и в MemeAlerts ничего не уходит.
#[tauri::command]
pub fn memecoins_set(state: State<'_, SharedState>, reward_id: String, coins: u64) -> Result<MemecoinsReply, String> {
    let shared: &SharedState = state.inner();
    twitch_rewards::require_login(shared)?;
    let list = twitch_rewards::cached(shared).ok_or_else(|| "Список наград ещё не загружен. Откройте «Подключения → Награды за баллы» или обновите вкладку.".to_string())?;
    let known = list.iter().find(|r| r.id == reward_id).map(|r| Known { manageable: r.manageable });
    shared.memecoins.change(&shared.data_dir, |rules| rules.set(&reward_id, coins, known))?;
    Ok(reply(shared))
}

/// Убрать награду из таблицы (награда на Twitch остаётся, выкупы снова обрабатывают сценарии и «действие награды»).
#[tauri::command]
pub fn memecoins_remove(state: State<'_, SharedState>, reward_id: String) -> Result<MemecoinsReply, String> {
    let shared: &SharedState = state.inner();
    shared.memecoins.change(&shared.data_dir, |rules| {
        rules.remove(&reward_id);
        Ok(())
    })?;
    Ok(reply(shared))
}

// ---------------------------------------------------------------------------------------------
// Ручная выдача стримером
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewerDto {
    pub id: String,
    pub name: String,
}

/// Ход ручной выдачи для окна (то же приходит событием `memecoins-run`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunDto {
    pub running: bool,
    pub total: usize,
    pub done: usize,
    pub granted: usize,
    pub coins: u64,
    pub failed: Vec<String>,
    pub failed_more: usize,
    pub stopped: Option<String>,
}

impl From<&engine::Run> for RunDto {
    fn from(r: &engine::Run) -> RunDto {
        RunDto {
            running: r.running,
            total: r.total,
            done: r.done,
            granted: r.granted,
            coins: r.coins,
            failed: r.failed.clone(),
            failed_more: r.failed_more,
            stopped: r.stopped.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewersReply {
    pub viewers: Vec<ViewerDto>,
    /// Список хоть раз загружали (или в него добавили зрителя по нику).
    pub loaded: bool,
    pub loading: bool,
    /// Когда список загружен последний раз (мс от 1970), `None` — не загружался.
    pub loaded_at: Option<u64>,
    /// Зрителей в MemeAlerts больше, чем программа читает: список неполный.
    pub truncated: bool,
    /// В программе сохранены токен и ID стримера MemeAlerts.
    pub connected: bool,
    pub note: &'static str,
    pub coins_max: u64,
    pub batch_max: usize,
    pub run: RunDto,
}

fn viewers_reply(state: &SharedState) -> ViewersReply {
    let (viewers, loaded_at, truncated) = {
        let v = state.memecoins.lock_viewers();
        let list: Vec<ViewerDto> = v.list.iter().map(|(id, name)| ViewerDto { id: id.clone(), name: name.clone() }).collect();
        (list, v.loaded_at, v.truncated)
    };
    ViewersReply {
        loaded: loaded_at.is_some() || !viewers.is_empty(),
        viewers,
        loading: state.memecoins.loading.load(Ordering::SeqCst),
        loaded_at,
        truncated,
        connected: memealerts::credentials(state).is_some(),
        note: ma::UNOFFICIAL_NOTE,
        coins_max: engine::COINS_MAX,
        batch_max: engine::MANUAL_MAX,
        run: RunDto::from(&state.memecoins.run_snapshot()),
    }
}

fn announce_run(app: &AppHandle, run: &engine::Run) {
    let _ = app.emit_all("memecoins-run", RunDto::from(run));
}

const NOT_CONNECTED: &str = "MemeAlerts не подключён. Подключите его в «Подключениях».";

/// Одна ручная выдача: зрители по одному, пауза между выдачами. Токен берётся заново перед каждой выдачей (отключили — остановка).
async fn run_manual(app: AppHandle, state: SharedState, targets: Vec<(String, String)>, coins: u64) {
    for (i, (id, name)) in targets.iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(Duration::from_millis(PAUSE_MS)).await;
        }
        let creds = memealerts::credentials(&state);
        let outcome = match &creds {
            Some((token, streamer_id)) => {
                let _turn = state.memecoins.gate.lock().await;
                memealerts::grant_to(token, streamer_id, id, coins).await
            }
            None => Outcome::Failed(Failure::Invalid("MemeAlerts отключили, пока шла выдача.".to_string())),
        };
        let stop_why: Option<String> = match &outcome {
            Outcome::Failed(f) if creds.is_none() || ma::stops_batch(f) => Some(f.text()),
            _ => None,
        };
        {
            let mut run = state.memecoins.lock_run();
            match &outcome {
                Outcome::Granted => run.ok(),
                Outcome::NotFound => run.fail(format!("{} — не найден в MemeAlerts", name)),
                Outcome::Failed(f) => run.fail(format!("{} — {}", name, f.text())),
            }
            if let Some(why) = &stop_why {
                run.stop(why.clone());
            }
        }
        announce_run(&app, &state.memecoins.run_snapshot());
        if stop_why.is_some() {
            break;
        }
    }
    let last = {
        let mut run = state.memecoins.lock_run();
        run.finish();
        run.clone()
    };
    announce_run(&app, &last);
    note(&app, &state, engine::run_summary(&last));
    if !last.failed.is_empty() {
        let shown: Vec<&str> = last.failed.iter().take(3).map(String::as_str).collect();
        note(&app, &state, format!("Мемкоины (вручную): не удалось: {}{}", shown.join("; "), if last.failed.len() + last.failed_more > 3 { " и другие." } else { "" }));
    }
}

/// Загруженный список зрителей и ход выдачи. Ничего не отправляет в MemeAlerts (список только из памяти).
#[tauri::command]
pub fn memecoins_viewers_get(state: State<'_, SharedState>) -> ViewersReply {
    viewers_reply(state.inner())
}

/// «Загрузить зрителей»: читает список из MemeAlerts (страницами, с паузами). Монеты не выдаются.
#[tauri::command]
pub async fn memecoins_viewers_load(state: State<'_, SharedState>) -> Result<ViewersReply, String> {
    let shared: SharedState = state.inner().clone();
    let (token, _) = memealerts::credentials(&shared).ok_or_else(|| NOT_CONNECTED.to_string())?;
    if shared.memecoins.loading.swap(true, Ordering::SeqCst) {
        return Err("Список уже загружается.".to_string());
    }
    let _loading = LoadingGuard(&shared.memecoins.loading);
    let (list, truncated) = memealerts::list_supporters(&token).await.map_err(|f| f.text())?;
    {
        let mut v = shared.memecoins.lock_viewers();
        v.list = list.into_iter().map(|s| (s.id, s.name)).collect();
        v.loaded_at = Some(now_ms());
        v.truncated = truncated;
    }
    drop(_loading);
    Ok(viewers_reply(&shared))
}

/// «Найти по нику»: ищет одного зрителя в MemeAlerts и добавляет его в загруженный список (если загрузить весь список нельзя
/// или зрителя в нём нет). Монеты не выдаются.
#[tauri::command]
pub async fn memecoins_viewer_find(state: State<'_, SharedState>, nick: String) -> Result<ViewersReply, String> {
    let shared: SharedState = state.inner().clone();
    let (token, _) = memealerts::credentials(&shared).ok_or_else(|| NOT_CONNECTED.to_string())?;
    let nick = ma::validate_nick(&nick)?;
    let found = memealerts::find_by_nick(&token, &nick).await.map_err(|f| f.text())?;
    match found {
        ma::Lookup::NotFound => Err(format!("Зритель «{}» не найден в MemeAlerts.", nick)),
        ma::Lookup::Found(id) => {
            {
                let mut v = shared.memecoins.lock_viewers();
                engine::add_known(&mut v.list, &id, &nick, ma::LIST_MAX)?;
            }
            Ok(viewers_reply(&shared))
        }
    }
}

/// «Выдать»: выбранным зрителям (номера из загруженного списка) по `coins` мемкоинов каждому. Команда сразу возвращает ответ,
/// сама выдача идёт в фоне; ход приходит событием `memecoins-run`. Идёт другая выдача — отказ.
#[tauri::command]
pub fn memecoins_give(app: AppHandle, state: State<'_, SharedState>, ids: Vec<String>, coins: u64) -> Result<ViewersReply, String> {
    let shared: SharedState = state.inner().clone();
    if memealerts::credentials(&shared).is_none() {
        return Err(NOT_CONNECTED.to_string());
    }
    let targets = {
        let v = shared.memecoins.lock_viewers();
        engine::check_manual(&ids, &v.list, coins)?
    };
    {
        let mut run = shared.memecoins.lock_run();
        if run.running {
            return Err("Выдача уже идёт. Дождитесь её конца.".to_string());
        }
        *run = engine::Run::start(targets.len(), coins);
    }
    announce_run(&app, &shared.memecoins.run_snapshot());
    let (a, s) = (app.clone(), shared.clone());
    tauri::async_runtime::spawn(async move { run_manual(a, s, targets, coins).await });
    Ok(viewers_reply(&shared))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("streamassist-memecoins-test-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rules_survive_a_restart() {
        let dir = temp_dir("restart");
        let svc = MemecoinsService::load(&dir);
        svc.change(&dir, |r| r.set("a-1", 50, Some(Known { manageable: true }))).unwrap();
        svc.change(&dir, |r| r.set("b_2", 500, Some(Known { manageable: true }))).unwrap();
        let again = MemecoinsService::load(&dir);
        assert_eq!(again.snapshot().get("a-1"), Some(50));
        assert_eq!(again.snapshot().get("b_2"), Some(500));
        again.forget(&dir, "a-1").unwrap();
        assert_eq!(MemecoinsService::load(&dir).snapshot().get("a-1"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_change_leaves_table_alone() {
        let dir = temp_dir("fail");
        let svc = MemecoinsService::load(&dir);
        assert!(svc.change(&dir, |r| r.set("a-1", 0, Some(Known { manageable: true }))).is_err());
        assert_eq!(svc.snapshot().len(), 0);
        assert!(!dir.join(FILE).exists()); // отказ ничего не записал
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_file_is_set_aside() {
        let dir = temp_dir("broken");
        std::fs::write(dir.join(FILE), "{ это не json").unwrap();
        let svc = MemecoinsService::load(&dir);
        assert_eq!(svc.snapshot().len(), 0);
        assert!(!dir.join(FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn id_rules_match_the_draft_engine() {
        let (long, too_long) = ("x".repeat(64), "x".repeat(65));
        for s in ["a-1", "ABC_9", "", "a b", "../x", "я", long.as_str(), too_long.as_str()] {
            assert_eq!(engine::id_ok(s), crate::rewards_draft::engine::id_ok(s), "расхождение на {:?}", s);
        }
    }
}
