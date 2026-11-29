//! MemeAlerts: подключение (токен и ID стримера) и сетевые запросы. Неофициальный способ, см. `engine.rs`.
//!
//! Этап 4: только подключение. Команды окна: `memealerts_connect` (проверка токена; монеты НЕ выдаются),
//! `memealerts_disconnect`, `memealerts_status`. Функция `grant` (поиск зрителя и выдача монет) готова для следующих этапов
//! (вкладка «Мемкоины», нода «Выдать мемкоины»), сейчас её никто не вызывает.
//!
//! Секреты — в Windows Credential Manager (`config::Secrets`; `secrets.json` — лишь запасное место): токен аккаунта MemeAlerts и ID стримера. В окно приходят маска
//! «••••1234» и флаги (`MemealertsView`). В ошибки, лог и ленту событий они не попадают: сетевые ошибки идут через
//! `connections::net_err`, а тексты отказов (`Failure::text`) токена и адреса не содержат.
//!
//! Что нельзя проверить без выдачи: ID стримера. Проверка токена — тот же поиск зрителя, что и при выдаче (он ID не использует),
//! поэтому после подключения статус честно говорит «ID стримера не проверялся».
//!
//! «Войти через MemeAlerts» (`login.rs` — чистая логика, здесь — окно и команды): отдельное окно `ma-login` на memealerts.com,
//! скрипт находит токен и ID и «переходит» на служебный адрес, который программа перехватывает и отменяет. Страница НЕ получает
//! доступа к командам программы (`dangerousRemoteDomainIpcAccess` не включается, права в `tauri.conf.json` не менялись).
//! Ручной ввод токена остаётся запасным способом.
pub mod engine;
pub mod login;

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use self::engine::{Failure, Lookup, Outcome, Supporter};
use self::login::{Gate, LoginView, Phase, Reason};
use crate::config::Secrets;
use crate::connections::{self, hint, net_err, persist, publish, ConnectionsView, Status};
use crate::state::SharedState;

/// Сколько ждать ответа MemeAlerts. Отдельная константа: свой предел, не общий для всех сервисов.
const TIMEOUT_SECS: u64 = 12;
/// Пауза между запросами страниц списка зрителей (без шквала запросов).
const LIST_PAUSE_MS: u64 = 300;

// ---------------------------------------------------------------------------------------------
// Что видит окно
// ---------------------------------------------------------------------------------------------

/// Состояние для окна. Токена и ID целиком здесь нет: только маска и флаги.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemealertsView {
    pub service: &'static str,
    pub has_token: bool,
    pub token_hint: Option<String>,
    pub has_streamer_id: bool,
    pub streamer_id_hint: Option<String>,
    /// Пометка «неофициальный способ…» (один текст на все места интерфейса).
    pub note: &'static str,
    pub status: Status,
    /// Ход «Войти через MemeAlerts»: `idle | waiting | needId | manual` и тексты (без секретов).
    pub login: LoginViewDto,
    /// Токен не приняли (401/403): окно показывает «Войти заново».
    pub reauth: bool,
}

/// `LoginView` для окна (ядро `login.rs` не зависит от serde, поэтому копия с `Serialize` лежит здесь).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginViewDto {
    pub state: &'static str,
    pub message: Option<&'static str>,
    pub detail: Option<&'static str>,
}

impl From<LoginView> for LoginViewDto {
    fn from(v: LoginView) -> Self {
        LoginViewDto { state: v.state, message: v.message, detail: v.detail }
    }
}

pub fn view(secrets: &Secrets, status: &Status, phase: Phase, reauth: bool) -> MemealertsView {
    MemealertsView {
        service: "MemeAlerts",
        has_token: secrets.memealerts_token.is_some(),
        token_hint: secrets.memealerts_token.as_deref().map(hint),
        has_streamer_id: secrets.memealerts_streamer_id.is_some(),
        streamer_id_hint: secrets.memealerts_streamer_id.as_deref().map(hint),
        note: engine::UNOFFICIAL_NOTE,
        status: status.clone(),
        login: phase.view().into(),
        reauth,
    }
}

/// Начальный статус при запуске программы (до проверки): есть и токен, и ID — «проверяем»; только токен (файл правили вручную) —
/// ошибка с понятным текстом; ничего нет — «не подключено».
pub fn initial_status(secrets: &Secrets) -> Status {
    match (&secrets.memealerts_token, &secrets.memealerts_streamer_id) {
        (Some(_), Some(_)) => Status::checking(),
        (Some(_), None) => Status::error("Не указан ID стримера в MemeAlerts. Подключитесь заново.".to_string()),
        _ => Status::off(),
    }
}

// ---------------------------------------------------------------------------------------------
// Сеть
// ---------------------------------------------------------------------------------------------

fn client() -> Result<reqwest::Client, Failure> {
    connections::http_client_secs(TIMEOUT_SECS).map_err(Failure::Network)
}

/// Один POST. Для ответа не 2xx тело не читается (оно не нужно и не должно попадать в тексты). Тело 2xx читается кусками
/// и не длиннее `BODY_MAX`.
async fn post(
    client: &reqwest::Client,
    path: &str,
    token: &str,
    body: String,
    read_body: bool,
) -> Result<(u16, String), Failure> {
    let mut resp = client
        .post(format!("{}{}", engine::BASE, path))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {}", token))
        .body(body)
        .send()
        .await
        .map_err(|e| Failure::Network(net_err(&e)))?;
    let status = resp.status().as_u16();
    if !(200..=299).contains(&status) || !read_body {
        return Ok((status, String::new()));
    }
    let mut buf: Vec<u8> = Vec::new();
    while let Some(part) = resp.chunk().await.map_err(|e| Failure::Network(net_err(&e)))? {
        if buf.len() + part.len() > engine::BODY_MAX {
            return Err(Failure::BadAnswer);
        }
        buf.extend_from_slice(&part);
    }
    let text = String::from_utf8(buf).map_err(|_| Failure::BadAnswer)?;
    Ok((status, text))
}

/// Токен и ID стримера, если оба сохранены (только для выдачи мемкоинов; наружу, в окно и в лог не уходят).
pub(crate) fn credentials(state: &SharedState) -> Option<(String, String)> {
    let c = state.lock_conn();
    match (c.secrets.memealerts_token.clone(), c.secrets.memealerts_streamer_id.clone()) {
        (Some(token), Some(id)) => Some((token, id)),
        _ => None,
    }
}

/// Проверка токена: тот же поиск, что и при выдаче. Монеты не выдаются.
async fn probe(client: &reqwest::Client, token: &str) -> Result<(), Failure> {
    let (status, text) = post(client, engine::SUPPORTERS_PATH, token, engine::probe_body(), true).await?;
    engine::parse_probe(status, &text)
}

async fn find_supporter(client: &reqwest::Client, token: &str, nick: &str) -> Result<Lookup, Failure> {
    let (status, text) = post(client, engine::SUPPORTERS_PATH, token, engine::supporters_body(nick), true).await?;
    engine::parse_supporters(status, &text, nick)
}

async fn give_bonus(
    client: &reqwest::Client,
    token: &str,
    streamer_id: &str,
    supporter_id: &str,
    coins: u64,
) -> Result<(), Failure> {
    let body = engine::give_bonus_body(supporter_id, streamer_id, coins).map_err(Failure::Invalid)?;
    let (status, _) = post(client, engine::GIVE_BONUS_PATH, token, body, false).await?;
    engine::parse_give(status)
}

/// Выдаёт мемкоины зрителю: находит его по нику и выдаёт `coins`. Возвращает итог (`Granted` / `NotFound` / `Failed`);
/// что делать с выкупом, решает `engine::settle`. Вызывается из `memecoins` (вкладка «Мемкоины»); на живом MemeAlerts не проверялась.
pub(crate) async fn grant(token: &str, streamer_id: &str, nick: &str, coins: u64) -> Outcome {
    let nick = match engine::validate_nick(nick) {
        Ok(n) => n,
        Err(e) => return Outcome::Failed(Failure::Invalid(e)),
    };
    if let Err(e) = engine::validate_coins(coins) {
        return Outcome::Failed(Failure::Invalid(e));
    }
    let client = match client() {
        Ok(c) => c,
        Err(f) => return Outcome::Failed(f),
    };
    let supporter_id = match engine::after_lookup(find_supporter(&client, token, &nick).await) {
        Ok(id) => id,
        Err(outcome) => return outcome,
    };
    engine::after_give(give_bonus(&client, token, streamer_id, &supporter_id, coins).await)
}

/// Выдаёт мемкоины зрителю, чей номер (`supporterId`) уже известен (список зрителей, ручная выдача стримером): без поиска по нику.
/// Номер и число монет проверяются в `give_bonus_body` / `validate_coins`. На живом MemeAlerts не проверялась.
pub(crate) async fn grant_to(token: &str, streamer_id: &str, supporter_id: &str, coins: u64) -> Outcome {
    if let Err(e) = engine::validate_coins(coins) {
        return Outcome::Failed(Failure::Invalid(e));
    }
    let client = match client() {
        Ok(c) => c,
        Err(f) => return Outcome::Failed(f),
    };
    engine::after_give(give_bonus(&client, token, streamer_id, supporter_id, coins).await)
}

/// Ищет одного зрителя по нику (тот же поиск, что при выдаче за выкуп). Монеты не выдаются.
pub(crate) async fn find_by_nick(token: &str, nick: &str) -> Result<Lookup, Failure> {
    let nick = engine::validate_nick(nick).map_err(Failure::Invalid)?;
    let client = client()?;
    find_supporter(&client, token, &nick).await
}

/// Читает список зрителей страницами по `LIST_PAGE` (запрос с пустым поиском), пока приходят новые, но не больше `LIST_MAX`.
/// Второе значение: `true` — список обрезан (на сервере зрителей больше, чем мы читаем). Монеты не выдаются.
/// Сколько вернёт сервер на пустой запрос, на живом MemeAlerts не проверялось.
pub(crate) async fn list_supporters(token: &str) -> Result<(Vec<Supporter>, bool), Failure> {
    let client = client()?;
    let mut all: Vec<Supporter> = Vec::new();
    let mut skip = 0usize;
    let mut finished = false;
    for page_no in 0..engine::LIST_PAGES_MAX {
        if page_no > 0 {
            tokio::time::sleep(Duration::from_millis(LIST_PAUSE_MS)).await;
        }
        let body = engine::supporters_page_body(skip, engine::LIST_PAGE);
        let (status, text) = post(&client, engine::SUPPORTERS_PATH, token, body, true).await?;
        let page = engine::parse_supporters_page(status, &text)?;
        skip += page.len();
        if !engine::merge_page(&mut all, page) {
            finished = true;
            break;
        }
    }
    let truncated = !finished || all.len() >= engine::LIST_MAX;
    Ok((all, truncated))
}

// ---------------------------------------------------------------------------------------------
// Проверка подключения
// ---------------------------------------------------------------------------------------------

/// Проверяет токен и применяет результат, только если за это время токен и ID не поменялись.
pub(crate) async fn check(app: &AppHandle, state: &SharedState, token: String, streamer_id: String) {
    let result = match client() {
        Err(f) => Err(f),
        Ok(c) => probe(&c, &token).await,
    };
    // 401/403 → «Войти заново»; остальные ошибки (сеть, 429, 5xx) токен не обесценивают
    let reauth = matches!(result, Err(Failure::TokenRejected));
    let status = match result {
        Ok(()) => Status::ok(Some("токен принят; ID стримера не проверялся".to_string())),
        Err(f) => Status::error(f.text()),
    };
    {
        let mut c = state.lock_conn();
        let same = c.secrets.memealerts_token.as_deref() == Some(token.as_str())
            && c.secrets.memealerts_streamer_id.as_deref() == Some(streamer_id.as_str());
        if !same {
            return;
        }
        c.memealerts = status;
        c.ma_reauth = reauth;
    }
    publish(app, state);
}

/// Один раз при запуске: если токен и ID сохранены, проверяет токен в фоне (окно не ждёт). Постоянных опросов нет.
pub fn spawn_startup_check(app: &AppHandle, state: &SharedState) {
    let saved = {
        let c = state.lock_conn();
        match (c.secrets.memealerts_token.clone(), c.secrets.memealerts_streamer_id.clone()) {
            (Some(token), Some(id)) => Some((token, id)),
            _ => None,
        }
    };
    if let Some((token, id)) = saved {
        let (app, state) = (app.clone(), state.clone());
        tauri::async_runtime::spawn(async move { check(&app, &state, token, id).await });
    }
}

// ---------------------------------------------------------------------------------------------
// Команды для интерфейса
// ---------------------------------------------------------------------------------------------

/// «Подключить»: проверка токена (монеты не выдаются). Пустое поле токена или ID = оставить сохранённое значение.
#[tauri::command]
pub async fn memealerts_connect(
    app: AppHandle,
    state: State<'_, SharedState>,
    token: Option<String>,
    streamer_id: Option<String>,
) -> Result<ConnectionsView, String> {
    let new_token = match token.as_deref().map(str::trim) {
        Some(t) if !t.is_empty() => Some(engine::validate_token(t)?),
        _ => None,
    };
    let new_id = match streamer_id.as_deref().map(str::trim) {
        Some(t) if !t.is_empty() => Some(engine::validate_streamer_id(t)?),
        _ => None,
    };
    let shared: SharedState = state.inner().clone();
    let (token, id) = {
        let c = shared.lock_conn();
        let pair = (
            new_token.or_else(|| c.secrets.memealerts_token.clone()),
            new_id.or_else(|| c.secrets.memealerts_streamer_id.clone()),
        );
        pair
    };
    let token = token.ok_or_else(|| "Вставьте токен MemeAlerts.".to_string())?;
    let id = id.ok_or_else(|| "Укажите ID стримера в MemeAlerts.".to_string())?;
    {
        let mut c = shared.lock_conn();
        c.secrets.memealerts_token = Some(token.clone());
        c.secrets.memealerts_streamer_id = Some(id.clone());
        c.memealerts = Status::checking();
        c.ma_login = Phase::Idle;
        c.ma_reauth = false;
    }
    if let Err(e) = persist(&shared) {
        shared.lock_conn().memealerts = Status::error(e.clone());
        publish(&app, &shared);
        return Err(e);
    }
    publish(&app, &shared);
    check(&app, &shared, token, id).await;
    let view = shared.lock_conn().view();
    Ok(view)
}

/// «Отключить»: токен и ID удаляются с диска.
#[tauri::command]
pub fn memealerts_disconnect(app: AppHandle, state: State<'_, SharedState>) -> Result<ConnectionsView, String> {
    let shared: SharedState = state.inner().clone();
    // идёт вход через сайт — закрываем и его, иначе окно «вернуло» бы токен после отключения
    lock_gate().close();
    close_login_window(&app);
    {
        let mut c = shared.lock_conn();
        c.secrets.memealerts_token = None;
        c.secrets.memealerts_streamer_id = None;
        c.memealerts = Status::off();
        c.ma_login = Phase::Idle;
        c.ma_reauth = false;
    }
    persist(&shared)?;
    Ok(publish(&app, &shared))
}

/// Состояние MemeAlerts отдельно от остальных подключений (маска и флаги, без секретов).
#[tauri::command]
pub fn memealerts_status(state: State<'_, SharedState>) -> MemealertsView {
    let c = state.lock_conn();
    let v = view(&c.secrets, &c.memealerts, c.ma_login, c.ma_reauth);
    v
}

// ---------------------------------------------------------------------------------------------
// «Войти через MemeAlerts»
// ---------------------------------------------------------------------------------------------

/// Скрипт окна входа (шаблон: код подставляется при открытии окна).
const LOGIN_SCRIPT: &str = include_str!("../../ma-login/ma-login.js");

/// Ворота одноразового кода. Отдельная переменная, а не поле `AppState`: так не меняются `state.rs` и сборка состояния в `main.rs`.
/// Кроме `login::Gate::accept` и `close` ничего с кодом не делают; код нигде не печатается.
static GATE: Mutex<Gate> = Mutex::new(Gate::new());

fn lock_gate() -> MutexGuard<'static, Gate> {
    // если другой поток упал с паникой, данные целы — работаем дальше (как `lock_conn`)
    GATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Меняет ход входа и сообщает окну.
fn set_phase(app: &AppHandle, state: &SharedState, phase: Phase) {
    state.lock_conn().ma_login = phase;
    publish(app, state);
}

fn close_login_window(app: &AppHandle) {
    if let Some(win) = app.get_window(login::LABEL) {
        let _ = win.close();
    }
}

/// Вызывается из `main.rs`, когда окно `ma-login` закрылось (кнопкой, крестиком или нами).
/// Если токен к этому моменту не принят — это «не получилось автоматически», окно программы покажет инструкцию.
pub fn login_window_closed(app: &AppHandle) {
    if !lock_gate().close() {
        return; // данные уже приняты или вход отменён нами: ничего показывать не нужно
    }
    let state: SharedState = app.state::<SharedState>().inner().clone();
    set_phase(app, &state, Phase::Manual(Reason::Closed));
}

/// Закрытие главного окна: окно входа тоже закрывается (иначе программа осталась бы висеть).
pub fn login_close_all(app: &AppHandle) {
    lock_gate().close();
    close_login_window(app);
}

/// Решение для каждого перехода в окне входа. Вызывается в потоке окна: только быстрые действия, никаких ожиданий.
fn on_navigate(app: &AppHandle, state: &SharedState, url: &tauri::Url) -> bool {
    if login::is_callback(url.scheme(), url.host_str(), url.port(), url.path()) {
        // служебный адрес: забираем данные (если код верный) и ВСЕГДА отменяем переход, в сеть он не уходит
        let accepted = lock_gate().accept(login::LABEL, url.fragment().unwrap_or(""));
        if let Ok(found) = accepted {
            let (app, state) = (app.clone(), state.clone());
            tauri::async_runtime::spawn(async move { finish_login(app, state, found).await });
        }
        // отказ (чужой код, мусор) молча игнорируется: подробности могли бы выдать содержимое
        return false;
    }
    login::allow_navigation(url.scheme(), url.host_str())
}

/// Сохраняет найденное как при ручном вводе, закрывает окно входа и запускает обычную проверку токена.
async fn finish_login(app: AppHandle, state: SharedState, found: login::Found) {
    let token = match engine::validate_token(&found.token) {
        Ok(t) => t,
        Err(_) => {
            close_login_window(&app);
            set_phase(&app, &state, Phase::Manual(Reason::Rejected));
            return;
        }
    };
    // ID, который не прошёл проверку, считаем ненайденным
    let found_id = found.id.as_deref().and_then(|i| engine::validate_streamer_id(i).ok());
    let id_now = {
        let mut c = state.lock_conn();
        c.secrets.memealerts_token = Some(token.clone());
        if let Some(i) = &found_id {
            c.secrets.memealerts_streamer_id = Some(i.clone());
        }
        // найденного ID нет, но раньше сохранённый есть (повторный вход тем же стримером) — он остаётся
        let id_now = c.secrets.memealerts_streamer_id.clone();
        c.ma_reauth = false;
        match &id_now {
            Some(_) => {
                c.ma_login = Phase::Idle;
                c.memealerts = Status::checking();
            }
            None => {
                c.ma_login = Phase::NeedId;
                c.memealerts = Status::error("Токен сохранён. Впишите ID стримера и нажмите «Подключить».".to_string());
            }
        }
        id_now
    };
    let saved = persist(&state);
    close_login_window(&app);
    if let Err(e) = saved {
        state.lock_conn().memealerts = Status::error(e);
        publish(&app, &state);
        return;
    }
    publish(&app, &state);
    if let Some(id) = id_now {
        check(&app, &state, token, id).await;
    }
}

/// Один таймер на сеанс: если за `WAIT_SECS` данных нет, окно программы подскажет «вставьте вручную». Окно входа не закрывается.
fn spawn_login_timeout(app: AppHandle, state: SharedState, code: String) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(login::WAIT_SECS)).await;
        if !lock_gate().is_open_with(&code) {
            return; // сеанс уже закончился или начался новый
        }
        let waiting = state.lock_conn().ma_login == Phase::Waiting;
        if waiting {
            set_phase(&app, &state, Phase::Manual(Reason::Timeout));
        }
    });
}

/// «Войти через MemeAlerts» / «Войти заново»: открывает окно входа. Команда `async`: на Windows окно нельзя создавать
/// из обычной команды (см. `popout.rs`). Окно уже открыто — выводит его вперёд, второго не создаёт.
#[tauri::command]
pub async fn memealerts_login_start(app: AppHandle, state: State<'_, SharedState>) -> Result<ConnectionsView, String> {
    let shared: SharedState = state.inner().clone();
    if let Some(win) = app.get_window(login::LABEL) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        let view = shared.lock_conn().view();
        return Ok(view);
    }
    let code = login::new_code();
    lock_gate().open(code.clone());
    set_phase(&app, &shared, Phase::Waiting);

    let script = login::script(LOGIN_SCRIPT, &code);
    let url = tauri::Url::parse(login::START_URL).map_err(|_| "Не удалось открыть окно входа.".to_string())?;
    let (nav_app, nav_state) = (app.clone(), shared.clone());
    let built = tauri::WindowBuilder::new(&app, login::LABEL, tauri::WindowUrl::External(url))
        // заголовок постоянный: ни токен, ни ID, ни название страницы в него не попадают
        .title("Вход в MemeAlerts")
        .inner_size(520.0, 760.0)
        .min_inner_size(380.0, 480.0)
        .resizable(true)
        .initialization_script(&script)
        .on_navigation(move |url| on_navigate(&nav_app, &nav_state, &url))
        .build();
    if built.is_err() {
        // текст ошибки не выводим: он ни к чему, а в окне есть понятное сообщение
        lock_gate().close();
        set_phase(&app, &shared, Phase::Manual(Reason::OpenFailed));
    } else {
        spawn_login_timeout(app.clone(), shared.clone(), code);
    }
    let view = shared.lock_conn().view();
    Ok(view)
}

/// «Отмена» во время входа: закрывает окно, сбрасывает ход входа. Сохранённый токен не трогает.
#[tauri::command]
pub async fn memealerts_login_cancel(app: AppHandle, state: State<'_, SharedState>) -> Result<ConnectionsView, String> {
    let shared: SharedState = state.inner().clone();
    lock_gate().close(); // сначала ворота: закрытие окна не покажет «не получилось»
    close_login_window(&app);
    shared.lock_conn().ma_login = Phase::Idle;
    Ok(publish(&app, &shared))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets(token: Option<&str>, id: Option<&str>) -> Secrets {
        Secrets {
            memealerts_token: token.map(str::to_string),
            memealerts_streamer_id: id.map(str::to_string),
            ..Secrets::default()
        }
    }

    #[test]
    fn view_hides_token_and_id() {
        let s = secrets(Some("TOKEN-SECRET-9876"), Some("STREAMER-ID-5432"));
        let json = serde_json::to_string(&view(&s, &Status::off(), Phase::Idle, false)).unwrap();
        assert!(!json.contains("SECRET") && !json.contains("STREAMER"));
        assert!(json.contains("••••9876") && json.contains("••••5432"));
        assert!(json.contains("\"hasToken\":true") && json.contains("\"hasStreamerId\":true"));
        assert!(json.contains("Неофициальный способ"));
    }

    #[test]
    fn empty_view_has_no_hints() {
        let json = serde_json::to_string(&view(&Secrets::default(), &Status::off(), Phase::Idle, false)).unwrap();
        assert!(json.contains("\"hasToken\":false") && json.contains("\"tokenHint\":null"));
        assert!(json.contains("\"streamerIdHint\":null"));
    }

    #[test]
    fn startup_status_follows_saved_data() {
        assert_eq!(initial_status(&Secrets::default()).state, "off");
        assert_eq!(initial_status(&secrets(Some("t"), Some("i"))).state, "checking");
        assert_eq!(initial_status(&secrets(Some("t"), None)).state, "error");
        assert_eq!(initial_status(&secrets(None, Some("i"))).state, "off");
    }

    #[test]
    fn view_carries_login_phase_without_secrets() {
        let s = secrets(Some("TOKEN-SECRET-9876"), Some("STREAMER-ID-5432"));
        let json = serde_json::to_string(&view(&s, &Status::off(), Phase::Manual(Reason::Timeout), true)).unwrap();
        assert!(json.contains("\"state\":\"manual\"") && json.contains("Вставьте вручную"), "{}", json);
        assert!(json.contains("\"reauth\":true"));
        assert!(!json.contains("SECRET") && !json.contains("STREAMER"));
        let idle = serde_json::to_string(&view(&s, &Status::off(), Phase::Idle, false)).unwrap();
        assert!(idle.contains("\"state\":\"idle\"") && idle.contains("\"reauth\":false"));
    }

    #[test]
    fn login_limits_match_engine() {
        // login.rs держит свои копии пределов (он не зависит от engine.rs); здесь проверяем, что они не разошлись
        let long_ok = "a".repeat(engine::TOKEN_MAX);
        let mut g = Gate::new();
        g.open("0123456789abcdef0123456789abcdef".to_string());
        assert!(g.accept(login::LABEL, &format!("c=0123456789abcdef0123456789abcdef&t={}", long_ok)).is_ok());
        g.open("0123456789abcdef0123456789abcdef".to_string());
        let too_long = "a".repeat(engine::TOKEN_MAX + 1);
        assert!(g.accept(login::LABEL, &format!("c=0123456789abcdef0123456789abcdef&t={}", too_long)).is_err());
        g.open("0123456789abcdef0123456789abcdef".to_string());
        let id_ok = "b".repeat(engine::ID_MAX);
        assert!(g.accept(login::LABEL, &format!("c=0123456789abcdef0123456789abcdef&t=x&i={}", id_ok)).is_ok());
    }

    #[test]
    fn found_id_of_24_hex_passes_engine_validation() {
        assert!(engine::validate_streamer_id("5f0123456789abcdef012345").is_ok());
    }

    #[test]
    fn login_script_matches_rust_constants() {
        // скрипт и Rust обязаны договариваться об одном служебном адресе и одном месте для кода
        assert!(LOGIN_SCRIPT.contains(login::CODE_PLACEHOLDER));
        let cb = format!("https://{}{}", login::CB_HOST, login::CB_PATH);
        assert!(LOGIN_SCRIPT.contains(&cb), "в скрипте другой служебный адрес");
        assert!(LOGIN_SCRIPT.contains("memealerts.com"));
        assert_eq!(login::START_URL, "https://memealerts.com");
        let filled = login::script(LOGIN_SCRIPT, "0123456789abcdef0123456789abcdef");
        assert!(!filled.contains(login::CODE_PLACEHOLDER));
    }

    #[test]
    fn login_script_never_logs_or_uses_the_ipc() {
        for bad in ["console.", "__TAURI", "XMLHttpRequest", "fetch(", "sendBeacon", "document.cookie", "WebSocket"] {
            assert!(!LOGIN_SCRIPT.contains(bad), "в скрипте входа не должно быть: {}", bad);
        }
    }
}
