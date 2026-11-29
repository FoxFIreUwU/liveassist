//! Описание сервера для интерфейса (раздел «Подключения», статус-бар, кнопки «Скопировать …»).
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    /// `"ok"` — сервер работает, `"error"` — запустить не удалось.
    pub status: &'static str,
    pub port: Option<u16>,
    /// Например `127.0.0.1:47800`.
    pub address: Option<String>,
    /// Понятное пользователю сообщение (ошибка или «порт изменился»).
    pub message: Option<String>,
    /// `true`, если прошлый порт был занят и взят другой — ссылку в OBS надо обновить.
    pub port_changed: bool,
}
