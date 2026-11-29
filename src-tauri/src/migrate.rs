//! Перенос данных из старой папки в новую — без потерь.
//!
//! Старая папка (`%APPDATA%\com.foxfire.streamassist`) остаётся нетронутой: файлы КОПИРУЮТСЯ, каждый
//! сверяется с оригиналом побайтно, и только потом в новой папке ставится метка `.migrated`.
//! Пока метки нет, программа работает со старой папкой, поэтому при любой ошибке ничего не теряется.
//! Только стандартная библиотека (без serde и сторонних крейтов), чтобы модуль проверялся отдельно.
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Метка «перенос завершён и проверен». Лежит в НОВОЙ папке.
pub const MARKER: &str = ".migrated";
/// Файл настроек: копируется последним, чтобы его наличие значило «перенос дошёл до конца».
pub const SETTINGS: &str = "settings.json";
/// Журнал аварий создаётся даже при чистой установке, поэтому «данными» не считается.
const IGNORE_FOR_DETECT: &[&str] = &["crash.log"];
/// Папка кэша WebView2 (если окажется внутри): открыта системой, копировать её не нужно.
const SKIP_DIRS: &[&str] = &["EBWebView"];

pub struct Plan {
    /// Папка, с которой работает программа в этом запуске.
    pub active: PathBuf,
    /// (старая, новая), если перенос ещё не сделан и нужно спросить пользователя.
    pub pending: Option<(PathBuf, PathBuf)>,
}

/// Все файлы папки: (путь относительно папки, размер). Ссылки пропускаются, метка в корне — тоже.
pub fn list_files(root: &Path) -> Result<Vec<(PathBuf, u64)>, String> {
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    Ok(out)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, u64)>) -> Result<(), String> {
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Не удалось прочитать папку {}: {}", dir.display(), e)),
    };
    for entry in rd {
        let entry = entry.map_err(|e| format!("Не удалось прочитать папку {}: {}", dir.display(), e))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("{}: {}", path.display(), e))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if meta.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            walk(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path.strip_prefix(root).map_err(|e| e.to_string())?.to_path_buf();
            if rel.components().count() == 1 && name == MARKER {
                continue;
            }
            out.push((rel, meta.len()));
        }
    }
    Ok(())
}

/// Есть ли в папке настоящие данные пользователя.
pub fn has_data(dir: &Path) -> bool {
    list_files(dir)
        .map(|f| f.iter().any(|(rel, _)| {
            let n = rel.to_string_lossy();
            !IGNORE_FOR_DETECT.contains(&n.as_ref())
        }))
        .unwrap_or(false)
}

/// Число файлов и общий размер (для окна «Перенести данные?»).
pub fn stats(dir: &Path) -> (usize, u64) {
    let f = list_files(dir).unwrap_or_default();
    (f.len(), f.iter().map(|(_, s)| *s).sum())
}

/// Выбор рабочей папки на запуске.
/// - в новой есть метка → работаем с новой;
/// - в старой нет данных (чистая установка) → работаем с новой;
/// - иначе работаем со СТАРОЙ и просим пользователя решить.
pub fn resolve(old: &Path, new: &Path) -> Plan {
    if old == new || new.join(MARKER).is_file() || !has_data(old) {
        return Plan { active: new.to_path_buf(), pending: None };
    }
    Plan { active: old.to_path_buf(), pending: Some((old.to_path_buf(), new.to_path_buf())) }
}

fn same_content(a: &Path, b: &Path) -> Result<bool, String> {
    let (ma, mb) = (fs::metadata(a).map_err(|e| e.to_string())?, fs::metadata(b).map_err(|e| e.to_string())?);
    if ma.len() != mb.len() {
        return Ok(false);
    }
    let mut fa = fs::File::open(a).map_err(|e| format!("{}: {}", a.display(), e))?;
    let mut fb = fs::File::open(b).map_err(|e| format!("{}: {}", b.display(), e))?;
    let (mut ba, mut bb) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let n = fa.read(&mut ba).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(true);
        }
        fb.read_exact(&mut bb[..n]).map_err(|e| e.to_string())?;
        if ba[..n] != bb[..n] {
            return Ok(false);
        }
    }
}

/// Копирует всё из `old` в `new`, сверяет каждый файл и ставит метку. Можно вызывать повторно:
/// уже совпадающие файлы пропускаются, изменившиеся — обновляются. Возвращает число файлов.
pub fn migrate(old: &Path, new: &Path) -> Result<usize, String> {
    if old == new {
        return Err("Старая и новая папки совпадают.".into());
    }
    let mut files = list_files(old)?;
    // settings.json — последним
    files.sort_by_key(|(rel, _)| rel.to_string_lossy() == SETTINGS);
    fs::create_dir_all(new).map_err(|e| format!("Не удалось создать папку {}: {}", new.display(), e))?;
    for (rel, _) in &files {
        let (src, dst) = (old.join(rel), new.join(rel));
        if dst.is_file() && same_content(&src, &dst)? {
            continue;
        }
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).map_err(|e| format!("Не удалось создать папку {}: {}", p.display(), e))?;
        }
        let tmp = dst.with_file_name(format!("{}.part", dst.file_name().unwrap_or_default().to_string_lossy()));
        fs::copy(&src, &tmp).map_err(|e| format!("Не удалось скопировать {}: {}", rel.display(), e))?;
        fs::rename(&tmp, &dst).map_err(|e| format!("Не удалось сохранить {}: {}", rel.display(), e))?;
    }
    // Итоговая сверка всех файлов, а не только что скопированных
    for (rel, _) in &files {
        let (src, dst) = (old.join(rel), new.join(rel));
        if !dst.is_file() || !same_content(&src, &dst)? {
            return Err(format!("Проверка не пройдена: файл «{}» в новой папке отличается от исходного. Старые данные не тронуты.", rel.display()));
        }
    }
    let note = format!("from={}\nfiles={}\n", old.display(), files.len());
    fs::write(new.join(MARKER), note).map_err(|e| format!("Не удалось записать метку: {}", e))?;
    Ok(files.len())
}

// ---------- архив .zip (без сжатия) ----------

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        table[i as usize] = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

fn le16(v: &mut Vec<u8>, n: u16) { v.extend_from_slice(&n.to_le_bytes()); }
fn le32(v: &mut Vec<u8>, n: u32) { v.extend_from_slice(&n.to_le_bytes()); }

/// Собирает zip со всеми файлами папки `src` (имена в UTF-8, пути через `/`). Пишет во временный файл и
/// переименовывает, поэтому половинчатого архива не остаётся. Возвращает число файлов.
pub fn write_zip(src: &Path, dest: &Path) -> Result<usize, String> {
    let files = list_files(src)?;
    let tmp = dest.with_extension("zip.part");
    let mut f = fs::File::create(&tmp).map_err(|e| format!("Не удалось создать архив: {}", e))?;
    let mut central: Vec<u8> = Vec::new();
    let mut offset: u64 = 0;
    for (rel, _) in &files {
        let data = fs::read(src.join(rel)).map_err(|e| format!("{}: {}", rel.display(), e))?;
        if data.len() as u64 > u32::MAX as u64 || offset > u32::MAX as u64 {
            return Err("Архив получился слишком большим для обычного zip.".into());
        }
        let name = rel.to_string_lossy().replace('\\', "/");
        let crc = crc32(&data);
        let mut h = Vec::new();
        le32(&mut h, 0x0403_4B50);
        le16(&mut h, 20); le16(&mut h, 0x0800); le16(&mut h, 0); // версия, флаг UTF-8, без сжатия
        le16(&mut h, 0); le16(&mut h, 0x0021);                   // время 00:00, дата 1980-01-01
        le32(&mut h, crc); le32(&mut h, data.len() as u32); le32(&mut h, data.len() as u32);
        le16(&mut h, name.len() as u16); le16(&mut h, 0);
        h.extend_from_slice(name.as_bytes());
        f.write_all(&h).map_err(|e| e.to_string())?;
        f.write_all(&data).map_err(|e| e.to_string())?;

        le32(&mut central, 0x0201_4B50);
        le16(&mut central, 20); le16(&mut central, 20); le16(&mut central, 0x0800); le16(&mut central, 0);
        le16(&mut central, 0); le16(&mut central, 0x0021);
        le32(&mut central, crc); le32(&mut central, data.len() as u32); le32(&mut central, data.len() as u32);
        le16(&mut central, name.len() as u16); le16(&mut central, 0); le16(&mut central, 0);
        le16(&mut central, 0); le16(&mut central, 0); le32(&mut central, 0);
        le32(&mut central, offset as u32);
        central.extend_from_slice(name.as_bytes());
        offset += h.len() as u64 + data.len() as u64;
    }
    if files.len() > u16::MAX as usize {
        return Err("Слишком много файлов для обычного zip.".into());
    }
    let mut end = Vec::new();
    le32(&mut end, 0x0605_4B50);
    le16(&mut end, 0); le16(&mut end, 0);
    le16(&mut end, files.len() as u16); le16(&mut end, files.len() as u16);
    le32(&mut end, central.len() as u32); le32(&mut end, offset as u32); le16(&mut end, 0);
    f.write_all(&central).map_err(|e| e.to_string())?;
    f.write_all(&end).map_err(|e| e.to_string())?;
    f.flush().map_err(|e| e.to_string())?;
    drop(f);
    fs::rename(&tmp, dest).map_err(|e| format!("Не удалось сохранить архив: {}", e))?;
    Ok(files.len())
}

/// Дата `ГГГГ-ММ-ДД` из секунд Unix (UTC) — для имени архива, без сторонних крейтов.
pub fn date_stamp(unix_secs: u64) -> String {
    let z = (unix_secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02}", y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("migrate-test-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn fixture(old: &Path) {
        fs::write(old.join("settings.json"), "{\"server_port\":47800}").unwrap();
        fs::write(old.join("secrets.json"), "{\"k\":\"секрет\"}").unwrap();
        fs::create_dir_all(old.join("sub/deep")).unwrap();
        fs::write(old.join("sub/deep/flows.json"), vec![7u8; 200_000]).unwrap();
        fs::write(old.join("музыка.json"), "[]").unwrap();
    }

    #[test]
    fn resolve_cases() {
        let (old, new) = (tmp("r-old"), tmp("r-new"));
        // чистая установка: в старой пусто (только crash.log)
        fs::write(old.join("crash.log"), "x").unwrap();
        assert!(resolve(&old, &new).pending.is_none());
        assert_eq!(resolve(&old, &new).active, new);
        // есть данные, метки нет → работаем со старой, просим решить
        fixture(&old);
        let p = resolve(&old, &new);
        assert!(p.pending.is_some());
        assert_eq!(p.active, old);
        // после переноса → новая
        migrate(&old, &new).unwrap();
        let p = resolve(&old, &new);
        assert!(p.pending.is_none());
        assert_eq!(p.active, new);
    }

    #[test]
    fn migrate_is_lossless_and_repeatable() {
        let (old, new) = (tmp("m-old"), tmp("m-new"));
        fixture(&old);
        let n = migrate(&old, &new).unwrap();
        assert_eq!(n, 4 + 0);
        assert_eq!(fs::read(new.join("sub/deep/flows.json")).unwrap(), vec![7u8; 200_000]);
        assert_eq!(fs::read_to_string(new.join("secrets.json")).unwrap(), "{\"k\":\"секрет\"}");
        assert!(new.join(MARKER).is_file());
        // старая папка не тронута
        assert!(old.join("settings.json").is_file() && !old.join(MARKER).exists());
        // второй проход (перед выходом) подхватывает изменения
        fs::write(old.join("settings.json"), "{\"server_port\":47801}").unwrap();
        migrate(&old, &new).unwrap();
        assert_eq!(fs::read_to_string(new.join("settings.json")).unwrap(), "{\"server_port\":47801}");
        // временных .part не осталось
        assert!(list_files(&new).unwrap().iter().all(|(r, _)| !r.to_string_lossy().ends_with(".part")));
    }

    #[test]
    fn dates_and_zip() {
        assert_eq!(date_stamp(0), "1970-01-01");
        assert_eq!(date_stamp(1_794_000_000), "2026-11-06");
        let old = tmp("z-old");
        fixture(&old);
        let out = std::env::temp_dir().join("migrate_test_out.zip");
        assert_eq!(write_zip(&old, &out).unwrap(), 4);
        assert!(out.is_file());
    }
}
