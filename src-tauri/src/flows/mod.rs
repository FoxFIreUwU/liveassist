//! Сценарии раздела «Баллы»: хранение, запуск по выкупу награды и выполнение нод.
//!
//! Редактор (`frontend/js/points.js`) только рисует граф и отправляет его сюда командой `flows_save`; Rust —
//! единственный источник правды. Что значит каждая нода, решает `engine.rs` (без Tauri,
//! с тестами); здесь — «живая» часть: взять шаг у ядра и выполнить его (показать в оверлее, подождать, закрыть выкуп).
//!
//! Работают ноды: «Выкуп награды», «Условие», «Рандом», «Пауза», «Алерт в оверлее», «Медиа в оверлее», «Звук»,
//! «Выдать мемкоины», «Выполнено», «Вернуть баллы». «Ответ в чат» пропускается (отправки от бота нет), «Заказ трека» и «Лот аукциона» —
//! заглушки, ветка на них заканчивается.
//!
//! Файл `flows.json` в папке данных хранит ровно то, что прислал редактор (с позициями нод и видом холста),
//! поэтому после перезапуска редактор открывается как был. Рабочая копия для запуска (`Scenario`) собирается из него
//! строгим разбором: всё лишнее и неверное отбрасывается.
pub mod engine;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tauri::{AppHandle, State};

use self::engine::{
    Act, Cooldowns, Ctx, Kind, Link, MediaKind, Node, Op, Pos, Scenario, Src, Step, Walker, What, COINS_MAX, MAX_NODES,
    MAX_SCENARIOS,
};
use crate::config;
use crate::connections::twitch_rewards;
use crate::events::{self, RedemptionInfo};
use crate::memecoins;
use crate::state::SharedState;

// Предел монет в ноде и предел таблицы / выдачи — одно число (иначе нода принимала бы то, что выдача отвергнет).
const _: () = assert!(COINS_MAX as u64 == memecoins::engine::COINS_MAX);

const FILE: &str = "flows.json";
/// Файл сценариев больше этого размера не принимаем (там десятки нод, а не мегабайты).
const MAX_BYTES: usize = 2_000_000;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// Разбор того, что прислал редактор
// ---------------------------------------------------------------------------------------------

fn text(v: &Value, key: &str, max: usize) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

/// Число из настроек ноды, приведённое к границам. Нет числа — значение по умолчанию.
fn num(v: &Value, key: &str, def: u32, lo: u32, hi: u32) -> u32 {
    match v.get(key).and_then(Value::as_f64) {
        Some(x) if x.is_finite() => x.round().max(lo as f64).min(hi as f64) as u32,
        _ => def,
    }
}

/// Сколько выходов у ноды (столько же, сколько в редакторе).
fn outs(kind: &Kind) -> usize {
    match kind {
        Kind::Cond { .. } | Kind::Rand { .. } | Kind::Coins { .. } => 2,
        Kind::Track | Kind::Auction | Kind::Done | Kind::Refund => 0,
        _ => 1,
    }
}

fn parse_kind(t: &str, p: &Value) -> Option<Kind> {
    Some(match t {
        "trigger" => Kind::Trigger { reward: text(p, "reward", 45) },
        "evfollow" => Kind::Event { ev: engine::Ev::Follow, min: 0 },
        "evsub" => Kind::Event { ev: engine::Ev::Sub, min: 0 },
        "evraid" => Kind::Event { ev: engine::Ev::Raid, min: num(p, "min", 0, 0, 100_000) as u64 },
        "cond" => {
            let what = match p.get("what").and_then(Value::as_str) {
                Some("price") => What::Price,
                Some("user") => What::User,
                _ => What::Comment,
            };
            let op = match (what, p.get("op").and_then(Value::as_str).unwrap_or("")) {
                (What::Comment, "empty") => Op::Empty,
                (What::Comment, "has") | (What::User, "has") => Op::Has,
                (What::Comment, "eq") | (What::User, "eq") | (What::Price, "eq") => Op::Eq,
                (What::Price, "lte") => Op::Lte,
                (What::Price, _) => Op::Gte,
                (What::User, _) => Op::Eq,
                (What::Comment, _) => Op::Filled,
            };
            Kind::Cond { what, op, val: text(p, "val", 100) }
        }
        "rand" => Kind::Rand { pct: num(p, "pct", 50, 0, 100) },
        "pause" => Kind::Pause { sec: num(p, "sec", 3, 1, 600) },
        "alert" => Kind::Alert {
            text: if p.get("text").map_or(false, Value::is_string) { text(p, "text", 120) } else { "{user}: {reward}".to_string() },
            sec: num(p, "sec", 6, 2, 15),
            cd: num(p, "cd", 0, 0, 3600),
        },
        "media" => Kind::Media {
            kind: match p.get("kind").and_then(Value::as_str) {
                Some("gif") => MediaKind::Gif,
                Some("video") => MediaKind::Video,
                _ => MediaKind::Image,
            },
            src: engine::clean_src(p.get("src").and_then(Value::as_str).unwrap_or("")),
            sec: num(p, "sec", 0, 0, 120),
            pos: match p.get("pos").and_then(Value::as_str) {
                Some("tl") => Pos::Tl,
                Some("tr") => Pos::Tr,
                Some("bl") => Pos::Bl,
                Some("br") => Pos::Br,
                Some("c") => Pos::C,
                _ => Pos::W,
            },
            size: num(p, "size", 50, 10, 100),
            vol: num(p, "vol", 80, 0, 100),
            cd: num(p, "cd", 0, 0, 3600),
        },
        "sound" => Kind::Sound {
            src: engine::clean_src(p.get("src").and_then(Value::as_str).unwrap_or("")),
            vol: num(p, "vol", 80, 0, 100),
            sec: num(p, "sec", 0, 0, 120),
            cd: num(p, "cd", 0, 0, 3600),
        },
"coins" => Kind::Coins { coins: num(p, "coins", 50, 1, COINS_MAX) },
        "chat" => Kind::Chat { text: if p.get("text").map_or(false, Value::is_string) { text(p, "text", 200) } else { "{user}, спасибо!".to_string() } },
        "track" => Kind::Track,
        "auction" => Kind::Auction,
        "done" => Kind::Done,
        "refund" => Kind::Refund,
        _ => return None,
    })
}

fn id_ok(id: &str) -> bool {
    id.len() >= 2 && id.len() <= 7 && id.starts_with('n') && id[1..].chars().all(|c| c.is_ascii_digit())
}

fn parse_scenario(raw: &Value) -> Scenario {
    let mut sc = Scenario {
        name: text(raw, "name", 40),
        on: raw.get("on").and_then(Value::as_bool).unwrap_or(true),
        nodes: Vec::new(),
        links: Vec::new(),
    };
    if let Some(list) = raw.get("nodes").and_then(Value::as_array) {
        for r in list.iter().take(MAX_NODES) {
            let id = r.get("id").and_then(Value::as_str).unwrap_or("");
            let t = r.get("t").and_then(Value::as_str).unwrap_or("");
            let empty = json!({});
            let Some(kind) = parse_kind(t, r.get("p").unwrap_or(&empty)) else { continue };
            if !id_ok(id) || sc.nodes.iter().any(|n| n.id == id) {
                continue;
            }
            if matches!(kind, Kind::Trigger { .. } | Kind::Event { .. }) && sc.nodes.iter().any(|n| matches!(n.kind, Kind::Trigger { .. } | Kind::Event { .. })) {
                continue; // начало сценария (выкуп или событие) одно
            }
            sc.nodes.push(Node { id: id.to_string(), kind });
        }
    }
    if let Some(list) = raw.get("links").and_then(Value::as_array) {
        for r in list.iter().take(300) {
            let find = |key: &str| {
                let id = r.get(key).and_then(Value::as_str)?;
                sc.nodes.iter().position(|n| n.id == id)
            };
            let (Some(a), Some(b)) = (find("a"), find("b")) else { continue };
            let Some(k) = r.get("k").and_then(Value::as_u64) else { continue };
            let k = k as usize;
            if a == b || k >= outs(&sc.nodes[a].kind) {
                continue;
            }
            sc.links.retain(|l| !(l.a == a && l.k == k)); // у выхода одна связь
            sc.links.push(Link { a, k, b });
        }
    }
    sc
}

/// Все сценарии из того, что хранит редактор (`{ sc: [...] }`). Номера сохраняются: сломанный сценарий
/// превращается в пустой выключенный, чтобы номера остальных не сдвинулись.
pub fn parse_all(raw: &Value) -> Vec<Scenario> {
    let Some(list) = raw.get("sc").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .take(MAX_SCENARIOS)
        .map(|r| if r.is_object() { parse_scenario(r) } else { Scenario { name: String::new(), on: false, nodes: Vec::new(), links: Vec::new() } })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Служба: хранение и общие счётчики
// ---------------------------------------------------------------------------------------------

struct Inner {
    raw: Value,
    list: Arc<Vec<Scenario>>,
    cd: Cooldowns,
    rng: u64,
}

pub struct FlowsService {
    inner: Mutex<Inner>,
}

impl FlowsService {
    /// Читает `flows.json` из папки данных (нет файла — сценариев нет, редактор покажет демо).
    pub fn load(dir: &Path) -> FlowsService {
        let raw: Value = config::load_json(dir, FILE);
        let list = Arc::new(parse_all(&raw));
        let seed = now_ms() | 1;
        FlowsService { inner: Mutex::new(Inner { raw, list, cd: Cooldowns::new(), rng: seed }) }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn raw(&self) -> Value {
        self.lock().raw.clone()
    }

    fn save(&self, dir: &Path, raw: Value) -> Result<(), String> {
        if !raw.is_object() {
            return Err("Сценарии пришли в неверном виде.".to_string());
        }
        if raw.to_string().len() > MAX_BYTES {
            return Err("Сценариев слишком много: файл получился больше 2 МБ.".to_string());
        }
        let list = Arc::new(parse_all(&raw));
        config::save_json(dir, FILE, &raw)?;
        let mut g = self.lock();
        g.raw = raw;
        g.list = list;
        g.cd.clear(); // правка сценария сбрасывает перезарядки показов
        Ok(())
    }

    fn snapshot(&self) -> Arc<Vec<Scenario>> {
        Arc::clone(&self.lock().list)
    }

    fn allow(&self, key: &str, cd_sec: u32) -> bool {
        self.lock().cd.allow(key, now_ms(), cd_sec)
    }

    /// Случайное число 0..=99 (xorshift; для «шанса» хватает, отдельная библиотека не нужна).
    fn roll(&self) -> u32 {
        let mut g = self.lock();
        let mut x = g.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        g.rng = x;
        ((x >> 11) % 100) as u32
    }
}

// ---------------------------------------------------------------------------------------------
// Запуск
// ---------------------------------------------------------------------------------------------

/// Номер запуска сценария. Уходит в оверлей вместе с каждым показом и звуком: показы ОДНОГО запуска идут вместе
/// (картинка + звук), показы РАЗНЫХ запусков встают в общую очередь (wmedia.js).
static RUN_SEQ: AtomicU64 = AtomicU64::new(0);

fn note(app: &AppHandle, state: &SharedState, line: String) {
    let (item, totals) = state.events.note(line, now_ms());
    events::announce(app, item, totals);
}

fn ctx_of(info: &RedemptionInfo) -> Ctx {
    Ctx {
        user_name: info.user_name.clone(),
        user_login: info.user_login.clone(),
        reward: info.title.clone(),
        cost: info.cost,
        comment: info.user_input.clone(),
    }
}

/// Пришёл выкуп: запускает все подходящие включённые сценарии. `true` — хотя бы один запущен
/// (тогда старое «действие награды» не выполняется, чтобы алерт не показался дважды).
pub fn on_redemption(app: &AppHandle, state: &SharedState, info: &RedemptionInfo) -> bool {
    let list = state.flows.snapshot();
    let ctx = ctx_of(info);
    let mut any = false;
    for (i, sc) in list.iter().enumerate() {
        if engine::matches(sc, &ctx) {
            any = true;
            spawn_run(app, state, Arc::clone(&list), i, info.clone(), false);
        }
    }
    any
}

fn ev_label(ev: engine::Ev) -> &'static str {
    match ev {
        engine::Ev::Follow => "Фоллоу",
        engine::Ev::Sub => "Подписка",
        engine::Ev::Raid => "Рейд",
    }
}

/// Пришло событие канала (фоллоу, подписка, рейд): запускает подходящие включённые сценарии.
/// Выдуманный «выкуп» нужен только чтобы переиспользовать запуск: награды и баллов у него нет, закрывать в Twitch нечего.
pub fn on_event(app: &AppHandle, state: &SharedState, ev: engine::Ev, name: &str, n: u64, text: &str) {
    let list = state.flows.snapshot();
    if !list.iter().any(|sc| engine::matches_event(sc, ev, n)) {
        return;
    }
    let info = RedemptionInfo {
        id: format!("ev:{}", now_ms()),
        reward_id: String::new(),
        title: ev_label(ev).to_string(),
        cost: n,
        user_name: name.to_string(),
        user_login: name.to_lowercase(),
        user_input: text.chars().take(200).collect(),
        status: "event".to_string(),
    };
    for (i, sc) in list.iter().enumerate() {
        if engine::matches_event(sc, ev, n) {
            spawn_run(app, state, Arc::clone(&list), i, info.clone(), false);
        }
    }
}

/// Событие из чата Twitch (подписка, подарок, рейд) → запуск сценариев. Остальные виды событий сценариям не нужны.
pub fn on_chat_event(app: &AppHandle, state: &SharedState, author: &str, e: &crate::chat::Event) {
    let (ev, n) = match e.kind.as_str() {
        "raid" => (engine::Ev::Raid, e.viewers.unwrap_or(0)),
        "sub" | "resub" | "subgift" | "submysterygift" | "giftpaidupgrade" | "primepaidupgrade" => {
            (engine::Ev::Sub, e.count.or(e.months).unwrap_or(1))
        }
        _ => return,
    };
    on_event(app, state, ev, author, n, &e.text);
}

fn spawn_run(app: &AppHandle, state: &SharedState, list: Arc<Vec<Scenario>>, idx: usize, info: RedemptionInfo, test: bool) {
    let (a, s) = (app.clone(), state.clone());
    tauri::async_runtime::spawn(async move { run(a, s, list, idx, info, test).await });
}

/// Выполняет сценарий до конца. `test` — «Тест выкупа»: выкуп выдуманный, поэтому в Twitch ничего не
/// отправляется, перезарядки не действуют, а каждый шаг записывается в журнал событий.
async fn run(app: AppHandle, state: SharedState, list: Arc<Vec<Scenario>>, idx: usize, info: RedemptionInfo, test: bool) {
    let Some(sc) = list.get(idx) else { return };
    let Some(mut walker) = Walker::new(sc) else { return };
    let ctx = ctx_of(&info);
    let run_id = RUN_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let who = if sc.name.is_empty() { "без названия".to_string() } else { sc.name.clone() };
    let say = |line: String| note(&app, &state, format!("{}«{}»: {}", if test { "Тест " } else { "Сценарий " }, who, line));
    while let Some(step) = walker.advance(&ctx, state.flows.roll()) {
        if test {
            say(describe(sc, &step));
        }
        match step.act {
            Act::Nothing | Act::Branch(_) => {}
            Act::Wait(s) => tokio::time::sleep(Duration::from_secs(s as u64)).await,
            Act::Say(t) => {
                if !test {
                    if let Err(e) = twitch_rewards::say(&state, &t).await {
                        say(e);
                    }
                }
            }
            Act::Skipped(why) => {
                if !test {
                    say(why.to_string());
                }
            }
            Act::Broken(msg) => {
                if !test {
                    say(msg);
                }
            }
            Act::Alert { text, sec } => {
                if cooled(&state, idx, &step.cd, test) {
                    state.overlay.publish_alert(json!({ "label": "", "title": text, "text": "", "note": "", "sec": sec }).to_string());
                }
            }
            Act::Media { kind, src, sec, pos, size, vol } => {
                if cooled(&state, idx, &step.cd, test) {
                    if let Some(url) = media_url(&state, &src) {
                        let muted = state.lock_ui().alerts_muted;
                        let vol = if muted { 0 } else { vol };
                        let show = |v: u32| {
                            json!({
                                "k": "media", "kind": match kind { MediaKind::Image => "image", MediaKind::Gif => "gif", MediaKind::Video => "video" },
                                "src": url, "sec": sec, "size": size, "vol": v, "run": run_id,
                                "pos": match pos { Pos::C => "c", Pos::Tl => "tl", Pos::Tr => "tr", Pos::Bl => "bl", Pos::Br => "br", Pos::W => "w" },
                            })
                            .to_string()
                        };
                        // Видео со звуком: звук играет ровно одна страница, остальные показывают его без звука (иначе звук дважды).
                        if matches!(kind, MediaKind::Video) && vol > 0 {
                            state.overlay.publish_fx_audio(show(vol), Some(show(0)));
                        } else {
                            state.overlay.publish_fx(show(vol));
                        }
                    } else {
                        say("не удалось открыть файл для показа (его нет или он слишком большой).".to_string());
                    }
                }
            }
            Act::Sound { src, vol, sec } => {
                if cooled(&state, idx, &step.cd, test) {
                    if state.lock_ui().alerts_muted {
                        if test {
                            say("звук не сыгран: включён тихий режим алертов.".to_string());
                        }
                    } else if let Some(url) = media_url(&state, &src) {
                        state.overlay.publish_fx_audio(json!({ "k": "sound", "src": url, "vol": vol, "sec": sec, "run": run_id }).to_string(), None);
                    } else {
                        say("не удалось открыть файл со звуком (его нет или он слишком большой).".to_string());
                    }
                }
            }
            Act::Coins { .. } | Act::Close | Act::Refund if !test && memecoins::owns(&state, &info.reward_id) => {
                // Награду ведёт вкладка «Мемкоины»: монеты и закрытие выкупа делает она. Нода «выдано» не ждёт итога — идём по ней, ничего не дублируя.
                if matches!(step.act, Act::Coins { .. }) {
                    say("эту награду ведёт вкладка «Мемкоины»: нода не выдаёт монеты и не закрывает выкуп.".to_string());
                    walker.resolve(true);
                }
            }
            Act::Coins { coins } => {
                // Выбор выхода зависит от итога выдачи. `None` — итог неизвестен: сценарий здесь заканчивается (см. `grant_for_flow`).
                let granted = if test {
                    Some(true) // в тесте выкуп выдуманный: монеты не выдаются, идём по выходу «выдано» (описание шага уже в журнале)
                } else {
                    let id = sc.nodes.get(step.node).map(|n| n.id.as_str()).unwrap_or("");
                    memecoins::grant_for_flow(&app, &state, &info, memecoins::engine::flow_key(&info.id, idx, id), coins as u64).await
                };
                if let Some(g) = granted {
                    walker.resolve(g);
                }
            }
            Act::Close => finish(&app, &state, &info, test, true, &say).await,
            Act::Refund => finish(&app, &state, &info, test, false, &say).await,
        }
    }
}

/// Перезарядка ноды: `true` — можно показывать.
fn cooled(state: &SharedState, idx: usize, cd: &Option<(String, u32)>, test: bool) -> bool {
    match cd {
        Some((key, sec)) if !test => state.flows.allow(&format!("{}:{}", idx, key), *sec),
        _ => true,
    }
}

/// Адрес файла для страницы оверлея: ссылка остаётся ссылкой, файл с диска отдаёт локальный сервер.
fn media_url(state: &SharedState, src: &Src) -> Option<String> {
    match src {
        Src::Url(u) => Some(u.clone()),
        Src::File(p) => state.overlay.media_register(p).map(|t| format!("/flow-media/{}", t)),
    }
}

/// «Выполнено» (`ok`) или «Вернуть баллы»: меняет статус выкупа в Twitch, ошибку (например, «награда чужая») пишет в журнал.
async fn finish(app: &AppHandle, state: &SharedState, info: &RedemptionInfo, test: bool, ok: bool, say: &(dyn Fn(String) + Sync)) {
    if test {
        return; // выкуп выдуманный: в Twitch отправлять нечего (описание шага уже в журнале)
    }
    if info.status != "unfulfilled" {
        if !ok {
            say("баллы вернуть нельзя: эта награда не попадает в очередь выкупов Twitch.".to_string());
        }
        return;
    }
    let (api, local) = if ok { ("FULFILLED", "fulfilled") } else { ("CANCELED", "canceled") };
    if let Err(e) = twitch_rewards::change_status(app, state, &info.id, api, local).await {
        say(e);
    }
}

/// Строка для журнала в режиме теста: что сделала нода.
fn describe(sc: &Scenario, s: &Step) -> String {
    let id = sc.nodes.get(s.node).map(|n| n.id.as_str()).unwrap_or("?");
    let what = match &s.act {
        Act::Nothing => "начало сценария".to_string(),
        Act::Branch(yes) => format!("условие: {}", if *yes { "да" } else { "нет" }),
        Act::Wait(n) => format!("пауза {} с", n),
        Act::Alert { text, .. } => format!("алерт «{}»", text),
        Act::Media { .. } => "показ картинки или видео в оверлее".to_string(),
        Act::Sound { .. } => "звук в оверлее".to_string(),
        Act::Coins { coins } => format!("выдать {} мемкоинов (в тесте монеты не выдаются, идём по выходу «выдано»)", coins),
        Act::Close => "«Выполнено» (в тесте выкуп не закрывается)".to_string(),
        Act::Refund => "«Вернуть баллы» (в тесте баллы не возвращаются)".to_string(),
        Act::Say(t) => format!("ответ в чат «{}» (в тесте в чат не пишем)", t),
        Act::Skipped(why) => (*why).to_string(),
        Act::Broken(m) => m.clone(),
    };
    format!("{} → {}", id, what)
}

// ---------------------------------------------------------------------------------------------
// Команды для окна
// ---------------------------------------------------------------------------------------------

/// Сценарии, как их сохранил редактор (`null`, если ещё ничего не сохранялось).
#[tauri::command]
pub fn flows_get(state: State<'_, SharedState>) -> Value {
    state.flows.raw()
}

/// Сохранить сценарии (то, что рисует редактор). Новые сценарии начинают работать сразу.
#[tauri::command]
pub fn flows_save(state: State<'_, SharedState>, data: Value) -> Result<(), String> {
    state.flows.save(&state.data_dir, data)
}

/// «Тест выкупа»: прогнать сценарий с выдуманным зрителем. Алерты, картинки и звуки идут в оверлей по-настоящему,
/// выкуп в Twitch не закрывается, каждый шаг пишется в журнал событий.
#[tauri::command]
pub fn flows_test(app: AppHandle, state: State<'_, SharedState>, index: usize) -> Result<(), String> {
    let shared: SharedState = state.inner().clone();
    let list = shared.flows.snapshot();
    let sc = list.get(index).ok_or_else(|| "Такого сценария нет. Сначала сохраните изменения.".to_string())?;
    let reward = sc
        .nodes
        .iter()
        .find_map(|n| match &n.kind {
            Kind::Trigger { reward } if !reward.trim().is_empty() => Some(reward.clone()),
            Kind::Event { ev, .. } => Some(ev_label(*ev).to_string()),
            _ => None,
        })
        .unwrap_or_else(|| "Тестовая награда".to_string());
    let info = RedemptionInfo {
        id: "test".to_string(),
        reward_id: "test".to_string(),
        title: reward,
        cost: 500,
        user_name: "Тестовый зритель".to_string(),
        user_login: "test_viewer".to_string(),
        user_input: "Тестовый комментарий".to_string(),
        status: "unfulfilled".to_string(),
    };
    spawn_run(&app, &shared, Arc::clone(&list), index, info, true);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({ "cur": 0, "sc": [
            { "name": "Привет, здоровяк", "on": true,
              "nodes": [
                { "id": "n1", "t": "trigger", "x": 0, "y": 0, "p": { "reward": "Привет" } },
                { "id": "n2", "t": "cond", "p": { "what": "price", "op": "gte", "val": "100" } },
                { "id": "n3", "t": "alert", "p": { "text": "{user}!", "sec": 99, "cd": 30 } },
                { "id": "n4", "t": "done" },
                { "id": "n4", "t": "refund" },
                { "id": "x9", "t": "done" },
                { "id": "n5", "t": "wat" },
                { "id": "n6", "t": "trigger", "p": {} }
              ],
              "links": [
                { "a": "n1", "k": 0, "b": "n2" }, { "a": "n2", "k": 0, "b": "n3" }, { "a": "n3", "k": 0, "b": "n4" },
                { "a": "n2", "k": 5, "b": "n4" }, { "a": "n4", "k": 0, "b": "n1" }, { "a": "n1", "k": 0, "b": "n1" },
                { "a": "n3", "k": 0, "b": "zz" }
              ] },
            "мусор"
        ] })
    }

    #[test]
    fn editor_data_is_parsed_strictly() {
        let all = parse_all(&sample());
        assert_eq!(all.len(), 2);
        let sc = &all[0];
        // дубль id, неверный id, неизвестный вид и второй триггер отброшены
        assert_eq!(sc.nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), vec!["n1", "n2", "n3", "n4"]);
        assert_eq!(sc.nodes[2].kind, Kind::Alert { text: "{user}!".into(), sec: 15, cd: 30 }); // 99 → 15
        assert_eq!(sc.nodes[1].kind, Kind::Cond { what: What::Price, op: Op::Gte, val: "100".into() });
        // верные связи остались; лишний выход, связь с собой, из «Выполнено» и на несуществующую ноду — нет
        assert_eq!(sc.links.len(), 3);
        // сломанный сценарий — пустой и выключенный, номера не сдвигаются
        assert!(!all[1].on && all[1].nodes.is_empty());
        assert!(parse_all(&json!(null)).is_empty());
    }

    #[test]
    fn parsed_scenario_runs_through_the_engine() {
        let all = parse_all(&sample());
        let ctx = Ctx { user_name: "Фокс".into(), user_login: "fox".into(), reward: "привет".into(), cost: 250, comment: String::new() };
        assert!(engine::matches(&all[0], &ctx));
        let mut w = Walker::new(&all[0]).unwrap();
        let mut acts = vec![];
        while let Some(s) = w.advance(&ctx, 0) {
            acts.push(s.act);
        }
        assert_eq!(acts[1], Act::Branch(true));
        assert_eq!(acts[2], Act::Alert { text: "Фокс!".into(), sec: 15 });
        assert_eq!(acts[3], Act::Close);
    }

    #[test]
    fn rolls_stay_in_range_and_vary() {
        let dir = std::env::temp_dir().join("streamassist-flows-test-none");
        let svc = FlowsService::load(&dir);
        let rolls: Vec<u32> = (0..200).map(|_| svc.roll()).collect();
        assert!(rolls.iter().all(|r| *r < 100));
        assert!(rolls.iter().any(|r| *r < 50) && rolls.iter().any(|r| *r >= 50));
    }

    #[test]
    fn coins_node_is_parsed_with_limits_and_two_exits() {
        let raw = json!({ "sc": [ { "name": "m", "on": true,
            "nodes": [
                { "id": "n1", "t": "trigger", "p": { "reward": "Мем" } },
                { "id": "n2", "t": "coins", "p": { "coins": 999999999 } },
                { "id": "n3", "t": "coins", "p": { "coins": 0 } },
                { "id": "n4", "t": "coins", "p": {} },
                { "id": "n5", "t": "coins", "p": { "coins": "много" } },
                { "id": "n6", "t": "done" },
                { "id": "n7", "t": "refund" }
            ],
            "links": [
                { "a": "n1", "k": 0, "b": "n2" },
                { "a": "n2", "k": 0, "b": "n6" }, { "a": "n2", "k": 1, "b": "n7" },
                { "a": "n2", "k": 2, "b": "n6" }
            ] } ] });
        let sc = &parse_all(&raw)[0];
        let coins: Vec<u32> = sc.nodes.iter().filter_map(|n| if let Kind::Coins { coins } = n.kind { Some(coins) } else { None }).collect();
        assert_eq!(coins, vec![COINS_MAX, 1, 50, 50]); // слишком много — предел, 0 — 1, нет числа или не число — 50
        assert_eq!(sc.links.len(), 3); // у ноды ровно два выхода: «выдано» и «не выдано»; третьего нет
        assert!(sc.links.iter().any(|l| l.a == 1 && l.k == 1));
    }
}
