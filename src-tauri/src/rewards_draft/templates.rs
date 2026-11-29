//! Группы (шаблоны) наград Twitch (этап 3). Чистая логика: без Tauri, без serde, без диска.
//!
//! Шаблон — набор наград: у каждой название, цена в баллах и (если нужно) число мемкоинов MemeAlerts.
//! «Создать группу» превращает шаблон в список правок «создать награду» (`to_changes`), которые `Draft::add_many`
//! кладёт в черновик одним действием: либо все, либо ни одной. На Twitch ничего не уходит до подтверждения (этап 2).
//!
//! * Встроенный шаблон один — «Мемкоины» (50 / 100 / 500 монет). Цены в баллах у него не заданы (`cost == 0`):
//!   их вводит стример перед созданием. Встроенные шаблоны нельзя удалить и перезаписать.
//! * Свои шаблоны хранит `Store` (файл на диске — в `mod.rs`). Пределы: 20 своих шаблонов, до 20 наград в каждом.
//! * Число монет сейчас только хранится и показывается; выдавать монеты будут этапы 4–6.
//! Проверка: файл подключается рядом с `engine.rs`; тесты запускаются командой `npm run test:rust`.

use super::engine::{clean, validate_cost, validate_title, Change};

pub const MAX_TEMPLATES: usize = 20;
pub const MAX_ITEMS: usize = 20;
pub const NAME_MAX: usize = 40;
pub const COINS_MAX: u64 = 1_000_000_000;
/// Id встроенного шаблона «Мемкоины».
pub const BUILTIN_MEM_ID: &str = "builtin-memcoins";

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Одна награда шаблона.
#[derive(Debug, Clone, PartialEq)]
pub struct TplItem {
    pub title: String,
    /// Цена в баллах; 0 — «не задана, спросить у стримера» (только у встроенных шаблонов).
    pub cost: u64,
    /// Сколько мемкоинов MemeAlerts даёт награда (если шаблон про монеты).
    pub coins: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub items: Vec<TplItem>,
    pub builtin: bool,
}

/// Встроенные шаблоны.
pub fn builtin() -> Vec<Template> {
    let item = |coins: u64| TplItem { title: format!("Мемкоины {}", coins), cost: 0, coins: Some(coins) };
    vec![Template {
        id: BUILTIN_MEM_ID.to_string(),
        name: "Мемкоины".to_string(),
        items: vec![item(50), item(100), item(500)],
        builtin: true,
    }]
}

/// Проверка и очистка своего шаблона. Возвращает очищенные название и награды.
/// Цена у своих наград обязательна (хотя бы 1 балл), названия внутри шаблона не повторяются (без учёта регистра).
pub fn validate_custom(name: &str, items: Vec<TplItem>) -> Result<(String, Vec<TplItem>), String> {
    let n = clean(name, 200);
    let len = n.chars().count();
    if len == 0 || len > NAME_MAX {
        return Err(format!("Название группы — от 1 до {} знаков.", NAME_MAX));
    }
    if items.is_empty() {
        return Err("В группе должна быть хотя бы одна награда.".to_string());
    }
    if items.len() > MAX_ITEMS {
        return Err(format!("В группе не больше {} наград.", MAX_ITEMS));
    }
    let mut out: Vec<TplItem> = Vec::with_capacity(items.len());
    for it in items {
        let title = validate_title(&it.title)?;
        validate_cost(it.cost).map_err(|e| format!("Награда «{}»: {}", title, e))?;
        let coins = match it.coins {
            Some(c) if c == 0 || c > COINS_MAX => {
                return Err(format!("Награда «{}»: число монет — от 1 до {}.", title, COINS_MAX));
            }
            other => other,
        };
        if out.iter().any(|x| same(&x.title, &title)) {
            return Err(format!("В группе два раза встречается название «{}».", title));
        }
        out.push(TplItem { title, cost: it.cost, coins });
    }
    Ok((n, out))
}

/// Превращает шаблон в правки «создать награду». `costs` — цены, которые стример подтвердил в окне: по одной на каждую
/// награду шаблона, по порядку (они же заменяют цены по умолчанию). Название и цена проверяются теми же правилами.
pub fn to_changes(t: &Template, costs: &[u64]) -> Result<Vec<Change>, String> {
    if t.items.is_empty() {
        return Err("В группе нет ни одной награды.".to_string());
    }
    if costs.len() != t.items.len() {
        return Err("Цены не совпадают с составом группы. Откройте список групп заново.".to_string());
    }
    let mut out: Vec<Change> = Vec::with_capacity(t.items.len());
    for (it, &cost) in t.items.iter().zip(costs.iter()) {
        let title = validate_title(&it.title)?;
        validate_cost(cost).map_err(|e| format!("Награда «{}»: {}", title, e))?;
        // награда с числом монет просит у зрителя комментарий: там он пишет свой ник в MemeAlerts (запасной путь — имя в Twitch)
        out.push(Change::Create { title, cost, ask_input: it.coins.is_some(), action: None });
    }
    Ok(out)
}

/// Свои шаблоны пользователя.
#[derive(Debug, Clone, PartialEq)]
pub struct Store {
    items: Vec<Template>,
    next_id: u64,
}

impl Default for Store {
    fn default() -> Self {
        Store::new()
    }
}

fn user_id(n: u64) -> String {
    format!("u{}", n)
}

impl Store {
    pub fn new() -> Store {
        Store { items: Vec::new(), next_id: 1 }
    }

    pub fn custom(&self) -> &[Template] {
        &self.items
    }

    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    /// Встроенные и свои шаблоны (сначала встроенные).
    pub fn all(&self) -> Vec<Template> {
        let mut v = builtin();
        v.extend(self.items.iter().cloned());
        v
    }

    pub fn find(&self, id: &str) -> Option<Template> {
        self.all().into_iter().find(|t| t.id == id)
    }

    /// Сохранить свой шаблон. Название группы не должно совпадать с уже существующим (без учёта регистра).
    pub fn add(&mut self, name: &str, items: Vec<TplItem>) -> Result<String, String> {
        let (name, items) = validate_custom(name, items)?;
        if self.items.len() >= MAX_TEMPLATES {
            return Err(format!("Своих групп не больше {}. Удалите ненужные.", MAX_TEMPLATES));
        }
        if self.all().iter().any(|t| same(&t.name, &name)) {
            return Err(format!("Группа «{}» уже есть. Выберите другое название.", name));
        }
        let id = user_id(self.next_id);
        self.next_id += 1;
        self.items.push(Template { id: id.clone(), name, items, builtin: false });
        Ok(id)
    }

    /// Удалить свой шаблон. Встроенный удалить нельзя (вернётся `Err`); `Ok(false)` — такого уже нет.
    pub fn remove(&mut self, id: &str) -> Result<bool, String> {
        if builtin().iter().any(|t| t.id == id) {
            return Err("Встроенную группу удалить нельзя.".to_string());
        }
        match self.items.iter().position(|t| t.id == id) {
            Some(p) => {
                self.items.remove(p);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Собрать из прочитанного с диска: испорченное и лишнее отбрасывается, правила те же, что в `add`.
    pub fn restore(list: Vec<Template>, next_id: u64) -> Store {
        let mut s = Store::new();
        let mut max_n: u64 = 0;
        for t in list {
            if s.items.len() >= MAX_TEMPLATES {
                break;
            }
            let n = match t.id.strip_prefix('u').and_then(|x| x.parse::<u64>().ok()) {
                Some(n) if n >= 1 => n,
                _ => continue,
            };
            if s.items.iter().any(|x| x.id == t.id) {
                continue;
            }
            let (name, items) = match validate_custom(&t.name, t.items) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if s.all().iter().any(|x| same(&x.name, &name)) {
                continue;
            }
            max_n = max_n.max(n);
            s.items.push(Template { id: t.id, name, items, builtin: false });
        }
        s.next_id = next_id.max(max_n + 1).max(1);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::engine::{Draft, Known, Outcome};

    fn it(title: &str, cost: u64, coins: Option<u64>) -> TplItem {
        TplItem { title: title.to_string(), cost, coins }
    }

    #[test]
    fn builtin_memcoins_has_three_rewards_without_prices() {
        let b = builtin();
        assert_eq!(b.len(), 1);
        let t = &b[0];
        assert!(t.builtin);
        assert_eq!(t.id, BUILTIN_MEM_ID);
        let coins: Vec<Option<u64>> = t.items.iter().map(|i| i.coins).collect();
        assert_eq!(coins, vec![Some(50), Some(100), Some(500)]);
        assert!(t.items.iter().all(|i| i.cost == 0), "цены вводит стример");
        assert_eq!(t.items[0].title, "Мемкоины 50");
    }

    #[test]
    fn builtin_titles_pass_the_reward_rules() {
        for t in builtin() {
            for i in &t.items {
                assert!(validate_title(&i.title).is_ok());
            }
        }
    }

    #[test]
    fn to_changes_uses_costs_from_the_window() {
        let t = builtin().remove(0);
        let ch = to_changes(&t, &[100, 200, 900]).unwrap();
        assert_eq!(ch.len(), 3);
        match &ch[2] {
            Change::Create { title, cost, ask_input, action } => {
                assert_eq!((title.as_str(), *cost, *ask_input, action.is_none()), ("Мемкоины 500", 900, true, true));
            }
            _ => panic!("ожидали создание"),
        }
    }

    #[test]
    fn to_changes_rejects_missing_zero_and_wrong_count() {
        let t = builtin().remove(0);
        let e = to_changes(&t, &[100, 0, 900]).unwrap_err();
        assert!(e.contains("Мемкоины 100") && e.contains("хотя бы 1 балл"), "{}", e);
        assert!(to_changes(&t, &[100, 200]).is_err());
        assert!(to_changes(&t, &[100, 200, 300, 400]).is_err());
        assert!(to_changes(&Template { id: "u1".into(), name: "Пустая".into(), items: vec![], builtin: false }, &[]).is_err());
    }

    #[test]
    fn group_goes_into_draft_in_one_go_and_nothing_if_one_fails() {
        let t = builtin().remove(0);
        let mut d = Draft::new();
        let r = d.add_many(to_changes(&t, &[100, 200, 900]).unwrap(), &[]).unwrap();
        assert_eq!(r.len(), 3);
        assert!(r.iter().all(|o| matches!(o, Outcome::Added(_))));
        assert_eq!(d.counts(), (3, 0, 0));
        // вторая попытка: названия уже лежат в черновике → ничего не добавляется
        let before = d.clone();
        assert!(d.add_many(to_changes(&t, &[1, 2, 3]).unwrap(), &[]).is_err());
        assert_eq!(d, before);
        // название уже есть на канале
        let known = vec![Known { id: "rw-1".into(), title: "мемкоины 100".into(), cost: 5, enabled: true, manageable: false }];
        let mut d2 = Draft::new();
        assert!(d2.add_many(to_changes(&t, &[1, 2, 3]).unwrap(), &known).is_err());
        assert!(d2.is_empty());
    }

    #[test]
    fn custom_template_is_validated() {
        let ok = validate_custom("  Мои награды ", vec![it(" Привет ", 10, None), it("Пока", 20, Some(7))]).unwrap();
        assert_eq!(ok.0, "Мои награды");
        assert_eq!(ok.1[0].title, "Привет");
        assert!(validate_custom("", vec![it("А", 1, None)]).is_err());
        assert!(validate_custom(&"я".repeat(NAME_MAX + 1), vec![it("А", 1, None)]).is_err());
        assert!(validate_custom("Г", vec![]).is_err());
        assert!(validate_custom("Г", vec![it("", 1, None)]).is_err());
        assert!(validate_custom("Г", vec![it(&"я".repeat(46), 1, None)]).is_err());
        assert!(validate_custom("Г", vec![it("А", 0, None)]).is_err(), "у своих цена обязательна");
        assert!(validate_custom("Г", vec![it("А", 1, Some(0))]).is_err());
        assert!(validate_custom("Г", vec![it("А", 1, Some(COINS_MAX + 1))]).is_err());
        assert!(validate_custom("Г", vec![it("А", 1, None), it(" а ", 2, None)]).is_err(), "повтор названия");
        let many: Vec<TplItem> = (0..=MAX_ITEMS).map(|i| it(&format!("Н{}", i), 1, None)).collect();
        assert!(validate_custom("Г", many).is_err());
    }

    #[test]
    fn store_adds_removes_and_numbers_do_not_repeat() {
        let mut s = Store::new();
        let a = s.add("Первая", vec![it("А", 1, None)]).unwrap();
        let b = s.add("Вторая", vec![it("Б", 2, None)]).unwrap();
        assert_eq!((a.as_str(), b.as_str()), ("u1", "u2"));
        assert_eq!(s.remove("u2"), Ok(true));
        assert_eq!(s.remove("u2"), Ok(false));
        let c = s.add("Третья", vec![it("В", 3, None)]).unwrap();
        assert_eq!(c, "u3", "номер удалённой группы не используется снова");
        assert_eq!(s.all().len(), 3, "встроенная + две свои");
        assert_eq!(s.all()[0].id, BUILTIN_MEM_ID);
        assert!(s.find("u3").is_some() && s.find("нет").is_none());
    }

    #[test]
    fn store_protects_builtin_and_duplicate_names_and_limit() {
        let mut s = Store::new();
        assert!(s.remove(BUILTIN_MEM_ID).is_err(), "встроенную удалить нельзя");
        assert!(s.add(" мемкоины ", vec![it("А", 1, None)]).is_err(), "имя встроенной занято");
        s.add("Своя", vec![it("А", 1, None)]).unwrap();
        assert!(s.add("СВОЯ", vec![it("Б", 1, None)]).is_err());
        let mut full = Store::new();
        for i in 0..MAX_TEMPLATES {
            full.add(&format!("Г{}", i), vec![it("А", 1, None)]).unwrap();
        }
        assert!(full.add("Лишняя", vec![it("А", 1, None)]).is_err());
    }

    #[test]
    fn restore_drops_garbage_and_keeps_numbering() {
        let good = Template { id: "u5".into(), name: "Хорошая".into(), items: vec![it("А", 1, None)], builtin: false };
        let bad_id = Template { id: "x1".into(), name: "Плохой id".into(), items: vec![it("А", 1, None)], builtin: false };
        let dup_id = good.clone();
        let zero_price = Template { id: "u6".into(), name: "Без цены".into(), items: vec![it("А", 0, None)], builtin: false };
        let clash = Template { id: "u7".into(), name: "мемкоины".into(), items: vec![it("А", 1, None)], builtin: false };
        let empty = Template { id: "u8".into(), name: "Пустая".into(), items: vec![], builtin: false };
        let s = Store::restore(vec![good, bad_id, dup_id, zero_price, clash, empty], 2);
        assert_eq!(s.custom().len(), 1);
        assert_eq!(s.custom()[0].id, "u5");
        assert!(!s.custom()[0].builtin, "флаг «встроенная» из файла не берётся");
        assert_eq!(s.next_id(), 6, "следующий номер больше всех прочитанных");
        // слишком много шаблонов
        let list: Vec<Template> = (1..=(MAX_TEMPLATES as u64 + 5))
            .map(|n| Template { id: format!("u{}", n), name: format!("Г{}", n), items: vec![it("А", 1, None)], builtin: false })
            .collect();
        assert_eq!(Store::restore(list, 1).custom().len(), MAX_TEMPLATES);
    }
}
