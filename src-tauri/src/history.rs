//! История эфиров Twitch: копится с нуля в `history.json` (папка данных рядом с `settings.json`).
//!
//! Новых запросов в сеть нет: данные берутся из уже идущего опроса `chat/live.rs` (раз в 45 с) —
//! зрители, название, категория; фоллоу и донаты — из шины событий (`events::announce`).
//! Эфир начинается, когда Twitch впервые ответил «в эфире», и заканчивается после 2 ответов «нет эфира» подряд.
//! Всё ограничено по размеру: 200 эфиров, до 720 точек графика на эфир (при переполнении точки прореживаются).
//! Файл пишется при окончании эфира и не чаще раза в 5 минут во время эфира.
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::chat::live::Side;
use crate::state::SharedState;

const FILE: &str = "history.json";
const KEEP: usize = 200;
const MAX_POINTS: usize = 720;
const SAVE_EVERY_MS: u64 = 300_000;
const OFF_TO_END: u8 = 2;
const CHAT_FILE: &str = "chat_all.json";
/// Сколько разных имён помнит чат за эфир и за всё время (защита от разрастания файла).
const MAX_NAMES: usize = 500;
const MAX_NAMES_ALL: usize = 2000;
const MIN_LEN_MS: u64 = 60_000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// Начало эфира, мс Unix (он же id).
    pub start: u64,
    /// Конец, мс Unix. `None` — эфир идёт сейчас.
    pub end: Option<u64>,
    pub title: String,
    /// Категория, где провели больше всего времени.
    pub game: String,
    pub max: u32,
    pub follows: u32,
    pub donations: u64,
    /// Точки графика: (секунд от начала, зрители).
    pub pts: Vec<(u32, u32)>,
    /// Время по категориям, секунд.
    pub cats: Vec<(String, u32)>,
    /// Сообщений в чате за эфир и кто сколько написал (до `MAX_NAMES` имён).
    pub msgs: u32,
    pub chatters: Vec<(String, u32)>,
    #[serde(skip)]
    cur_game: String,
    #[serde(skip)]
    last_ms: u64,
}

impl Session {
    fn avg(&self) -> u32 {
        if self.pts.is_empty() {
            return 0;
        }
        (self.pts.iter().map(|p| p.1 as u64).sum::<u64>() / self.pts.len() as u64) as u32
    }
    fn secs(&self, now: u64) -> u64 {
        self.end.unwrap_or(now).saturating_sub(self.start) / 1000
    }
    fn top_game(&self) -> String {
        self.cats.iter().max_by_key(|c| c.1).map(|c| c.0.clone()).unwrap_or_default()
    }
}

/// Строка таблицы «История эфиров».
#[derive(Serialize)]
pub struct Row {
    pub id: u64,
    pub live: bool,
    pub title: String,
    pub game: String,
    pub secs: u64,
    pub max: u32,
    pub avg: u32,
    pub follows: u32,
    pub donations: u64,
    pub msgs: u32,
    pub chatters: u32,
}

#[derive(Default)]
struct Inner {
    done: Vec<Session>,
    cur: Option<Session>,
    off: u8,
    saved_ms: u64,
    /// Чат за всё время: ник → сообщений.
    all: std::collections::HashMap<String, u32>,
    all_dirty: bool,
}

pub struct History {
    inner: Mutex<Inner>,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(140).collect()
}

fn thin(pts: &mut Vec<(u32, u32)>) {
    // каждая вторая точка, но последняя остаётся
    let last = pts.last().copied();
    let mut i = 0;
    pts.retain(|_| {
        i += 1;
        i % 2 == 1
    });
    if let (Some(l), Some(n)) = (last, pts.last()) {
        if *n != l {
            pts.push(l);
        }
    }
}

impl History {
    pub fn load(dir: &Path) -> History {
        let mut done: Vec<Session> = crate::config::load_json(dir, FILE);
        // после аварийного выхода эфир мог остаться «идущим»: закрываем по последней точке
        for s in done.iter_mut() {
            if s.end.is_none() {
                let off = s.pts.last().map_or(0, |p| p.0 as u64 * 1000);
                s.end = Some(s.start + off);
            }
        }
        done.truncate(KEEP);
        let all: std::collections::HashMap<String, u32> = crate::config::load_json(dir, CHAT_FILE);
        History { inner: Mutex::new(Inner { done, all, ..Default::default() }) }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(dir: &Path, g: &mut Inner, now: u64) {
        let mut all: Vec<Session> = Vec::with_capacity(g.done.len() + 1);
        if let Some(c) = &g.cur {
            all.push(c.clone());
        }
        all.extend(g.done.iter().cloned());
        g.saved_ms = now;
        if let Err(e) = crate::config::save_json(dir, FILE, &all) {
            eprintln!("history: {}", e);
        }
        if g.all_dirty {
            g.all_dirty = false;
            if let Err(e) = crate::config::save_json(dir, CHAT_FILE, &g.all) {
                eprintln!("history: {}", e);
            }
        }
    }

    /// Сообщение зрителя в чате Twitch (уже без дублей). Считается и за эфир, и за всё время.
    pub fn on_chat(&self, dir: &Path, author: &str) {
        let name = clean(author);
        if name.is_empty() {
            return;
        }
        let now = now_ms();
        let mut g = self.lock();
        if g.all.contains_key(&name) || g.all.len() < MAX_NAMES_ALL {
            *g.all.entry(name.clone()).or_insert(0) += 1;
            g.all_dirty = true;
        }
        if let Some(s) = g.cur.as_mut() {
            s.msgs += 1;
            match s.chatters.iter().position(|c| c.0 == name) {
                Some(i) => s.chatters[i].1 += 1,
                None if s.chatters.len() < MAX_NAMES => s.chatters.push((name, 1)),
                None => {}
            }
        }
        if g.all_dirty && now.saturating_sub(g.saved_ms) >= SAVE_EVERY_MS {
            Self::save(dir, &mut g, now);
        }
    }

    /// Вызывается при каждом ответе Twitch (раз в ~45 с).
    pub fn on_twitch(&self, dir: &Path, side: &Side) {
        let now = now_ms();
        let mut g = self.lock();
        if side.live {
            g.off = 0;
            if g.cur.is_none() {
                let start = side.since.unwrap_or(now).min(now);
                g.cur = Some(Session { start, last_ms: now, ..Default::default() });
            }
            let Some(s) = g.cur.as_mut() else { return };
            let dt = (now.saturating_sub(s.last_ms) / 1000).min(120) as u32;
            s.last_ms = now;
            if let Some(t) = &side.title {
                s.title = clean(t);
            }
            let game = side.game.as_deref().map(clean).unwrap_or_default();
            if !game.is_empty() {
                s.cur_game = game;
            }
            if dt > 0 && !s.cur_game.is_empty() {
                match s.cats.iter_mut().find(|c| c.0 == s.cur_game) {
                    Some(c) => c.1 += dt,
                    None => s.cats.push((s.cur_game.clone(), dt)),
                }
                s.game = s.top_game();
            }
            if let Some(v) = side.viewers {
                let v = v.min(u32::MAX as u64) as u32;
                s.max = s.max.max(v);
                s.pts.push((((now.saturating_sub(s.start)) / 1000) as u32, v));
                if s.pts.len() > MAX_POINTS {
                    thin(&mut s.pts);
                }
            }
            if now.saturating_sub(g.saved_ms) >= SAVE_EVERY_MS {
                Self::save(dir, &mut g, now);
            }
        } else if g.cur.is_some() {
            g.off += 1;
            if g.off >= OFF_TO_END {
                if let Some(mut s) = g.cur.take() {
                    s.end = Some(s.last_ms.max(s.start));
                    if s.end.unwrap_or(0).saturating_sub(s.start) >= MIN_LEN_MS {
                        g.done.insert(0, s);
                        g.done.truncate(KEEP);
                    }
                }
                g.off = 0;
                Self::save(dir, &mut g, now);
            }
        }
    }

    /// Новый фоллоу или настоящий донат во время эфира.
    pub fn on_event(&self, kind: &str, amount: Option<u64>, test: bool) {
        if test {
            return;
        }
        let mut g = self.lock();
        if let Some(s) = g.cur.as_mut() {
            match kind {
                "follow" => s.follows += 1,
                "donation" => s.donations += amount.unwrap_or(0),
                _ => {}
            }
        }
    }

    fn rows(&self) -> Vec<Row> {
        let now = now_ms();
        let g = self.lock();
        g.cur
            .iter()
            .map(|s| (s, true))
            .chain(g.done.iter().map(|s| (s, false)))
            .map(|(s, live)| Row {
                id: s.start,
                live,
                title: s.title.clone(),
                game: s.game.clone(),
                secs: s.secs(now),
                max: s.max,
                avg: s.avg(),
                follows: s.follows,
                donations: s.donations,
                msgs: s.msgs,
                chatters: s.chatters.len() as u32,
            })
            .collect()
    }

    fn one(&self, id: u64) -> Option<Session> {
        let g = self.lock();
        g.cur.iter().chain(g.done.iter()).find(|s| s.start == id).cloned()
    }
}

/// Таблица эфиров, новые первыми.
#[tauri::command]
pub fn history_list(state: State<'_, SharedState>) -> Vec<Row> {
    state.history.rows()
}

/// Самые активные в чате за всё время (первые `limit`).
#[tauri::command]
pub fn history_chat_all(state: State<'_, SharedState>, limit: Option<usize>) -> Vec<(String, u32)> {
    let g = state.history.lock();
    let mut v: Vec<(String, u32)> = g.all.iter().map(|(k, n)| (k.clone(), *n)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(limit.unwrap_or(10).min(50));
    v
}

/// Один эфир целиком: точки графика и категории (для карточек и графика).
#[tauri::command]
pub fn history_session(state: State<'_, SharedState>, id: u64) -> Option<Session> {
    state.history.one(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(v: u64) -> Side {
        Side { live: true, viewers: Some(v), since: None, title: Some("т".into()), game: Some("Just Chatting".into()) }
    }

    fn test_dir(name: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "ff_hist_{}_{}_{}",
            name,
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn session_lifecycle() {
        let dir = test_dir("session");
        let h = History::load(&dir);
        h.on_twitch(&dir, &live(5));
        h.on_twitch(&dir, &live(9));
        h.on_event("follow", None, false);
        h.on_event("donation", Some(100), false);
        h.on_event("donation", Some(500), true);
        let r = h.rows();
        assert_eq!((r.len(), r[0].live, r[0].max, r[0].follows, r[0].donations), (1, true, 9, 1, 100));
        h.on_twitch(&dir, &Side::default());
        assert!(h.rows()[0].live); // одна пропущенная проверка — эфир ещё идёт
    }

    #[test]
    fn chat_counts_stream_and_all_time() {
        let dir = test_dir("chat");
        let h = History::load(&dir);
        h.on_chat(&dir, "вася"); // эфира нет: только «за всё время»
        h.on_twitch(&dir, &live(1));
        h.on_chat(&dir, "вася");
        h.on_chat(&dir, "петя");
        let r = h.rows();
        assert_eq!((r[0].msgs, r[0].chatters), (2, 2));
        assert_eq!(h.lock().all.get("вася"), Some(&2));
    }

    #[test]
    fn thin_keeps_last() {
        let mut p: Vec<(u32, u32)> = (0..6).map(|i| (i, i)).collect();
        thin(&mut p);
        assert_eq!(p.last(), Some(&(5, 5)));
        assert!(p.len() < 6);
    }
}
