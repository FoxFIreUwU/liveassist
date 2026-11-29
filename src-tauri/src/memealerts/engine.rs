//! MemeAlerts (неофициальный способ): чистая логика без Tauri, сети и внешних библиотек (только `std`).
//!
//! Официального API у MemeAlerts нет. Схема взята из работающего кода знакомого пользователя
//! (github wenjiro/AutoIssMemeCoins, Streamer.bot) и может измениться без предупреждения:
//!   1) поиск зрителя — `POST /api/supporters`, тело `{"limit":1,"skip":0,"query":"<ник>","filters":[0]}`;
//!      в ответе `data[0].supporterName` сверяется с ником без учёта регистра, дальше берётся `supporterId`;
//!   2) выдача — `POST /api/user/give-bonus`, тело `{"userId":"<supporterId>","streamerId":"<ID стримера>","value":<монеты>}`;
//!   3) успех — любой ответ 2xx.
//!
//! Здесь живёт всё, что можно проверить без сети: проверка введённого, сборка тел запросов, разбор ответов и правила
//! «найден / не найден / ошибка». Сами запросы и команды окна — в `mod.rs`. Образцы ответов в тестах составлены по схеме
//! выше, а не получены от настоящего MemeAlerts: проверить на живом сервисе нельзя.
//!
//! JSON разбирается собственным небольшим читателем (`parse_json`): так ядро проверяется одним
//! `rustc --edition 2021 --test engine.rs`. Читатель строгий (по RFC 8259) и ограничен по размеру и глубине.

// Часть функций (поиск по нику, выдача, итоги) подключается этапом 5 «Мемкоины»; до тех пор компилятор считает их неиспользуемыми.
#![allow(dead_code)]

// ---------------------------------------------------------------------------------------------
// Пределы
// ---------------------------------------------------------------------------------------------

/// Пометка, которая показывается в интерфейсе везде, где речь о MemeAlerts.
pub const UNOFFICIAL_NOTE: &str =
    "Неофициальный способ, официального пока нет; MemeAlerts может изменить его без предупреждения.";

/// Адрес API (без завершающей косой черты).
pub const BASE: &str = "https://memealerts.com/api";
pub const SUPPORTERS_PATH: &str = "/supporters";
pub const GIVE_BONUS_PATH: &str = "/user/give-bonus";

/// Запрос для проверки токена: тот же вид, что и при настоящем поиске, монеты не выдаются.
pub const PROBE_QUERY: &str = "a";
/// Токен: не длиннее. Настоящие токены (JWT) короче, предел защищает только от мусора.
pub const TOKEN_MAX: usize = 4096;
/// Идентификаторы (зритель, стример): не длиннее.
pub const ID_MAX: usize = 64;
/// Ник зрителя: не длиннее (у Twitch 25 знаков, но имя в MemeAlerts может быть и отображаемым).
pub const NICK_MAX: usize = 64;
/// Сколько монет можно выдать за раз. Это наша защита от опечатки, а не правило MemeAlerts.
pub const COINS_MAX: u64 = 100_000;
/// Ответ длиннее этого не разбирается (защита памяти).
pub const BODY_MAX: usize = 1024 * 1024;
/// Сколько записей из `data` просматривается при поиске ника.
pub const SCAN_MAX: usize = 10;

/// Сколько уровней вложенности допускается (у ответов MemeAlerts их 3–4).
const JSON_DEPTH_MAX: usize = 16;
const JSON_ITEMS_MAX: usize = 10_000;
const JSON_STR_MAX: usize = 64 * 1024;

// ---------------------------------------------------------------------------------------------
// Небольшой читатель JSON
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    /// Поле объекта (первое с таким именем). У не-объекта — `None`.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(v) => Some(v),
            _ => None,
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Reader<'a> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r')) {
            self.i += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, ()> {
        if depth >= JSON_DEPTH_MAX {
            return Err(());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.word(b"true", Json::Bool(true)),
            Some(b'f') => self.word(b"false", Json::Bool(false)),
            Some(b'n') => self.word(b"null", Json::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.number(),
            _ => Err(()),
        }
    }

    fn word(&mut self, word: &[u8], value: Json) -> Result<Json, ()> {
        if self.b[self.i..].starts_with(word) {
            self.i += word.len();
            Ok(value)
        } else {
            Err(())
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.i;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        self.i - start
    }

    fn number(&mut self) -> Result<Json, ()> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err(()),
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if self.digits() == 0 {
                return Err(());
            }
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.i += 1;
            }
            if self.digits() == 0 {
                return Err(());
            }
        }
        let text = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| ())?;
        text.parse::<f64>().map(Json::Num).map_err(|_| ())
    }

    fn hex4(&mut self) -> Result<u32, ()> {
        let mut v = 0u32;
        for _ in 0..4 {
            let c = self.peek().ok_or(())?;
            self.i += 1;
            v = v * 16 + (c as char).to_digit(16).ok_or(())?;
        }
        Ok(v)
    }

    fn string(&mut self) -> Result<String, ()> {
        self.i += 1; // открывающая кавычка
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = self.peek().ok_or(())?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).map_err(|_| ()),
                b'\\' => {
                    let e = self.peek().ok_or(())?;
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let hi = self.hex4()?;
                            if (0xD800..0xDC00).contains(&hi) {
                                // первая половина суррогатной пары: сразу за ней обязана идти вторая
                                if self.peek() != Some(b'\\') {
                                    return Err(());
                                }
                                self.i += 1;
                                if self.peek() != Some(b'u') {
                                    return Err(());
                                }
                                self.i += 1;
                                let lo = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return Err(());
                                }
                                char::from_u32(0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)).ok_or(())?
                            } else if (0xDC00..0xE000).contains(&hi) {
                                return Err(()); // вторая половина без первой
                            } else {
                                char::from_u32(hi).ok_or(())?
                            }
                        }
                        _ => return Err(()),
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                0..=0x1f => return Err(()), // управляющий знак внутри строки запрещён
                _ => out.push(c),
            }
            if out.len() > JSON_STR_MAX {
                return Err(());
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, ()> {
        self.i += 1; // [
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            if items.len() > JSON_ITEMS_MAX {
                return Err(());
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Arr(items));
                }
                _ => return Err(()),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, ()> {
        self.i += 1; // {
        let mut fields = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(Json::Obj(fields));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(());
            }
            let key = self.string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(());
            }
            self.i += 1;
            let value = self.value(depth + 1)?;
            fields.push((key, value));
            if fields.len() > JSON_ITEMS_MAX {
                return Err(());
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Obj(fields));
                }
                _ => return Err(()),
            }
        }
    }
}

/// Разбирает JSON строго: весь текст должен быть одним значением. Слишком длинный текст, глубина больше 16 и
/// любая синтаксическая ошибка — `Err`.
pub fn parse_json(text: &str) -> Result<Json, ()> {
    if text.len() > BODY_MAX {
        return Err(());
    }
    let mut r = Reader { b: text.as_bytes(), i: 0 };
    let v = r.value(0)?;
    r.skip_ws();
    if r.i == r.b.len() {
        Ok(v)
    } else {
        Err(())
    }
}

// ---------------------------------------------------------------------------------------------
// Проверка введённого
// ---------------------------------------------------------------------------------------------

/// Идентификатор (зритель, стример): буквы и цифры латиницей, «_» и «-», до `ID_MAX` знаков.
/// Идентификаторы MemeAlerts этому подходят; строже нужно потому, что они попадают в тело запроса.
pub fn id_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= ID_MAX && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Токен аккаунта MemeAlerts. Допускается вставка вместе со словом «Bearer». Внутри — только видимые знаки ASCII
/// (токен уходит в заголовок). В тексты ошибок сам токен не попадает.
pub fn validate_token(raw: &str) -> Result<String, String> {
    let mut t = raw.trim();
    // `get`, а не срез `t[..7]`: срез по середине русской буквы вызвал бы панику
    if t.get(..7).map_or(false, |head| head.eq_ignore_ascii_case("bearer ")) {
        t = t[7..].trim();
    } else if t.eq_ignore_ascii_case("bearer") {
        t = "";
    }
    if t.is_empty() {
        return Err("Вставьте токен MemeAlerts.".to_string());
    }
    if t.len() > TOKEN_MAX {
        return Err("Токен слишком длинный. Проверьте, что вставлен только токен.".to_string());
    }
    if !t.chars().all(|c| c.is_ascii_graphic()) {
        return Err("Токен выглядит неверно: в нём не должно быть пробелов, переносов строк и русских букв.".to_string());
    }
    Ok(t.to_string())
}

/// ID стримера в MemeAlerts.
pub fn validate_streamer_id(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Err("Укажите ID стримера в MemeAlerts.".to_string());
    }
    if !id_ok(t) {
        return Err("ID стримера выглядит неверно: допустимы латинские буквы, цифры, «_» и «-», не больше 64 знаков.".to_string());
    }
    Ok(t.to_string())
}

/// Ник зрителя для поиска: без пробелов по краям и без «@» в начале, без управляющих знаков.
pub fn validate_nick(raw: &str) -> Result<String, String> {
    let t = raw.trim().trim_start_matches('@').trim();
    if t.is_empty() {
        return Err("У выкупа нет ника зрителя.".to_string());
    }
    if t.chars().count() > NICK_MAX || t.chars().any(|c| c.is_control()) {
        return Err("Ник зрителя выглядит неверно.".to_string());
    }
    Ok(t.to_string())
}

/// Сколько монет выдать: от 1 до `COINS_MAX`.
pub fn validate_coins(n: u64) -> Result<u64, String> {
    if n == 0 {
        return Err("Число мемкоинов должно быть больше нуля.".to_string());
    }
    if n > COINS_MAX {
        return Err(format!("За один раз можно выдать не больше {} мемкоинов.", COINS_MAX));
    }
    Ok(n)
}

// ---------------------------------------------------------------------------------------------
// Тела запросов
// ---------------------------------------------------------------------------------------------

/// Строка в виде JSON-литерала (с кавычками и экранированием).
pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Тело поиска зрителя: `{"limit":1,"skip":0,"query":"<ник>","filters":[0]}`.
pub fn supporters_body(query: &str) -> String {
    format!("{{\"limit\":1,\"skip\":0,\"query\":{},\"filters\":[0]}}", json_string(query))
}

/// Тело проверки токена (тот же поиск, ничего не выдаётся).
pub fn probe_body() -> String {
    supporters_body(PROBE_QUERY)
}

/// Тело выдачи: `{"userId":"…","streamerId":"…","value":N}`. Идентификаторы и число монет проверяются.
pub fn give_bonus_body(supporter_id: &str, streamer_id: &str, coins: u64) -> Result<String, String> {
    if !id_ok(supporter_id) {
        return Err("Идентификатор зрителя в MemeAlerts выглядит неверно.".to_string());
    }
    if !id_ok(streamer_id) {
        return Err("ID стримера выглядит неверно.".to_string());
    }
    let coins = validate_coins(coins)?;
    Ok(format!(
        "{{\"userId\":{},\"streamerId\":{},\"value\":{}}}",
        json_string(supporter_id),
        json_string(streamer_id),
        coins
    ))
}

// ---------------------------------------------------------------------------------------------
// Ответы и правила «найден / не найден / ошибка»
// ---------------------------------------------------------------------------------------------

/// Почему запрос к MemeAlerts не удался. Не «зритель не найден»: это отдельный исход (`Outcome::NotFound`).
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// 401 / 403: токен не принят.
    TokenRejected,
    /// 429: слишком много запросов.
    RateLimited,
    /// Любой другой код, кроме 2xx.
    Server(u16),
    /// Ответ 2xx, но не такой, как ждали (не JSON, нет `data`, нет нужных полей): вероятно, способ изменился.
    BadAnswer,
    /// Сеть: готовый русский текст из `net_err` (адреса и токена в нём нет).
    Network(String),
    /// Данные для выдачи не прошли нашу проверку (ник, монеты, идентификаторы): запрос не отправлялся.
    Invalid(String),
}

impl Failure {
    pub fn text(&self) -> String {
        match self {
            Failure::TokenRejected => {
                "MemeAlerts не принял токен. Возьмите новый токен в аккаунте MemeAlerts и подключитесь заново.".to_string()
            }
            Failure::RateLimited => "MemeAlerts просит подождать: слишком много запросов.".to_string(),
            Failure::Server(code) => format!("MemeAlerts вернул ошибку {}. Попробуйте позже.", code),
            Failure::BadAnswer => {
                "MemeAlerts ответил в неожиданном виде. Возможно, он изменил свой неофициальный способ.".to_string()
            }
            Failure::Network(text) | Failure::Invalid(text) => text.clone(),
        }
    }
}

/// Код ответа → успех или причина.
pub fn classify(status: u16) -> Result<(), Failure> {
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err(Failure::TokenRejected),
        429 => Err(Failure::RateLimited),
        other => Err(Failure::Server(other)),
    }
}

/// Результат поиска зрителя (когда сам запрос удался).
#[derive(Debug, Clone, PartialEq)]
pub enum Lookup {
    /// Нашли: `supporterId`.
    Found(String),
    /// Список пуст или в нём нет зрителя с таким ником.
    NotFound,
}

/// Ники равны без учёта регистра (и пробелов по краям).
pub fn same_nick(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    !a.is_empty() && a.to_lowercase() == b.to_lowercase()
}

/// Корень ответа с обязательным списком `data`.
fn data_list(body: &str) -> Result<Vec<Json>, Failure> {
    let root = parse_json(body).map_err(|_| Failure::BadAnswer)?;
    match root.get("data").and_then(Json::as_array) {
        Some(list) => Ok(list.to_vec()),
        None => Err(Failure::BadAnswer),
    }
}

/// Разбор ответа поиска: просматриваются первые `SCAN_MAX` записей `data`, ищется `supporterName`, равный нику.
/// Запись без текстового `supporterName` считается признаком того, что формат изменился (`BadAnswer`), а не «зритель не найден»:
/// иначе из-за смены формата выкуп молча отменялся бы со словами «зритель не найден».
pub fn parse_supporters(status: u16, body: &str, nick: &str) -> Result<Lookup, Failure> {
    classify(status)?;
    let list = data_list(body)?;
    for entry in list.iter().take(SCAN_MAX) {
        let name = entry.get("supporterName").and_then(Json::as_str).ok_or(Failure::BadAnswer)?;
        if same_nick(name, nick) {
            let id = entry.get("supporterId").and_then(Json::as_str).ok_or(Failure::BadAnswer)?;
            if !id_ok(id) {
                return Err(Failure::BadAnswer);
            }
            return Ok(Lookup::Found(id.to_string()));
        }
    }
    Ok(Lookup::NotFound)
}

/// Разбор ответа проверки токена: 2xx и список `data` (может быть пустым).
pub fn parse_probe(status: u16, body: &str) -> Result<(), Failure> {
    classify(status)?;
    data_list(body).map(|_| ())
}

/// Разбор ответа выдачи: успех — любой 2xx (как в исходной схеме), тело не разбирается.
pub fn parse_give(status: u16) -> Result<(), Failure> {
    classify(status)
}

// ---------------------------------------------------------------------------------------------
// Список зрителей (ручная выдача стримером)
// ---------------------------------------------------------------------------------------------

/// Сколько зрителей просим за один запрос списка. Сервер может отдать меньше (свой предел): это не ошибка,
/// читаем дальше, пока приходят новые зрители.
pub const LIST_PAGE: usize = 100;
/// Сколько зрителей читаем всего. Если их больше, список «обрезан» (окно говорит об этом).
pub const LIST_MAX: usize = 5000;
/// Не больше стольких запросов списка за раз (страховка от сервера, который не слушает `skip`).
pub const LIST_PAGES_MAX: usize = 200;

/// Зритель из MemeAlerts: номер (`supporterId`) и имя (`supporterName`).
#[derive(Debug, Clone, PartialEq)]
pub struct Supporter {
    pub id: String,
    pub name: String,
}

/// Тело запроса страницы списка: тот же поиск зрителей, но с пустым запросом: `{"limit":N,"skip":M,"query":"","filters":[0]}`.
/// Что сервер вернёт на пустой запрос, на живом MemeAlerts не проверялось.
pub fn supporters_page_body(skip: usize, limit: usize) -> String {
    format!("{{\"limit\":{},\"skip\":{},\"query\":\"\",\"filters\":[0]}}", limit, skip)
}

/// Разбор страницы списка. Каждая запись обязана иметь текстовые `supporterName` и допустимый `supporterId`;
/// иначе это `BadAnswer` (формат изменился), а не «зрителей нет». Имя без пробелов по краям и без управляющих знаков,
/// не длиннее `NICK_MAX` знаков.
pub fn parse_supporters_page(status: u16, body: &str) -> Result<Vec<Supporter>, Failure> {
    classify(status)?;
    let list = data_list(body)?;
    let mut out = Vec::with_capacity(list.len());
    for entry in list.iter() {
        let name = entry.get("supporterName").and_then(Json::as_str).ok_or(Failure::BadAnswer)?;
        let id = entry.get("supporterId").and_then(Json::as_str).ok_or(Failure::BadAnswer)?;
        if !id_ok(id) {
            return Err(Failure::BadAnswer);
        }
        let clean: String = name.trim().chars().filter(|c| !c.is_control()).take(NICK_MAX).collect();
        out.push(Supporter { id: id.to_string(), name: clean });
    }
    Ok(out)
}

/// Добавляет страницу к общему списку (повторы по номеру отбрасываются, предел `LIST_MAX`).
/// `true` — читать следующую страницу: на этой были новые зрители и предел не достигнут. Пустая страница или страница
/// без новых зрителей (сервер не слушает `skip`) — `false`.
pub fn merge_page(all: &mut Vec<Supporter>, page: Vec<Supporter>) -> bool {
    let mut seen: std::collections::HashSet<String> = all.iter().map(|s| s.id.clone()).collect();
    let mut added = 0usize;
    for s in page {
        if all.len() >= LIST_MAX {
            break;
        }
        if seen.insert(s.id.clone()) {
            all.push(s);
            added += 1;
        }
    }
    added > 0 && all.len() < LIST_MAX
}

/// Эта ошибка делает дальнейшие выдачи в той же пачке бессмысленными (токен не принят, слишком много запросов):
/// пачка останавливается, остальным зрителям ничего не выдаётся.
pub fn stops_batch(f: &Failure) -> bool {
    matches!(f, Failure::TokenRejected | Failure::RateLimited)
}

/// Итог всей выдачи одному зрителю.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Granted,
    NotFound,
    Failed(Failure),
}

/// Что делать с выкупом награды Twitch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Settle {
    /// «Выполнен».
    Fulfilled,
    /// «Отменён»: баллы зрителю возвращаются.
    Canceled,
}

/// После поиска: `Ok(supporterId)` — можно выдавать; `Err(исход)` — выдавать нельзя, это уже итог.
pub fn after_lookup(lookup: Result<Lookup, Failure>) -> Result<String, Outcome> {
    match lookup {
        Ok(Lookup::Found(id)) => Ok(id),
        Ok(Lookup::NotFound) => Err(Outcome::NotFound),
        Err(f) => Err(Outcome::Failed(f)),
    }
}

/// После выдачи.
pub fn after_give(give: Result<(), Failure>) -> Outcome {
    match give {
        Ok(()) => Outcome::Granted,
        Err(f) => Outcome::Failed(f),
    }
}

/// Правило: успех — выкуп «выполнен»; зритель не найден или любая ошибка — «отменён» (баллы возвращаются).
pub fn settle(outcome: &Outcome) -> Settle {
    match outcome {
        Outcome::Granted => Settle::Fulfilled,
        Outcome::NotFound | Outcome::Failed(_) => Settle::Canceled,
    }
}

/// Строка для ленты событий и окна. Токена и адресов в ней нет.
pub fn outcome_text(outcome: &Outcome, nick: &str, coins: u64) -> String {
    match outcome {
        Outcome::Granted => format!("Мемкоины: {} получил {} шт.", nick, coins),
        Outcome::NotFound => format!("Мемкоины: зритель «{}» не найден в MemeAlerts.", nick),
        Outcome::Failed(f) => format!("Мемкоины: не удалось выдать зрителю «{}». {}", nick, f.text()),
    }
}

// ---------------------------------------------------------------------------------------------
// Тесты
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // Образцы составлены по описанию схемы (data[0].supporterName / supporterId), а не получены от настоящего MemeAlerts.
    const FOUND: &str = r#"{"data":[{"supporterId":"65f1a2b3c4d5e6f708192a3b","supporterName":"FoxFire","balance":5}],"total":1}"#;

    // ----- читатель JSON -----

    #[test]
    fn json_reads_objects_arrays_and_scalars() {
        let v = parse_json(r#" {"a":[1,-2.5e1,true,false,null,"x"],"b":{"c":"d"}} "#).unwrap();
        let a = v.get("a").unwrap().as_array().unwrap();
        assert_eq!(a.len(), 6);
        assert_eq!(a[0], Json::Num(1.0));
        assert_eq!(a[1], Json::Num(-25.0));
        assert_eq!(a[2], Json::Bool(true));
        assert_eq!(a[4], Json::Null);
        assert_eq!(v.get("b").unwrap().get("c").unwrap().as_str(), Some("d"));
        assert!(v.get("нет").is_none());
        assert!(Json::Null.get("a").is_none());
    }

    #[test]
    fn json_reads_escapes_cyrillic_and_surrogate_pairs() {
        let v = parse_json(r#""a\"b\\c\/d\n\t\u0041 Привет \ud83d\ude00""#).unwrap();
        assert_eq!(v.as_str(), Some("a\"b\\c/d\n\tA Привет 😀"));
    }

    #[test]
    fn json_rejects_broken_text() {
        for bad in [
            "", " ", "{", "[1,]", "{\"a\":1,}", "{\"a\" 1}", "{a:1}", "[1 2]", "01", "1.", "1e", "-", "tru", "nul",
            "\"abc", "\"a\\x\"", "\"\\u12\"", "\"\\ud83d\"", "\"\\ud83dx\"", "\"\\ude00\"", "\"\\ud83d\\u0041\"",
            "\"a\nb\"", "{} {}", "[] x", "'a'",
        ] {
            assert!(parse_json(bad).is_err(), "должно быть ошибкой: {:?}", bad);
        }
    }

    #[test]
    fn json_limits_depth_and_size() {
        let ok = format!("{}{}", "[".repeat(16), "]".repeat(16));
        assert!(parse_json(&ok).is_ok());
        let too_deep = format!("{}{}", "[".repeat(17), "]".repeat(17));
        assert!(parse_json(&too_deep).is_err());
        let deep = format!("{}{}", "[".repeat(40), "]".repeat(40));
        assert!(parse_json(&deep).is_err());
        let big = format!("\"{}\"", "a".repeat(BODY_MAX));
        assert!(parse_json(&big).is_err());
        let long_string = format!("\"{}\"", "a".repeat(JSON_STR_MAX + 1));
        assert!(parse_json(&long_string).is_err());
    }

    // ----- проверка введённого -----

    #[test]
    fn token_is_trimmed_and_bearer_removed() {
        assert_eq!(validate_token("  abc.def-123  ").unwrap(), "abc.def-123");
        assert_eq!(validate_token("Bearer abc.def").unwrap(), "abc.def");
        assert_eq!(validate_token("bearer   abc.def ").unwrap(), "abc.def");
    }

    #[test]
    fn token_rejects_bad_input_without_echoing_it() {
        assert!(validate_token("").is_err());
        assert!(validate_token("   ").is_err());
        assert!(validate_token("Bearer ").is_err());
        assert!(validate_token("BEARER").is_err());
        // русские буквы на границе седьмого байта: не должно быть паники, только понятная ошибка
        assert!(validate_token("ббббб").is_err());
        assert!(validate_token("абвгдежзик").is_err());
        let with_space = validate_token("SECRET1 SECRET2").unwrap_err();
        assert!(!with_space.contains("SECRET"));
        assert!(validate_token("токен").is_err());
        assert!(validate_token("abc\ndef").is_err());
        assert!(validate_token(&"a".repeat(TOKEN_MAX + 1)).is_err());
        assert!(validate_token(&"a".repeat(TOKEN_MAX)).is_ok());
    }

    #[test]
    fn streamer_id_rules() {
        assert_eq!(validate_streamer_id(" 65f1a2b3c4d5e6f708192a3b ").unwrap(), "65f1a2b3c4d5e6f708192a3b");
        assert!(validate_streamer_id("").is_err());
        assert!(validate_streamer_id("a b").is_err());
        assert!(validate_streamer_id("a\"b").is_err());
        assert!(validate_streamer_id("ид").is_err());
        assert!(validate_streamer_id(&"a".repeat(ID_MAX + 1)).is_err());
    }

    #[test]
    fn nick_rules() {
        assert_eq!(validate_nick("  @FoxFire ").unwrap(), "FoxFire");
        assert_eq!(validate_nick("Фокс").unwrap(), "Фокс");
        assert!(validate_nick("").is_err());
        assert!(validate_nick("@").is_err());
        assert!(validate_nick("a\u{7}b").is_err());
        assert!(validate_nick(&"я".repeat(NICK_MAX + 1)).is_err());
    }

    #[test]
    fn coins_rules() {
        assert!(validate_coins(0).is_err());
        assert_eq!(validate_coins(1).unwrap(), 1);
        assert_eq!(validate_coins(COINS_MAX).unwrap(), COINS_MAX);
        assert!(validate_coins(COINS_MAX + 1).is_err());
    }

    // ----- тела запросов -----

    #[test]
    fn supporters_body_has_the_documented_shape() {
        assert_eq!(
            supporters_body("FoxFire"),
            r#"{"limit":1,"skip":0,"query":"FoxFire","filters":[0]}"#
        );
        assert_eq!(probe_body(), r#"{"limit":1,"skip":0,"query":"a","filters":[0]}"#);
    }

    #[test]
    fn nick_with_special_characters_survives_the_body() {
        for nick in ["a\"b", "a\\b", "line\nbreak", "tab\there", "Привет 😀", "\u{1}x", "{\"limit\":99}"] {
            let body = supporters_body(nick);
            let parsed = parse_json(&body).expect("тело должно быть корректным JSON");
            assert_eq!(parsed.get("query").unwrap().as_str(), Some(nick));
            assert_eq!(parsed.get("limit"), Some(&Json::Num(1.0)), "ник не должен менять другие поля");
        }
    }

    #[test]
    fn give_bonus_body_has_the_documented_shape() {
        assert_eq!(
            give_bonus_body("65f1a2b3c4d5e6f708192a3b", "streamer-1", 500).unwrap(),
            r#"{"userId":"65f1a2b3c4d5e6f708192a3b","streamerId":"streamer-1","value":500}"#
        );
    }

    #[test]
    fn give_bonus_body_checks_ids_and_coins() {
        assert!(give_bonus_body("", "s", 1).is_err());
        assert!(give_bonus_body("a\"b", "s", 1).is_err());
        assert!(give_bonus_body("u", "", 1).is_err());
        assert!(give_bonus_body("u", "s s", 1).is_err());
        assert!(give_bonus_body("u", "s", 0).is_err());
        assert!(give_bonus_body("u", "s", COINS_MAX + 1).is_err());
    }

    // ----- ответ поиска -----

    #[test]
    fn supporter_is_found() {
        assert_eq!(
            parse_supporters(200, FOUND, "FoxFire"),
            Ok(Lookup::Found("65f1a2b3c4d5e6f708192a3b".to_string()))
        );
    }

    #[test]
    fn nick_is_compared_without_case() {
        let id = Ok(Lookup::Found("65f1a2b3c4d5e6f708192a3b".to_string()));
        assert_eq!(parse_supporters(200, FOUND, "foxfire"), id);
        assert_eq!(parse_supporters(200, FOUND, "  FOXFIRE "), id);
        let ru = r#"{"data":[{"supporterId":"u1","supporterName":"Фокс"}]}"#;
        assert_eq!(parse_supporters(200, ru, "фокс"), Ok(Lookup::Found("u1".to_string())));
    }

    #[test]
    fn empty_list_means_not_found() {
        assert_eq!(parse_supporters(200, r#"{"data":[]}"#, "FoxFire"), Ok(Lookup::NotFound));
    }

    #[test]
    fn someone_elses_nick_means_not_found() {
        // поиск по части ника вернул другого зрителя: выдавать ему нельзя
        let other = r#"{"data":[{"supporterId":"u2","supporterName":"FoxFire2"}]}"#;
        assert_eq!(parse_supporters(200, other, "FoxFire"), Ok(Lookup::NotFound));
    }

    #[test]
    fn exact_match_is_found_even_if_not_first() {
        let two = r#"{"data":[{"supporterId":"u2","supporterName":"FoxFire2"},{"supporterId":"u1","supporterName":"foxfire"}]}"#;
        assert_eq!(parse_supporters(200, two, "FoxFire"), Ok(Lookup::Found("u1".to_string())));
    }

    #[test]
    fn only_first_entries_are_scanned() {
        let mut items = Vec::new();
        for i in 0..SCAN_MAX {
            items.push(format!(r#"{{"supporterId":"u{}","supporterName":"other{}"}}"#, i, i));
        }
        items.push(r#"{"supporterId":"late","supporterName":"FoxFire"}"#.to_string());
        let body = format!(r#"{{"data":[{}]}}"#, items.join(","));
        assert_eq!(parse_supporters(200, &body, "FoxFire"), Ok(Lookup::NotFound));
    }

    #[test]
    fn changed_format_is_an_error_not_not_found() {
        for body in [
            "не json",
            "",
            "null",
            r#"{}"#,
            r#"{"data":null}"#,
            r#"{"data":{"supporterName":"FoxFire"}}"#,
            r#"{"data":["FoxFire"]}"#,
            r#"{"data":[{"name":"FoxFire","id":"u1"}]}"#,
            r#"{"data":[{"supporterName":"FoxFire"}]}"#,
            r#"{"data":[{"supporterName":"FoxFire","supporterId":5}]}"#,
            r#"{"data":[{"supporterName":"FoxFire","supporterId":"a\"b"}]}"#,
            r#"{"data":[{"supporterName":"FoxFire","supporterId":""}]}"#,
        ] {
            assert_eq!(parse_supporters(200, body, "FoxFire"), Err(Failure::BadAnswer), "тело: {:?}", body);
        }
    }

    #[test]
    fn http_errors_are_classified_before_the_body_is_read() {
        assert_eq!(parse_supporters(401, FOUND, "FoxFire"), Err(Failure::TokenRejected));
        assert_eq!(parse_supporters(403, "", "FoxFire"), Err(Failure::TokenRejected));
        assert_eq!(parse_supporters(429, "", "FoxFire"), Err(Failure::RateLimited));
        assert_eq!(parse_supporters(500, FOUND, "FoxFire"), Err(Failure::Server(500)));
        assert_eq!(parse_supporters(404, "", "FoxFire"), Err(Failure::Server(404)));
        assert_eq!(parse_supporters(302, "", "FoxFire"), Err(Failure::Server(302)));
        assert_eq!(parse_supporters(199, "", "FoxFire"), Err(Failure::Server(199)));
    }

    // ----- проверка токена и выдача -----

    #[test]
    fn probe_accepts_any_data_list() {
        assert_eq!(parse_probe(200, FOUND), Ok(()));
        assert_eq!(parse_probe(200, r#"{"data":[]}"#), Ok(()));
        assert_eq!(parse_probe(401, r#"{"data":[]}"#), Err(Failure::TokenRejected));
        assert_eq!(parse_probe(200, r#"{"ok":true}"#), Err(Failure::BadAnswer));
        assert_eq!(parse_probe(200, "<html>"), Err(Failure::BadAnswer));
        assert_eq!(parse_probe(503, ""), Err(Failure::Server(503)));
    }

    #[test]
    fn give_succeeds_on_any_2xx() {
        assert_eq!(parse_give(200), Ok(()));
        assert_eq!(parse_give(201), Ok(()));
        assert_eq!(parse_give(204), Ok(()));
        assert_eq!(parse_give(400), Err(Failure::Server(400)));
        assert_eq!(parse_give(401), Err(Failure::TokenRejected));
        assert_eq!(parse_give(429), Err(Failure::RateLimited));
        assert_eq!(parse_give(500), Err(Failure::Server(500)));
    }

    // ----- правила: найден / не найден / ошибка -----

    #[test]
    fn found_viewer_goes_on_to_give() {
        assert_eq!(after_lookup(Ok(Lookup::Found("u1".to_string()))), Ok("u1".to_string()));
    }

    #[test]
    fn not_found_and_errors_stop_before_give() {
        assert_eq!(after_lookup(Ok(Lookup::NotFound)), Err(Outcome::NotFound));
        assert_eq!(after_lookup(Err(Failure::RateLimited)), Err(Outcome::Failed(Failure::RateLimited)));
        assert_eq!(
            after_lookup(Err(Failure::Network("нет сети".to_string()))),
            Err(Outcome::Failed(Failure::Network("нет сети".to_string())))
        );
    }

    #[test]
    fn give_result_becomes_outcome() {
        assert_eq!(after_give(Ok(())), Outcome::Granted);
        assert_eq!(after_give(Err(Failure::Server(500))), Outcome::Failed(Failure::Server(500)));
    }

    #[test]
    fn redemption_is_fulfilled_only_on_success() {
        assert_eq!(settle(&Outcome::Granted), Settle::Fulfilled);
        assert_eq!(settle(&Outcome::NotFound), Settle::Canceled);
        assert_eq!(settle(&Outcome::Failed(Failure::BadAnswer)), Settle::Canceled);
        assert_eq!(settle(&Outcome::Failed(Failure::TokenRejected)), Settle::Canceled);
        assert_eq!(settle(&Outcome::Failed(Failure::Network("x".to_string()))), Settle::Canceled);
        assert_eq!(settle(&Outcome::Failed(Failure::Invalid("x".to_string()))), Settle::Canceled);
    }

    #[test]
    fn texts_are_russian_and_mention_the_cause() {
        assert!(Failure::TokenRejected.text().contains("токен"));
        assert!(Failure::RateLimited.text().contains("подождать"));
        assert!(Failure::Server(502).text().contains("502"));
        assert!(Failure::BadAnswer.text().contains("изменил"));
        assert_eq!(Failure::Network("Сервер не ответил вовремя.".to_string()).text(), "Сервер не ответил вовремя.");
        assert_eq!(Failure::Invalid("Ник неверный.".to_string()).text(), "Ник неверный.");
        assert!(UNOFFICIAL_NOTE.contains("Неофициальный") && UNOFFICIAL_NOTE.contains("без предупреждения"));
        assert!(outcome_text(&Outcome::Granted, "Fox", 50).contains("50"));
        assert!(outcome_text(&Outcome::NotFound, "Fox", 50).contains("не найден"));
        let failed = outcome_text(&Outcome::Failed(Failure::Server(500)), "Fox", 50);
        assert!(failed.contains("Fox") && failed.contains("500"));
    }

    // ----- список зрителей -----

    const PAGE: &str = r#"{"data":[{"supporterId":"65f1a2b3c4d5e6f708192a3b","supporterName":"  FoxFire "},{"supporterId":"65f1a2b3c4d5e6f708192a3c","supporterName":"Лиса"}],"total":2}"#;

    fn sup(id: &str, name: &str) -> Supporter {
        Supporter { id: id.to_string(), name: name.to_string() }
    }

    #[test]
    fn page_body_has_empty_query_and_paging() {
        let b = supporters_page_body(200, 100);
        assert_eq!(b, r#"{"limit":100,"skip":200,"query":"","filters":[0]}"#);
        assert!(parse_json(&b).is_ok());
    }

    #[test]
    fn page_is_parsed_with_clean_names() {
        let list = parse_supporters_page(200, PAGE).unwrap();
        assert_eq!(list, vec![sup("65f1a2b3c4d5e6f708192a3b", "FoxFire"), sup("65f1a2b3c4d5e6f708192a3c", "Лиса")]);
        assert_eq!(parse_supporters_page(200, r#"{"data":[]}"#).unwrap(), vec![]);
        let long = format!(r#"{{"data":[{{"supporterId":"a1","supporterName":"{}"}}]}}"#, "я".repeat(NICK_MAX + 20));
        assert_eq!(parse_supporters_page(200, &long).unwrap()[0].name.chars().count(), NICK_MAX);
    }

    #[test]
    fn page_with_unexpected_shape_is_bad_answer_not_empty() {
        for bad in [
            "не json",
            r#"{"items":[]}"#,
            r#"{"data":[{"supporterId":"a1"}]}"#,
            r#"{"data":[{"supporterName":"Фокс"}]}"#,
            r#"{"data":[{"supporterId":"a b","supporterName":"Фокс"}]}"#,
            r#"{"data":[{"supporterId":5,"supporterName":"Фокс"}]}"#,
        ] {
            assert_eq!(parse_supporters_page(200, bad), Err(Failure::BadAnswer), "{}", bad);
        }
        assert_eq!(parse_supporters_page(401, PAGE), Err(Failure::TokenRejected));
        assert_eq!(parse_supporters_page(429, PAGE), Err(Failure::RateLimited));
        assert_eq!(parse_supporters_page(500, PAGE), Err(Failure::Server(500)));
    }

    #[test]
    fn merge_stops_on_empty_page_repeats_and_limit() {
        let mut all = Vec::new();
        assert!(merge_page(&mut all, vec![sup("a1", "A"), sup("a2", "B")]));
        // та же страница ещё раз (сервер не слушает skip): новых нет — стоп, повторов в списке нет
        assert!(!merge_page(&mut all, vec![sup("a1", "A"), sup("a2", "B")]));
        assert_eq!(all.len(), 2);
        assert!(!merge_page(&mut all, vec![]));
        // повтор внутри одной страницы
        assert!(merge_page(&mut all, vec![sup("a3", "C"), sup("a3", "C")]));
        assert_eq!(all.len(), 3);
        // предел
        let mut big: Vec<Supporter> = (0..LIST_MAX - 1).map(|i| sup(&format!("id{}", i), "x")).collect();
        assert!(!merge_page(&mut big, vec![sup("x1", "n"), sup("x2", "n")]));
        assert_eq!(big.len(), LIST_MAX);
    }

    #[test]
    fn only_token_and_rate_errors_stop_a_batch() {
        assert!(stops_batch(&Failure::TokenRejected));
        assert!(stops_batch(&Failure::RateLimited));
        assert!(!stops_batch(&Failure::Server(500)));
        assert!(!stops_batch(&Failure::Network("x".to_string())));
        assert!(!stops_batch(&Failure::BadAnswer));
        assert!(!stops_batch(&Failure::Invalid("x".to_string())));
    }
}
