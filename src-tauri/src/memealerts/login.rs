//! «Войти через MemeAlerts»: чистая логика входа (только `std`, без Tauri, serde и reqwest).
//!
//! Как данные попадают в программу (канал выбран самым узким):
//! окно с меткой `ma-login` открывает memealerts.com. Скрипт (`src-tauri/ma-login/ma-login.js`) находит токен и ID и
//! пытается «перейти» на служебный адрес `https://streamassist.invalid/ma-login#c=<код>&t=<токен>&i=<ID>`. Программа
//! видит этот переход раньше, чем он случится (`WindowBuilder::on_navigation`), забирает данные из части после `#`
//! и ОТМЕНЯЕТ переход. Адрес с `.invalid` не существует (RFC 2606), а часть после `#` никогда не уходит в сеть.
//! Страница не получает доступа ни к одной команде программы: `dangerousRemoteDomainIpcAccess` НЕ включается.
//!
//! Что здесь проверяется без Tauri: одноразовый код (`Gate`), метка окна, разбор данных, какие переходы разрешены,
//! состояния для интерфейса (`Phase`). Токен и ID в `Debug` скрыты и в тексты отказов не попадают.
use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

/// Метка окна входа. Принимаем данные только от окна с этой меткой.
pub const LABEL: &str = "ma-login";
/// Страница, которую открывает окно.
pub const START_URL: &str = "https://memealerts.com";
/// Служебный адрес перехвата. `.invalid` никогда не существует в сети.
pub const CB_HOST: &str = "streamassist.invalid";
pub const CB_PATH: &str = "/ma-login";
/// Место в скрипте, куда подставляется одноразовый код.
pub const CODE_PLACEHOLDER: &str = "__SA_CODE__";
/// Сколько ждать входа, прежде чем подсказать «вставьте вручную» (окно при этом остаётся открытым). Один таймер, не опрос.
pub const WAIT_SECS: u64 = 300;

/// Пределы данных (те же, что у `engine::TOKEN_MAX` и `engine::ID_MAX`; совпадение проверяет тест в `mod.rs`).
const TOKEN_MAX: usize = 4096;
const ID_MAX: usize = 64;
const CODE_LEN: usize = 32;

pub const MSG_WAITING: &str = "Окно входа открыто. Войдите в MemeAlerts как обычно: токен программа заберёт сама.";
pub const MSG_MANUAL: &str = "Не удалось получить токен автоматически. Вставьте вручную";
pub const MSG_NEED_ID: &str = "Токен получен и сохранён. ID стримера найти не удалось: впишите его вручную.";

// ---------------------------------------------------------------------------------------------
// Состояния для интерфейса
// ---------------------------------------------------------------------------------------------

/// Почему вход автоматически не получился (для строки пояснения под главным сообщением).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reason {
    /// Окно закрыли до того, как токен нашёлся.
    Closed,
    /// За `WAIT_SECS` токен не нашёлся (сайт хранит его не в хранилище страницы, например в cookie httpOnly,
    /// или вход во встроенном окне не проходит).
    Timeout,
    /// Скрипт передал значение, которое не похоже на токен.
    Rejected,
    /// Окно входа не открылось.
    OpenFailed,
}

impl Reason {
    pub fn text(self) -> &'static str {
        match self {
            Reason::Closed => "Окно входа закрыто, а токен так и не найден.",
            Reason::Timeout => {
                "За 5 минут токен не нашёлся. Возможно, сайт хранит его не в памяти страницы, или вход во встроенном окне не проходит."
            }
            Reason::Rejected => "Найденное значение не похоже на токен.",
            Reason::OpenFailed => "Окно входа не открылось.",
        }
    }
}

/// Ход входа через сайт.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    /// Вход не идёт.
    Idle,
    /// Окно открыто, ждём вход.
    Waiting,
    /// Токен получен и сохранён, ID найти не удалось — просим вписать вручную.
    NeedId,
    /// Автоматически не получилось — просим вставить вручную и показываем инструкцию.
    Manual(Reason),
}

/// Что видит окно программы (текст приходит из Rust, как и пометка «неофициальный способ»).
#[derive(Debug, Clone, PartialEq)]
pub struct LoginView {
    /// `"idle" | "waiting" | "needId" | "manual"`.
    pub state: &'static str,
    pub message: Option<&'static str>,
    pub detail: Option<&'static str>,
}

impl Phase {
    pub fn view(self) -> LoginView {
        match self {
            Phase::Idle => LoginView { state: "idle", message: None, detail: None },
            Phase::Waiting => LoginView { state: "waiting", message: Some(MSG_WAITING), detail: None },
            Phase::NeedId => LoginView { state: "needId", message: Some(MSG_NEED_ID), detail: None },
            Phase::Manual(r) => LoginView { state: "manual", message: Some(MSG_MANUAL), detail: Some(r.text()) },
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Одноразовый код
// ---------------------------------------------------------------------------------------------

/// Новый одноразовый код: 32 шестнадцатеричных знака (128 бит).
/// Источник случайности — `RandomState` из стандартной библиотеки: её ключи берутся из системного генератора
/// (на Windows — `BCryptGenRandom`), отдельная библиотека не нужна. К ним подмешивается время.
pub fn new_code() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mut out = String::with_capacity(CODE_LEN);
    for round in 0..2u64 {
        // каждый `RandomState::new()` — свои случайные ключи
        let mut h = RandomState::new().build_hasher();
        h.write_u64(nanos);
        h.write_u64(round);
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

/// Подставляет код в шаблон скрипта. Код — только hex, поэтому в строку JS ничего лишнего не попадёт.
pub fn script(template: &str, code: &str) -> String {
    debug_assert!(code_ok(code));
    template.replace(CODE_PLACEHOLDER, code)
}

fn code_ok(code: &str) -> bool {
    code.len() == CODE_LEN && code.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Сравнение без раннего выхода: время не зависит от того, сколько знаков совпало.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = (a.len() ^ b.len()) as u8;
    for i in 0..a.len().min(b.len()) {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

// ---------------------------------------------------------------------------------------------
// Что приходит от страницы
// ---------------------------------------------------------------------------------------------

/// Найденное скриптом. Секреты: в `Debug` скрыты.
pub struct Found {
    pub token: String,
    pub id: Option<String>,
}

impl fmt::Debug for Found {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Found").field("token", &"<скрыт>").field("id", &self.id.as_ref().map(|_| "<скрыт>")).finish()
    }
}

/// Почему данные отклонены. Тексты секретов не несут; ничего из этого пользователю не показывается.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reject {
    /// Окно входа не открывалось или данные уже приняты (код одноразовый).
    NoSession,
    /// Метка окна не `ma-login`.
    WrongWindow,
    /// Данные не в том виде, какой шлёт наш скрипт.
    Malformed,
    /// Код не тот.
    BadCode,
}

/// Знак, допустимый в данных от страницы: безопасные для адреса (JWT и 24 hex в них укладываются).
fn value_ok(v: &str) -> bool {
    v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
}

struct Parsed<'a> {
    code: &'a str,
    token: &'a str,
    id: Option<&'a str>,
}

/// Разбор `c=<код>&t=<токен>[&i=<ID>]`. Строго: только эти три ключа, без повторов, значения из безопасных знаков.
fn parse(fragment: &str) -> Option<Parsed<'_>> {
    let (mut code, mut token, mut id) = (None, None, None);
    for part in fragment.split('&') {
        let (k, v) = part.split_once('=')?;
        if v.is_empty() || !value_ok(v) {
            return None;
        }
        let slot = match k {
            "c" => &mut code,
            "t" => &mut token,
            "i" => &mut id,
            _ => return None,
        };
        if slot.is_some() {
            return None;
        }
        *slot = Some(v);
    }
    let (code, token) = (code?, token?);
    if token.len() > TOKEN_MAX || id.map_or(false, |i| i.len() > ID_MAX) {
        return None;
    }
    Some(Parsed { code, token, id })
}

/// Ворота: принимают РОВНО ОДИН вызов с верным кодом из окна `ma-login`.
/// Неверный код или метка сеанс не закрывают (чужая страница не может сорвать вход, не зная кода).
pub struct Gate {
    pending: Option<String>,
}

impl Gate {
    pub const fn new() -> Self {
        Gate { pending: None }
    }

    /// Начинает новый сеанс: прежний код перестаёт действовать.
    pub fn open(&mut self, code: String) {
        self.pending = Some(code);
    }

    #[allow(dead_code)] // нужен тестам; в программе хватает `is_open_with` и `close`
    pub fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    /// Открыт ли сеанс с ЭТИМ кодом (чтобы таймер старого сеанса не трогал новый).
    pub fn is_open_with(&self, code: &str) -> bool {
        self.pending.as_deref().map_or(false, |c| same(c, code))
    }

    /// Закрывает сеанс. Возвращает, был ли он открыт.
    pub fn close(&mut self) -> bool {
        self.pending.take().is_some()
    }

    /// Принять данные от окна `label` (`fragment` — часть адреса после `#`).
    /// Порядок проверок: есть сеанс → метка окна → вид данных → код. Успех закрывает сеанс: второй вызов получит `NoSession`.
    pub fn accept(&mut self, label: &str, fragment: &str) -> Result<Found, Reject> {
        let expected = match &self.pending {
            Some(c) => c.as_str(),
            None => return Err(Reject::NoSession),
        };
        if label != LABEL {
            return Err(Reject::WrongWindow);
        }
        let parsed = parse(fragment).ok_or(Reject::Malformed)?;
        if !same(expected, parsed.code) {
            return Err(Reject::BadCode);
        }
        let found = Found { token: parsed.token.to_string(), id: parsed.id.map(str::to_string) };
        self.pending = None;
        Ok(found)
    }
}

// ---------------------------------------------------------------------------------------------
// Какие переходы разрешены в окне входа
// ---------------------------------------------------------------------------------------------

/// Это служебный адрес перехвата (и только он): https, наш хост, без порта, наш путь.
pub fn is_callback(scheme: &str, host: Option<&str>, port: Option<u16>, path: &str) -> bool {
    scheme == "https" && host == Some(CB_HOST) && port.is_none() && path == CB_PATH
}

/// Остальные переходы: только `https://…` (вход через сайт и сторонние службы) и `about:blank`.
/// `http`, `file`, `javascript`, `data` и любые свои схемы окно входа не открывает.
pub fn allow_navigation(scheme: &str, host: Option<&str>) -> bool {
    match scheme {
        "https" => host.map_or(false, |h| !h.is_empty()),
        "about" => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "eyJhbGciOiJIUzI1NiJ9.eyJpZCI6IjVmMDAifQ.c2lnbmF0dXJl";
    const ID: &str = "5f0123456789abcdef012345";
    // Тот же образец проверяется в tests/ma-login.test.js (формат один на обе стороны).
    const SAMPLE_CODE: &str = "0123456789abcdef0123456789abcdef";
    const SAMPLE_FRAGMENT: &str =
        "c=0123456789abcdef0123456789abcdef&t=eyJhbGciOiJIUzI1NiJ9.eyJpZCI6IjVmMDAifQ.c2lnbmF0dXJl&i=5f0123456789abcdef012345";

    fn opened(code: &str) -> Gate {
        let mut g = Gate::new();
        g.open(code.to_string());
        g
    }

    fn frag(code: &str, token: &str, id: Option<&str>) -> String {
        match id {
            Some(i) => format!("c={}&t={}&i={}", code, token, i),
            None => format!("c={}&t={}", code, token),
        }
    }

    #[test]
    fn accepts_sample_from_script() {
        let mut g = opened(SAMPLE_CODE);
        let f = g.accept(LABEL, SAMPLE_FRAGMENT).unwrap();
        assert_eq!(f.token, TOKEN);
        assert_eq!(f.id.as_deref(), Some(ID));
    }

    #[test]
    fn token_without_id_is_accepted() {
        let mut g = opened(SAMPLE_CODE);
        let f = g.accept(LABEL, &frag(SAMPLE_CODE, TOKEN, None)).unwrap();
        assert_eq!(f.token, TOKEN);
        assert!(f.id.is_none());
    }

    #[test]
    fn code_is_one_shot() {
        let mut g = opened(SAMPLE_CODE);
        assert!(g.accept(LABEL, &frag(SAMPLE_CODE, TOKEN, Some(ID))).is_ok());
        // повтор с тем же верным кодом отклоняется
        assert_eq!(g.accept(LABEL, &frag(SAMPLE_CODE, TOKEN, Some(ID))).unwrap_err(), Reject::NoSession);
        assert!(!g.is_open());
    }

    #[test]
    fn foreign_window_is_rejected_even_with_right_code() {
        let mut g = opened(SAMPLE_CODE);
        for label in ["main", "pop-chat", "ma-login2", "Ma-Login", ""] {
            assert_eq!(g.accept(label, &frag(SAMPLE_CODE, TOKEN, Some(ID))).unwrap_err(), Reject::WrongWindow, "{}", label);
        }
        // отказ чужому окну сеанс не закрыл: настоящее окно всё ещё может передать данные
        assert!(g.accept(LABEL, &frag(SAMPLE_CODE, TOKEN, Some(ID))).is_ok());
    }

    #[test]
    fn wrong_code_is_rejected_and_does_not_spend_the_session() {
        let mut g = opened(SAMPLE_CODE);
        let bad = "ffffffffffffffffffffffffffffffff";
        assert_eq!(g.accept(LABEL, &frag(bad, TOKEN, Some(ID))).unwrap_err(), Reject::BadCode);
        assert_eq!(g.accept(LABEL, &frag("", TOKEN, None)).unwrap_err(), Reject::Malformed);
        assert!(g.is_open());
        assert!(g.accept(LABEL, &frag(SAMPLE_CODE, TOKEN, Some(ID))).is_ok());
    }

    #[test]
    fn nothing_is_accepted_without_a_session() {
        let mut g = Gate::new();
        assert_eq!(g.accept(LABEL, SAMPLE_FRAGMENT).unwrap_err(), Reject::NoSession);
        let mut g = opened(SAMPLE_CODE);
        assert!(g.close());
        assert!(!g.close());
        assert_eq!(g.accept(LABEL, SAMPLE_FRAGMENT).unwrap_err(), Reject::NoSession);
    }

    #[test]
    fn reopening_invalidates_the_old_code() {
        let mut g = opened(SAMPLE_CODE);
        let newer = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        g.open(newer.to_string());
        assert!(!g.is_open_with(SAMPLE_CODE) && g.is_open_with(newer));
        assert_eq!(g.accept(LABEL, &frag(SAMPLE_CODE, TOKEN, None)).unwrap_err(), Reject::BadCode);
        assert!(g.accept(LABEL, &frag(newer, TOKEN, None)).is_ok());
    }

    #[test]
    fn malformed_data_is_rejected() {
        let mut g = opened(SAMPLE_CODE);
        let c = SAMPLE_CODE;
        let long = "a".repeat(TOKEN_MAX + 1);
        let long_id = "b".repeat(ID_MAX + 1);
        let cases: Vec<String> = vec![
            String::new(),
            "garbage".into(),
            format!("c={}", c),                                // нет токена
            format!("t={}", TOKEN),                            // нет кода
            format!("c={}&t={}&x=1", c, TOKEN),                // чужой ключ
            format!("c={}&c={}&t={}", c, c, TOKEN),            // повтор ключа
            format!("c={}&t=", c),                             // пустое значение
            format!("c={}&t=a b", c),                          // пробел
            format!("c={}&t=a%20b", c),                        // процентные последовательности не принимаем
            format!("c={}&t={}&i=a/b", c, TOKEN),              // знак вне списка
            format!("c={}&t={}", c, long),                     // слишком длинный токен
            format!("c={}&t={}&i={}", c, TOKEN, long_id),      // слишком длинный ID
            format!("c={}&t={}&", c, TOKEN),                   // пустая часть
            format!("c={}&t=т", c),                            // не ASCII
        ];
        for case in &cases {
            assert_eq!(g.accept(LABEL, case).unwrap_err(), Reject::Malformed, "{:?}", case);
        }
        assert!(g.is_open(), "мусор не должен закрывать сеанс");
    }

    #[test]
    fn debug_hides_secrets() {
        let mut g = opened(SAMPLE_CODE);
        let f = g.accept(LABEL, SAMPLE_FRAGMENT).unwrap();
        let text = format!("{:?}", f);
        assert!(!text.contains("eyJ") && !text.contains(ID), "{}", text);
    }

    #[test]
    fn new_codes_are_hex_32_and_differ() {
        let a = new_code();
        let b = new_code();
        assert!(code_ok(&a) && code_ok(&b), "{} {}", a, b);
        assert_ne!(a, b);
        let halves_differ = a[..16] != a[16..];
        assert!(halves_differ, "обе половины кода не должны совпадать");
    }

    #[test]
    fn same_compares_whole_strings() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "abcd"));
        assert!(!same("", "a"));
        assert!(same("", ""));
    }

    #[test]
    fn script_gets_the_code_and_nothing_else_changes() {
        let tpl = "var CODE = '__SA_CODE__'; var X = 1;";
        let out = script(tpl, SAMPLE_CODE);
        assert_eq!(out, format!("var CODE = '{}'; var X = 1;", SAMPLE_CODE));
        assert!(!out.contains(CODE_PLACEHOLDER));
    }

    #[test]
    fn only_the_service_address_is_a_callback() {
        assert!(is_callback("https", Some(CB_HOST), None, CB_PATH));
        assert!(!is_callback("http", Some(CB_HOST), None, CB_PATH));
        assert!(!is_callback("https", Some("memealerts.com"), None, CB_PATH));
        assert!(!is_callback("https", Some("streamassist.invalid.evil.com"), None, CB_PATH));
        assert!(!is_callback("https", Some(CB_HOST), Some(8443), CB_PATH));
        assert!(!is_callback("https", Some(CB_HOST), None, "/other"));
        assert!(!is_callback("https", None, None, CB_PATH));
    }

    #[test]
    fn login_window_may_open_only_https_and_blank() {
        assert!(allow_navigation("https", Some("memealerts.com")));
        assert!(allow_navigation("https", Some("accounts.google.com")));
        assert!(allow_navigation("about", None));
        assert!(!allow_navigation("https", None));
        assert!(!allow_navigation("http", Some("memealerts.com")));
        assert!(!allow_navigation("file", None));
        assert!(!allow_navigation("javascript", None));
        assert!(!allow_navigation("data", None));
        assert!(!allow_navigation("tauri", Some("localhost")));
        assert!(!allow_navigation("ms-windows-store", Some("x")));
    }

    #[test]
    fn phases_have_ui_texts() {
        assert_eq!(Phase::Idle.view().state, "idle");
        assert_eq!(Phase::Waiting.view().message, Some(MSG_WAITING));
        assert_eq!(Phase::NeedId.view().state, "needId");
        let m = Phase::Manual(Reason::Timeout).view();
        assert_eq!(m.state, "manual");
        assert_eq!(m.message, Some("Не удалось получить токен автоматически. Вставьте вручную"));
        assert!(m.detail.is_some());
        for r in [Reason::Closed, Reason::Timeout, Reason::Rejected, Reason::OpenFailed] {
            assert!(!r.text().is_empty());
        }
    }
}
