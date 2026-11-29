//! Шина событий: донаты, рейды, фоллоу, треки. Из неё питаются «Обзор», алерты и окно стримера.
//!
//! Журнал событий и сумма донатов живут только пока программа запущена.
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use tauri::Manager;

/// Сумма тестового доната, ₽ (как в макете).
pub const TEST_DONATION: u64 = 500;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EventItem {
    pub id: u64,
    /// `"donation"`, `"follow"` (новый фоллоу из EventSub), `"reward"`, `"note"` (позже — `"raid"`, `"track"`).
    pub kind: String,
    /// Готовая строка для ленты.
    pub text: String,
    pub amount: Option<u64>,
    /// Время, мс от начала эпохи (как у сообщений чата).
    pub ts: u64,
    /// Тестовое событие — не настоящий донат.
    pub test: bool,
    /// Для события `"reward"` (выкуп награды за баллы канала): подробности для алерта и действий.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redemption: Option<RedemptionInfo>,
}

/// Выкуп награды за баллы канала (из EventSub). Текст зрителей уже очищен от управляющих символов.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedemptionInfo {
    /// Id выкупа (по нему Twitch меняет статус и по нему мы отсекаем повторы).
    pub id: String,
    pub reward_id: String,
    pub title: String,
    pub cost: u64,
    pub user_name: String,
    pub user_login: String,
    /// Комментарий зрителя, если награда его просит (иначе пусто).
    pub user_input: String,
    pub status: String,
}

/// «1 балл», «2 балла», «5 баллов».
pub fn points_word(n: u64) -> &'static str {
    let (m10, m100) = (n % 10, n % 100);
    if m10 == 1 && m100 != 11 {
        "балл"
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        "балла"
    } else {
        "баллов"
    }
}

/// Строка для ленты: «Viewer — «Алерт» (500 баллов): комментарий».
pub fn redemption_text(r: &RedemptionInfo) -> String {
    let mut s = format!(
        "{} — «{}» ({} {})",
        r.user_name,
        r.title,
        r.cost,
        points_word(r.cost)
    );
    if !r.user_input.is_empty() {
        s.push_str(": ");
        s.push_str(&r.user_input);
    }
    s
}

#[derive(serde::Serialize, Clone)]
struct NewEvent {
    item: EventItem,
    totals: Totals,
}

/// Статус выкупа изменился (кнопка «Выполнено» / «Вернуть баллы» или автоматически после алерта).
pub fn announce_status(app: &tauri::AppHandle, redemption_id: &str, status: &str) {
    let _ = app.emit_all(
        "redemption-updated",
        serde_json::json!({ "id": redemption_id, "status": status }),
    );
}

/// Итоги изменились без нового события в ленте (например, начался эфир и счётчик фоллоу обнулился).
pub fn announce_totals(app: &tauri::AppHandle, totals: Totals) {
    let _ = app.emit_all("events-totals", totals);
}

/// Событие `events-new` всем окнам программы (так же, как у «Тестового доната»).
pub fn announce(app: &tauri::AppHandle, item: EventItem, totals: Totals) {
    if let Some(st) = app.try_state::<crate::state::SharedState>() {
        st.history.on_event(&item.kind, item.amount, item.test);
    }
    let _ = app.emit_all("events-new", NewEvent { item, totals });
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Totals {
    /// Сумма донатов за сессию, ₽ (пока включая тестовые).
    pub donations: u64,
    /// Новые фоллоу на Twitch с начала текущего эфира (или с запуска программы, если эфир ещё не определён).
    pub follows: u64,
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    items: VecDeque<EventItem>,
    donations: u64,
    follows: u64,
}

#[derive(Default)]
pub struct EventLog {
    inner: Mutex<Inner>,
}

impl EventLog {
    pub fn new() -> EventLog {
        EventLog::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Добавляет событие в журнал. Возвращает его и новые итоги.
    fn push(
        &self,
        kind: &str,
        text: String,
        amount: Option<u64>,
        ts: u64,
        test: bool,
        redemption: Option<RedemptionInfo>,
    ) -> (EventItem, Totals) {
        let mut g = self.lock();
        g.next_id += 1;
        let item = EventItem {
            id: g.next_id,
            kind: kind.to_string(),
            text,
            amount,
            ts,
            test,
            redemption,
        };
        if kind == "donation" {
            g.donations += amount.unwrap_or(0);
        }
        if kind == "follow" {
            g.follows += 1;
        }
        g.items.push_back(item.clone());
        (
            item,
            Totals {
                donations: g.donations,
                follows: g.follows,
            },
        )
    }

    /// Кнопка «Тестовый донат».
    pub fn test_donation(&self, ts: u64) -> (EventItem, Totals) {
        self.push(
            "donation",
            format!("Тест: Фоксяндрия Неозможная — {} ₽", TEST_DONATION),
            Some(TEST_DONATION),
            ts,
            true,
            None,
        )
    }

    /// Выкуп награды за баллы: попадает в журнал, на сумму донатов не влияет.
    pub fn redemption(&self, info: RedemptionInfo, ts: u64) -> (EventItem, Totals) {
        let text = redemption_text(&info);
        self.push("reward", text, None, ts, false, Some(info))
    }

    /// Новый фоллоу: попадает в журнал и в счётчик. Имя уже очищено от управляющих символов.
    pub fn follow(&self, name: &str, ts: u64) -> (EventItem, Totals) {
        self.push(
            "follow",
            format!("{} — новый фоллоу", name),
            None,
            ts,
            false,
            None,
        )
    }

    /// Начался новый эфир: счётчик фоллоу идёт с нуля. Лента событий остаётся.
    pub fn new_stream(&self) -> Totals {
        let mut g = self.lock();
        g.follows = 0;
        Totals {
            donations: g.donations,
            follows: g.follows,
        }
    }

    /// Системная заметка в ленте («Заказ трека пока недоступен…»). На итоги не влияет.
    pub fn note(&self, text: String, ts: u64) -> (EventItem, Totals) {
        self.push("note", text, None, ts, false, None)
    }

    /// Выкуп из журнала по id Twitch.
    pub fn find_redemption(&self, redemption_id: &str) -> Option<RedemptionInfo> {
        self.lock()
            .items
            .iter()
            .filter_map(|i| i.redemption.as_ref())
            .find(|r| r.id == redemption_id)
            .cloned()
    }

    /// Запоминает новый статус выкупа (`fulfilled` / `canceled`). `false` — такого выкупа в журнале нет.
    pub fn set_redemption_status(&self, redemption_id: &str, status: &str) -> bool {
        let mut g = self.lock();
        for item in g.items.iter_mut() {
            if let Some(r) = item.redemption.as_mut() {
                if r.id == redemption_id {
                    r.status = status.to_string();
                    return true;
                }
            }
        }
        false
    }

    /// Последние выкупы наград, новые первыми.
    pub fn recent_redemptions(&self, limit: usize) -> Vec<EventItem> {
        self.lock()
            .items
            .iter()
            .rev()
            .filter(|i| i.redemption.is_some())
            .take(limit)
            .cloned()
            .collect()
    }

    /// Последние события, новые первыми.
    pub fn recent(&self, limit: usize) -> Vec<EventItem> {
        self.lock()
            .items
            .iter()
            .rev()
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn totals(&self) -> Totals {
        let g = self.lock();
        Totals {
            donations: g.donations,
            follows: g.follows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_donation_is_logged_and_counted() {
        let log = EventLog::new();
        assert_eq!(log.totals().donations, 0);
        let (a, t1) = log.test_donation(1000);
        let (b, t2) = log.test_donation(2000);
        assert!(a.test && a.kind == "donation" && a.amount == Some(500));
        assert_eq!(t1.donations, 500);
        assert_eq!(t2.donations, 1000);
        assert!(b.id > a.id);
        let r = log.recent(10);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].id, b.id, "новые события идут первыми");
    }

    #[test]
    fn journal_keeps_all_session_events() {
        let log = EventLog::new();
        for i in 0..250 {
            log.test_donation(i);
        }
        assert_eq!(log.recent(10_000).len(), 250);
        assert_eq!(log.totals().donations, 250 * TEST_DONATION);
        assert!(EventLog::new().recent(10_000).is_empty());
    }

    #[test]
    fn redemption_is_logged_but_not_counted_as_donation() {
        let log = EventLog::new();
        let info = RedemptionInfo {
            id: "r1".into(),
            reward_id: "w1".into(),
            title: "Алерт".into(),
            cost: 500,
            user_name: "Viewer".into(),
            user_login: "viewer".into(),
            user_input: "привет".into(),
            status: "unfulfilled".into(),
        };
        let (item, totals) = log.redemption(info, 5);
        assert_eq!(item.kind, "reward");
        assert_eq!(item.amount, None);
        assert!(!item.test);
        assert_eq!(totals.donations, 0);
        assert_eq!(item.text, "Viewer — «Алерт» (500 баллов): привет");
        assert_eq!(log.recent(5).len(), 1);
        let json = serde_json::to_string(&item).unwrap();
        assert!(json.contains("\"rewardId\":\"w1\""));
    }

    #[test]
    fn redemption_status_can_be_changed_and_found() {
        let log = EventLog::new();
        let mk = |id: &str| RedemptionInfo {
            id: id.into(),
            reward_id: "w".into(),
            title: "t".into(),
            cost: 1,
            user_name: "u".into(),
            user_login: "u".into(),
            user_input: String::new(),
            status: "unfulfilled".into(),
        };
        log.redemption(mk("a"), 1);
        log.test_donation(2);
        log.redemption(mk("b"), 3);
        assert_eq!(log.find_redemption("a").unwrap().status, "unfulfilled");
        assert!(log.set_redemption_status("a", "fulfilled"));
        assert_eq!(log.find_redemption("a").unwrap().status, "fulfilled");
        assert!(!log.set_redemption_status("нет такого", "canceled"));
        let r = log.recent_redemptions(10);
        assert_eq!(r.len(), 2, "донаты в список выкупов не попадают");
        assert_eq!(r[0].redemption.as_ref().unwrap().id, "b");
        let (n, totals) = log.note("заметка".into(), 4);
        assert_eq!(n.kind, "note");
        assert_eq!(totals.donations, 500, "заметка на сумму донатов не влияет");
    }

    #[test]
    fn follows_are_logged_counted_and_reset_by_new_stream() {
        let log = EventLog::new();
        assert_eq!(log.totals().follows, 0);
        let (a, t1) = log.follow("Viewer_1", 10);
        let (_, t2) = log.follow("Viewer_2", 11);
        assert_eq!(a.kind, "follow");
        assert_eq!(a.text, "Viewer_1 — новый фоллоу");
        assert!(!a.test && a.amount.is_none());
        assert_eq!((t1.follows, t2.follows), (1, 2));
        assert_eq!(t2.donations, 0, "фоллоу на донаты не влияют");
        log.test_donation(12);
        assert_eq!(log.totals().follows, 2, "донат фоллоу не трогает");
        let t = log.new_stream();
        assert_eq!(
            (t.follows, t.donations),
            (0, 500),
            "новый эфир обнуляет только фоллоу"
        );
        assert_eq!(log.recent(10).len(), 3, "лента остаётся");
        assert_eq!(log.follow("Viewer_3", 13).1.follows, 1);
    }

    #[test]
    fn points_word_declension() {
        assert_eq!(points_word(1), "балл");
        assert_eq!(points_word(2), "балла");
        assert_eq!(points_word(5), "баллов");
        assert_eq!(points_word(11), "баллов");
        assert_eq!(points_word(21), "балл");
        assert_eq!(points_word(112), "баллов");
        assert_eq!(points_word(0), "баллов");
    }

    #[test]
    fn recent_respects_limit() {
        let log = EventLog::new();
        for i in 0..5 {
            log.test_donation(i);
        }
        assert_eq!(log.recent(2).len(), 2);
        assert_eq!(log.recent(0).len(), 0);
    }
}
