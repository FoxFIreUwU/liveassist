//! Потеря интернета и недоступность сервисов: уведомление Windows.
//!
//! Никаких опросов по таймеру. Проверка запускается ТОЛЬКО после сетевой ошибки запроса (`net_err`)
//! и сама заканчивается, как только связь в порядке. Через секунду после ошибки программа пробует
//! открыть соединение (TCP) с тремя публичными адресами и с тем сервисом, на котором случилась ошибка:
//!  • ни один публичный адрес не открылся: пропал интернет (например, у провайдера);
//!  • интернет есть, но сервис не открылся: сервис недоступен или заблокирован.
//! Короткий обрыв, который успел пройти, уведомления не даёт: нужны две проверки подряд.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::AppHandle;
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

static APP: OnceLock<AppHandle> = OnceLock::new();
static BUSY: AtomicBool = AtomicBool::new(false);
/// Сервисы (адрес и порт), на которых были сетевые ошибки в этот раз.
static HOSTS: Mutex<Vec<(String, u16)>> = Mutex::new(Vec::new());

#[derive(Clone, PartialEq)]
enum Level {
    Internet,
    Services(Vec<String>),
}

pub fn init(app: AppHandle) {
    let _ = APP.set(app);
}

/// Вызывается из `net_err`. Запоминает только адрес сервера (без пути и токенов).
pub(crate) fn report(e: &reqwest::Error) {
    if !(e.is_connect() || e.is_timeout()) || APP.get().is_none() {
        return;
    }
    if let Some(u) = e.url() {
        if let (Some(h), Some(p)) = (u.host_str(), u.port_or_known_default()) {
            if h == "localhost" || h.starts_with("127.") {
                return;
            }
            if let Ok(mut v) = HOSTS.lock() {
                if v.len() < 8 && !v.iter().any(|(x, _)| x == h) {
                    v.push((h.to_string(), p));
                }
            }
        }
    }
    if !BUSY.swap(true, Ordering::SeqCst) {
        tauri::async_runtime::spawn(run());
    }
}

async fn tcp_ok(addr: &str) -> bool {
    matches!(
        timeout(Duration::from_secs(2), TcpStream::connect(addr)).await,
        Ok(Ok(_))
    )
}

/// Адреса указаны числами, чтобы проверка не зависела от DNS. Пробуются все сразу;
/// хватает одного открывшегося, остальных не ждём.
async fn internet_up() -> bool {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<bool>(3);
    for a in ["1.1.1.1:443", "8.8.8.8:443", "77.88.8.8:53"] {
        let tx = tx.clone();
        tauri::async_runtime::spawn(async move {
            let _ = tx.send(tcp_ok(a).await).await;
        });
    }
    drop(tx);
    while let Some(ok) = rx.recv().await {
        if ok {
            return true;
        }
    }
    false
}

fn service_name(host: &str) -> String {
    let h = host.to_lowercase();
    let name = if h.contains("twitch") {
        "Twitch"
    } else if h.contains("memealerts") {
        "MemeAlerts"
    } else if h.contains("googleapis") || h.contains("youtube") {
        "YouTube"
    } else if h.contains("donatex") {
        "DonateX"
    } else {
        return host.to_string();
    };
    name.to_string()
}

/// `None` — со связью всё в порядке.
async fn check() -> Option<Level> {
    if !internet_up().await {
        return Some(Level::Internet);
    }
    let hosts = HOSTS.lock().map(|v| v.clone()).unwrap_or_default();
    let n = hosts.len();
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Option<String>>(n.max(1));
    for (h, p) in hosts {
        let tx = tx.clone();
        tauri::async_runtime::spawn(async move {
            let bad = !tcp_ok(&format!("{h}:{p}")).await;
            let _ = tx
                .send(if bad { Some(service_name(&h)) } else { None })
                .await;
        });
    }
    drop(tx);
    let mut bad = Vec::new();
    while let Some(r) = rx.recv().await {
        if let Some(name) = r {
            bad.push(name);
        }
    }
    bad.sort();
    bad.dedup();
    if bad.is_empty() {
        None
    } else {
        Some(Level::Services(bad))
    }
}

fn notify(title: &str, body: &str) {
    if let Some(app) = APP.get() {
        let id = app.config().tauri.bundle.identifier.clone();
        let _ = tauri::api::notification::Notification::new(id)
            .title(title)
            .body(body)
            .show();
    }
}

async fn run() {
    // Быстро: первая проверка через секунду. Чтобы случайный сбой не пугал, о проблеме сообщаем,
    // когда две проверки подряд (с паузой в секунду) её подтвердили. Обычно это 3–6 секунд.
    let mut told: Option<Level> = None;
    let mut wait = 1u64;
    let mut streak = 0u32;
    loop {
        sleep(Duration::from_secs(wait)).await;
        match check().await {
            None => {
                if told.is_some() {
                    notify("Связь восстановилась", "LiveAssist снова на связи.");
                }
                break;
            }
            Some(level) => {
                streak += 1;
                if streak < 2 {
                    continue;
                }
                if told.as_ref() != Some(&level) {
                    match &level {
                        Level::Internet => notify(
                            "Нет интернета",
                            "Похоже, пропало соединение с интернетом, возможно, у провайдера. LiveAssist продолжит сам, когда связь вернётся.",
                        ),
                        Level::Services(names) => notify(
                            &format!("Нет связи: {}", names.join(", ")),
                            "Интернет работает, но до сервиса не достучаться. Он может быть недоступен или заблокирован. Программа будет пробовать снова.",
                        ),
                    }
                    told = Some(level);
                }
                // пока проблема держится, ждём возвращения связи: проверки реже, но не дольше 15 секунд
                wait = if wait < 5 { 5 } else { (wait * 2).min(15) };
            }
        }
    }
    if let Ok(mut v) = HOSTS.lock() {
        v.clear();
    }
    BUSY.store(false, Ordering::SeqCst);
}
