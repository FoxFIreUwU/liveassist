//! Черновик действий с наградами Twitch: хранение на диске и команды окна.
//!
//! Любая правка награды (создать, изменить, удалить) сначала попадает сюда. `draft_add`, `draft_remove` и `draft_clear`
//! на Twitch ничего не отправляют; на Twitch уходит только `draft_apply` — по явному подтверждению стримера, по одному
//! пункту с паузой. Всё, что значит каждая правка и как они склеиваются, решает `engine.rs` (без Tauri, с тестами);
//! здесь — файл `draft_rewards.json` и команды.
//!
//! Файл лежит в папке данных. Секретов в нём нет: только названия, цены и id наград.
//! Правка сначала применяется к копии черновика, копия пишется на диск, и только потом заменяет рабочий черновик:
//! если диск не принял запись, окно получает ошибку, а черновик в памяти остаётся прежним.
pub mod engine;
pub mod templates;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, State};

use self::engine::{Base, Change, Draft, Item, Known, Outcome};
use self::templates::{Store as TplStore, Template, TplItem};
use crate::config;
use crate::connections::twitch_rewards::{self, RewardsReply};
use crate::state::SharedState;

const FILE: &str = "draft_rewards.json";
/// Свои группы (шаблоны) наград пользователя. Встроенные в файл не пишутся.
const TPL_FILE: &str = "reward_templates.json";
/// Пауза между запросами к Twitch при отправке (запросы идут строго по очереди, без шквала).
const PAUSE_MS: u64 = 400;
const BUSY: &str = "Идёт отправка на Twitch. Дождитесь её окончания.";

// ---------------------------------------------------------------------------------------------
// Файл на диске
// ---------------------------------------------------------------------------------------------

fn str_of(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(|s| s.to_string())
}

fn base_from(v: &Value) -> Option<Base> {
    let b = v.get("base")?;
    Some(Base { title: str_of(b, "title")?, cost: b.get("cost")?.as_u64()?, enabled: b.get("enabled")?.as_bool()? })
}

fn item_from_value(v: &Value) -> Option<Item> {
    let id = v.get("id")?.as_u64()?;
    match v.get("kind")?.as_str()? {
        "create" => Some(Item {
            id,
            change: Change::Create {
                title: str_of(v, "title")?,
                cost: v.get("cost")?.as_u64()?,
                ask_input: v.get("askInput").and_then(Value::as_bool).unwrap_or(false),
                action: str_of(v, "action"),
            },
            base: None,
        }),
        "update" => Some(Item {
            id,
            change: Change::Update {
                reward_id: str_of(v, "rewardId")?,
                title: str_of(v, "title"),
                cost: v.get("cost").and_then(Value::as_u64),
                enabled: v.get("enabled").and_then(Value::as_bool),
            },
            base: Some(base_from(v)?),
        }),
        "delete" => Some(Item { id, change: Change::Delete { reward_id: str_of(v, "rewardId")? }, base: Some(base_from(v)?) }),
        _ => None,
    }
}

fn base_to_value(b: &Base) -> Value {
    json!({ "title": b.title, "cost": b.cost, "enabled": b.enabled })
}

fn item_to_value(it: &Item) -> Value {
    let base: Option<Value> = it.base.as_ref().map(base_to_value);
    match &it.change {
        Change::Create { title, cost, ask_input, action } => {
            json!({ "id": it.id, "kind": "create", "title": title, "cost": cost, "askInput": ask_input, "action": action })
        }
        Change::Update { reward_id, title, cost, enabled } => {
            json!({ "id": it.id, "kind": "update", "rewardId": reward_id, "title": title, "cost": cost, "enabled": enabled, "base": base })
        }
        Change::Delete { reward_id } => json!({ "id": it.id, "kind": "delete", "rewardId": reward_id, "base": base }),
    }
}

fn to_value(d: &Draft) -> Value {
    let items: Vec<Value> = d.items().iter().map(item_to_value).collect();
    json!({ "schema": 1, "nextId": d.next_id(), "items": items })
}

/// Строгий разбор файла: всё неверное отбрасывается (правила те же, что при добавлении правки).
fn from_value(raw: &Value) -> Draft {
    let next = raw.get("nextId").and_then(Value::as_u64).unwrap_or(1);
    let items: Vec<Item> = match raw.get("items").and_then(Value::as_array) {
        Some(list) => list.iter().filter_map(item_from_value).collect(),
        None => Vec::new(),
    };
    Draft::restore(items, next)
}

// ---------------------------------------------------------------------------------------------
// Файл со своими группами наград
// ---------------------------------------------------------------------------------------------

fn tpl_item_from(v: &Value) -> Option<TplItem> {
    Some(TplItem {
        title: str_of(v, "title")?,
        cost: v.get("cost")?.as_u64()?,
        coins: v.get("coins").and_then(Value::as_u64),
    })
}

fn tpl_from(v: &Value) -> Option<Template> {
    let items: Vec<TplItem> = v.get("items")?.as_array()?.iter().filter_map(tpl_item_from).collect();
    Some(Template { id: str_of(v, "id")?, name: str_of(v, "name")?, items, builtin: false })
}

/// Строгий разбор файла групп: что не прошло проверку (`Store::restore`), отбрасывается.
fn tpl_from_value(raw: &Value) -> TplStore {
    let next = raw.get("nextId").and_then(Value::as_u64).unwrap_or(1);
    let list: Vec<Template> = match raw.get("templates").and_then(Value::as_array) {
        Some(l) => l.iter().filter_map(tpl_from).collect(),
        None => Vec::new(),
    };
    TplStore::restore(list, next)
}

fn tpl_to_value(s: &TplStore) -> Value {
    let list: Vec<Value> = s
        .custom()
        .iter()
        .map(|t| {
            let items: Vec<Value> =
                t.items.iter().map(|i| json!({ "title": i.title, "cost": i.cost, "coins": i.coins })).collect();
            json!({ "id": t.id, "name": t.name, "items": items })
        })
        .collect();
    json!({ "schema": 1, "nextId": s.next_id(), "templates": list })
}

// ---------------------------------------------------------------------------------------------
// Хранилище в памяти
// ---------------------------------------------------------------------------------------------

pub struct DraftService {
    inner: Mutex<Draft>,
    /// Свои группы наград (этап 3). Живут отдельно от черновика и не очищаются при выходе из Twitch.
    templates: Mutex<TplStore>,
    /// Идёт отправка на Twitch: в это время черновик не правится, а вторая отправка не стартует.
    applying: AtomicBool,
}

impl DraftService {
    /// Читает `draft_rewards.json` при старте. Нет файла — черновик пуст; повреждённый файл откладывается в сторону.
    pub fn load(dir: &Path) -> DraftService {
        let raw: Value = config::load_json(dir, FILE);
        let tpl_raw: Value = config::load_json(dir, TPL_FILE);
        DraftService {
            inner: Mutex::new(from_value(&raw)),
            templates: Mutex::new(tpl_from_value(&tpl_raw)),
            applying: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Draft> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Очистить черновик (выход из Twitch-аккаунта: пункты прежнего канала чужому каналу не нужны).
    pub fn reset(&self, dir: &Path) -> Result<(), String> {
        self.change_unchecked(dir, |d| {
            d.clear();
            Ok(())
        })
    }

    /// Копия текущего черновика.
    pub fn snapshot(&self) -> Draft {
        self.lock().clone()
    }

    fn lock_tpl(&self) -> MutexGuard<'_, TplStore> {
        self.templates.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Копия списка групп.
    pub fn templates_snapshot(&self) -> TplStore {
        self.lock_tpl().clone()
    }

    /// Как `change`, но для своих групп: копия → запись на диск → замена. Ошибка диска не портит список в памяти.
    fn change_templates<R>(&self, dir: &Path, f: impl FnOnce(&mut TplStore) -> Result<R, String>) -> Result<R, String> {
        let mut guard = self.lock_tpl();
        let mut work: TplStore = (*guard).clone();
        let result = f(&mut work)?;
        if work != *guard {
            config::save_json(dir, TPL_FILE, &tpl_to_value(&work))?;
            *guard = work;
        }
        Ok(result)
    }

    /// Применяет `f` к копии, пишет копию на диск и только после этого делает её рабочей.
    /// Замок держится на всё время (файл крошечный), поэтому две правки одновременно не потеряются.
    fn change<R>(&self, dir: &Path, f: impl FnOnce(&mut Draft) -> Result<R, String>) -> Result<R, String> {
        if self.applying.load(Ordering::SeqCst) {
            return Err(BUSY.to_string());
        }
        self.change_unchecked(dir, f)
    }

    /// То же, но без проверки «идёт отправка»: нужна самой отправке (убрать ушедший пункт) и очистке при выходе из аккаунта.
    fn change_unchecked<R>(&self, dir: &Path, f: impl FnOnce(&mut Draft) -> Result<R, String>) -> Result<R, String> {
        let mut guard = self.lock();
        let mut work: Draft = (*guard).clone();
        let result = f(&mut work)?;
        if work != *guard {
            config::save_json(dir, FILE, &to_value(&work))?;
            *guard = work;
        }
        Ok(result)
    }
}

// ---------------------------------------------------------------------------------------------
// Что видит окно
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemDto {
    /// Номер пункта (его окно возвращает в `draft_remove`).
    pub id: u64,
    /// `create` / `update` / `delete`.
    pub kind: &'static str,
    pub reward_id: Option<String>,
    /// Что изменится, готовыми строками на русском.
    pub lines: Vec<String>,
    /// Почему пункт устарел (награду изменили или удалили на сайте и т. п.) или `None`.
    pub stale: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftReply {
    pub items: Vec<ItemDto>,
    pub count: usize,
    pub creates: usize,
    pub updates: usize,
    pub deletes: usize,
    /// Список наград канала загружен: только тогда можно добавлять правки и узнавать об устаревших пунктах.
    pub rewards_loaded: bool,
    /// Короткое пояснение к последней правке (склеилась, вернулась к исходной и т. п.).
    pub note: Option<String>,
}

/// Награды канала из памяти программы (без запросов к Twitch). `None` — список ещё не загружали.
fn known_list(state: &SharedState) -> Option<Vec<Known>> {
    let list = twitch_rewards::cached(state)?;
    Some(
        list.into_iter()
            .map(|r| Known { id: r.id, title: r.title, cost: r.cost, enabled: r.enabled, manageable: r.manageable })
            .collect(),
    )
}

fn reply(state: &SharedState, note: Option<String>) -> DraftReply {
    let known = known_list(state);
    let draft = state.drafts.snapshot();
    let items: Vec<ItemDto> = draft
        .views(known.as_deref())
        .into_iter()
        .map(|v| ItemDto { id: v.id, kind: v.kind, reward_id: v.reward_id, lines: v.lines, stale: v.stale })
        .collect();
    let (creates, updates, deletes) = draft.counts();
    DraftReply { count: items.len(), items, creates, updates, deletes, rewards_loaded: known.is_some(), note }
}

fn outcome_note(o: Outcome) -> Option<String> {
    match o {
        Outcome::Added(_) => None,
        Outcome::Merged(_) => Some("Правка объединена с предыдущей: в черновике она одна.".to_string()),
        Outcome::Reverted => Some("Значения снова такие же, как сейчас на Twitch: пункт убран из черновика.".to_string()),
        Outcome::Unchanged => Some("Ничего не изменилось.".to_string()),
    }
}

// ---------------------------------------------------------------------------------------------
// Команды окна (ничего не отправляют на Twitch)
// ---------------------------------------------------------------------------------------------

/// Что окно просит положить в черновик. Лишние поля игнорируются, недостающие — значения по умолчанию.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DraftRequest {
    /// `create` / `update` / `delete`.
    pub kind: String,
    /// Для `update` и `delete`: id награды из списка.
    pub reward_id: Option<String>,
    /// `create`: название; `update`: новое название (если меняется).
    pub title: Option<String>,
    /// `create`: цена; `update`: новая цена (если меняется).
    pub cost: Option<u64>,
    /// `update`: включить или выключить награду.
    pub enabled: Option<bool>,
    /// `create`: зритель пишет текст при выкупе.
    pub ask_input: Option<bool>,
    /// `create`: действие награды (`alert` / `track` / `auction`), локальная настройка.
    pub action: Option<String>,
}

fn to_change(r: DraftRequest) -> Result<Change, String> {
    let action = r.action.map(|a| a.trim().to_string()).filter(|a| !a.is_empty() && a != "none");
    if let Some(a) = &action {
        if !twitch_rewards::action_ok(a) {
            return Err("Такого действия нет.".to_string());
        }
    }
    match r.kind.as_str() {
        "create" => Ok(Change::Create {
            title: r.title.unwrap_or_default(),
            cost: r.cost.unwrap_or(0),
            ask_input: r.ask_input.unwrap_or(false),
            action,
        }),
        "update" => Ok(Change::Update {
            reward_id: r.reward_id.unwrap_or_default(),
            title: r.title,
            cost: r.cost,
            enabled: r.enabled,
        }),
        "delete" => Ok(Change::Delete { reward_id: r.reward_id.unwrap_or_default() }),
        _ => Err("Такого вида правки нет.".to_string()),
    }
}

/// Текущий черновик.
#[tauri::command]
pub fn draft_get(state: State<'_, SharedState>) -> DraftReply {
    let shared: SharedState = state.inner().clone();
    reply(&shared, None)
}

/// Положить правку в черновик (создать / изменить / удалить награду). На Twitch ничего не отправляется.
#[tauri::command]
pub fn draft_add(state: State<'_, SharedState>, request: DraftRequest) -> Result<DraftReply, String> {
    let shared: SharedState = state.inner().clone();
    let known = known_list(&shared).ok_or_else(|| "Сначала обновите список наград.".to_string())?;
    let change = to_change(request)?;
    let outcome = shared.drafts.change(&shared.data_dir, |d| d.add(change, &known))?;
    Ok(reply(&shared, outcome_note(outcome)))
}

/// Убрать один пункт («Отменить» у строки).
#[tauri::command]
pub fn draft_remove(state: State<'_, SharedState>, id: u64) -> Result<DraftReply, String> {
    let shared: SharedState = state.inner().clone();
    let removed = shared.drafts.change(&shared.data_dir, |d| Ok(d.remove(id)))?;
    let note = if removed { None } else { Some("Такого пункта уже нет.".to_string()) };
    Ok(reply(&shared, note))
}

/// Очистить весь черновик («Отменить» на панели).
#[tauri::command]
pub fn draft_clear(state: State<'_, SharedState>) -> Result<DraftReply, String> {
    let shared: SharedState = state.inner().clone();
    shared.drafts.change(&shared.data_dir, |d| {
        d.clear();
        Ok(())
    })?;
    Ok(reply(&shared, None))
}

// ---------------------------------------------------------------------------------------------
// Отправка на Twitch (только после подтверждения в окне)
// ---------------------------------------------------------------------------------------------

/// Пока значение живёт, идёт отправка. Исчезает само (в том числе при ошибке), так что флаг не «залипнет».
struct ApplyGuard {
    state: SharedState,
}

impl Drop for ApplyGuard {
    fn drop(&mut self) {
        self.state.drafts.applying.store(false, Ordering::SeqCst);
    }
}

/// Занять «отправку». Вторая отправка одновременно не стартует (дважды нажатая кнопка не создаст награды дважды).
fn begin_apply(state: &SharedState) -> Result<ApplyGuard, String> {
    if state.drafts.applying.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return Err("Отправка уже идёт. Дождитесь её окончания.".to_string());
    }
    Ok(ApplyGuard { state: state.clone() })
}

/// Итог по одному пункту.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResultDto {
    /// Номер пункта в черновике.
    pub id: u64,
    pub ok: bool,
    /// Что это была за правка (те же строки, что в списке «что изменится»).
    pub lines: Vec<String>,
    /// «Готово.» или понятная причина, почему не вышло.
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyReply {
    pub results: Vec<ApplyResultDto>,
    pub sent: usize,
    pub failed: usize,
    /// Черновик после отправки: неудавшиеся пункты остались в нём.
    pub draft: DraftReply,
    /// Список наград после отправки (окно обновляет строки).
    pub rewards: RewardsReply,
}

/// Отправить один пункт. Устаревший пункт не отправляется: награду успели изменить на сайте, решать стримеру.
async fn send_one(app: &AppHandle, shared: &SharedState, item: &Item, known: &[Known]) -> Result<(), String> {
    if let Some(why) = engine::stale_reason(item, known) {
        return Err(format!("Пропущено. {} Пункт остался в черновике.", why));
    }
    match &item.change {
        Change::Create { title, cost, ask_input, action } => {
            if action.as_deref() == Some("track") && !ask_input {
                return Err("Для награды «Заказ трека» обязательно включите поле комментария: зритель должен отправить ссылку YouTube или название трека.".to_string());
            }
            twitch_rewards::create_reward(app, shared, title, *cost, *ask_input, action.clone()).await
        }
        Change::Update { reward_id, title, cost, enabled } => {
            if let Some(t) = title {
                if engine::title_taken_by_other(known, reward_id, t) {
                    return Err(format!(
                        "Пропущено. Название «{}» сейчас носит другая награда. Сначала переименуйте или удалите её, потом отправьте этот пункт.",
                        t
                    ));
                }
            }
            twitch_rewards::update_reward(app, shared, reward_id, title.as_deref(), *cost, *enabled).await
        }
        Change::Delete { reward_id } => twitch_rewards::delete_reward(app, shared, reward_id).await,
    }
}

/// Отправить выбранные пункты на Twitch по очереди: удаления, изменения, создания; между запросами пауза.
/// Неудавшийся пункт остаётся в черновике, остальные не страдают. Если Twitch просит подождать или нужно войти снова,
/// остальные пункты не отправляются (они остаются в черновике).
#[tauri::command]
pub async fn draft_apply(app: AppHandle, state: State<'_, SharedState>, ids: Vec<u64>) -> Result<ApplyReply, String> {
    let shared: SharedState = state.inner().clone();
    twitch_rewards::require_login(&shared)?;
    let _guard = begin_apply(&shared)?;
    let picked = engine::pick_for_send(shared.drafts.snapshot().items(), &ids);
    if picked.is_empty() {
        return Err("Не выбрано ни одного пункта.".to_string());
    }
    // Свежий список наград: видно, что успели изменить на сайте. Не получилось — ничего не отправляем.
    twitch_rewards::refresh(&app, &shared).await?;

    let mut results: Vec<ApplyResultDto> = Vec::new();
    let mut stop: Option<String> = None;
    let mut sent_any = false;
    for item in picked.iter() {
        let lines = engine::describe(item);
        if let Some(why) = &stop {
            results.push(ApplyResultDto { id: item.id, ok: false, lines, text: format!("Не отправлено: {}", why) });
            continue;
        }
        if sent_any {
            tokio::time::sleep(Duration::from_millis(PAUSE_MS)).await;
        }
        sent_any = true;
        let known: Vec<Known> = known_list(&shared).unwrap_or_default();
        match send_one(&app, &shared, item, &known).await {
            Ok(()) => {
                let removal = shared.drafts.change_unchecked(&shared.data_dir, |d| Ok(d.remove(item.id)));
                let text = match removal {
                    Ok(_) => "Готово.".to_string(),
                    Err(e) => format!("Готово на Twitch, но черновик не удалось обновить: {}", e),
                };
                results.push(ApplyResultDto { id: item.id, ok: true, lines, text });
            }
            Err(e) => {
                if engine::stops_batch(&e) {
                    stop = Some(e.clone());
                }
                results.push(ApplyResultDto { id: item.id, ok: false, lines, text: e });
            }
        }
    }
    let sent = results.iter().filter(|r| r.ok).count();
    let failed = results.len() - sent;
    Ok(ApplyReply { results, sent, failed, draft: reply(&shared, None), rewards: twitch_rewards::reply(&shared) })
}

// ---------------------------------------------------------------------------------------------
// Группы (шаблоны) наград (этап 3). Команды ничего не отправляют на Twitch: группа только ложится в черновик.
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TplItemDto {
    pub title: String,
    /// Цена в баллах; 0 — не задана (стример вводит её в окне перед созданием).
    pub cost: u64,
    /// Сколько мемкоинов MemeAlerts даёт награда (если задано).
    pub coins: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateDto {
    pub id: String,
    pub name: String,
    /// Встроенная группа: её нельзя удалить.
    pub builtin: bool,
    pub items: Vec<TplItemDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplatesReply {
    pub templates: Vec<TemplateDto>,
}

fn templates_reply(state: &SharedState) -> TemplatesReply {
    let templates = state
        .drafts
        .templates_snapshot()
        .all()
        .into_iter()
        .map(|t| TemplateDto {
            id: t.id,
            name: t.name,
            builtin: t.builtin,
            items: t.items.into_iter().map(|i| TplItemDto { title: i.title, cost: i.cost, coins: i.coins }).collect(),
        })
        .collect();
    TemplatesReply { templates }
}

/// Награда в новой группе, как её присылает окно.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TplItemRequest {
    pub title: String,
    pub cost: u64,
    pub coins: Option<u64>,
}

/// Список групп: встроенные и свои.
#[tauri::command]
pub fn template_list(state: State<'_, SharedState>) -> TemplatesReply {
    let shared: SharedState = state.inner().clone();
    templates_reply(&shared)
}

/// Сохранить свою группу (название и награды с ценами). На Twitch ничего не уходит.
#[tauri::command]
pub fn template_save(
    state: State<'_, SharedState>,
    name: String,
    items: Vec<TplItemRequest>,
) -> Result<TemplatesReply, String> {
    let shared: SharedState = state.inner().clone();
    let list: Vec<TplItem> = items.into_iter().map(|i| TplItem { title: i.title, cost: i.cost, coins: i.coins }).collect();
    shared.drafts.change_templates(&shared.data_dir, |s| s.add(&name, list).map(|_| ()))?;
    Ok(templates_reply(&shared))
}

/// Удалить свою группу. Встроенную удалить нельзя.
#[tauri::command]
pub fn template_delete(state: State<'_, SharedState>, id: String) -> Result<TemplatesReply, String> {
    let shared: SharedState = state.inner().clone();
    shared.drafts.change_templates(&shared.data_dir, |s| s.remove(&id).map(|_| ()))?;
    Ok(templates_reply(&shared))
}

/// Положить всю группу в черновик одним действием: все награды или ни одной. `costs` — цены баллами по порядку наград
/// (их подтверждает стример в окне). На Twitch ничего не отправляется: дальше обычное подтверждение этапа 2.
#[tauri::command]
pub fn template_use(state: State<'_, SharedState>, id: String, costs: Vec<u64>) -> Result<DraftReply, String> {
    let shared: SharedState = state.inner().clone();
    let known = known_list(&shared).ok_or_else(|| "Сначала обновите список наград.".to_string())?;
    let tpl = shared.drafts.templates_snapshot().find(&id).ok_or_else(|| "Такой группы нет.".to_string())?;
    let changes = templates::to_changes(&tpl, &costs)?;
    shared.drafts.change(&shared.data_dir, |d| d.add_many(changes, &known).map(|_| ()))?;
    Ok(reply(&shared, Some(format!("Группа «{}» добавлена в черновик: на Twitch пока ничего не отправлено.", tpl.name))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Vec<Known> {
        vec![
            Known { id: "rw-1".into(), title: "Мем 50".into(), cost: 300, enabled: true, manageable: true },
            Known { id: "rw-2".into(), title: "Старая".into(), cost: 200, enabled: true, manageable: true },
        ]
    }

    #[test]
    fn draft_file_roundtrip() {
        let mut d = Draft::new();
        let k = known();
        d.add(Change::Create { title: "Новая".into(), cost: 10, ask_input: true, action: Some("alert".into()) }, &k).unwrap();
        d.add(Change::Update { reward_id: "rw-1".into(), title: None, cost: Some(400), enabled: Some(false) }, &k).unwrap();
        d.add(Change::Delete { reward_id: "rw-2".into() }, &k).unwrap();
        let back = from_value(&to_value(&d));
        assert_eq!(back, d);
        assert_eq!(back.next_id(), d.next_id());
        assert!(from_value(&json!("мусор")).is_empty());
    }

    #[test]
    fn templates_file_roundtrip_and_garbage() {
        let mut s = TplStore::new();
        s.add("Мои", vec![
            TplItem { title: "А".into(), cost: 10, coins: Some(5) },
            TplItem { title: "Б".into(), cost: 20, coins: None },
        ])
        .unwrap();
        s.add("Ещё", vec![TplItem { title: "В".into(), cost: 1, coins: None }]).unwrap();
        s.remove("u1").unwrap();
        let back = tpl_from_value(&tpl_to_value(&s));
        assert_eq!(back, s);
        assert_eq!(back.next_id(), 3, "номер удалённой группы не используется снова и после перезапуска");
        assert_eq!(tpl_from_value(&json!("мусор")), TplStore::new());
    }
}
