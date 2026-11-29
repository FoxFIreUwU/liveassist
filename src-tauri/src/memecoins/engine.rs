//! Мемкоины за баллы: чистая логика без Tauri, serde и сети (проверяется одним `rustc --edition 2021 --test`).
//!
//! Таблица «награда Twitch → N мемкоинов MemeAlerts» (`Rules`), решение, что делать с пришедшим выкупом (`plan`),
//! очередь выдач (`Pipeline`: по одному, без повторов, с пределом) и готовые русские тексты.
//! Сами запросы к MemeAlerts и к Twitch — в `mod.rs`; правила «найден / не найден / ошибка» — в `memealerts/engine.rs`.
//!
//! Правило проекта: если награда есть в этой таблице, выкуп обрабатывает ТОЛЬКО эта вкладка. Сценарии раздела «Баллы» и
//! старое «действие награды» для неё не запускаются (решает `mod.rs`: `handle_redemption` вызывается первым).

use std::collections::VecDeque;

/// Не больше наград в таблице (столько же, сколько наград на канале Twitch).
pub const MAX_RULES: usize = 50;
/// Предел монет за один выкуп. Должен совпадать с `memealerts::engine::COINS_MAX` (это проверяет `mod.rs`).
pub const COINS_MAX: u64 = 100_000;
/// Сколько выкупов может ждать своей очереди. Лишние остаются в очереди Twitch нетронутыми.
pub const PENDING_MAX: usize = 100;
/// Сколько последних номеров выкупов помним, чтобы не выдать монеты дважды за один выкуп.
pub const SEEN_MAX: usize = 200;

/// Тот же вид номера, что принимает `rewards_draft::engine::id_ok` (совпадение проверяет тест в `mod.rs`).
pub fn id_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// «1 мемкоин», «2 мемкоина», «5 мемкоинов».
pub fn coins_word(n: u64) -> &'static str {
    let (m10, m100) = (n % 10, n % 100);
    if m10 == 1 && m100 != 11 {
        "мемкоин"
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        "мемкоина"
    } else {
        "мемкоинов"
    }
}

// ---------------------------------------------------------------------------------------------
// Таблица
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub reward_id: String,
    pub coins: u64,
}

/// Что про награду известно из списка наград канала.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Known {
    /// Создана в StreamAssist: только у таких программа может закрыть выкуп.
    pub manageable: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rules {
    list: Vec<Rule>,
}

impl Rules {
    pub fn new() -> Rules {
        Rules { list: Vec::new() }
    }

    pub fn all(&self) -> &[Rule] {
        &self.list
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn get(&self, reward_id: &str) -> Option<u64> {
        self.list.iter().find(|r| r.reward_id == reward_id).map(|r| r.coins)
    }

    /// Проверка числа монет (1…`COINS_MAX`).
    pub fn check_coins(coins: u64) -> Result<u64, String> {
        if coins == 0 {
            Err("Укажите, сколько мемкоинов выдавать: хотя бы 1.".to_string())
        } else if coins > COINS_MAX {
            Err(format!("Слишком много мемкоинов за один выкуп: не больше {}.", COINS_MAX))
        } else {
            Ok(coins)
        }
    }

    /// Задать или заменить число монет награды. `reward` — что известно о награде из списка канала (`None` — такой награды нет).
    pub fn set(&mut self, reward_id: &str, coins: u64, reward: Option<Known>) -> Result<(), String> {
        if !id_ok(reward_id) {
            return Err("Не удалось определить награду.".to_string());
        }
        let known = reward.ok_or_else(|| "Такой награды нет в списке канала. Обновите список наград.".to_string())?;
        if !known.manageable {
            return Err("Эта награда создана на сайте Twitch: программа не сможет закрыть её выкуп. Создайте награду в StreamAssist (группа «Мемкоины» или кнопка «Создать награду»).".to_string());
        }
        Rules::check_coins(coins)?;
        if let Some(r) = self.list.iter_mut().find(|r| r.reward_id == reward_id) {
            r.coins = coins;
            return Ok(());
        }
        if self.list.len() >= MAX_RULES {
            return Err(format!("В таблице уже {} наград: это предел.", MAX_RULES));
        }
        self.list.push(Rule { reward_id: reward_id.to_string(), coins });
        Ok(())
    }

    /// Убрать награду из таблицы. `true` — она там была.
    pub fn remove(&mut self, reward_id: &str) -> bool {
        let before = self.list.len();
        self.list.retain(|r| r.reward_id != reward_id);
        self.list.len() != before
    }

    /// Собрать таблицу из строк файла. Неверные строки (плохой номер, 0 или слишком много монет, повтор) отбрасываются;
    /// строк больше предела — лишние тоже. Второе число — сколько строк отброшено.
    pub fn restore(rows: Vec<(String, u64)>) -> (Rules, usize) {
        let mut rules = Rules::new();
        let mut dropped = 0;
        for (id, coins) in rows {
            let ok = id_ok(&id) && Rules::check_coins(coins).is_ok() && rules.get(&id).is_none() && rules.list.len() < MAX_RULES;
            if ok {
                rules.list.push(Rule { reward_id: id, coins });
            } else {
                dropped += 1;
            }
        }
        (rules, dropped)
    }
}

// ---------------------------------------------------------------------------------------------
// Решение по выкупу
// ---------------------------------------------------------------------------------------------

/// Выкуп, как его видит это ядро (только нужные поля).
#[derive(Debug, Clone, Copy)]
pub struct Redeem<'a> {
    pub id: &'a str,
    pub reward_id: &'a str,
    pub title: &'a str,
    /// `unfulfilled` / `fulfilled` / `canceled`.
    pub status: &'a str,
    pub user_name: &'a str,
    pub user_login: &'a str,
    /// Комментарий зрителя к награде (пусто, если награда ничего не спрашивает). Здесь зритель пишет свой ник в MemeAlerts.
    pub user_input: &'a str,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// Награды нет в таблице: выкуп обрабатывают сценарии и «действие награды», как раньше.
    NotMine,
    /// Выкуп наш, но делать нечего или нельзя; в Twitch ничего не отправляется. Строка — для ленты событий.
    Leave(String),
    /// Выкуп наш, но выдать нельзя (например, MemeAlerts не подключён): выкуп закрывается как «отменён», баллы возвращаются.
    Fail(String),
    /// Выдать `coins` зрителю; ник для поиска — по очереди из `nicks` (первый, потом запасные).
    Grant { coins: u64, nicks: Vec<String> },
}

/// Ники для поиска: сначала отображаемое имя, затем логин (если отличается без учёта регистра). Пустые отбрасываются.
pub fn nick_candidates(user_name: &str, user_login: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in [user_name, user_login] {
        let n = raw.trim();
        if n.is_empty() {
            continue;
        }
        if out.iter().any(|o| o.to_lowercase() == n.to_lowercase()) {
            continue;
        }
        out.push(n.to_string());
    }
    out
}

/// Ники для поиска в MemeAlerts. Если зритель написал ник в комментарии к награде — ищем ТОЛЬКО его (без «@» в начале, пробелы по краям
/// убираются): имя в MemeAlerts может отличаться от имени в Twitch, и зритель сам знает, кому начислять. Опечатка = «не найден», выкуп отменяется,
/// баллы возвращаются (зритель может повторить). Комментария нет — запасной путь: отображаемое имя Twitch, затем логин (`nick_candidates`).
pub fn viewer_nicks(comment: &str, user_name: &str, user_login: &str) -> Vec<String> {
    let c = comment.trim().trim_start_matches('@').trim();
    if !c.is_empty() {
        return vec![c.to_string()];
    }
    nick_candidates(user_name, user_login)
}

/// Что делать с выкупом.
/// * `manageable` — награда создана в StreamAssist (`None` — награды нет в списке канала);
/// * `connected` — в программе сохранены токен и ID стримера MemeAlerts.
pub fn plan(rules: &Rules, r: &Redeem, manageable: Option<bool>, connected: bool) -> Plan {
    let Some(coins) = rules.get(r.reward_id) else { return Plan::NotMine };
    if r.status != "unfulfilled" {
        return Plan::Leave(format!(
            "Мемкоины: выкуп «{}» от {} уже закрыт или не ждёт решения; монеты не выдавались.",
            r.title, r.user_name
        ));
    }
    if manageable != Some(true) {
        return Plan::Leave(format!(
            "Мемкоины: награда «{}» не создана в StreamAssist (или её нет в списке канала), выкуп закрыть нельзя; монеты не выдавались.",
            r.title
        ));
    }
    if !connected {
        return Plan::Fail("MemeAlerts не подключён: сначала подключите его в «Подключениях». Баллы возвращены.".to_string());
    }
    let nicks = viewer_nicks(r.user_input, r.user_name, r.user_login);
    if nicks.is_empty() {
        return Plan::Fail("у зрителя нет имени, найти его в MemeAlerts нельзя. Баллы возвращены.".to_string());
    }
    Plan::Grant { coins, nicks }
}

/// Строка о том, как закончилось закрытие выкупа, если оно не удалось. `None` — всё в порядке (говорить нечего).
/// `granted` — монеты выданы; `closed` — результат смены статуса выкупа в Twitch.
pub fn closing_note(granted: bool, closed: &Result<(), String>) -> Option<String> {
    match (granted, closed) {
        (_, Ok(())) => None,
        (true, Err(e)) => Some(format!(
            "Монеты выданы, но выкуп закрыть не удалось: {} Закройте его на сайте Twitch как «выполнен», повторно выдавать не нужно.",
            e
        )),
        (false, Err(e)) => Some(format!(
            "Монеты не выданы, и баллы вернуть не удалось: {} Верните баллы на сайте Twitch.",
            e
        )),
    }
}

// ---------------------------------------------------------------------------------------------
// Очередь выдач
// ---------------------------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
pub enum Admit {
    /// Выкуп уже принимали (повторное событие): ничего не делать.
    Duplicate,
    /// Очередь полна: выкуп остаётся в очереди Twitch нетронутым.
    Full,
    /// Принят. `start` — рабочая задача сейчас не идёт, её надо запустить.
    Queued { start: bool },
}

/// Очередь «по одному». Хранит и последние принятые номера выкупов (предел `SEEN_MAX`), и ожидающие задачи (предел `PENDING_MAX`).
#[derive(Debug)]
pub struct Pipeline<T> {
    queue: VecDeque<T>,
    running: bool,
    seen: VecDeque<String>,
}

impl<T> Pipeline<T> {
    pub fn new() -> Pipeline<T> {
        Pipeline { queue: VecDeque::new(), running: false, seen: VecDeque::new() }
    }

    pub fn pending(&self) -> usize {
        self.queue.len()
    }

    /// Принять задачу по выкупу `id`.
    pub fn admit(&mut self, id: &str, job: T) -> Admit {
        if self.seen.iter().any(|s| s == id) {
            return Admit::Duplicate;
        }
        if self.queue.len() >= PENDING_MAX {
            return Admit::Full;
        }
        self.seen.push_back(id.to_string());
        while self.seen.len() > SEEN_MAX {
            self.seen.pop_front();
        }
        self.queue.push_back(job);
        let start = !self.running;
        self.running = true;
        Admit::Queued { start }
    }

    /// Следующая задача. Когда очередь пуста, рабочая задача считается закончившейся (следующий `admit` вернёт `start: true`).
    pub fn next(&mut self) -> Option<T> {
        let job = self.queue.pop_front();
        if job.is_none() {
            self.running = false;
        }
        job
    }
}

// ---------------------------------------------------------------------------------------------
// Нода «Выдать мемкоины» в сценариях
// ---------------------------------------------------------------------------------------------

/// Решение для ноды «Выдать мемкоины»: выдавать или нет.
#[derive(Debug, Clone, PartialEq)]
pub enum FlowPlan {
    /// Выдать; ники для поиска — как у вкладки (`nick_candidates`).
    Grant { nicks: Vec<String> },
    /// Не выдавать (сценарий пойдёт по выходу «не выдано»). Строка — для ленты событий.
    Skip(String),
}

/// Те же правила безопасности, что у вкладки «Мемкоины» (`plan`): монеты выдаём, только если выкуп ждёт решения и программа
/// умеет его закрыть (награда создана в StreamAssist) — иначе зритель получил бы монеты, а выкуп навсегда остался бы в очереди.
/// Решение о закрытии выкупа здесь не принимается: его принимают ноды «Выполнено» и «Вернуть баллы» самого сценария.
pub fn flow_plan(r: &Redeem, manageable: Option<bool>, connected: bool) -> FlowPlan {
    if r.status != "unfulfilled" {
        return FlowPlan::Skip(format!(
            "Мемкоины (сценарий): выкуп «{}» от {} уже закрыт или не ждёт решения; монеты не выдавались.",
            r.title, r.user_name
        ));
    }
    if manageable != Some(true) {
        return FlowPlan::Skip(format!(
            "Мемкоины (сценарий): награда «{}» не создана в StreamAssist (или её нет в списке канала), выкуп закрыть нельзя; монеты не выдавались.",
            r.title
        ));
    }
    if !connected {
        return FlowPlan::Skip("Мемкоины (сценарий): MemeAlerts не подключён, монеты не выдавались. Подключите его в «Подключениях».".to_string());
    }
    let nicks = viewer_nicks(r.user_input, r.user_name, r.user_login);
    if nicks.is_empty() {
        return FlowPlan::Skip("Мемкоины (сценарий): у зрителя нет имени, найти его в MemeAlerts нельзя; монеты не выдавались.".to_string());
    }
    FlowPlan::Grant { nicks }
}

/// Ключ «один выкуп, одна нода»: повторное событие того же выкупа не выдаст монеты второй раз, а две РАЗНЫЕ ноды
/// (две «Выдать мемкоины» подряд или в двух сценариях) выдают каждая своё — это решение автора сценария.
/// Начинается с `flow:`, поэтому не совпадёт с номером выкупа, который вкладка «Мемкоины» кладёт в ту же очередь.
pub fn flow_key(redemption_id: &str, scenario: usize, node_id: &str) -> String {
    format!("flow:{}:{}:{}", redemption_id, scenario, node_id)
}

// ---------------------------------------------------------------------------------------------
// Ручная выдача стримером (без выкупа награды)
// ---------------------------------------------------------------------------------------------

/// Сколько зрителей можно выбрать за одну выдачу (защита от случайного «выдать всем» на тысячи человек).
pub const MANUAL_MAX: usize = 500;
/// Сколько строк «не получили» хранится в итоге выдачи (остальные считаются числом).
pub const FAILED_KEEP: usize = 20;

/// Проверяет выбор стримера: хотя бы один зритель, не больше `MANUAL_MAX`, все есть в загруженном списке, число монет 1…`COINS_MAX`.
/// Повторы убираются, порядок сохраняется. Возвращает пары (номер, имя) из списка. `known` — загруженный список (номер, имя).
pub fn check_manual(ids: &[String], known: &[(String, String)], coins: u64) -> Result<Vec<(String, String)>, String> {
    Rules::check_coins(coins)?;
    let mut out: Vec<(String, String)> = Vec::new();
    for id in ids {
        if out.iter().any(|(i, _)| i == id) {
            continue;
        }
        match known.iter().find(|(i, _)| i == id) {
            Some((i, n)) => out.push((i.clone(), n.clone())),
            None => return Err("Одного из выбранных зрителей нет в загруженном списке. Загрузите список заново.".to_string()),
        }
    }
    if out.is_empty() {
        return Err("Выберите хотя бы одного зрителя.".to_string());
    }
    if out.len() > MANUAL_MAX {
        return Err(format!("За один раз можно выдать не больше чем {} зрителям. Выбрано: {}.", MANUAL_MAX, out.len()));
    }
    Ok(out)
}

/// Добавляет найденного по нику зрителя в загруженный список (повтор по номеру не добавляется). `true` — добавлен новый.
/// Предел списка тот же, что при загрузке (`limit`).
pub fn add_known(list: &mut Vec<(String, String)>, id: &str, name: &str, limit: usize) -> Result<bool, String> {
    if list.iter().any(|(i, _)| i == id) {
        return Ok(false);
    }
    if list.len() >= limit {
        return Err("Список зрителей переполнен.".to_string());
    }
    list.push((id.to_string(), name.to_string()));
    Ok(true)
}

/// Ход и итог ручной выдачи. Одна выдача за раз (`running`); окно показывает счётчики и несколько последних неудач.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    pub running: bool,
    pub total: usize,
    pub done: usize,
    pub granted: usize,
    /// Сколько мемкоинов выдаётся каждому.
    pub coins: u64,
    /// Строки «Имя — причина» (не больше `FAILED_KEEP`).
    pub failed: Vec<String>,
    /// Сколько неудач не поместилось в `failed`.
    pub failed_more: usize,
    /// Выдача остановлена досрочно: причина (токен не принят, слишком много запросов, MemeAlerts отключили).
    pub stopped: Option<String>,
}

impl Run {
    pub fn start(total: usize, coins: u64) -> Run {
        Run { running: true, total, coins, ..Run::default() }
    }

    pub fn ok(&mut self) {
        self.done += 1;
        self.granted += 1;
    }

    pub fn fail(&mut self, line: String) {
        self.done += 1;
        if self.failed.len() < FAILED_KEEP {
            self.failed.push(line);
        } else {
            self.failed_more += 1;
        }
    }

    pub fn stop(&mut self, why: String) {
        self.stopped = Some(why);
    }

    pub fn finish(&mut self) {
        self.running = false;
    }

    /// Сколько зрителей ничего не получили (включая тех, до кого выдача не дошла из-за остановки).
    pub fn missed(&self) -> usize {
        self.total.saturating_sub(self.granted)
    }
}

/// Строка для ленты событий об итоге ручной выдачи. Токена и адресов в ней нет.
pub fn run_summary(run: &Run) -> String {
    let mut text = format!(
        "Мемкоины (вручную): по {} {} получили {} из {} зрителей.",
        run.coins,
        coins_word(run.coins),
        run.granted,
        run.total
    );
    if run.missed() > 0 {
        text.push_str(&format!(" Не получили: {}.", run.missed()));
    }
    if let Some(why) = &run.stopped {
        text.push_str(&format!(" Выдача остановлена: {}", why));
    }
    text
}

// ---------------------------------------------------------------------------------------------
// Тесты
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: Option<Known> = Some(Known { manageable: true });

    fn redeem<'a>(reward_id: &'a str, status: &'a str) -> Redeem<'a> {
        Redeem { id: "r1", reward_id, title: "Мем 50", status, user_name: "Фокс", user_login: "fox", user_input: "" }
    }

    #[test]
    fn set_checks_reward_and_coins() {
        let mut r = Rules::new();
        assert!(r.set("a-1", 50, OWN).is_ok());
        assert_eq!(r.get("a-1"), Some(50));
        assert!(r.set("a-1", 100, OWN).is_ok()); // замена, не второй пункт
        assert_eq!((r.len(), r.get("a-1")), (1, Some(100)));
        assert!(r.set("a-2", 0, OWN).is_err());
        assert!(r.set("a-2", COINS_MAX + 1, OWN).is_err());
        assert!(r.set("a-2", COINS_MAX, OWN).is_ok());
        assert!(r.set("../x", 5, OWN).is_err());
        assert!(r.set("", 5, OWN).is_err());
        assert!(r.set("a-3", 5, None).unwrap_err().contains("нет в списке"));
        assert!(r.set("a-3", 5, Some(Known { manageable: false })).unwrap_err().contains("сайте Twitch"));
        assert_eq!(r.len(), 2); // отказы ничего не добавили
    }

    #[test]
    fn rules_are_limited_to_fifty() {
        let mut r = Rules::new();
        for i in 0..MAX_RULES {
            assert!(r.set(&format!("id{}", i), 1, OWN).is_ok());
        }
        assert!(r.set("one-more", 1, OWN).unwrap_err().contains("предел"));
        assert!(r.set("id0", 7, OWN).is_ok()); // замена существующей работает и при полной таблице
        assert_eq!(r.get("id0"), Some(7));
    }

    #[test]
    fn remove_reports_whether_it_existed() {
        let mut r = Rules::new();
        r.set("a", 5, OWN).unwrap();
        assert!(r.remove("a"));
        assert!(!r.remove("a"));
        assert_eq!(r.len(), 0);
    }

    #[test]
    fn restore_drops_bad_rows() {
        let rows = vec![
            ("ok-1".to_string(), 50),
            ("ok-1".to_string(), 60),      // повтор
            ("bad id".to_string(), 5),     // пробел в номере
            ("zero".to_string(), 0),
            ("huge".to_string(), COINS_MAX + 1),
            ("ok-2".to_string(), 500),
        ];
        let (r, dropped) = Rules::restore(rows);
        assert_eq!(dropped, 4);
        assert_eq!(r.all().iter().map(|x| x.reward_id.as_str()).collect::<Vec<_>>(), vec!["ok-1", "ok-2"]);
        assert_eq!(r.get("ok-1"), Some(50));
        let many: Vec<(String, u64)> = (0..MAX_RULES + 5).map(|i| (format!("i{}", i), 1)).collect();
        let (r, dropped) = Rules::restore(many);
        assert_eq!((r.len(), dropped), (MAX_RULES, 5));
    }

    #[test]
    fn plan_not_mine_when_reward_is_not_in_table() {
        let r = Rules::new();
        assert_eq!(plan(&r, &redeem("zzz", "unfulfilled"), Some(true), true), Plan::NotMine);
    }

    #[test]
    fn plan_grants_when_everything_is_in_order() {
        let mut r = Rules::new();
        r.set("a-1", 50, OWN).unwrap();
        match plan(&r, &redeem("a-1", "unfulfilled"), Some(true), true) {
            Plan::Grant { coins, nicks } => {
                assert_eq!(coins, 50);
                assert_eq!(nicks, vec!["Фокс".to_string(), "fox".to_string()]);
            }
            other => panic!("ожидали выдачу, получили {:?}", other),
        }
    }

    #[test]
    fn plan_leaves_closed_and_foreign_redemptions() {
        let mut r = Rules::new();
        r.set("a-1", 50, OWN).unwrap();
        assert!(matches!(plan(&r, &redeem("a-1", "fulfilled"), Some(true), true), Plan::Leave(_)));
        assert!(matches!(plan(&r, &redeem("a-1", "canceled"), Some(true), true), Plan::Leave(_)));
        assert!(matches!(plan(&r, &redeem("a-1", "unfulfilled"), Some(false), true), Plan::Leave(_)));
        assert!(matches!(plan(&r, &redeem("a-1", "unfulfilled"), None, true), Plan::Leave(_)));
    }

    #[test]
    fn plan_fails_when_memealerts_is_not_connected() {
        let mut r = Rules::new();
        r.set("a-1", 50, OWN).unwrap();
        match plan(&r, &redeem("a-1", "unfulfilled"), Some(true), false) {
            Plan::Fail(text) => assert!(text.contains("не подключён") && text.contains("возвращены")),
            other => panic!("{:?}", other),
        }
    }

    #[test]
    fn plan_fails_for_nameless_viewer() {
        let mut r = Rules::new();
        r.set("a-1", 5, OWN).unwrap();
        let red = Redeem { user_name: "  ", user_login: "", ..redeem("a-1", "unfulfilled") };
        assert!(matches!(plan(&r, &red, Some(true), true), Plan::Fail(_)));
    }

    #[test]
    fn nick_candidates_dedup_without_case() {
        assert_eq!(nick_candidates("Fox", "fox"), vec!["Fox".to_string()]);
        assert_eq!(nick_candidates("", "fox"), vec!["fox".to_string()]);
        assert_eq!(nick_candidates(" Фокс ", "foxyandria"), vec!["Фокс".to_string(), "foxyandria".to_string()]);
        assert!(nick_candidates("", " ").is_empty());
    }

    #[test]
    fn closing_note_is_silent_on_success_and_loud_on_failure() {
        assert_eq!(closing_note(true, &Ok(())), None);
        assert_eq!(closing_note(false, &Ok(())), None);
        let granted = closing_note(true, &Err("Twitch не ответил.".to_string())).unwrap();
        assert!(granted.contains("Монеты выданы") && granted.contains("повторно выдавать не нужно"));
        let refused = closing_note(false, &Err("Twitch не ответил.".to_string())).unwrap();
        assert!(refused.contains("Монеты не выданы") && refused.contains("Верните баллы"));
    }

    #[test]
    fn coins_word_declines() {
        assert_eq!(coins_word(1), "мемкоин");
        assert_eq!(coins_word(2), "мемкоина");
        assert_eq!(coins_word(5), "мемкоинов");
        assert_eq!(coins_word(11), "мемкоинов");
        assert_eq!(coins_word(21), "мемкоин");
        assert_eq!(coins_word(100), "мемкоинов");
    }

    #[test]
    fn pipeline_starts_one_worker_and_runs_in_order() {
        let mut p: Pipeline<u32> = Pipeline::new();
        assert_eq!(p.admit("a", 1), Admit::Queued { start: true });
        assert_eq!(p.admit("b", 2), Admit::Queued { start: false }); // рабочая задача уже идёт
        assert_eq!(p.pending(), 2);
        assert_eq!(p.next(), Some(1));
        assert_eq!(p.next(), Some(2));
        assert_eq!(p.next(), None); // очередь опустела: рабочая задача закончилась
        assert_eq!(p.admit("c", 3), Admit::Queued { start: true });
    }

    #[test]
    fn pipeline_ignores_repeated_redemption_ids() {
        let mut p: Pipeline<u32> = Pipeline::new();
        assert_eq!(p.admit("a", 1), Admit::Queued { start: true });
        assert_eq!(p.admit("a", 1), Admit::Duplicate);
        assert_eq!(p.next(), Some(1));
        assert_eq!(p.next(), None);
        assert_eq!(p.admit("a", 1), Admit::Duplicate); // и после выполнения повтор не пройдёт
    }

    #[test]
    fn pipeline_is_bounded() {
        let mut p: Pipeline<usize> = Pipeline::new();
        for i in 0..PENDING_MAX {
            assert!(matches!(p.admit(&format!("r{}", i), i), Admit::Queued { .. }));
        }
        assert_eq!(p.admit("overflow", 0), Admit::Full);
        assert_eq!(p.pending(), PENDING_MAX);
        // отказанный выкуп не запомнен: когда место появится, его можно принять
        assert!(p.next().is_some());
        assert!(matches!(p.admit("overflow", 0), Admit::Queued { .. }));
    }

    #[test]
    fn pipeline_remembers_only_recent_ids() {
        let mut p: Pipeline<usize> = Pipeline::new();
        for i in 0..SEEN_MAX + 10 {
            let id = format!("r{}", i);
            assert!(matches!(p.admit(&id, i), Admit::Queued { .. }));
            while p.next().is_some() {}
        }
        assert_eq!(p.admit("r0", 0), Admit::Queued { start: true }); // самый старый забыт
        assert_eq!(p.admit(&format!("r{}", SEEN_MAX + 9), 0), Admit::Duplicate); // свежий помним
    }

    #[test]
    fn flow_plan_follows_the_same_safety_rules_as_the_table() {
        let ok = redeem("a-1", "unfulfilled");
        assert_eq!(flow_plan(&ok, Some(true), true), FlowPlan::Grant { nicks: vec!["Фокс".to_string(), "fox".to_string()] });
        // чужая награда, награды нет в списке, выкуп уже закрыт, MemeAlerts не подключён — монеты не выдаём
        for (status, manageable, connected, word) in [
            ("unfulfilled", Some(false), true, "не создана"),
            ("unfulfilled", None, true, "не создана"),
            ("fulfilled", Some(true), true, "закрыт"),
            ("canceled", Some(true), true, "закрыт"),
            ("unfulfilled", Some(true), false, "не подключён"),
        ] {
            let r = redeem("a-1", status);
            match flow_plan(&r, manageable, connected) {
                FlowPlan::Skip(t) => assert!(t.contains(word), "{:?}: {}", (status, manageable, connected), t),
                other => panic!("ожидали отказ, получили {:?}", other),
            }
        }
        // зритель без имени
        let nameless = Redeem { id: "r1", reward_id: "a-1", title: "Мем", status: "unfulfilled", user_name: " ", user_login: "", user_input: "" };
        assert!(matches!(flow_plan(&nameless, Some(true), true), FlowPlan::Skip(_)));
        // в тексте отказа нет секретов: только название награды и имя зрителя
        if let FlowPlan::Skip(t) = flow_plan(&redeem("a-1", "fulfilled"), Some(true), true) {
            assert!(t.contains("Мем 50") && t.contains("Фокс"));
        }
    }

    #[test]
    fn flow_keys_are_unique_per_node_and_never_clash_with_table_ids() {
        assert_eq!(flow_key("r1", 0, "n2"), flow_key("r1", 0, "n2")); // повтор события — тот же ключ
        assert_ne!(flow_key("r1", 0, "n2"), flow_key("r1", 0, "n3")); // другая нода
        assert_ne!(flow_key("r1", 0, "n2"), flow_key("r1", 1, "n2")); // другой сценарий
        assert_ne!(flow_key("r1", 0, "n2"), flow_key("r2", 0, "n2")); // другой выкуп
        assert!(!id_ok(&flow_key("r1", 0, "n2"))); // двоеточие: настоящий номер выкупа так не выглядит
        // общая очередь: повтор той же ноды отвергается, другая нода и выкуп вкладки принимаются
        let mut p: Pipeline<u8> = Pipeline::new();
        assert_eq!(p.admit(&flow_key("r1", 0, "n2"), 1), Admit::Queued { start: true });
        assert_eq!(p.admit(&flow_key("r1", 0, "n2"), 2), Admit::Duplicate);
        assert_eq!(p.admit(&flow_key("r1", 0, "n3"), 3), Admit::Queued { start: false });
        assert_eq!(p.admit("r1", 4), Admit::Queued { start: false });
        assert_eq!((p.next(), p.next(), p.next()), (Some(1), Some(3), Some(4))); // строго по порядку, по одной
    }

    #[test]
    fn nick_from_the_comment_wins_and_has_no_fallback() {
        assert_eq!(viewer_nicks("  @Fox_MA ", "Фокс", "fox"), vec!["Fox_MA".to_string()]); // только ник из комментария
        assert_eq!(viewer_nicks("", "Фокс", "fox"), vec!["Фокс".to_string(), "fox".to_string()]); // комментария нет — имена Twitch
        assert_eq!(viewer_nicks("   ", "Фокс", "fox"), vec!["Фокс".to_string(), "fox".to_string()]);
        assert_eq!(viewer_nicks("@", "Фокс", "fox"), vec!["Фокс".to_string(), "fox".to_string()]); // одна «@» — не ник
        assert!(viewer_nicks("", " ", "").is_empty());
        // в плане и у вкладки, и у ноды
        let r = Redeem { user_input: "Fox_MA", ..redeem("a-1", "unfulfilled") };
        assert_eq!(plan(&{ let mut x = Rules::new(); x.set("a-1", 5, OWN).unwrap(); x }, &r, Some(true), true), Plan::Grant { coins: 5, nicks: vec!["Fox_MA".to_string()] });
        assert_eq!(flow_plan(&r, Some(true), true), FlowPlan::Grant { nicks: vec!["Fox_MA".to_string()] });
        // ник из комментария заменяет и пустое имя зрителя
        let nameless = Redeem { user_name: " ", user_login: "", user_input: "Fox_MA", ..redeem("a-1", "unfulfilled") };
        assert!(matches!(flow_plan(&nameless, Some(true), true), FlowPlan::Grant { .. }));
    }

    // ----- ручная выдача -----

    fn known() -> Vec<(String, String)> {
        vec![("a1".to_string(), "Фокс".to_string()), ("a2".to_string(), "Лиса".to_string()), ("a3".to_string(), "Волк".to_string())]
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn manual_check_accepts_known_viewers_without_repeats() {
        let got = check_manual(&ids(&["a2", "a1", "a2"]), &known(), 50).unwrap();
        assert_eq!(got, vec![("a2".to_string(), "Лиса".to_string()), ("a1".to_string(), "Фокс".to_string())]);
    }

    #[test]
    fn manual_check_refuses_bad_input() {
        assert!(check_manual(&[], &known(), 50).is_err());
        assert!(check_manual(&ids(&["a1"]), &known(), 0).is_err());
        assert!(check_manual(&ids(&["a1"]), &known(), COINS_MAX + 1).is_err());
        assert!(check_manual(&ids(&["a1"]), &known(), COINS_MAX).is_ok());
        // зрителя нет в списке: выдача не принимается целиком (ни один из выбранных не получит монеты)
        let err = check_manual(&ids(&["a1", "zzz"]), &known(), 5).unwrap_err();
        assert!(err.contains("нет в загруженном списке"), "{}", err);
        let many: Vec<(String, String)> = (0..MANUAL_MAX + 1).map(|i| (format!("id{}", i), "x".to_string())).collect();
        let all: Vec<String> = many.iter().map(|(i, _)| i.clone()).collect();
        assert!(check_manual(&all, &many, 1).is_err());
        assert!(check_manual(&all[..MANUAL_MAX], &many, 1).is_ok());
    }

    #[test]
    fn add_known_skips_repeats_and_respects_limit() {
        let mut list = known();
        assert_eq!(add_known(&mut list, "a1", "Другое имя", 10), Ok(false));
        assert_eq!(list[0].1, "Фокс");
        assert_eq!(add_known(&mut list, "a9", "Новый", 10), Ok(true));
        assert_eq!(list.len(), 4);
        assert!(add_known(&mut list, "a10", "Ещё", 4).is_err());
    }

    #[test]
    fn run_counts_successes_and_keeps_only_some_failures() {
        let mut run = Run::start(30, 50);
        assert!(run.running && run.total == 30 && run.coins == 50 && run.done == 0);
        run.ok();
        for i in 0..(FAILED_KEEP + 3) {
            run.fail(format!("Зритель {} — ошибка", i));
        }
        run.finish();
        assert!(!run.running);
        assert_eq!((run.done, run.granted), (1 + FAILED_KEEP + 3, 1));
        assert_eq!(run.failed.len(), FAILED_KEEP);
        assert_eq!(run.failed_more, 3);
        assert_eq!(run.missed(), 29);
    }

    #[test]
    fn run_summary_tells_the_truth() {
        let mut run = Run::start(3, 50);
        run.ok();
        run.ok();
        run.ok();
        run.finish();
        let t = run_summary(&run);
        assert!(t.contains("по 50 мемкоинов получили 3 из 3"), "{}", t);
        assert!(!t.contains("Не получили") && !t.contains("остановлена"), "{}", t);
        let mut part = Run::start(4, 1);
        part.ok();
        part.fail("Лиса — не найден".to_string());
        part.stop("MemeAlerts не принял токен.".to_string());
        part.finish();
        let t = run_summary(&part);
        assert!(t.contains("по 1 мемкоин получили 1 из 4"), "{}", t);
        assert!(t.contains("Не получили: 3."), "{}", t); // двое не дошли до выдачи, один не найден
        assert!(t.contains("Выдача остановлена: MemeAlerts не принял токен."), "{}", t);
    }
}
