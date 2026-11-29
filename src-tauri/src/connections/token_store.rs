//! Хранилище токенов Twitch: Windows Credential Manager («Диспетчер учётных данных»).
//!
//! Решение владельца проекта: токены входа лежат НЕ в `secrets.json`, а в защищённом хранилище
//! Windows (библиотека `keyring`). Это единственное исключение из правила «секреты — в `secrets.json`»
//! Остальные секреты (ключ YouTube, токен DonateX) остаются как были.
//!
//! В хранилище лежит ОДНА запись: оба токена в маленьком JSON. Токены нигде не печатаются:
//! у `Tokens` собственный `Debug`, который их скрывает.
use serde::{Deserialize, Serialize};
use std::fmt;

/// Пара токенов стримера. Access живёт около 4 часов, refresh — для получения нового access.
#[derive(Clone, PartialEq)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
}

impl fmt::Debug for Tokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Tokens(<скрыто>)")
    }
}

#[derive(Serialize, Deserialize)]
struct Blob {
    a: String,
    r: String,
}

/// Токены → строка для хранилища.
pub fn encode(t: &Tokens) -> String {
    serde_json::to_string(&Blob { a: t.access.clone(), r: t.refresh.clone() }).unwrap_or_default()
}

/// Строка из хранилища → токены. Повреждённая или пустая запись — `None` (как будто входа не было).
pub fn decode(text: &str) -> Option<Tokens> {
    let b: Blob = serde_json::from_str(text).ok()?;
    if b.a.is_empty() || b.r.is_empty() {
        return None;
    }
    Some(Tokens { access: b.a, refresh: b.r })
}

/// Куда кладутся токены. Интерфейс нужен, чтобы логику входа можно было проверять без Windows.
pub trait TokenStore: Send + Sync {
    /// `Ok(None)` — записи нет (входа не было).
    fn load(&self) -> Result<Option<Tokens>, String>;
    fn save(&self, tokens: &Tokens) -> Result<(), String>;
    /// Удаляет запись. Если её и не было — это не ошибка.
    fn clear(&self) -> Result<(), String>;
}

/// Настоящее хранилище. Только Windows; на других системах (разработка) возвращает понятную ошибку.
pub struct SystemStore;

#[cfg(windows)]
mod win {
    pub const SERVICE: &str = "com.foxfire.streamassist";
    pub const ACCOUNT: &str = "twitch-streamer";
    pub const FAIL: &str = "Не удалось обратиться к хранилищу паролей Windows.";

    pub fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, ACCOUNT).map_err(|_| FAIL.to_string())
    }
}

#[cfg(windows)]
impl TokenStore for SystemStore {
    fn load(&self) -> Result<Option<Tokens>, String> {
        match win::entry()?.get_password() {
            Ok(text) => Ok(decode(&text)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(win::FAIL.to_string()),
        }
    }

    fn save(&self, tokens: &Tokens) -> Result<(), String> {
        win::entry()?.set_password(&encode(tokens)).map_err(|_| win::FAIL.to_string())
    }

    fn clear(&self) -> Result<(), String> {
        match win::entry()?.delete_password() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(win::FAIL.to_string()),
        }
    }
}

#[cfg(not(windows))]
const ONLY_WINDOWS: &str = "Хранилище паролей Windows доступно только в Windows.";

#[cfg(not(windows))]
impl TokenStore for SystemStore {
    fn load(&self) -> Result<Option<Tokens>, String> {
        Err(ONLY_WINDOWS.to_string())
    }
    fn save(&self, _tokens: &Tokens) -> Result<(), String> {
        Err(ONLY_WINDOWS.to_string())
    }
    fn clear(&self) -> Result<(), String> {
        Err(ONLY_WINDOWS.to_string())
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use std::sync::Mutex;

    /// Хранилище в памяти — для проверок без Windows.
    #[derive(Default)]
    pub struct MemStore(pub Mutex<Option<Tokens>>);

    impl TokenStore for MemStore {
        fn load(&self) -> Result<Option<Tokens>, String> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, tokens: &Tokens) -> Result<(), String> {
            *self.0.lock().unwrap() = Some(tokens.clone());
            Ok(())
        }
        fn clear(&self) -> Result<(), String> {
            *self.0.lock().unwrap() = None;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Tokens {
        Tokens { access: "acc-SECRET-1".to_string(), refresh: "ref-SECRET-2".to_string() }
    }

    #[test]
    fn encode_decode_round_trip() {
        assert_eq!(decode(&encode(&sample())), Some(sample()));
    }

    #[test]
    fn broken_or_empty_records_mean_no_login() {
        assert_eq!(decode(""), None);
        assert_eq!(decode("не json"), None);
        assert_eq!(decode(r#"{"a":"","r":"x"}"#), None);
        assert_eq!(decode(r#"{"a":"x","r":""}"#), None);
        assert_eq!(decode(r#"{"a":"x"}"#), None);
    }

    #[test]
    fn debug_never_shows_tokens() {
        let shown = format!("{:?} {:?}", sample(), Some(sample()));
        assert!(!shown.contains("SECRET"));
    }

    #[test]
    fn memory_store_behaves_like_the_real_one() {
        let s = testing::MemStore::default();
        assert_eq!(s.load().unwrap(), None);
        s.save(&sample()).unwrap();
        assert_eq!(s.load().unwrap(), Some(sample()));
        s.clear().unwrap();
        s.clear().unwrap(); // повторное удаление — не ошибка
        assert_eq!(s.load().unwrap(), None);
    }
}
