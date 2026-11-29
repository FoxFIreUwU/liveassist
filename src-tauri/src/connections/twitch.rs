//! Twitch: разбор имени канала.
//!
//! Чат Twitch читается БЕЗ входа и без токена (анонимный ник `justinfanNNNNN`, как в виджете
//! `unified-chat`), поэтому «вход» — это просто имя канала. Само чтение чата — `chat/twitch.rs`.
//! Отправка сообщений в чат (кнопка «Тест в чат») требует входа через OAuth и пока не поддерживается.

/// Приводит ввод (`shroud`, `#Shroud`, `https://twitch.tv/shroud/`) к имени канала.
pub fn normalize_channel(input: &str) -> Result<String, String> {
    let mut t = input.trim();
    if let Some(i) = t.find("twitch.tv/") {
        t = &t[i + "twitch.tv/".len()..];
    }
    let t = t.trim_start_matches('#').trim_start_matches('@');
    let name = t
        .split(|c: char| c == '/' || c == '?' || c == '#')
        .next()
        .unwrap_or("")
        .to_lowercase();
    if name.is_empty() {
        return Err("Укажите канал Twitch.".to_string());
    }
    let valid = name.len() >= 3
        && name.len() <= 25
        && name.chars().all(|c: char| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        return Err(
            "Имя канала Twitch: 3–25 символов, только латинские буквы, цифры и «_».".to_string(),
        );
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_different_inputs() {
        assert_eq!(normalize_channel("shroud").unwrap(), "shroud");
        assert_eq!(normalize_channel("  #Shroud ").unwrap(), "shroud");
        assert_eq!(normalize_channel("@Some_Name").unwrap(), "some_name");
        assert_eq!(
            normalize_channel("https://www.twitch.tv/Shroud/").unwrap(),
            "shroud"
        );
        assert_eq!(
            normalize_channel("twitch.tv/shroud?sr=a").unwrap(),
            "shroud"
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(normalize_channel("").is_err());
        assert!(normalize_channel("   ").is_err());
        assert!(normalize_channel("ab").is_err());
        assert!(normalize_channel("имя_канала").is_err());
        assert!(normalize_channel("a b c").is_err());
        assert!(normalize_channel(&"a".repeat(26)).is_err());
        assert!(normalize_channel("name\r\nJOIN #other").is_err());
    }

}
