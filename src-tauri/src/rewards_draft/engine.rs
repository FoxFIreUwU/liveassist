//! Ядро черновика наград Twitch (этап 1). Чистая логика: без Tauri и без внешних библиотек, только `std`.
//!
//! Идея: любое создание, изменение и удаление награды сначала попадает сюда, в черновик, и только потом
//! (этап 2, после подтверждения) уходит на Twitch. Здесь нет ни сети, ни диска: хранение на диске и команды окна
//! лежат в `mod.rs`, а этот файл можно проверять отдельно: `rustc --edition 2021 --test engine.rs`.
//!
//! Что умеет ядро:
//! * принимать правки трёх видов (`Change`): создать, изменить (цена / название / включена), удалить;
//! * проверять их теми же правилами, что и «Создать награду» (`validate_new` — единый источник правил для
//!   `twitch_rewards::validate_new_reward`);
//! * склеивать правки одной награды: две смены цены дают одну, возврат к исходному значению убирает пункт;
//! * держать пределы: не больше `MAX_ITEMS` пунктов и не больше `MAX_REWARDS` наград на канале (с учётом черновика);
//! * объяснять по-русски, что изменится (`describe`), и помечать устаревшие пункты (`stale_reason`).

pub const MAX_ITEMS: usize = 100;
pub const MAX_REWARDS: usize = 50;
pub const TITLE_MAX: usize = 45;
pub const COST_MAX: u64 = 1_000_000_000;

const NOT_FOUND: &str = "Такой награды нет в списке канала. Обновите список наград.";
const FOREIGN: &str = "Эта награда создана не в StreamAssist, поэтому Twitch не разрешает программе её менять или удалять. \
     Сделайте это на сайте Twitch.";
const DELETE_PENDING: &str = "Эта награда уже помечена на удаление. Уберите пометку из черновика, если передумали.";

// ---------------------------------------------------------------------------------------------
// Общие правила
// ---------------------------------------------------------------------------------------------

/// Id награды (у Twitch это UUID): потом подставляется в адрес запроса, поэтому проверяется строго.
pub fn id_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Убирает управляющие символы, обрезает по длине, срезает пробелы по краям.
pub fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

/// Название награды: от 1 до `TITLE_MAX` знаков. Возвращает очищенное название.
pub fn validate_title(title: &str) -> Result<String, String> {
    let t = clean(title, 200);
    let n = t.chars().count();
    if n == 0 || n > TITLE_MAX {
        return Err(format!("Название награды — от 1 до {} знаков.", TITLE_MAX));
    }
    Ok(t)
}

/// Цена награды: от 1 балла.
pub fn validate_cost(cost: u64) -> Result<(), String> {
    if cost == 0 {
        return Err("Цена награды — хотя бы 1 балл.".to_string());
    }
    if cost > COST_MAX {
        return Err("Цена награды слишком большая.".to_string());
    }
    Ok(())
}

/// Правила для новой награды (название и цена). Возвращает очищенное название.
pub fn validate_new(title: &str, cost: u64) -> Result<String, String> {
    let t = validate_title(title)?;
    validate_cost(cost)?;
    Ok(t)
}

/// «1 балл», «2 балла», «5 баллов».
pub fn points_word(n: u64) -> &'static str {
    let (m10, m100) = (n % 10, n % 100);
    if m10 == 1 && m100 != 11 {
        "балл"
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        "балла"
    } else {
        "баллов"
    }
}

fn same_title(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

// ---------------------------------------------------------------------------------------------
// Данные
// ---------------------------------------------------------------------------------------------

/// Награда канала в том виде, как её сейчас знает программа (из списка Twitch).
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub id: String,
    pub title: String,
    pub cost: u64,
    pub enabled: bool,
    /// Создана этим приложением: только такие награды можно менять и удалять.
    pub manageable: bool,
}

/// Как награда выглядела, когда правку положили в черновик. По нему видно, что награду успели изменить на сайте.
#[derive(Debug, Clone, PartialEq)]
pub struct Base {
    pub title: String,
    pub cost: u64,
    pub enabled: bool,
}

impl Base {
    fn of(k: &Known) -> Base {
        Base { title: k.title.clone(), cost: k.cost, enabled: k.enabled }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Новая награда. `action` — локальная настройка (действие награды), на Twitch не уходит.
    Create { title: String, cost: u64, ask_input: bool, action: Option<String> },
    /// Изменение: заполнены только те поля, которые меняются.
    Update { reward_id: String, title: Option<String>, cost: Option<u64>, enabled: Option<bool> },
    Delete { reward_id: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Номер пункта в черновике (не id награды). Не повторяется и не уменьшается.
    pub id: u64,
    pub change: Change,
    /// Для `Update` и `Delete`: вид награды на момент правки. Для `Create` — `None`.
    pub base: Option<Base>,
}

impl Item {
    pub fn kind(&self) -> &'static str {
        match &self.change {
            Change::Create { .. } => "create",
            Change::Update { .. } => "update",
            Change::Delete { .. } => "delete",
        }
    }

    /// Id награды, к которой относится пункт (у «создать» его ещё нет).
    pub fn reward_id(&self) -> Option<&str> {
        match &self.change {
            Change::Create { .. } => None,
            Change::Update { reward_id, .. } => Some(reward_id.as_str()),
            Change::Delete { reward_id } => Some(reward_id.as_str()),
        }
    }
}

/// Что произошло с черновиком после `add`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    /// Новый пункт.
    Added(u64),
    /// Правка склеена с уже лежащей в черновике правкой той же награды.
    Merged(u64),
    /// Значения вернулись к исходным, пункт убран из черновика.
    Reverted,
    /// Ничего не изменилось (правка совпала с тем, что уже есть).
    Unchanged,
}

/// Пункт для окна: понятные строки на русском и пометка «устарел».
#[derive(Debug, Clone, PartialEq)]
pub struct ItemView {
    pub id: u64,
    pub kind: &'static str,
    pub reward_id: Option<String>,
    pub lines: Vec<String>,
    pub stale: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Черновик
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    items: Vec<Item>,
    next_id: u64,
}

impl Default for Draft {
    fn default() -> Self {
        Draft::new()
    }
}

impl Draft {
    pub fn new() -> Draft {
        Draft { items: Vec::new(), next_id: 1 }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Сколько пунктов каждого вида: (создать, изменить, удалить).
    pub fn counts(&self) -> (usize, usize, usize) {
        let (mut c, mut u, mut d) = (0, 0, 0);
        for it in &self.items {
            match &it.change {
                Change::Create { .. } => c += 1,
                Change::Update { .. } => u += 1,
                Change::Delete { .. } => d += 1,
            }
        }
        (c, u, d)
    }

    fn new_id(&mut self) -> u64 {
        if self.next_id == 0 {
            self.next_id = 1;
        }
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn full_error() -> String {
        format!("В черновике уже {} пунктов — это предел. Отправьте или отмените часть изменений.", MAX_ITEMS)
    }

    fn update_pos(&self, reward_id: &str) -> Option<usize> {
        self.items.iter().position(|it| match &it.change {
            Change::Update { reward_id: r, .. } => r.as_str() == reward_id,
            _ => false,
        })
    }

    fn delete_pos(&self, reward_id: &str) -> Option<usize> {
        self.items.iter().position(|it| match &it.change {
            Change::Delete { reward_id: r } => r.as_str() == reward_id,
            _ => false,
        })
    }

    /// Сколько наград будет на канале, если применить весь черновик.
    fn projected(&self, known: &[Known]) -> usize {
        let mut n = known.len();
        for it in &self.items {
            match &it.change {
                Change::Create { .. } => n += 1,
                Change::Delete { reward_id } => {
                    if known.iter().any(|k| k.id == *reward_id) {
                        n = n.saturating_sub(1);
                    }
                }
                Change::Update { .. } => {}
            }
        }
        n
    }

    /// Названия, которые будут заняты после применения черновика (для проверки «такое название уже есть»).
    /// `skip_reward` — награда, которую как раз правим; `skip_item` — пункт, который заменяется.
    fn taken_titles(&self, known: &[Known], skip_reward: Option<&str>, skip_item: Option<usize>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for k in known {
            if skip_reward == Some(k.id.as_str()) {
                continue;
            }
            if self.delete_pos(&k.id).is_some() {
                continue; // награду удалят — название освободится
            }
            let mut t = k.title.clone();
            if let Some(p) = self.update_pos(&k.id) {
                if skip_item != Some(p) {
                    if let Change::Update { title: Some(nt), .. } = &self.items[p].change {
                        t = nt.clone();
                    }
                }
            }
            out.push(t);
        }
        for (i, it) in self.items.iter().enumerate() {
            if skip_item == Some(i) {
                continue;
            }
            if let Change::Create { title, .. } = &it.change {
                out.push(title.clone());
            }
        }
        out
    }

    /// Положить правку в черновик. Данные проверяются здесь, на входе; `known` — награды канала из памяти программы.
    pub fn add(&mut self, change: Change, known: &[Known]) -> Result<Outcome, String> {
        match change {
            Change::Create { title, cost, ask_input, action } => self.add_create(title, cost, ask_input, action, known),
            Change::Update { reward_id, title, cost, enabled } => self.add_update(reward_id, title, cost, enabled, known),
            Change::Delete { reward_id } => self.add_delete(reward_id, known),
        }
    }

    fn add_create(
        &mut self,
        title: String,
        cost: u64,
        ask_input: bool,
        action: Option<String>,
        known: &[Known],
    ) -> Result<Outcome, String> {
        let title = validate_new(&title, cost)?;
        if self.items.len() >= MAX_ITEMS {
            return Err(Draft::full_error());
        }
        let taken = self.taken_titles(known, None, None);
        if taken.iter().any(|t| same_title(t, &title)) {
            return Err(format!("Награда «{}» уже есть на канале или лежит в черновике. Выберите другое название.", title));
        }
        if self.projected(known) >= MAX_REWARDS {
            return Err(format!(
                "На канале не больше {} наград за баллы (с учётом черновика). Удалите ненужные награды.",
                MAX_REWARDS
            ));
        }
        let id = self.new_id();
        self.items.push(Item { id, change: Change::Create { title, cost, ask_input, action }, base: None });
        Ok(Outcome::Added(id))
    }

    fn add_update(
        &mut self,
        reward_id: String,
        title: Option<String>,
        cost: Option<u64>,
        enabled: Option<bool>,
        known: &[Known],
    ) -> Result<Outcome, String> {
        if !id_ok(&reward_id) {
            return Err("Не удалось определить награду. Обновите список наград.".to_string());
        }
        if title.is_none() && cost.is_none() && enabled.is_none() {
            return Err("В правке нет изменений.".to_string());
        }
        let k = match known.iter().find(|k| k.id == reward_id) {
            Some(k) => k,
            None => return Err(NOT_FOUND.to_string()),
        };
        if !k.manageable {
            return Err(FOREIGN.to_string());
        }
        if self.delete_pos(&reward_id).is_some() {
            return Err(DELETE_PENDING.to_string());
        }
        let new_title = match title {
            Some(t) => Some(validate_title(&t)?),
            None => None,
        };
        if let Some(c) = cost {
            validate_cost(c)?;
        }

        // Что уже накоплено по этой награде.
        let existing = self.update_pos(&reward_id);
        let mut t: Option<String> = None;
        let mut c: Option<u64> = None;
        let mut e: Option<bool> = None;
        let mut base = Base::of(k);
        if let Some(p) = existing {
            let it = &self.items[p];
            if let Change::Update { title: t0, cost: c0, enabled: e0, .. } = &it.change {
                t = t0.clone();
                c = *c0;
                e = *e0;
            }
            if let Some(b) = &it.base {
                base = b.clone();
            }
        }

        // Новая правка поверх накопленной.
        if new_title.is_some() {
            t = new_title;
        }
        if cost.is_some() {
            c = cost;
        }
        if enabled.is_some() {
            e = enabled;
        }

        // Всё, что совпало с исходным видом награды, из правки убирается.
        if t.as_deref() == Some(base.title.as_str()) {
            t = None;
        }
        if c == Some(base.cost) {
            c = None;
        }
        if e == Some(base.enabled) {
            e = None;
        }

        if let Some(nt) = &t {
            let taken = self.taken_titles(known, Some(reward_id.as_str()), existing);
            if taken.iter().any(|x| same_title(x, nt)) {
                return Err(format!("Название «{}» уже занято другой наградой. Выберите другое.", nt));
            }
        }

        if t.is_none() && c.is_none() && e.is_none() {
            return match existing {
                Some(p) => {
                    self.items.remove(p);
                    Ok(Outcome::Reverted)
                }
                None => Ok(Outcome::Unchanged),
            };
        }

        let change = Change::Update { reward_id, title: t, cost: c, enabled: e };
        match existing {
            Some(p) => {
                let id = self.items[p].id;
                self.items[p].change = change;
                self.items[p].base = Some(base);
                Ok(Outcome::Merged(id))
            }
            None => {
                if self.items.len() >= MAX_ITEMS {
                    return Err(Draft::full_error());
                }
                let id = self.new_id();
                self.items.push(Item { id, change, base: Some(base) });
                Ok(Outcome::Added(id))
            }
        }
    }

    fn add_delete(&mut self, reward_id: String, known: &[Known]) -> Result<Outcome, String> {
        if !id_ok(&reward_id) {
            return Err("Не удалось определить награду. Обновите список наград.".to_string());
        }
        let k = match known.iter().find(|k| k.id == reward_id) {
            Some(k) => k,
            None => return Err(NOT_FOUND.to_string()),
        };
        if !k.manageable {
            return Err(FOREIGN.to_string());
        }
        if self.delete_pos(&reward_id).is_some() {
            return Ok(Outcome::Unchanged);
        }
        let upd = self.update_pos(&reward_id);
        if upd.is_none() && self.items.len() >= MAX_ITEMS {
            return Err(Draft::full_error());
        }
        // Удаление «съедает» накопленную правку той же награды; исходный вид берём из неё.
        let mut base = Base::of(k);
        if let Some(p) = upd {
            if let Some(b) = &self.items[p].base {
                base = b.clone();
            }
            self.items.remove(p);
        }
        let id = self.new_id();
        self.items.push(Item { id, change: Change::Delete { reward_id }, base: Some(base) });
        Ok(Outcome::Added(id))
    }

    /// Положить в черновик сразу несколько правок (группа наград): **все или ни одной**.
    /// Правки применяются к копии; хоть одна не прошла проверку — черновик остаётся как был, а ошибка называет награду.
    pub fn add_many(&mut self, changes: Vec<Change>, known: &[Known]) -> Result<Vec<Outcome>, String> {
        if changes.is_empty() {
            return Err("В группе нет ни одной награды.".to_string());
        }
        let mut work = self.clone();
        let mut out: Vec<Outcome> = Vec::with_capacity(changes.len());
        for change in changes {
            let name = match &change {
                Change::Create { title, .. } => Some(clean(title, 200)),
                _ => None,
            };
            match work.add(change, known) {
                Ok(o) => out.push(o),
                Err(e) => {
                    return Err(match name {
                        Some(n) if !n.is_empty() => format!("Группа не добавлена. Награда «{}»: {}", n, e),
                        _ => format!("Группа не добавлена. {}", e),
                    })
                }
            }
        }
        *self = work;
        Ok(out)
    }

    /// Убрать пункт из черновика. `false` — такого пункта уже нет.
    pub fn remove(&mut self, id: u64) -> bool {
        match self.items.iter().position(|it| it.id == id) {
            Some(p) => {
                self.items.remove(p);
                true
            }
            None => false,
        }
    }

    /// Убрать всё. Нумерация пунктов не сбрасывается.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Собрать черновик из прочитанного с диска. Всё неверное и лишнее отбрасывается, правила те же, что в `add`.
    pub fn restore(items: Vec<Item>, next_id: u64) -> Draft {
        let mut d = Draft::new();
        let mut max_id: u64 = 0;
        for it in items {
            if d.items.len() >= MAX_ITEMS {
                break;
            }
            if it.id == 0 || d.items.iter().any(|x| x.id == it.id) {
                continue;
            }
            // У одной награды в черновике не больше одного пункта.
            if let Some(r) = it.reward_id() {
                if d.items.iter().any(|x| x.reward_id() == Some(r)) {
                    continue;
                }
            }
            if let Some(ok) = sanitize(it) {
                if ok.id > max_id {
                    max_id = ok.id;
                }
                d.items.push(ok);
            }
        }
        d.next_id = next_id.max(max_id + 1).max(1);
        d
    }

    // -----------------------------------------------------------------------------------------
    // Что показать окну
    // -----------------------------------------------------------------------------------------

    /// Пункты для окна. `known` — `None`, пока список наград не загружали: тогда устаревшие пункты определить нельзя.
    pub fn views(&self, known: Option<&[Known]>) -> Vec<ItemView> {
        self.items
            .iter()
            .map(|it| ItemView {
                id: it.id,
                kind: it.kind(),
                reward_id: it.reward_id().map(|s| s.to_string()),
                lines: describe(it),
                stale: match known {
                    Some(list) => stale_reason(it, list),
                    None => None,
                },
            })
            .collect()
    }
}

/// Проверка пункта, прочитанного с диска. `None` — пункт испорчен, его выбрасываем.
fn sanitize(item: Item) -> Option<Item> {
    let Item { id, change, base } = item;
    match change {
        Change::Create { title, cost, ask_input, action } => {
            let t = validate_new(&title, cost).ok()?;
            Some(Item { id, change: Change::Create { title: t, cost, ask_input, action }, base: None })
        }
        Change::Update { reward_id, title, cost, enabled } => {
            if !id_ok(&reward_id) {
                return None;
            }
            let b = clean_base(base?)?;
            let t = match title {
                Some(t) => Some(validate_title(&t).ok()?),
                None => None,
            };
            if let Some(c) = cost {
                validate_cost(c).ok()?;
            }
            if t.is_none() && cost.is_none() && enabled.is_none() {
                return None;
            }
            Some(Item { id, change: Change::Update { reward_id, title: t, cost, enabled }, base: Some(b) })
        }
        Change::Delete { reward_id } => {
            if !id_ok(&reward_id) {
                return None;
            }
            let b = clean_base(base?)?;
            Some(Item { id, change: Change::Delete { reward_id }, base: Some(b) })
        }
    }
}

fn clean_base(b: Base) -> Option<Base> {
    let title = clean(&b.title, 100);
    if title.is_empty() {
        return None;
    }
    Some(Base { title, cost: b.cost, enabled: b.enabled })
}

/// Понятные строки на русском: что изменится. У одного пункта их может быть несколько (цена и название сразу).
pub fn describe(item: &Item) -> Vec<String> {
    let name = match &item.base {
        Some(b) => b.title.clone(),
        None => "награда".to_string(),
    };
    let old_cost = match &item.base {
        Some(b) => b.cost,
        None => 0,
    };
    match &item.change {
        Change::Create { title, cost, ask_input, .. } => {
            let mut s = format!("Создать награду «{}» за {} {}", title, cost, points_word(*cost));
            if *ask_input {
                s.push_str(" (зритель пишет текст)");
            }
            vec![s]
        }
        Change::Update { title, cost, enabled, .. } => {
            let mut lines: Vec<String> = Vec::new();
            if let Some(t) = title {
                lines.push(format!("Название: «{}» → «{}»", name, t));
            }
            if let Some(c) = cost {
                lines.push(format!("Цена «{}»: {} → {}", name, old_cost, c));
            }
            if let Some(e) = enabled {
                if *e {
                    lines.push(format!("«{}»: включить", name));
                } else {
                    lines.push(format!("«{}»: выключить", name));
                }
            }
            lines
        }
        Change::Delete { .. } => vec![format!("Удалить награду «{}»", name)],
    }
}

/// Почему пункт устарел (понятный текст) или `None`, если всё в порядке.
pub fn stale_reason(item: &Item, known: &[Known]) -> Option<String> {
    match &item.change {
        Change::Create { title, .. } => {
            if known.iter().any(|k| same_title(&k.title, title)) {
                Some("Награда с таким названием уже появилась на канале.".to_string())
            } else {
                None
            }
        }
        Change::Update { reward_id, .. } | Change::Delete { reward_id } => {
            let k = match known.iter().find(|k| k.id == *reward_id) {
                Some(k) => k,
                None => return Some("Этой награды больше нет на Twitch.".to_string()),
            };
            if !k.manageable {
                return Some("Эта награда создана не в StreamAssist: менять её нельзя.".to_string());
            }
            if let Some(b) = &item.base {
                if b.title != k.title || b.cost != k.cost || b.enabled != k.enabled {
                    return Some("Награду изменили на сайте Twitch после того, как правка попала в черновик. Проверьте пункт.".to_string());
                }
            }
            None
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Отправка (этап 2): какие пункты и в каком порядке
// ---------------------------------------------------------------------------------------------

/// Порядок отправки: сначала удаления, потом изменения, потом создания; внутри вида — по номеру пункта.
/// Так название, которое освобождает удаление или переименование, уже свободно, когда до него доходит очередь.
pub fn send_rank(change: &Change) -> u8 {
    match change {
        Change::Delete { .. } => 0,
        Change::Update { .. } => 1,
        Change::Create { .. } => 2,
    }
}

/// Выбранные окном пункты (`ids`) в порядке отправки. Номер, которого нет в черновике, и повтор номера игнорируются.
pub fn pick_for_send(items: &[Item], ids: &[u64]) -> Vec<Item> {
    let mut out: Vec<Item> = items.iter().filter(|it| ids.contains(&it.id)).cloned().collect();
    out.sort_by_key(|it| (send_rank(&it.change), it.id));
    out
}

/// Название `title` сейчас носит другая награда (не `reward_id`)? Проверяется прямо перед отправкой переименования:
/// обмен названиями двух наград (A→B и B→A) Twitch отклонит, поэтому такой пункт не отправляется.
pub fn title_taken_by_other(known: &[Known], reward_id: &str, title: &str) -> bool {
    known.iter().any(|k| k.id != reward_id && same_title(&k.title, title))
}

/// Ошибка такая, что продолжать отправку бессмысленно: нужно войти в Twitch снова или Twitch просит подождать.
/// Остальные пункты тогда не отправляются и остаются в черновике.
pub fn stops_batch(error: &str) -> bool {
    error.starts_with("Нужно войти") || error.starts_with("Сначала войдите") || error.contains("просит немного подождать")
}

// ---------------------------------------------------------------------------------------------
// Тесты
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn k(id: &str, title: &str, cost: u64) -> Known {
        Known { id: id.to_string(), title: title.to_string(), cost, enabled: true, manageable: true }
    }

    fn create(title: &str, cost: u64) -> Change {
        Change::Create { title: title.to_string(), cost, ask_input: false, action: None }
    }

    fn price(id: &str, cost: u64) -> Change {
        Change::Update { reward_id: id.to_string(), title: None, cost: Some(cost), enabled: None }
    }

    fn delete(id: &str) -> Change {
        Change::Delete { reward_id: id.to_string() }
    }

    fn known_one() -> Vec<Known> {
        vec![k("rw-1", "Мем 50", 300)]
    }

    #[test]
    fn rules_are_the_same_as_for_new_reward() {
        assert_eq!(validate_new("  Алерт \u{7} ", 100).unwrap(), "Алерт");
        assert!(validate_new("", 100).is_err());
        assert!(validate_new(&"я".repeat(46), 100).is_err());
        assert!(validate_new(&"я".repeat(45), 100).is_ok());
        assert!(validate_new("ок", 0).is_err());
        assert!(validate_new("ок", COST_MAX + 1).is_err());
        assert!(validate_new("ок", COST_MAX).is_ok());
    }

    #[test]
    fn ids_are_strict() {
        assert!(id_ok("92af127c-7326-4483-a52b-b0da0be61c01"));
        assert!(!id_ok("") && !id_ok("a/b") && !id_ok("a b") && !id_ok("a&id=1") && !id_ok(&"a".repeat(65)));
    }

    #[test]
    fn points_word_is_russian() {
        assert_eq!(points_word(1), "балл");
        assert_eq!(points_word(2), "балла");
        assert_eq!(points_word(5), "баллов");
        assert_eq!(points_word(11), "баллов");
        assert_eq!(points_word(21), "балл");
        assert_eq!(points_word(112), "баллов");
    }

    #[test]
    fn create_is_added_and_validated() {
        let mut d = Draft::new();
        assert_eq!(d.add(create("  Мем 100 ", 500), &[]), Ok(Outcome::Added(1)));
        assert_eq!(d.len(), 1);
        match &d.items()[0].change {
            Change::Create { title, cost, .. } => assert!(title.as_str() == "Мем 100" && *cost == 500),
            _ => panic!("ждали создание"),
        }
        assert!(d.add(create("", 5), &[]).is_err());
        assert!(d.add(create("Ок", 0), &[]).is_err());
        assert_eq!(d.len(), 1, "плохие правки в черновик не попали");
    }

    #[test]
    fn create_rejects_duplicate_titles_ignoring_case() {
        let mut d = Draft::new();
        let known = known_one();
        assert!(d.add(create("мем 50", 100), &known).is_err(), "такая награда уже есть на канале");
        assert!(d.add(create("Новая", 100), &known).is_ok());
        assert!(d.add(create("НОВАЯ", 200), &known).is_err(), "такая уже лежит в черновике");
        assert_eq!(d.len(), 1);
    }

    #[test]
    fn channel_limit_counts_the_draft() {
        let known: Vec<Known> = (0..49).map(|i| k(&format!("id-{}", i), &format!("Награда {}", i), 10)).collect();
        let mut d = Draft::new();
        assert!(d.add(create("Пятидесятая", 10), &known).is_ok());
        assert!(d.add(create("Пятьдесят первая", 10), &known).is_err(), "49 + 1 + 1 > 50");
        // удаление освобождает место
        assert!(d.add(delete("id-0"), &known).is_ok());
        assert!(d.add(create("Пятьдесят первая", 10), &known).is_ok());
    }

    #[test]
    fn draft_size_is_limited() {
        let known: Vec<Known> = (0..(MAX_ITEMS + 1)).map(|i| k(&format!("id-{}", i), &format!("Н {}", i), 10)).collect();
        let mut d = Draft::new();
        for i in 0..MAX_ITEMS {
            assert!(d.add(price(&format!("id-{}", i), 20), &known).is_ok(), "пункт {}", i);
        }
        assert_eq!(d.len(), MAX_ITEMS);
        assert!(d.add(price(&format!("id-{}", MAX_ITEMS), 20), &known).is_err());
        assert!(d.add(delete(&format!("id-{}", MAX_ITEMS)), &known).is_err());
        // но уже лежащий пункт можно править
        assert_eq!(d.add(price("id-0", 30), &known), Ok(Outcome::Merged(1)));
    }

    #[test]
    fn two_price_changes_become_one() {
        let known = known_one();
        let mut d = Draft::new();
        assert_eq!(d.add(price("rw-1", 400), &known), Ok(Outcome::Added(1)));
        assert_eq!(d.add(price("rw-1", 450), &known), Ok(Outcome::Merged(1)));
        assert_eq!(d.len(), 1);
        match &d.items()[0].change {
            Change::Update { cost, .. } => assert_eq!(*cost, Some(450)),
            _ => panic!("ждали изменение"),
        }
        assert_eq!(d.items()[0].base, Some(Base { title: "Мем 50".to_string(), cost: 300, enabled: true }), "исходный вид не потерян");
    }

    #[test]
    fn different_fields_of_one_reward_are_merged_into_one_item() {
        let known = known_one();
        let mut d = Draft::new();
        d.add(price("rw-1", 400), &known).unwrap();
        let off = Change::Update { reward_id: "rw-1".to_string(), title: None, cost: None, enabled: Some(false) };
        assert_eq!(d.add(off, &known), Ok(Outcome::Merged(1)));
        let rename = Change::Update { reward_id: "rw-1".to_string(), title: Some(" Мем 100 ".to_string()), cost: None, enabled: None };
        assert_eq!(d.add(rename, &known), Ok(Outcome::Merged(1)));
        assert_eq!(d.len(), 1);
        assert_eq!(
            describe(&d.items()[0]),
            vec![
                "Название: «Мем 50» → «Мем 100»".to_string(),
                "Цена «Мем 50»: 300 → 400".to_string(),
                "«Мем 50»: выключить".to_string(),
            ]
        );
    }

    #[test]
    fn returning_to_original_value_removes_the_item() {
        let known = known_one();
        let mut d = Draft::new();
        d.add(price("rw-1", 400), &known).unwrap();
        assert_eq!(d.add(price("rw-1", 300), &known), Ok(Outcome::Reverted));
        assert!(d.is_empty());
        // правка, которая и так совпадает с наградой, ничего не добавляет
        assert_eq!(d.add(price("rw-1", 300), &known), Ok(Outcome::Unchanged));
        assert!(d.is_empty());
    }

    #[test]
    fn update_is_checked() {
        let known = vec![k("rw-1", "Мем 50", 300), Known { manageable: false, ..k("rw-2", "Чужая", 100) }];
        let mut d = Draft::new();
        assert!(d.add(price("rw-1", 0), &known).is_err(), "цена 0");
        assert!(d.add(price("нет", 10), &known).is_err(), "плохой id");
        assert!(d.add(price("rw-9", 10), &known).is_err(), "награды нет в списке");
        assert!(d.add(price("rw-2", 10), &known).unwrap_err().contains("не в StreamAssist"), "чужую награду менять нельзя");
        assert!(d.add(delete("rw-2"), &known).is_err(), "чужую награду удалять нельзя");
        let empty = Change::Update { reward_id: "rw-1".to_string(), title: None, cost: None, enabled: None };
        assert!(d.add(empty, &known).is_err());
        let long = Change::Update { reward_id: "rw-1".to_string(), title: Some("я".repeat(46)), cost: None, enabled: None };
        assert!(d.add(long, &known).is_err());
        assert!(d.is_empty());
    }

    #[test]
    fn rename_cannot_take_a_used_title() {
        let known = vec![k("rw-1", "Мем 50", 300), k("rw-2", "Мем 100", 600)];
        let mut d = Draft::new();
        let to = |t: &str| Change::Update { reward_id: "rw-1".to_string(), title: Some(t.to_string()), cost: None, enabled: None };
        assert!(d.add(to("мем 100"), &known).is_err());
        assert!(d.add(to("МЕМ 50"), &known).is_ok(), "смена регистра своего названия разрешена");
        // название, которое освободит удаление, брать можно
        d.add(delete("rw-2"), &known).unwrap();
        assert!(d.add(to("Мем 100"), &known).is_ok());
    }

    #[test]
    fn delete_replaces_update_and_blocks_new_updates() {
        let known = known_one();
        let mut d = Draft::new();
        d.add(price("rw-1", 400), &known).unwrap();
        assert_eq!(d.add(delete("rw-1"), &known), Ok(Outcome::Added(2)));
        assert_eq!(d.len(), 1, "изменение заменено удалением");
        assert_eq!(d.items()[0].kind(), "delete");
        assert_eq!(d.items()[0].base.as_ref().map(|b| b.cost), Some(300), "исходный вид сохранён");
        assert!(d.add(price("rw-1", 500), &known).is_err(), "после удаления менять нельзя");
        assert_eq!(d.add(delete("rw-1"), &known), Ok(Outcome::Unchanged), "второе удаление ничего не добавляет");
        assert_eq!(d.len(), 1);
        // «передумал»: убрали пункт — награда снова доступна
        assert!(d.remove(2));
        assert!(d.add(price("rw-1", 500), &known).is_ok());
    }

    #[test]
    fn remove_and_clear() {
        let known = known_one();
        let mut d = Draft::new();
        d.add(create("А", 1), &known).unwrap();
        d.add(create("Б", 1), &known).unwrap();
        assert!(!d.remove(99));
        assert!(d.remove(1));
        assert_eq!(d.len(), 1);
        d.clear();
        assert!(d.is_empty());
        assert_eq!(d.add(create("В", 1), &known), Ok(Outcome::Added(3)), "номера не повторяются");
    }

    #[test]
    fn counts_by_kind() {
        let known = vec![k("rw-1", "А", 1), k("rw-2", "Б", 1), k("rw-3", "В", 1)];
        let mut d = Draft::new();
        d.add(create("Новая", 5), &known).unwrap();
        d.add(price("rw-1", 5), &known).unwrap();
        d.add(delete("rw-2"), &known).unwrap();
        assert_eq!(d.counts(), (1, 1, 1));
    }

    #[test]
    fn descriptions_are_plain_russian() {
        let known = known_one();
        let mut d = Draft::new();
        d.add(price("rw-1", 400), &known).unwrap();
        d.add(Change::Create { title: "Мем 500".to_string(), cost: 2000, ask_input: true, action: None }, &known).unwrap();
        d.add(create("Мем 1", 1), &known).unwrap();
        let v = d.views(Some(known.as_slice()));
        assert_eq!(v[0].lines, vec!["Цена «Мем 50»: 300 → 400".to_string()]);
        assert_eq!(v[1].lines, vec!["Создать награду «Мем 500» за 2000 баллов (зритель пишет текст)".to_string()]);
        assert_eq!(v[2].lines, vec!["Создать награду «Мем 1» за 1 балл".to_string()]);
        let mut d2 = Draft::new();
        d2.add(delete("rw-1"), &known).unwrap();
        assert_eq!(d2.views(None)[0].lines, vec!["Удалить награду «Мем 50»".to_string()]);
        for it in d.items() {
            for line in describe(it) {
                assert!(!line.contains("Update") && !line.contains("Some(") && !line.contains("reward_id"), "без технических слов: {}", line);
            }
        }
    }

    #[test]
    fn stale_items_are_marked() {
        let known = known_one();
        let mut d = Draft::new();
        d.add(price("rw-1", 400), &known).unwrap();
        d.add(create("Новая", 10), &known).unwrap();

        // всё как было — устаревших нет
        assert!(d.views(Some(known.as_slice())).iter().all(|v| v.stale.is_none()));
        // список наград не загружен — определить нельзя
        assert!(d.views(None).iter().all(|v| v.stale.is_none()));

        // награду изменили на сайте
        let changed = vec![k("rw-1", "Мем 50", 350)];
        assert!(d.views(Some(changed.as_slice()))[0].stale.as_ref().unwrap().contains("изменили на сайте"));
        // награду удалили на сайте
        let none: Vec<Known> = Vec::new();
        assert!(d.views(Some(none.as_slice()))[0].stale.as_ref().unwrap().contains("больше нет"));
        // награда стала «чужой»
        let foreign = vec![Known { manageable: false, ..k("rw-1", "Мем 50", 300) }];
        assert!(d.views(Some(foreign.as_slice()))[0].stale.is_some());
        // такое название уже появилось на канале
        let dup = vec![k("rw-1", "Мем 50", 300), k("rw-7", "новая", 5)];
        assert!(d.views(Some(dup.as_slice()))[1].stale.as_ref().unwrap().contains("уже появилась"));
        assert!(d.views(Some(dup.as_slice()))[0].stale.is_none());
    }

    #[test]
    fn restore_drops_garbage_and_keeps_numbering() {
        let good_base = Some(Base { title: "Мем 50".to_string(), cost: 300, enabled: true });
        let items = vec![
            Item { id: 5, change: create("Хорошая", 10), base: None },
            Item { id: 5, change: create("Повтор номера", 10), base: None },
            Item { id: 0, change: create("Нулевой номер", 10), base: None },
            Item { id: 6, change: create("", 10), base: None },
            Item { id: 7, change: create("Цена 0", 0), base: None },
            Item { id: 8, change: price("rw-1", 400), base: good_base.clone() },
            Item { id: 9, change: price("rw-1", 500), base: good_base.clone() },
            Item { id: 10, change: price("../x", 500), base: good_base.clone() },
            Item { id: 11, change: price("rw-2", 500), base: None },
            Item { id: 12, change: delete("rw-3"), base: good_base.clone() },
            Item { id: 13, change: Change::Update { reward_id: "rw-4".to_string(), title: None, cost: None, enabled: None }, base: good_base },
        ];
        let d = Draft::restore(items, 3);
        let ids: Vec<u64> = d.items().iter().map(|i| i.id).collect();
        assert_eq!(ids, vec![5, 8, 12]);
        assert_eq!(d.next_id(), 13, "новые номера не пересекутся со старыми");
        let mut d2 = d.clone();
        d2.add(create("Ещё", 5), &[]).unwrap();
        assert_eq!(d2.items().last().map(|i| i.id), Some(13));
    }

    #[test]
    fn restore_caps_size() {
        let items: Vec<Item> = (1..=(MAX_ITEMS as u64 + 20))
            .map(|i| Item { id: i, change: create(&format!("Н {}", i), 5), base: None })
            .collect();
        assert_eq!(Draft::restore(items, 1).len(), MAX_ITEMS);
    }

    #[test]
    fn send_order_is_deletes_then_updates_then_creates() {
        let mut d = Draft::new();
        let known = vec![k("rw-1", "Один", 100), k("rw-2", "Два", 200), k("rw-3", "Три", 300)];
        d.add(create("Новая", 10), &known).unwrap(); // номер 1
        d.add(price("rw-1", 150), &known).unwrap(); // номер 2
        d.add(delete("rw-2"), &known).unwrap(); // номер 3
        d.add(price("rw-3", 350), &known).unwrap(); // номер 4
        let all: Vec<u64> = d.items().iter().map(|i| i.id).collect();
        let order: Vec<u64> = pick_for_send(d.items(), &all).iter().map(|i| i.id).collect();
        assert_eq!(order, vec![3, 2, 4, 1], "удаление, потом изменения по номеру, потом создание");
    }

    #[test]
    fn pick_for_send_takes_only_chosen_and_ignores_unknown_and_repeats() {
        let mut d = Draft::new();
        let known = vec![k("rw-1", "Один", 100), k("rw-2", "Два", 200)];
        d.add(price("rw-1", 150), &known).unwrap(); // 1
        d.add(price("rw-2", 250), &known).unwrap(); // 2
        let got = pick_for_send(d.items(), &[2, 2, 99]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].id, 2);
        assert!(pick_for_send(d.items(), &[]).is_empty());
    }

    #[test]
    fn title_taken_by_other_ignores_self_and_case() {
        let known = vec![k("rw-1", "Мем 50", 100), k("rw-2", "Мем 100", 200)];
        assert!(title_taken_by_other(&known, "rw-1", " мем 100 "));
        assert!(!title_taken_by_other(&known, "rw-2", "МЕМ 100"), "своё же название не мешает");
        assert!(!title_taken_by_other(&known, "rw-1", "Свободное"));
    }

    #[test]
    fn title_taken_after_removing_the_freeing_item_is_caught_before_sending() {
        // Бета→Гамма (освобождает «Бета»), Альфа→Бета: оба лежат в черновике. Если убрать первый пункт,
        // второй станет конфликтным: ядро при `remove` этого не проверяет, поэтому его останавливает отправка.
        let known = vec![k("rw-a", "Альфа", 100), k("rw-b", "Бета", 100)];
        let rename = |id: &str, t: &str| Change::Update { reward_id: id.to_string(), title: Some(t.to_string()), cost: None, enabled: None };
        let mut d = Draft::new();
        d.add(rename("rw-b", "Гамма"), &known).unwrap(); // номер 1
        d.add(rename("rw-a", "Бета"), &known).unwrap(); // номер 2
        assert!(d.remove(1));
        let left = d.items().iter().find(|i| i.reward_id() == Some("rw-a")).expect("пункт rw-a остался");
        match &left.change {
            Change::Update { reward_id, title: Some(t), .. } => assert!(title_taken_by_other(&known, reward_id, t)),
            _ => panic!("ожидали переименование"),
        }
    }

    #[test]
    fn stops_batch_on_login_and_rate_limit_only() {
        assert!(stops_batch("Нужно войти в Twitch снова."));
        assert!(stops_batch("Сначала войдите в Twitch."));
        assert!(stops_batch("Twitch просит немного подождать. Повторите через минуту."));
        assert!(!stops_batch("Название уже занято другой наградой. Выберите другое."));
        assert!(!stops_batch("Пропущено. Этой награды больше нет на Twitch. Пункт остался в черновике."));
    }

    #[test]
    fn add_many_adds_all_in_one_go() {
        let mut d = Draft::new();
        let r = d.add_many(vec![create("Мем 50", 100), create("Мем 100", 200), create("Мем 500", 900)], &[]).unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(d.len(), 3);
        assert_eq!(d.counts(), (3, 0, 0));
    }

    #[test]
    fn add_many_is_all_or_nothing() {
        let mut d = Draft::new();
        d.add(create("Уже тут", 10), &[]).unwrap();
        let before = d.clone();
        // вторая награда с тем же названием, что и первая из группы
        let e = d.add_many(vec![create("А", 1), create("а", 2)], &[]).unwrap_err();
        assert!(e.contains("Группа не добавлена") && e.contains("«а»"), "{}", e);
        assert_eq!(d, before, "черновик не изменился, нумерация тоже");
        // название уже есть на канале
        let e2 = d.add_many(vec![create("Новая", 1), create("мем 50", 2)], &known_one()).unwrap_err();
        assert!(e2.contains("уже есть"), "{}", e2);
        assert_eq!(d, before);
        // цена 0
        assert!(d.add_many(vec![create("Б", 5), create("В", 0)], &[]).is_err());
        assert_eq!(d, before);
        assert!(d.add_many(vec![], &[]).is_err());
    }

    #[test]
    fn add_many_respects_limit_of_50_rewards() {
        let known: Vec<Known> = (0..48).map(|i| k(&format!("rw-{}", i), &format!("Н{}", i), 10)).collect();
        let mut d = Draft::new();
        // 48 + 2 = 50: помещается
        assert!(d.add_many(vec![create("Новая 1", 1), create("Новая 2", 1)], &known).is_ok());
        // ещё три: больше 50, ни одна не добавляется
        let before = d.clone();
        let e = d.add_many(vec![create("Лишняя 1", 1), create("Лишняя 2", 1)], &known).unwrap_err();
        assert!(e.contains("не больше 50"), "{}", e);
        assert_eq!(d, before);
    }
}
