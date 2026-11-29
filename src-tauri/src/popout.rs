//! Блоки «Окна стримера» в отдельных окнах (настоящие окна Tauri, а не `window.open`).
//!
//! Окно показывает страницу `popout.html`, которая берёт данные у Rust так же, как главное окно
//! (события и команды). Сейчас выносятся только блоки, у которых уже есть настоящие данные в Rust:
//! «Чат» и «Оверлей и алерты». Остальные блоки получат вынос вместе со своим разделом.
use tauri::{AppHandle, Manager};

/// Блок, который можно вынести: идентификатор, заголовок окна, размер (ширина, высота).
pub struct Spec {
    pub id: &'static str,
    pub title: &'static str,
    pub size: (f64, f64),
    /// Страница окна: блоки открывают `popout.html`, всё «Окно стримера» целиком — основную страницу (она по метке окна прячет меню).
    pub url: &'static str,
}

/// Id целого «Окна стримера» (не блок): страница `index.html` в режиме без меню.
pub const STREAM: &str = "stream";

pub const SPECS: [Spec; 3] = [
    Spec { id: "chat", title: "Чат", size: (420.0, 640.0), url: "popout.html" },
    Spec { id: "alerts", title: "Оверлей и алерты", size: (400.0, 300.0), url: "popout.html" },
    Spec { id: STREAM, title: "Окно стримера", size: (1180.0, 760.0), url: "index.html" },
];

const PREFIX: &str = "pop-";

pub fn spec(id: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.id == id)
}

pub fn label(id: &str) -> String {
    format!("{}{}", PREFIX, id)
}

/// Из метки окна (`pop-chat`) — идентификатор блока (`chat`), если это окно выноса.
pub fn id_from_label(label: &str) -> Option<&str> {
    label.strip_prefix(PREFIX).filter(|id| spec(id).is_some())
}

/// Открывает окно блока. Уже открыто — выводит его вперёд, второе не создаётся.
pub fn open(app: &AppHandle, id: &str) -> Result<(), String> {
    let sp = spec(id).ok_or_else(|| "Этот блок пока нельзя вынести в отдельное окно: в нём макетные данные.".to_string())?;
    let label = label(sp.id);
    if let Some(win) = app.get_window(&label) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }
    tauri::WindowBuilder::new(app, &label, tauri::WindowUrl::App(sp.url.into()))
        .title(format!("FoxFire — {}", sp.title))
        .inner_size(sp.size.0, sp.size.1)
        .min_inner_size(if sp.id == STREAM { 760.0 } else { 300.0 }, if sp.id == STREAM { 520.0 } else { 200.0 })
        .resizable(true)
        // «Окно стримера» рисует свою панель (index.html, она выезжает при наведении вверх); у остальных блоков — системная рамка
        .decorations(sp.id != STREAM)
        .build()
        .map_err(|e| format!("Не удалось открыть окно: {}", e))?;
    Ok(())
}

/// Закрывает окно блока (кнопка «Вернуть сюда»). Нет такого окна — ничего не делает.
pub fn close(app: &AppHandle, id: &str) -> Result<(), String> {
    if spec(id).is_none() {
        return Ok(());
    }
    if let Some(win) = app.get_window(&label(id)) {
        win.close().map_err(|e| format!("Не удалось закрыть окно: {}", e))?;
    }
    Ok(())
}

/// Закрывает все окна выноса (когда закрылось главное окно).
pub fn close_all(app: &AppHandle) {
    for sp in SPECS.iter() {
        if let Some(win) = app.get_window(&label(sp.id)) {
            let _ = win.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_round_trip_only_for_known_blocks() {
        assert_eq!(label("chat"), "pop-chat");
        assert_eq!(id_from_label("pop-chat"), Some("chat"));
        assert_eq!(id_from_label("pop-alerts"), Some("alerts"));
        assert_eq!(id_from_label("pop-stream"), Some("stream"));
        assert_eq!(id_from_label("pop-mixer"), None);
        assert_eq!(id_from_label("main"), None);
        assert_eq!(id_from_label("pop-"), None);
    }

    #[test]
    fn every_pop_out_block_is_a_dashboard_block() {
        for sp in SPECS.iter().filter(|s| s.id != STREAM) {
            assert!(crate::dash::BLOCKS.contains(&sp.id), "{} нет среди блоков окна стримера", sp.id);
            assert!(sp.size.0 >= 300.0 && sp.size.1 >= 200.0);
        }
    }
}
