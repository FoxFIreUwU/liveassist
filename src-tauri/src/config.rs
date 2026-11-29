//! Настройки приложения на диске.
//!
//! Файл `settings.json` лежит в папке данных приложения (на Windows это
//! `%APPDATA%\com.foxfire.streamassist\`), а НЕ рядом с `.exe`: так настройки переживают
//! обновление и переустановку программы, а программа может стоять в защищённой папке.
//! Секреты (токены, API-ключи) лежат рядом, но в ОТДЕЛЬНОМ файле `secrets.json`, а не в
//! файлах, которые раздаёт локальный сервер для OBS.
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;

/// Имя файла настроек внутри папки данных.
pub const SETTINGS_FILE: &str = "settings.json";
/// Имя файла с секретами (API-ключ YouTube, токен донатов). Отдельный файл — чтобы секреты
/// случайно не попали в экспорт настроек, логи или раздачу по http.
pub const SECRETS_FILE: &str = "secrets.json";

/// Все НЕсекретные настройки приложения. Новые поля добавляются с `#[serde(default)]`,
/// поэтому файл от старой версии программы читается без ошибок.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Версия формата файла (на будущее, для миграций).
    pub schema: u32,
    /// Последний порт локального сервера. Берём его первым при следующем запуске,
    /// чтобы ссылка для OBS оставалась той же.
    pub server_port: Option<u16>,
    /// Канал Twitch (без `#`, в нижнем регистре). `None` — не подключено.
    pub twitch_channel: Option<String>,
    /// Канал YouTube в виде `@имя` или `channel/UC…`. `None` — не подключено.
    pub youtube_channel: Option<String>,
    /// Режим YouTube: `"nokey"` (без ключа) или `"apikey"` (через API-ключ).
    pub youtube_mode: String,
    /// Вход стримера через Twitch: id и ник, которые вернул сам Twitch (`/validate`). Это не секреты;
    /// токены лежат отдельно, в Windows Credential Manager.
    pub twitch_user_id: Option<String>,
    pub twitch_login: Option<String>,
    /// Что делать с наградой за баллы: id награды → действие (`alert` / `track` / `auction`).
    /// Награды без записи ничего не запускают (выкуп просто виден в ленте).
    pub reward_actions: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            schema: 1,
            server_port: None,
            twitch_channel: None,
            youtube_channel: None,
            youtube_mode: "nokey".to_string(),
            twitch_user_id: None,
            twitch_login: None,
            reward_actions: BTreeMap::new(),
        }
    }
}

/// Секреты. Лежат только в папке данных приложения (`secrets.json`), в интерфейс целиком
/// никогда не отдаются (только маска вида «••••1234») и в `Debug`-вывод не попадают.
/// Файл не шифруется: он доступен тем, кто имеет доступ к вашей учётной записи Windows.
#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Secrets {
    pub youtube_api_key: Option<String>,
    pub donatex_token: Option<String>,
    /// Токен аккаунта стримера в MemeAlerts (неофициальный способ, см. `memealerts/`).
    pub memealerts_token: Option<String>,
    /// ID стримера в MemeAlerts (идёт в тело запроса выдачи монет). Лежит рядом с токеном, в интерфейс — только маска.
    pub memealerts_streamer_id: Option<String>,
}

impl fmt::Debug for Secrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Secrets")
            .field("youtube_api_key", &self.youtube_api_key.as_ref().map(|_| "<скрыто>"))
            .field("donatex_token", &self.donatex_token.as_ref().map(|_| "<скрыто>"))
            .field("memealerts_token", &self.memealerts_token.as_ref().map(|_| "<скрыто>"))
            .field("memealerts_streamer_id", &self.memealerts_streamer_id.as_ref().map(|_| "<скрыто>"))
            .finish()
    }
}

/// Имя файла, в который переименовывается повреждённый `name.json`.
fn broken_name(file: &str) -> String {
    match file.strip_suffix(".json") {
        Some(stem) => format!("{}.broken.json", stem),
        None => format!("{}.broken", file),
    }
}

/// Читает JSON-файл из папки данных. Нет файла (первый запуск) или он нечитаем — значения по
/// умолчанию. Если файл есть, но это не корректный JSON, он переименовывается в `*.broken.json`,
/// чтобы пользователь мог его посмотреть, а программа запустилась с чистыми значениями.
pub(crate) fn load_json<T: DeserializeOwned + Default>(dir: &Path, file: &str) -> T {
    let path = dir.join(file);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => return T::default(),
    };
    match serde_json::from_str::<T>(&text) {
        Ok(value) => value,
        Err(_) => {
            let _ = fs::rename(&path, dir.join(broken_name(file)));
            T::default()
        }
    }
}

/// Записывает JSON «безопасно»: сначала во временный файл, потом переименование.
/// Если питание или программа оборвутся посреди записи, старый файл останется целым.
pub(crate) fn save_json<T: Serialize>(dir: &Path, file: &str, value: &T) -> Result<(), String> {
    let json = serde_json::to_string_pretty(value)
        .map_err(|e| format!("Не удалось подготовить данные к записи: {}", e))?;
    let tmp = dir.join(format!("{}.tmp", file));
    let target = dir.join(file);
    fs::write(&tmp, json).map_err(|e| format!("Не удалось записать файл {} на диск: {}", file, e))?;
    fs::rename(&tmp, &target).map_err(|e| format!("Не удалось сохранить файл {}: {}", file, e))
}

pub fn load(dir: &Path) -> Settings {
    load_json(dir, SETTINGS_FILE)
}

pub fn save(dir: &Path, settings: &Settings) -> Result<(), String> {
    save_json(dir, SETTINGS_FILE, settings)
}

// ---------------------------------------------------------------------------------------------
// Секреты в Windows Credential Manager
// ---------------------------------------------------------------------------------------------
// Каждый секрет — отдельная запись («youtube_api_key» и т. д.): у одной записи предел размера около 1280 знаков, а токен
// MemeAlerts длинный. `secrets.json` остаётся запасным местом: туда попадает только то, что не удалось положить в хранилище
// (и всё на системах без него и в тестах). Старый файл со значениями при первом запуске переносится в хранилище, а из
// файла значения стираются.

#[cfg(all(windows, not(test)))]
mod vault {
    const SERVICE: &str = "com.foxfire.streamassist";
    /// Длина одной части (в знаках): у записи Windows предел около 1280 знаков, длинный токен делится на части.
    const CHUNK: usize = 800;

    fn key(name: &str, i: usize) -> String {
        if i == 0 { format!("secret:{}", name) } else { format!("secret:{}#{}", name, i) }
    }
    fn entry(name: &str, i: usize) -> Option<keyring::Entry> {
        keyring::Entry::new(SERVICE, &key(name, i)).ok()
    }
    fn read(name: &str, i: usize) -> Result<Option<String>, ()> {
        match entry(name, i).ok_or(())?.get_password() {
            Ok(v) if !v.is_empty() => Ok(Some(v)),
            Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(()),
        }
    }
    fn remove(name: &str, i: usize) -> Result<(), ()> {
        match entry(name, i).ok_or(())?.delete_password() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(()),
        }
    }
    /// «N|часть»: первая запись хранит число частей. Запись без такого начала — старый формат, целое значение.
    fn split_head(v: &str) -> Option<(usize, &str)> {
        let (n, rest) = v.split_once('|')?;
        if n.is_empty() || n.len() > 3 || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some((n.parse().ok()?, rest))
    }
    fn parts_of(first: &str) -> usize {
        split_head(first).map(|(n, _)| n).unwrap_or(1).clamp(1, 64)
    }
    /// `Ok(None)` — записи нет; `Err` — хранилище недоступно.
    pub fn get(name: &str) -> Result<Option<String>, ()> {
        let Some(first) = read(name, 0)? else { return Ok(None) };
        let Some((n, head)) = split_head(&first) else { return Ok(Some(first)) };
        let mut out = head.to_string();
        for i in 1..n.clamp(1, 64) {
            out.push_str(&read(name, i)?.ok_or(())?);
        }
        Ok(Some(out))
    }
    pub fn set(name: &str, value: &str) -> Result<(), ()> {
        let old = read(name, 0).ok().flatten().map(|f| parts_of(&f)).unwrap_or(1);
        let chars: Vec<char> = value.chars().collect();
        let parts: Vec<String> = chars.chunks(CHUNK).map(|c| c.iter().collect()).collect();
        let n = parts.len().max(1);
        for (i, p) in parts.iter().enumerate() {
            let text = if i == 0 { format!("{}|{}", n, p) } else { p.clone() };
            entry(name, i).ok_or(())?.set_password(&text).map_err(|_| ())?;
        }
        for i in n..old {
            let _ = remove(name, i);
        }
        Ok(())
    }
    pub fn delete(name: &str) -> Result<(), ()> {
        let n = read(name, 0).ok().flatten().map(|f| parts_of(&f)).unwrap_or(1);
        for i in 1..n {
            let _ = remove(name, i);
        }
        remove(name, 0)
    }
}

#[cfg(not(all(windows, not(test))))]
mod vault {
    pub fn get(_name: &str) -> Result<Option<String>, ()> {
        Err(())
    }
    pub fn set(_name: &str, _value: &str) -> Result<(), ()> {
        Err(())
    }
    pub fn delete(_name: &str) -> Result<(), ()> {
        Err(())
    }
}

/// Все поля секретов вместе с именами записей в хранилище.
fn secret_fields(s: &mut Secrets) -> [(&'static str, &mut Option<String>); 4] {
    [
        ("youtube_api_key", &mut s.youtube_api_key),
        ("donatex_token", &mut s.donatex_token),
        ("memealerts_token", &mut s.memealerts_token),
        ("memealerts_streamer_id", &mut s.memealerts_streamer_id),
    ]
}

pub fn load_secrets(dir: &Path) -> Secrets {
    let mut s: Secrets = load_json(dir, SECRETS_FILE);
    let had_file_values = s != Secrets::default();
    for (name, field) in secret_fields(&mut s) {
        if let Ok(Some(v)) = vault::get(name) {
            *field = Some(v); // хранилище главнее файла
        }
    }
    if had_file_values {
        // перенос старого файла: значения уходят в хранилище, из файла стираются (что не вышло — остаётся в файле)
        if let Err(e) = save_secrets(dir, &s) {
            eprintln!("Секреты: перенос в хранилище Windows не завершён: {}", e);
        }
    }
    // Одна строка в терминал при каждом запуске (значений нет): видно, сработал ли новый код и где лежат секреты.
    let in_file = std::fs::read_to_string(dir.join(SECRETS_FILE)).map(|t| t.contains("\"") && t.matches("null").count() < 4 && t.trim() != "{}").unwrap_or(false);
    eprintln!(
        "Секреты: папка {}; в хранилище Windows {} из 4; файл secrets.json {} ({} байт).",
        dir.display(),
        secret_fields(&mut s).iter().filter(|(n, _)| matches!(vault::get(n), Ok(Some(_)))).count(),
        if in_file { "ЕЩЁ СОДЕРЖИТ ДАННЫЕ" } else { "пуст или удалён" },
        std::fs::metadata(dir.join(SECRETS_FILE)).map(|m| m.len() as i64).unwrap_or(-1)
    );
    s
}

/// Чистка старых копий: после переноса данных в новую папку в старой (`legacy`) мог остаться открытый `secrets.json`.
/// Секреты, которых ещё нет в текущих (хранилище главнее), забираются из него, затем файл стирается. Не получилось
/// сохранить — старый файл не трогаем (иначе секрет пропал бы). Остатки `secrets.json.tmp` убираются в обеих папках.
pub fn scrub_legacy_secrets(active: &Path, legacy: &Path, mut current: Secrets) -> Secrets {
    let _ = fs::remove_file(active.join(format!("{}.tmp", SECRETS_FILE)));
    if active == legacy {
        return current;
    }
    let _ = fs::remove_file(legacy.join(format!("{}.tmp", SECRETS_FILE)));
    let path = legacy.join(SECRETS_FILE);
    let Ok(text) = fs::read_to_string(&path) else { return current };
    let Ok(mut old) = serde_json::from_str::<Secrets>(&text) else {
        eprintln!("Секреты: старый файл {} не читается, удалите его вручную.", path.display());
        return current;
    };
    let mut changed = false;
    {
        let mut o = secret_fields(&mut old);
        for (i, (_, cf)) in secret_fields(&mut current).into_iter().enumerate() {
            if cf.is_none() {
                if let Some(v) = o[i].1.take() {
                    *cf = Some(v);
                    changed = true;
                }
            }
        }
    }
    if changed && save_secrets(active, &current).is_err() {
        eprintln!("Секреты: не удалось сохранить значения из старой папки, старый файл оставлен.");
        return current;
    }
    let wiped = fs::remove_file(&path).is_ok() || fs::write(&path, "{}").is_ok();
    eprintln!("Секреты: старый файл в {} {}.", legacy.display(), if wiped { "очищен" } else { "НЕ УДАЛОСЬ ОЧИСТИТЬ, удалите вручную" });
    current
}

pub fn save_secrets(dir: &Path, secrets: &Secrets) -> Result<(), String> {
    let mut all = secrets.clone();
    let mut residual = Secrets::default();
    {
        let rest = secret_fields(&mut residual);
        for (i, (name, field)) in secret_fields(&mut all).into_iter().enumerate() {
            match field.take() {
                Some(v) => {
                    if vault::set(name, &v).is_err() {
                        *rest[i].1 = Some(v); // хранилища нет — запасное место: файл
                    }
                }
                None => {
                    let _ = vault::delete(name);
                }
            }
        }
    }
    if residual == Secrets::default() {
        // в файле больше нечего хранить: удаляем его совсем (раньше там оставались открытые значения)
        let path = dir.join(SECRETS_FILE);
        if !path.exists() || fs::remove_file(&path).is_ok() {
            return Ok(());
        }
        // удалить не дали (файл открыт в другой программе): стираем содержимое на месте, это работает и там, где переименование запрещено
        return fs::write(&path, "{}").map_err(|e| format!("Не удалось очистить {}: {} (закройте файл в других программах)", SECRETS_FILE, e));
    }
    match save_json(dir, SECRETS_FILE, &residual) {
        Ok(()) => Ok(()),
        Err(first) => {
            // запасной путь: записать прямо в файл, без временного файла и переименования
            let json = serde_json::to_string_pretty(&residual).map_err(|e| e.to_string())?;
            fs::write(dir.join(SECRETS_FILE), json).map_err(|_| first)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "streamassist-test-{}-{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = temp_dir("missing");
        assert_eq!(load(&dir), Settings::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_then_load_round_trip() {
        let dir = temp_dir("roundtrip");
        let settings = Settings {
            schema: 1,
            server_port: Some(47803),
            twitch_channel: Some("shroud".to_string()),
            youtube_channel: Some("@example".to_string()),
            youtube_mode: "apikey".to_string(),
            twitch_user_id: Some("12345".to_string()),
            twitch_login: Some("foxstreamer".to_string()),
            reward_actions: BTreeMap::from([("rw-1".to_string(), "alert".to_string())]),
        };
        save(&dir, &settings).unwrap();
        assert_eq!(load(&dir), settings);
        assert!(!dir.join("settings.json.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_file_is_kept_aside() {
        let dir = temp_dir("broken");
        fs::write(dir.join(SETTINGS_FILE), "{ это не json").unwrap();
        assert_eq!(load(&dir), Settings::default());
        assert!(dir.join("settings.broken.json").exists());
        assert!(!dir.join(SETTINGS_FILE).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_file_without_new_fields_still_loads() {
        let dir = temp_dir("old");
        fs::write(dir.join(SETTINGS_FILE), "{}").unwrap();
        assert_eq!(load(&dir), Settings::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_from_older_version_get_new_defaults() {
        let dir = temp_dir("older");
        fs::write(dir.join(SETTINGS_FILE), r#"{"server_port":47803}"#).unwrap();
        let s = load(&dir);
        assert_eq!(s.server_port, Some(47803));
        assert_eq!(s.youtube_mode, "nokey");
        assert_eq!(s.twitch_channel, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn secrets_round_trip_and_are_hidden_in_debug() {
        let dir = temp_dir("secrets");
        let secrets = Secrets {
            youtube_api_key: Some("AIza-very-secret".to_string()),
            donatex_token: Some("tok-very-secret".to_string()),
            memealerts_token: Some("ma-very-secret".to_string()),
            memealerts_streamer_id: Some("streamer-very-secret".to_string()),
        };
        save_secrets(&dir, &secrets).unwrap();
        assert_eq!(load_secrets(&dir), secrets);
        let shown = format!("{:?}", secrets);
        assert!(!shown.contains("very-secret"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_secrets_file_without_memealerts_still_loads() {
        let dir = temp_dir("oldsecrets");
        fs::write(dir.join(SECRETS_FILE), r#"{"donatex_token":"tok-12345678"}"#).unwrap();
        let s = load_secrets(&dir);
        assert_eq!(s.donatex_token.as_deref(), Some("tok-12345678"));
        assert_eq!(s.memealerts_token, None);
        assert_eq!(s.memealerts_streamer_id, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_secrets_file_is_kept_aside() {
        let dir = temp_dir("brokensecrets");
        fs::write(dir.join(SECRETS_FILE), "не json").unwrap();
        assert_eq!(load_secrets(&dir), Secrets::default());
        assert!(dir.join("secrets.broken.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn secrets_are_not_stored_in_settings_file() {
        let dir = temp_dir("separate");
        save(&dir, &Settings::default()).unwrap();
        let text = fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap();
        assert!(!text.contains("api_key") && !text.contains("token"));
        let _ = fs::remove_dir_all(&dir);
    }
}
