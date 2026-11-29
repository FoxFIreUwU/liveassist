//! Ядро сценариев раздела «Баллы»: что значит каждая нода и куда идёт выкуп дальше.
//!
//! Здесь НЕТ Tauri, сети и файлов — только чистые функции, поэтому ядро проверяется обычными тестами
//! (`cargo test flows::engine`) и даже отдельным `rustc --test`. Всё «живое» (показать в оверлее, подождать,
//! закрыть выкуп в Twitch) делает `flows/mod.rs`: он берёт шаг из ядра и выполняет его.
//!
//! Как это работает: `Walker` идёт по сценарию от ноды «Выкуп награды». На каждом вызове `advance` он
//! отдаёт один шаг — «что сделать» (`Act`) — и сам выбирает следующую ноду по связям. Условия и рандом
//! решаются прямо внутри `advance`; пауза, алерт, медиа, звук, «Выполнено» и «Вернуть баллы» — это
//! действия, которые выполняет вызывающий.
use std::collections::HashMap;

pub const MAX_SCENARIOS: usize = 20;
pub const MAX_NODES: usize = 60;
/// Столько нод выкуп может пройти за один запуск (защита от зацикливания, даже если файл испорчен).
pub const MAX_STEPS: usize = 120;
/// Сколько всего секунд сценарий может провести в паузах.
pub const MAX_WAIT_TOTAL: u32 = 1800;
pub const SRC_MAX: usize = 300;
/// Сколько мемкоинов нода «Выдать мемкоины» может выдать за один запуск. Должно совпадать с `memecoins::engine::COINS_MAX`
/// (это проверяет `flows/mod.rs`: `const _: () = assert!(…)`).
pub const COINS_MAX: u32 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum What {
    Comment,
    Price,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Filled,
    Empty,
    Has,
    Eq,
    Gte,
    Lte,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MediaKind {
    Image,
    Gif,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pos {
    C,
    Tl,
    Tr,
    Bl,
    Br,
    /// В рамке виджета «Медиа из сценариев» (если его нет в сцене — по центру)
    W,
}

/// Какое событие запускает сценарий (кроме выкупа награды).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ev {
    Follow,
    Sub,
    Raid,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Trigger { reward: String },
    /// Начало сценария по событию канала: фоллоу, подписка, рейд. `min` — не меньше стольких (зрителей в рейде); 0 — любое.
    Event { ev: Ev, min: u64 },
    Cond { what: What, op: Op, val: String },
    Rand { pct: u32 },
    Pause { sec: u32 },
    Alert { text: String, sec: u32, cd: u32 },
    Media { kind: MediaKind, src: String, sec: u32, pos: Pos, size: u32, vol: u32, cd: u32 },
    /// sec: 0 — играть до конца файла, иначе оборвать на этой секунде
    Sound { src: String, vol: u32, sec: u32, cd: u32 },
    /// «Ответ в чат»: отправки от бота пока нет — нода пропускается, сценарий идёт дальше.
    Chat { text: String },
    /// Заглушки: очереди треков и аукциона ещё нет. Ветка здесь заканчивается, выкуп остаётся в очереди Twitch.
    Track,
    Auction,
    /// «Выдать мемкоины»: выдать зрителю, который выкупил награду, `coins` мемкоинов MemeAlerts. Два выхода: 0 — «выдано», 1 — «не выдано».
    Coins { coins: u32 },
    Done,
    Refund,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub kind: Kind,
}

/// Связь «выход k ноды a → вход ноды b» (номера нод в `Scenario::nodes`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Link {
    pub a: usize,
    pub k: usize,
    pub b: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scenario {
    pub name: String,
    pub on: bool,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
}

/// Кто и что выкупил. Тексты зрителя уже очищены при разборе выкупа.
#[derive(Debug, Clone, PartialEq)]
pub struct Ctx {
    pub user_name: String,
    pub user_login: String,
    pub reward: String,
    pub cost: u64,
    pub comment: String,
}

// ---------------------------------------------------------------------------------------------
// Файлы и ссылки
// ---------------------------------------------------------------------------------------------

pub const EXT_IMAGE: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
pub const EXT_GIF: [&str; 2] = ["gif", "webp"];
pub const EXT_VIDEO: [&str; 2] = ["mp4", "webm"];
pub const EXT_SOUND: [&str; 3] = ["mp3", "wav", "ogg"];

#[derive(Debug, Clone, PartialEq)]
pub enum Src {
    /// Ссылка `https://…`: страница оверлея открывает её сама.
    Url(String),
    /// Файл на этом компьютере (`C:\…`): страницу его не открыть, отдаёт локальный сервер программы.
    File(String),
}

/// Убирает управляющие символы и парные кавычки по краям (Проводник «Копировать как путь» их добавляет).
pub fn clean_src(raw: &str) -> String {
    let s: String = raw.chars().filter(|c| !c.is_control()).collect();
    let mut s = s.trim().to_string();
    if s.chars().count() > 1 && s.starts_with('"') && s.ends_with('"') {
        s = s[1..s.len() - 1].trim().to_string();
    }
    s.chars().take(SRC_MAX).collect()
}

fn ext_of(src: &str) -> String {
    let base = src.split(|c| c == '?' || c == '#').next().unwrap_or("");
    let name = base.rsplit(|c| c == '/' || c == '\\').next().unwrap_or("");
    match name.rsplit_once('.') {
        Some((_, e)) if !e.is_empty() && e.len() <= 5 => e.to_ascii_lowercase(),
        _ => String::new(),
    }
}

fn is_drive_path(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

/// Проверяет, что `src` — разрешённая ссылка или путь с допустимым расширением. `Err` — причина по-русски.
pub fn check_src(src: &str, allowed: &[&str]) -> Result<Src, String> {
    let s = clean_src(src);
    if s.is_empty() {
        return Err("не указан файл или ссылка".to_string());
    }
    let url = s.len() > 8 && s.get(..8).map_or(false, |p| p.eq_ignore_ascii_case("https://"));
    if !url && !is_drive_path(&s) {
        return Err("нужен путь вида C:\\Папка\\файл или ссылка https://".to_string());
    }
    // `..` в пути и пути-«сети» не допускаем: файл должен быть назван явно
    if !url && (s.contains("..") || s.starts_with("\\\\")) {
        return Err("путь должен вести прямо к файлу".to_string());
    }
    let e = ext_of(&s);
    if !allowed.contains(&e.as_str()) {
        return Err(format!("формат .{} не подходит", e));
    }
    Ok(if url { Src::Url(s) } else { Src::File(s) })
}

pub fn media_exts(kind: MediaKind) -> &'static [&'static str] {
    match kind {
        MediaKind::Image => &EXT_IMAGE,
        MediaKind::Gif => &EXT_GIF,
        MediaKind::Video => &EXT_VIDEO,
    }
}

// ---------------------------------------------------------------------------------------------
// Тексты и условия
// ---------------------------------------------------------------------------------------------

/// Подставляет `{user}`, `{reward}`, `{comment}`. Один проход по шаблону: если в комментарии зрителя
/// написано «{user}», оно останется текстом и не будет подставлено второй раз.
pub fn fill(template: &str, ctx: &Ctx, max: usize) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let (val, len) = if tail.starts_with("{user}") {
            (Some(ctx.user_name.as_str()), 6)
        } else if tail.starts_with("{reward}") {
            (Some(ctx.reward.as_str()), 8)
        } else if tail.starts_with("{comment}") {
            (Some(ctx.comment.as_str()), 9)
        } else {
            (None, 1)
        };
        match val {
            Some(v) => out.push_str(v),
            None => out.push('{'),
        }
        rest = &tail[len..];
    }
    out.push_str(rest);
    out.chars().filter(|c| !c.is_control()).take(max).collect()
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn has(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.trim().to_lowercase())
}

/// «Да» или «нет» для ноды «Условие».
pub fn eval(what: What, op: Op, val: &str, ctx: &Ctx) -> bool {
    match what {
        What::Comment => match op {
            Op::Filled => !ctx.comment.trim().is_empty(),
            Op::Empty => ctx.comment.trim().is_empty(),
            Op::Has => !val.trim().is_empty() && has(&ctx.comment, val),
            Op::Eq => same(&ctx.comment, val),
            _ => false,
        },
        What::Price => {
            let want: u64 = val.trim().parse().unwrap_or(0);
            match op {
                Op::Gte => ctx.cost >= want,
                Op::Lte => ctx.cost <= want,
                Op::Eq => ctx.cost == want,
                _ => false,
            }
        }
        What::User => match op {
            Op::Eq => same(&ctx.user_name, val) || same(&ctx.user_login, val),
            Op::Has => !val.trim().is_empty() && (has(&ctx.user_name, val) || has(&ctx.user_login, val)),
            _ => false,
        },
    }
}

/// Подходит ли выкуп этому сценарию: сценарий включён, у него есть триггер, награда названа так же (или не названа).
pub fn matches(sc: &Scenario, ctx: &Ctx) -> bool {
    if !sc.on {
        return false;
    }
    sc.nodes.iter().any(|n| match &n.kind {
        Kind::Trigger { reward } => reward.trim().is_empty() || same(reward, &ctx.reward),
        _ => false,
    })
}

/// Подходит ли событие канала этому сценарию. `n` — число (зрителей в рейде, месяцев, подарков; для фоллоу 1).
pub fn matches_event(sc: &Scenario, ev: Ev, n: u64) -> bool {
    sc.on
        && sc.nodes.iter().any(|x| match &x.kind {
            Kind::Event { ev: e, min } => *e == ev && n >= *min,
            _ => false,
        })
}

// ---------------------------------------------------------------------------------------------
// Прогулка по графу
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// Ничего делать не надо (вход в сценарий, развилка).
    Nothing,
    /// Условие или рандом решились: `true` — выход «да».
    Branch(bool),
    Alert { text: String, sec: u32 },
    Media { kind: MediaKind, src: Src, sec: u32, pos: Pos, size: u32, vol: u32 },
    Sound { src: Src, vol: u32, sec: u32 },
    /// Подождать столько секунд.
    Wait(u32),
    /// «Выполнено»: закрыть выкуп.
    Close,
    /// «Вернуть баллы».
    Refund,
    /// «Выдать мемкоины»: выдать `coins` зрителю. Ядро дальше не идёт, пока вызывающий не сообщит итог через `Walker::resolve`
    /// (выдача занимает время и может не получиться, а от итога зависит, какой выход взять).
    Coins { coins: u32 },
    /// «Ответ в чат»: написать в чат от имени стримера.
    Say(String),
    /// Нода пока ничего не умеет; причина — для журнала.
    Skipped(&'static str),
    /// В ноде ошибка (например, неверный файл): показать нечего, сценарий идёт дальше.
    Broken(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// Номер ноды в сценарии и её id — для журнала.
    pub node: usize,
    pub act: Act,
    /// Для действий, у которых есть кулдаун: (ключ ноды, секунды). 0 секунд — кулдауна нет.
    pub cd: Option<(String, u32)>,
}

pub struct Walker<'a> {
    sc: &'a Scenario,
    cur: Option<usize>,
    steps: usize,
    waited: u32,
    /// Нода «Выдать мемкоины», итог которой ещё не сообщили (`resolve`). Пока она висит, `advance` ничего не отдаёт.
    waiting: Option<usize>,
}

impl<'a> Walker<'a> {
    /// Начинает с ноды «Выкуп награды». `None` — в сценарии её нет.
    pub fn new(sc: &'a Scenario) -> Option<Walker<'a>> {
        let start = sc.nodes.iter().position(|n| matches!(n.kind, Kind::Trigger { .. } | Kind::Event { .. }))?;
        Some(Walker { sc, cur: Some(start), steps: 0, waited: 0, waiting: None })
    }

    fn follow(&self, from: usize, k: usize) -> Option<usize> {
        self.sc.links.iter().find(|l| l.a == from && l.k == k).map(|l| l.b)
    }

    /// Сообщить итог выдачи мемкоинов: `true` — «выдано» (выход 0), `false` — «не выдано» (выход 1).
    /// Работает один раз после шага `Act::Coins`; без такого шага ничего не меняет.
    pub fn resolve(&mut self, granted: bool) {
        if let Some(i) = self.waiting.take() {
            self.cur = self.follow(i, if granted { 0 } else { 1 });
        }
    }

    /// Следующий шаг или `None`, когда сценарий закончился. `roll` — случайное число 0..=99
    /// (даёт вызывающий: так ядро остаётся предсказуемым и проверяемым).
    pub fn advance(&mut self, ctx: &Ctx, roll: u32) -> Option<Step> {
        let i = self.cur?;
        if self.steps >= MAX_STEPS || i >= self.sc.nodes.len() {
            self.cur = None;
            return None;
        }
        self.steps += 1;
        let node = &self.sc.nodes[i];
        let key = node.id.clone();
        let (act, next, cd) = match &node.kind {
            Kind::Trigger { .. } | Kind::Event { .. } => (Act::Nothing, self.follow(i, 0), None),
            Kind::Cond { what, op, val } => {
                let yes = eval(*what, *op, val, ctx);
                (Act::Branch(yes), self.follow(i, if yes { 0 } else { 1 }), None)
            }
            Kind::Rand { pct } => {
                let yes = roll < (*pct).min(100);
                (Act::Branch(yes), self.follow(i, if yes { 0 } else { 1 }), None)
            }
            Kind::Pause { sec } => {
                let left = MAX_WAIT_TOTAL.saturating_sub(self.waited);
                let s = (*sec).min(left);
                self.waited += s;
                (Act::Wait(s), self.follow(i, 0), None)
            }
            Kind::Alert { text, sec, cd } => (
                Act::Alert { text: fill(text, ctx, 120), sec: (*sec).clamp(2, 15) },
                self.follow(i, 0),
                Some((key, *cd)),
            ),
            Kind::Media { kind, src, sec, pos, size, vol, cd } => {
                let act = match check_src(src, media_exts(*kind)) {
                    Ok(s) => Act::Media {
                        kind: *kind,
                        src: s,
                        sec: (*sec).min(120), // 0 — по длине видео (определяет оверлей)
                        pos: *pos,
                        size: (*size).clamp(10, 100),
                        vol: (*vol).min(100),
                    },
                    Err(e) => Act::Broken(format!("«Медиа в оверлее»: {}.", e)),
                };
                (act, self.follow(i, 0), Some((key, *cd)))
            }
            Kind::Sound { src, vol, sec, cd } => {
                let act = match check_src(src, &EXT_SOUND) {
                    Ok(s) => Act::Sound { src: s, vol: (*vol).min(100), sec: (*sec).min(120) },
                    Err(e) => Act::Broken(format!("«Звук»: {}.", e)),
                };
                (act, self.follow(i, 0), Some((key, *cd)))
            }
            Kind::Chat { text } => (Act::Say(fill(text, ctx, 200)), self.follow(i, 0), None),
            Kind::Track => (Act::Skipped("«Заказ трека»: очередь треков ещё не готова"), None, None),
            Kind::Auction => (Act::Skipped("«Лот аукциона»: аукцион ещё не готов"), None, None),
            // следующую ноду выберет `resolve` по итогу выдачи
            Kind::Coins { coins } => (Act::Coins { coins: (*coins).clamp(1, COINS_MAX) }, None, None),
            Kind::Done => (Act::Close, None, None),
            Kind::Refund => (Act::Refund, None, None),
        };
        let wait = matches!(node.kind, Kind::Coins { .. });
        self.cur = next;
        self.waiting = if wait { Some(i) } else { None };
        Some(Step { node: i, act, cd })
    }
}

// ---------------------------------------------------------------------------------------------
// Кулдауны
// ---------------------------------------------------------------------------------------------

/// Перезарядка «показа»: пока не прошло N секунд с прошлого раза, нода ничего не показывает
/// (сценарий при этом идёт дальше). Одна на ноду, общая для всех зрителей.
#[derive(Default)]
pub struct Cooldowns {
    last: HashMap<String, u64>,
}

impl Cooldowns {
    pub fn new() -> Cooldowns {
        Cooldowns::default()
    }

    /// `true` — можно показывать (и «время последнего показа» обновляется); `false` — ещё перезаряжается.
    pub fn allow(&mut self, key: &str, now_ms: u64, cd_sec: u32) -> bool {
        if cd_sec == 0 {
            return true;
        }
        if let Some(&t) = self.last.get(key) {
            if now_ms < t.saturating_add(cd_sec as u64 * 1000) {
                return false;
            }
        }
        if self.last.len() >= 500 {
            self.last.clear(); // ключей на деле единицы; предел — только защита памяти
        }
        self.last.insert(key.to_string(), now_ms);
        true
    }

    pub fn clear(&mut self) {
        self.last.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> Ctx {
        Ctx { user_name: "Фокс".into(), user_login: "fox".into(), reward: "Привет, здоровяк".into(), cost: 500, comment: "Ку-ку {user}".into() }
    }
    fn n(id: &str, kind: Kind) -> Node {
        Node { id: id.into(), kind }
    }
    fn l(a: usize, k: usize, b: usize) -> Link {
        Link { a, k, b }
    }
    fn trig() -> Kind {
        Kind::Trigger { reward: "привет, ЗДОРОВЯК ".into() }
    }
    fn run(sc: &Scenario, c: &Ctx, roll: u32) -> Vec<Step> {
        let mut w = Walker::new(sc).unwrap();
        let mut v = vec![];
        while let Some(s) = w.advance(c, roll) {
            v.push(s);
        }
        v
    }

    #[test]
    fn templates_fill_once_and_cannot_inject() {
        let c = ctx();
        assert_eq!(fill("{user}: {reward}", &c, 120), "Фокс: Привет, здоровяк");
        // шаблон из комментария не подставляется второй раз
        assert_eq!(fill("{comment}", &c, 120), "Ку-ку {user}");
        assert_eq!(fill("{нет} { {user", &c, 120), "{нет} { {user");
        assert_eq!(fill("{user}{user}{user}", &c, 8), "ФоксФокс");
        let mut bad = ctx();
        bad.user_name = "а\u{7}б".into();
        assert_eq!(fill("{user}", &bad, 20), "аб");
    }

    #[test]
    fn conditions_work_for_comment_price_and_user() {
        let mut c = ctx();
        assert!(eval(What::Comment, Op::Filled, "", &c));
        assert!(!eval(What::Comment, Op::Empty, "", &c));
        assert!(eval(What::Comment, Op::Has, "КУ-КУ", &c));
        assert!(!eval(What::Comment, Op::Has, "  ", &c)); // пустой текст «содержит» всё — так не считаем
        assert!(eval(What::Comment, Op::Eq, "  ку-ку {USER} ", &c));
        c.comment = "   ".into();
        assert!(eval(What::Comment, Op::Empty, "", &c));
        assert!(eval(What::Price, Op::Gte, "500", &c));
        assert!(!eval(What::Price, Op::Gte, "501", &c));
        assert!(eval(What::Price, Op::Lte, "500", &c));
        assert!(eval(What::Price, Op::Eq, " 500 ", &c));
        assert!(!eval(What::Price, Op::Eq, "abc", &c)); // непонятное число считается нулём
        assert!(eval(What::User, Op::Eq, "FOX", &c)); // и ник, и логин
        assert!(eval(What::User, Op::Eq, "фокс", &c));
        assert!(eval(What::User, Op::Has, "ок", &c));
        assert!(!eval(What::User, Op::Has, "", &c));
        assert!(!eval(What::Comment, Op::Gte, "1", &c)); // неподходящая пара — «нет», а не паника
    }

    #[test]
    fn scenario_matches_by_reward_name_and_switch() {
        let mut sc = Scenario { name: "x".into(), on: true, nodes: vec![n("n1", trig())], links: vec![] };
        let c = ctx();
        assert!(matches(&sc, &c)); // регистр и пробелы не важны
        sc.nodes[0].kind = Kind::Trigger { reward: "Другая".into() };
        assert!(!matches(&sc, &c));
        sc.nodes[0].kind = Kind::Trigger { reward: "".into() };
        assert!(matches(&sc, &c)); // пусто — любая награда
        sc.on = false;
        assert!(!matches(&sc, &c));
        sc.on = true;
        sc.nodes.clear();
        assert!(!matches(&sc, &c));
        assert!(Walker::new(&sc).is_none());
    }

    #[test]
    fn demo_scenario_goes_yes_and_no_branches() {
        // Выкуп → Условие(комментарий не пуст) → да: Алерт → Выполнено / нет: Чат → Вернуть
        let sc = Scenario {
            name: "demo".into(),
            on: true,
            nodes: vec![
                n("n1", trig()),
                n("n2", Kind::Cond { what: What::Comment, op: Op::Filled, val: String::new() }),
                n("n3", Kind::Alert { text: "{user}: {reward}".into(), sec: 6, cd: 0 }),
                n("n4", Kind::Done),
                n("n5", Kind::Chat { text: "ok".into() }),
                n("n6", Kind::Refund),
            ],
            links: vec![l(0, 0, 1), l(1, 0, 2), l(1, 1, 4), l(2, 0, 3), l(4, 0, 5)],
        };
        let yes = run(&sc, &ctx(), 0);
        let acts: Vec<&Act> = yes.iter().map(|s| &s.act).collect();
        assert_eq!(acts[0], &Act::Nothing);
        assert_eq!(acts[1], &Act::Branch(true));
        assert_eq!(acts[2], &Act::Alert { text: "Фокс: Привет, здоровяк".into(), sec: 6 });
        assert_eq!(acts[3], &Act::Close);
        assert_eq!(acts.len(), 4);

        let mut empty = ctx();
        empty.comment = String::new();
        let no = run(&sc, &empty, 0);
        let acts: Vec<&Act> = no.iter().map(|s| &s.act).collect();
        assert_eq!(acts[1], &Act::Branch(false));
        assert_eq!(acts[2], &Act::Say("ok".into())); // чат-нода выполняется независимо от наличия комментария
        assert_eq!(acts[3], &Act::Refund);
    }

    #[test]
    fn random_uses_the_roll_and_limits() {
        let mk = |pct| Scenario {
            name: "r".into(),
            on: true,
            nodes: vec![n("n1", trig()), n("n2", Kind::Rand { pct }), n("n3", Kind::Done), n("n4", Kind::Refund)],
            links: vec![l(0, 0, 1), l(1, 0, 2), l(1, 1, 3)],
        };
        let last = |sc: &Scenario, roll| run(sc, &ctx(), roll).pop().unwrap().act;
        assert_eq!(last(&mk(50), 49), Act::Close);
        assert_eq!(last(&mk(50), 50), Act::Refund);
        assert_eq!(last(&mk(0), 0), Act::Refund); // 0% — никогда «да»
        assert_eq!(last(&mk(100), 99), Act::Close); // 100% — всегда «да»
        assert_eq!(last(&mk(500), 99), Act::Close); // лишнее обрезается
    }

    #[test]
    fn pause_is_capped_and_total_wait_is_limited() {
        let sc = Scenario {
            name: "p".into(),
            on: true,
            nodes: vec![
                n("n1", trig()),
                n("n2", Kind::Pause { sec: 600 }),
                n("n3", Kind::Pause { sec: 600 }),
                n("n4", Kind::Pause { sec: 600 }),
                n("n5", Kind::Pause { sec: 600 }),
            ],
            links: vec![l(0, 0, 1), l(1, 0, 2), l(2, 0, 3), l(3, 0, 4)],
        };
        let waits: Vec<u32> = run(&sc, &ctx(), 0)
            .iter()
            .filter_map(|s| if let Act::Wait(x) = s.act { Some(x) } else { None })
            .collect();
        assert_eq!(waits, vec![600, 600, 600, 0]); // 1800 с на весь запуск
    }

    #[test]
    fn broken_graph_with_a_cycle_cannot_run_forever() {
        let sc = Scenario {
            name: "c".into(),
            on: true,
            nodes: vec![n("n1", trig()), n("n2", Kind::Pause { sec: 1 }), n("n3", Kind::Pause { sec: 1 })],
            links: vec![l(0, 0, 1), l(1, 0, 2), l(2, 0, 1)],
        };
        assert_eq!(run(&sc, &ctx(), 0).len(), MAX_STEPS);
    }

    #[test]
    fn stubs_end_or_pass_through_and_dead_ends_stop() {
        let sc = Scenario {
            name: "s".into(),
            on: true,
            nodes: vec![n("n1", trig()), n("n2", Kind::Track), n("n3", Kind::Done)],
            links: vec![l(0, 0, 1), l(1, 0, 2)], // связь из «Заказа трека» не используется: у него нет выходов
        };
        let v = run(&sc, &ctx(), 0);
        assert_eq!(v.len(), 2);
        assert!(matches!(v[1].act, Act::Skipped(_)));
        // нода без связи дальше — конец сценария
        let sc2 = Scenario { name: "e".into(), on: true, nodes: vec![n("n1", trig())], links: vec![] };
        assert_eq!(run(&sc2, &ctx(), 0).len(), 1);
    }

    #[test]
    fn sources_are_checked_strictly() {
        assert_eq!(check_src("\"C:\\Звуки\\fyr.MP3\" ", &EXT_SOUND), Ok(Src::File("C:\\Звуки\\fyr.MP3".into())));
        assert_eq!(check_src("https://x.ru/a.png?v=1", &EXT_IMAGE), Ok(Src::Url("https://x.ru/a.png?v=1".into())));
        assert!(check_src("", &EXT_IMAGE).is_err());
        assert!(check_src("http://x.ru/a.png", &EXT_IMAGE).is_err()); // только https
        assert!(check_src("/etc/passwd.png", &EXT_IMAGE).is_err());
        assert!(check_src("C:\\a\\..\\b.png", &EXT_IMAGE).is_err());
        assert!(check_src("\\\\server\\share\\a.png", &EXT_IMAGE).is_err());
        assert!(check_src("C:\\a.svg", &EXT_IMAGE).is_err()); // svg не допускается
        assert!(check_src("C:\\a.mp4", &EXT_GIF).is_err());
        assert!(check_src("C:\\noext", &EXT_IMAGE).is_err());
    }

    #[test]
    fn media_and_sound_nodes_report_bad_files_but_keep_going() {
        let sc = Scenario {
            name: "m".into(),
            on: true,
            nodes: vec![
                n("n1", trig()),
                n("n2", Kind::Media { kind: MediaKind::Video, src: "C:\\a.png".into(), sec: 5, pos: Pos::C, size: 50, vol: 80, cd: 0 }),
                n("n3", Kind::Sound { src: "C:\\Звуки\\ура.wav".into(), vol: 500, sec: 0, cd: 7 }),
                n("n4", Kind::Done),
            ],
            links: vec![l(0, 0, 1), l(1, 0, 2), l(2, 0, 3)],
        };
        let v = run(&sc, &ctx(), 0);
        assert!(matches!(v[1].act, Act::Broken(_)));
        assert_eq!(v[2].act, Act::Sound { src: Src::File("C:\\Звуки\\ура.wav".into()), vol: 100, sec: 0 });
        assert_eq!(v[2].cd, Some(("n3".to_string(), 7)));
        assert_eq!(v[3].act, Act::Close);
    }

    #[test]
    fn cooldown_blocks_until_time_passes() {
        let mut c = Cooldowns::new();
        assert!(c.allow("n1", 1_000, 10));
        assert!(!c.allow("n1", 5_000, 10)); // ещё 5 с
        assert!(c.allow("n2", 5_000, 10)); // другая нода — отдельный счёт
        assert!(c.allow("n1", 11_000, 10)); // прошло ровно 10 с
        assert!(c.allow("n1", 11_001, 0)); // 0 — без перезарядки
        assert!(c.allow("n1", 11_002, 0));
        c.clear();
        assert!(c.allow("n2", 11_003, 10));
    }

    #[test]
    fn coins_node_waits_for_the_result_and_picks_the_branch() {
        // Выкуп → Выдать мемкоины → выдано: Выполнено / не выдано: Вернуть баллы
        let sc = Scenario {
            name: "c".into(),
            on: true,
            nodes: vec![n("n1", trig()), n("n2", Kind::Coins { coins: 50 }), n("n3", Kind::Done), n("n4", Kind::Refund)],
            links: vec![l(0, 0, 1), l(1, 0, 2), l(1, 1, 3)],
        };
        let go = |granted: bool| {
            let mut w = Walker::new(&sc).unwrap();
            let mut acts = vec![];
            while let Some(s) = w.advance(&ctx(), 0) {
                let coins = matches!(s.act, Act::Coins { .. });
                acts.push(s.act);
                if coins {
                    w.resolve(granted);
                }
            }
            acts
        };
        let yes = go(true);
        assert_eq!(yes, vec![Act::Nothing, Act::Coins { coins: 50 }, Act::Close]);
        let no = go(false);
        assert_eq!(no, vec![Act::Nothing, Act::Coins { coins: 50 }, Act::Refund]);
    }

    #[test]
    fn coins_node_without_resolve_stops_and_resolve_works_once() {
        let sc = Scenario {
            name: "c".into(),
            on: true,
            nodes: vec![n("n1", trig()), n("n2", Kind::Coins { coins: 5 }), n("n3", Kind::Pause { sec: 1 }), n("n4", Kind::Done)],
            links: vec![l(0, 0, 1), l(1, 0, 2), l(2, 0, 3)],
        };
        let mut w = Walker::new(&sc).unwrap();
        w.resolve(true); // до шага «Выдать мемкоины» ничего не делает
        assert!(w.advance(&ctx(), 0).is_some()); // вход
        assert!(matches!(w.advance(&ctx(), 0).unwrap().act, Act::Coins { coins: 5 }));
        // итог не сообщили: сценарий дальше не идёт (монеты нельзя «пропустить» молча)
        assert!(w.advance(&ctx(), 0).is_none());
        assert!(w.advance(&ctx(), 0).is_none());
        w.resolve(true);
        assert!(matches!(w.advance(&ctx(), 0).unwrap().act, Act::Wait(1)));
        w.resolve(false); // повторное сообщение итога ничего не меняет
        assert_eq!(w.advance(&ctx(), 0).unwrap().act, Act::Close);
        assert!(w.advance(&ctx(), 0).is_none());
    }

    #[test]
    fn coins_node_has_limits_and_a_free_exit_may_end_the_scenario() {
        let mk = |coins| Scenario {
            name: "c".into(),
            on: true,
            nodes: vec![n("n1", trig()), n("n2", Kind::Coins { coins })],
            links: vec![l(0, 0, 1)], // у «Выдать мемкоины» нет связей дальше: сценарий просто заканчивается
        };
        let first = |coins| {
            let sc = mk(coins);
            let mut w = Walker::new(&sc).unwrap();
            w.advance(&ctx(), 0);
            let act = w.advance(&ctx(), 0).unwrap().act;
            w.resolve(true);
            assert!(w.advance(&ctx(), 0).is_none());
            act
        };
        assert_eq!(first(0), Act::Coins { coins: 1 }); // 0 поднимается до 1 (ноль выдавать нечего)
        assert_eq!(first(7), Act::Coins { coins: 7 });
        assert_eq!(first(u32::MAX), Act::Coins { coins: COINS_MAX });
    }
}
