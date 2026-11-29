//! Шина оверлея: что видят все открытые страницы оверлея (источники в OBS).
//!
//! Хранит (1) последние сообщения чата, чтобы только что открытая страница сразу показала ленту,
//! (2) сцены, которые передало окно программы, (3) список подключённых страниц. Новое сообщение или
//! новые сцены рассылаются всем сразу — страницы сами ничего не опрашивают.
//!
//! Модуль не знает ни про Tauri, ни про формат сообщения: сообщения и сцены здесь — готовый JSON-текст.
use std::collections::VecDeque;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard};

/// Сколько последних сообщений отдаётся только что подключившейся странице.
pub const RECENT_MAX: usize = 120;
/// Очередь одной страницы. Не успевает читать (завис OBS) — отключаем, а не копим память.
const QUEUE: usize = 256;
/// Сколько разных файлов со сценариев можно держать «разрешёнными» одновременно.
const MEDIA_MAX: usize = 200;

/// Сцена, готовая к отправке странице оверлея.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub slug: String,
    /// JSON сцены: `{"slug":…,"w":…,"h":…,"layers":[…]}` (собирает `scene.rs`).
    pub json: String,
}

/// Есть ли в сценах виджет «Плеер» с включённым визуализатором в «живом» режиме (по умолчанию он живой).
fn scenes_want_levels(scenes: &[Scene]) -> bool {
    scenes.iter().any(|s| {
        let v: serde_json::Value = match serde_json::from_str(&s.json) {
            Ok(v) => v,
            Err(_) => return false,
        };
        v.get("layers")
            .and_then(|l| l.as_array())
            .map_or(false, |layers| {
                layers.iter().any(|l| {
                    let c = l.get("c");
                    l.get("k").and_then(|k| k.as_str()) == Some("Плеер")
                        && c.and_then(|c| c.get("vReact")).and_then(|x| x.as_str()) != Some("anim")
                        && c.and_then(|c| c.get("showVis")).and_then(|x| x.as_bool()) != Some(false)
                })
            })
    })
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Одно сообщение чата (JSON).
    Chat(Arc<str>),
    /// Сцены изменились: страница сама проверит, коснулось ли это её сцены.
    Scenes,
    /// «Скрыть оверлей» включили или выключили: страницы прячут или показывают всё на экране.
    Hidden(bool),
    /// Изменилась музыка («Сейчас играет»): страница забирает свежее состояние через `Hub::music`.
    Music,
    /// Новые уровни визуализатора (16 чисел): страница забирает свежие через `Hub::levels`.
    Levels,
    /// Изменилась активная цель сбора: страница забирает свежую через `Hub::goal`.
    Goal,
    /// Изменились зрители или время эфира (виджет «Счётчик зрителей»): страница забирает свежее через `Hub::viewers`.
    Viewers,
    /// Изменилось состояние «Аукциона» или «Колеса» (виджеты в оверлее): страница забирает свежее через `Hub::inter`.
    Inter,
    /// Алерт (JSON `{label,title,text,note}`): показывается один раз и нигде не хранится — страница,
    /// открытая позже, старые алерты не увидит.
    Alert(Arc<str>),
    /// Показ из сценария (JSON `{k:"media"|"sound", …}`): как и алерт, показывается один раз и нигде не хранится.
    Fx(Arc<str>),
}

/// Что страница получает при подключении: сцены и последние сообщения — одним снимком.
pub struct Snapshot {
    pub scenes: Arc<Vec<Scene>>,
    pub recent: Vec<Arc<str>>,
    /// Оверлей сейчас скрыт.
    pub hidden: bool,
}

type Listener = Arc<dyn Fn(usize) + Send + Sync>;

struct Inner {
    scenes: Arc<Vec<Scene>>,
    recent: VecDeque<Arc<str>>,
    hidden: bool,
    /// Последнее состояние плеера (JSON): сразу показывается только что открытой странице.
    music: Option<Arc<str>>,
    /// Музыка с компьютера (JSON) и играет ли она сейчас: из неё и из заказа складывается `music`.
    pc_music: Option<Arc<str>>,
    pc_playing: bool,
    /// Заказанный трек (JSON) и стоит ли он на паузе. Пока он играет (или стоит на паузе, а на ПК тихо), показывается он.
    order_music: Option<(Arc<str>, bool)>,
    /// Последние уровни визуализатора: JSON `[..16 чисел..]` или `null` («звука нет»).
    levels: Option<Arc<str>>,
    /// Активная цель сбора (JSON `{…}` или `null` — «цели нет»): сразу показывается только что открытой странице.
    goal: Option<Arc<str>>,
    /// Зрители и время эфира обеих площадок (JSON `{"twitch":{…},"youtube":{…}}`): сразу показывается только что открытой странице.
    viewers: Option<Arc<str>>,
    /// Состояние аукциона и колеса фортуны (JSON `{"a":{…},"w":{…}}`): сразу показывается только что открытой странице.
    inter: Option<Arc<str>>,
    /// В какой-то сцене есть виджет «Плеер» с живым визуализатором.
    scene_wants_levels: bool,
    /// Файлы с диска, которые сценарии разрешили показывать: (код, путь). Отдаются по адресу `/flow-media/<код>`.
    media: Vec<(String, String)>,
    media_seq: u64,
    subs: Vec<(u64, SyncSender<Event>)>,
    /// Какие из страниц сами сообщили, что они — «Браузерный источник» OBS (`?obs=1`). Звук из сценариев играет одна страница,
    /// и OBS-источник в этом выборе стоит впереди обычной вкладки браузера.
    obs: Vec<u64>,
    next_id: u64,
    closed: bool,
    listener: Option<Listener>,
}

pub struct Hub {
    inner: Mutex<Inner>,
}

/// Подписка страницы. Пока жива — страница получает события; при удалении отписывается сама.
pub struct Subscription {
    pub rx: Receiver<Event>,
    pub snapshot: Snapshot,
    id: u64,
    hub: Arc<Hub>,
}

impl Subscription {
    pub fn id(&self) -> u64 {
        self.id
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.hub.unsubscribe(self.id);
    }
}

impl Hub {
    /// Музыка с компьютера (готовый JSON): запоминаем и сообщаем всем страницам. Что именно увидит страница,
    /// решает `update_music`: заказанный трек важнее музыки с ПК.
    pub fn set_music(&self, json: String) {
        self.update_music(|g| {
            g.pc_playing = json.contains("\"status\":\"playing\"");
            g.pc_music = Some(Arc::from(json));
        });
    }

    /// Заказанный трек (готовый JSON и «на паузе ли он»); `None` — заказанной музыки нет, возвращается музыка с ПК.
    pub fn set_order_music(&self, v: Option<(String, bool)>) {
        self.update_music(|g| g.order_music = v.map(|(j, p)| (Arc::from(j), p)));
    }

    /// Общий путь: правка → пересчёт итогового состояния → повод забрать свежее для страниц. Если итог не изменился, тишина.
    fn update_music(&self, f: impl FnOnce(&mut Inner)) {
        let (listener, count) = {
            let mut g = self.lock();
            if g.closed {
                return;
            }
            f(&mut *g);
            // Заказанный трек всегда имеет приоритет над выбранным источником Windows
            // (браузер, Яндекс Музыка и т. п.). В том числе во время паузы:
            // состояние заказа остаётся видимым, а музыка ПК возвращается только
            // когда SongreqService явно сбрасывает order_music в None.
            let effective = match &g.order_music {
                Some((ordered, _paused)) => Some(ordered.clone()),
                None => g.pc_music.clone(),
            };
            if effective == g.music {
                return;
            }
            g.music = effective;
            let before = g.subs.len();
            g.subs.retain(|(_, tx)| match tx.try_send(Event::Music) {
                Ok(()) | Err(TrySendError::Full(_)) => true,
                Err(TrySendError::Disconnected(_)) => false,
            });
            (
                if g.subs.len() != before {
                    g.listener.clone()
                } else {
                    None
                },
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
    }

    pub fn new() -> Arc<Hub> {
        Arc::new(Hub {
            inner: Mutex::new(Inner {
                scenes: Arc::new(Vec::new()),
                recent: VecDeque::new(),
                hidden: false,
                music: None,
                pc_music: None,
                pc_playing: false,
                order_music: None,
                levels: None,
                goal: None,
                viewers: None,
                inter: None,
                scene_wants_levels: false,
                media: Vec::new(),
                media_seq: 0,
                subs: Vec::new(),
                obs: Vec::new(),
                next_id: 1,
                closed: false,
                listener: None,
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Вызывается при каждом изменении числа подключённых страниц (в том числе при `set`).
    /// Вызов идёт уже без блокировки шины, поэтому внутри можно делать что угодно.
    pub fn on_clients<F: Fn(usize) + Send + Sync + 'static>(&self, f: F) {
        self.lock().listener = Some(Arc::new(f));
    }

    fn notify(listener: Option<Listener>, count: usize) {
        if let Some(l) = listener {
            l(count);
        }
    }

    pub fn clients(&self) -> usize {
        self.lock().subs.len()
    }

    /// Новое сообщение чата (готовый JSON): в память «последних» и всем страницам.
    pub fn publish_chat(&self, json: String) {
        let msg: Arc<str> = Arc::from(json);
        let (listener, count) = {
            let mut g = self.lock();
            if g.closed {
                return;
            }
            g.recent.push_back(Arc::clone(&msg));
            while g.recent.len() > RECENT_MAX {
                g.recent.pop_front();
            }
            let before = g.subs.len();
            g.subs
                .retain(|(_, tx)| match tx.try_send(Event::Chat(Arc::clone(&msg))) {
                    Ok(()) => true,
                    // не успевает читать или уже ушла — отключаем
                    Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => false,
                });
            (
                if g.subs.len() != before {
                    g.listener.clone()
                } else {
                    None
                },
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
    }

    /// Новые сцены от окна программы: запоминаем и сообщаем всем страницам.
    pub fn set_scenes(&self, scenes: Vec<Scene>) {
        let (listener, count) = {
            let mut g = self.lock();
            if g.closed {
                return;
            }
            g.scene_wants_levels = scenes_want_levels(&scenes);
            g.scenes = Arc::new(scenes);
            let before = g.subs.len();
            g.subs.retain(|(_, tx)| match tx.try_send(Event::Scenes) {
                Ok(()) => true,
                // «Scenes» — это лишь повод перечитать сцены: если очередь полна, там и так
                // лежит много непрочитанного, и страница дойдёт до свежих сцен позже.
                Err(TrySendError::Full(_)) => true,
                Err(TrySendError::Disconnected(_)) => false,
            });
            (
                if g.subs.len() != before {
                    g.listener.clone()
                } else {
                    None
                },
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
    }

    /// «Скрыть оверлей»: запоминаем и сообщаем всем страницам сразу. Повтор того же значения
    /// никому ничего не рассылает.
    pub fn set_hidden(&self, hidden: bool) {
        let (listener, count) = {
            let mut g = self.lock();
            if g.closed || g.hidden == hidden {
                return;
            }
            g.hidden = hidden;
            let before = g.subs.len();
            g.subs
                .retain(|(_, tx)| match tx.try_send(Event::Hidden(hidden)) {
                    Ok(()) => true,
                    // страница, у которой переполнена очередь, дальше не читает — отключаем, иначе она
                    // навсегда осталась бы в старом состоянии
                    Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => false,
                });
            (
                if g.subs.len() != before {
                    g.listener.clone()
                } else {
                    None
                },
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
    }

    pub fn hidden(&self) -> bool {
        self.lock().hidden
    }

    /// Новые уровни визуализатора (готовый JSON: `[…]` или `null`). Как и музыка, это лишь повод забрать свежее.
    pub fn set_levels(&self, json: String) {
        let mut g = self.lock();
        if g.closed {
            return;
        }
        g.levels = Some(Arc::from(json));
        g.subs.retain(|(_, tx)| {
            !matches!(
                tx.try_send(Event::Levels),
                Err(TrySendError::Disconnected(_))
            )
        });
    }

    pub fn levels(&self) -> Option<Arc<str>> {
        self.lock().levels.clone()
    }

    /// Новая активная цель сбора (готовый JSON: `{…}` или `null`, если цели нет): запоминаем и сообщаем всем
    /// страницам. Как и музыка, это лишь повод забрать свежее: если у страницы очередь полна, она получит его позже.
    pub fn set_goal(&self, json: String) {
        let (listener, count) = {
            let mut g = self.lock();
            if g.closed {
                return;
            }
            g.goal = Some(Arc::from(json));
            let before = g.subs.len();
            g.subs.retain(|(_, tx)| match tx.try_send(Event::Goal) {
                Ok(()) | Err(TrySendError::Full(_)) => true,
                Err(TrySendError::Disconnected(_)) => false,
            });
            (
                if g.subs.len() != before {
                    g.listener.clone()
                } else {
                    None
                },
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
    }

    /// Новые зрители и время эфира (готовый JSON): запоминаем и сообщаем всем страницам. Как у цели, это лишь повод забрать свежее.
    pub fn set_viewers(&self, json: String) {
        let (listener, count) = {
            let mut g = self.lock();
            if g.closed {
                return;
            }
            g.viewers = Some(Arc::from(json));
            let before = g.subs.len();
            g.subs.retain(|(_, tx)| match tx.try_send(Event::Viewers) {
                Ok(()) | Err(TrySendError::Full(_)) => true,
                Err(TrySendError::Disconnected(_)) => false,
            });
            (
                if g.subs.len() != before {
                    g.listener.clone()
                } else {
                    None
                },
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
    }

    /// Новое состояние аукциона и колеса (готовый JSON): запоминаем и сообщаем всем страницам. Как у цели, это лишь повод забрать свежее.
    pub fn set_inter(&self, json: String) {
        let (listener, count) = {
            let mut g = self.lock();
            if g.closed {
                return;
            }
            g.inter = Some(Arc::from(json));
            let before = g.subs.len();
            g.subs.retain(|(_, tx)| match tx.try_send(Event::Inter) {
                Ok(()) | Err(TrySendError::Full(_)) => true,
                Err(TrySendError::Disconnected(_)) => false,
            });
            (
                if g.subs.len() != before {
                    g.listener.clone()
                } else {
                    None
                },
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
    }

    /// Последнее состояние аукциона и колеса (JSON) или `None`, пока программа ничего не присылала.
    pub fn inter(&self) -> Option<Arc<str>> {
        self.lock().inter.clone()
    }

    /// Последние известные зрители и время эфира (JSON) или `None`, пока площадки ничего не сообщали.
    pub fn viewers(&self) -> Option<Arc<str>> {
        self.lock().viewers.clone()
    }

    /// Алерт для всех открытых страниц. Не хранится; если у страницы очередь полна, она его пропустит
    /// (страницу при этом не отключаем: чат ей важнее, а потерянный алерт — не повод рвать связь).
    pub fn publish_alert(&self, json: String) {
        let msg: Arc<str> = Arc::from(json);
        let (listener, count) = {
            let mut g = self.lock();
            if g.closed {
                return;
            }
            let before = g.subs.len();
            g.subs.retain(
                |(_, tx)| match tx.try_send(Event::Alert(Arc::clone(&msg))) {
                    Ok(()) | Err(TrySendError::Full(_)) => true,
                    Err(TrySendError::Disconnected(_)) => false,
                },
            );
            (
                if g.subs.len() != before {
                    g.listener.clone()
                } else {
                    None
                },
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
    }

    /// Показ из сценария (картинка, видео, звук) для всех открытых страниц. Не хранится.
    pub fn publish_fx(&self, json: String) {
        let msg: Arc<str> = Arc::from(json);
        let (listener, count) = {
            let mut g = self.lock();
            if g.closed {
                return;
            }
            let before = g.subs.len();
            g.subs
                .retain(|(_, tx)| match tx.try_send(Event::Fx(Arc::clone(&msg))) {
                    Ok(()) | Err(TrySendError::Full(_)) => true,
                    Err(TrySendError::Disconnected(_)) => false,
                });
            (
                if g.subs.len() != before {
                    g.listener.clone()
                } else {
                    None
                },
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
    }

    /// Показ из сценария, у которого есть звук (видео с громкостью или нода «Звук»).
    ///
    /// Раньше такой показ уходил всем страницам, и каждая играла звук сама: два источника в OBS (или источник плюс открытая
    /// вкладка) — звук дважды. Теперь звук получает ровно одна страница: «Браузерный источник» OBS (самый ранний из
    /// подключённых), а если такого нет — самая ранняя страница. Остальным уходит `quiet` — тот же показ без звука
    /// (`None` — не посылать им ничего: например, у ноды «Звук» нет картинки).
    pub fn publish_fx_audio(&self, loud: String, quiet: Option<String>) {
        let loud: Arc<str> = Arc::from(loud);
        let quiet: Option<Arc<str>> = quiet.map(Arc::from);
        let (listener, count) = {
            let mut g = self.lock();
            if g.closed {
                return;
            }
            let owner = {
                let obs = &g.obs;
                g.subs
                    .iter()
                    .map(|(i, _)| *i)
                    .find(|i| obs.contains(i))
                    .or_else(|| g.subs.first().map(|(i, _)| *i))
            };
            let before = g.subs.len();
            g.subs.retain(|(id, tx)| {
                let msg = if Some(*id) == owner {
                    Some(&loud)
                } else {
                    quiet.as_ref()
                };
                match msg {
                    None => true,
                    Some(m) => match tx.try_send(Event::Fx(Arc::clone(m))) {
                        Ok(()) | Err(TrySendError::Full(_)) => true,
                        Err(TrySendError::Disconnected(_)) => false,
                    },
                }
            });
            let live: Vec<u64> = g.subs.iter().map(|(i, _)| *i).collect();
            g.obs.retain(|i| live.contains(i));
            (
                if g.subs.len() != before {
                    g.listener.clone()
                } else {
                    None
                },
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
    }

    /// Страница сообщила, что она — «Браузерный источник» OBS (адрес WebSocket с `?obs=1`).
    pub fn mark_obs(&self, id: u64) {
        let mut g = self.lock();
        if g.subs.iter().any(|(i, _)| *i == id) && !g.obs.contains(&id) {
            g.obs.push(id);
        }
    }

    /// Разрешает показывать файл с диска и возвращает его код для адреса `/flow-media/<код>`. Путь сюда попадает
    /// только из сохранённого сценария и уже проверен (расширение, без `..`); отдаются только такие файлы.
    pub fn media_register(&self, path: &str) -> Option<String> {
        let mut g = self.lock();
        if g.closed {
            return None;
        }
        if let Some((code, _)) = g.media.iter().find(|(_, p)| p == path) {
            return Some(code.clone());
        }
        if g.media.len() >= MEDIA_MAX {
            g.media.remove(0);
        }
        g.media_seq += 1;
        let code = format!("m{}", g.media_seq);
        g.media.push((code.clone(), path.to_string()));
        Some(code)
    }

    /// Путь файла по коду из `media_register`.
    pub fn media_path(&self, code: &str) -> Option<String> {
        self.lock()
            .media
            .iter()
            .find(|(c, _)| c == code)
            .map(|(_, p)| p.clone())
    }

    /// Последняя известная цель (JSON) или `None`, если DonateX ещё не отвечал.
    pub fn goal(&self) -> Option<Arc<str>> {
        self.lock().goal.clone()
    }

    /// Нужен ли оверлею живой визуализатор: страница открыта и в сцене есть виджет «Плеер» с живым режимом.
    pub fn levels_wanted(&self) -> bool {
        let g = self.lock();
        g.scene_wants_levels && !g.subs.is_empty()
    }

    /// Последнее состояние плеера или `None`, если музыка ещё не определялась.
    pub fn music(&self) -> Option<Arc<str>> {
        self.lock().music.clone()
    }

    pub fn scenes(&self) -> Arc<Vec<Scene>> {
        Arc::clone(&self.lock().scenes)
    }

    /// Подписка и снимок берутся под одной блокировкой: между «что было» и «что будет»
    /// ни одно сообщение не потеряется и не задвоится. После `close` — `None`.
    pub fn subscribe(self: &Arc<Hub>) -> Option<Subscription> {
        let (sub, listener, count) = {
            let mut g = self.lock();
            if g.closed {
                return None;
            }
            let (tx, rx) = sync_channel(QUEUE);
            let id = g.next_id;
            g.next_id += 1;
            g.subs.push((id, tx));
            let snapshot = Snapshot {
                scenes: Arc::clone(&g.scenes),
                recent: g.recent.iter().cloned().collect(),
                hidden: g.hidden,
            };
            (
                Subscription {
                    rx,
                    snapshot,
                    id,
                    hub: Arc::clone(self),
                },
                g.listener.clone(),
                g.subs.len(),
            )
        };
        Hub::notify(listener, count);
        Some(sub)
    }

    /// Отписывает страницу, которая закрылась: её очередь закрывается, поток записи просыпается.
    pub fn kick(&self, id: u64) {
        self.unsubscribe(id);
    }

    fn unsubscribe(&self, id: u64) {
        let (listener, count, changed) = {
            let mut g = self.lock();
            let before = g.subs.len();
            g.subs.retain(|(i, _)| *i != id);
            g.obs.retain(|i| *i != id);
            (g.listener.clone(), g.subs.len(), g.subs.len() != before)
        };
        if changed {
            Hub::notify(listener, count);
        }
    }

    /// Остановка: все страницы отключаются, новые не принимаются. Безопасно вызывать повторно.
    pub fn close(&self) {
        let (listener, had) = {
            let mut g = self.lock();
            g.closed = true;
            let had = !g.subs.is_empty();
            g.subs.clear(); // отправители закрываются → страницы получают «отключено»
            g.obs.clear();
            (g.listener.clone(), had)
        };
        if had {
            Hub::notify(listener, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;

    fn chat(sub: &Subscription) -> String {
        match sub.rx.recv_timeout(Duration::from_secs(1)).unwrap() {
            Event::Chat(m) => m.to_string(),
            other => panic!("ждали сообщение, пришло {:?}", other),
        }
    }

    #[test]
    fn new_page_gets_recent_messages_then_live_ones_without_gap_or_repeat() {
        let hub = Hub::new();
        hub.publish_chat("1".into());
        hub.publish_chat("2".into());
        let sub = hub.subscribe().unwrap();
        assert_eq!(
            sub.snapshot
                .recent
                .iter()
                .map(|m| m.to_string())
                .collect::<Vec<_>>(),
            vec!["1", "2"]
        );
        hub.publish_chat("3".into());
        assert_eq!(chat(&sub), "3");
        assert!(matches!(
            sub.rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));
    }

    #[test]
    fn recent_is_bounded() {
        let hub = Hub::new();
        for i in 0..(RECENT_MAX + 30) {
            hub.publish_chat(i.to_string());
        }
        let sub = hub.subscribe().unwrap();
        assert_eq!(sub.snapshot.recent.len(), RECENT_MAX);
        assert_eq!(sub.snapshot.recent[0].as_ref(), "30");
    }

    #[test]
    fn every_page_gets_every_message() {
        let hub = Hub::new();
        let a = hub.subscribe().unwrap();
        let b = hub.subscribe().unwrap();
        hub.publish_chat("x".into());
        assert_eq!(chat(&a), "x");
        assert_eq!(chat(&b), "x");
        assert_eq!(hub.clients(), 2);
    }

    #[test]
    fn dropping_subscription_removes_it_and_reports_count() {
        let hub = Hub::new();
        let seen = Arc::new(AtomicUsize::new(99));
        let s2 = Arc::clone(&seen);
        hub.on_clients(move |n| s2.store(n, Ordering::SeqCst));
        let a = hub.subscribe().unwrap();
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        let b = hub.subscribe().unwrap();
        assert_eq!(seen.load(Ordering::SeqCst), 2);
        drop(a);
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        assert_eq!(hub.clients(), 1);
        drop(b);
        assert_eq!(seen.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn page_that_stops_reading_is_dropped_instead_of_eating_memory() {
        let hub = Hub::new();
        let slow = hub.subscribe().unwrap();
        let fast = hub.subscribe().unwrap();
        for i in 0..(QUEUE + 5) {
            hub.publish_chat(i.to_string());
            let _ = fast.rx.try_recv();
        }
        assert_eq!(hub.clients(), 1, "медленная страница должна быть отключена");
        // у отключённой читателя осталось накопленное, потом — «отключено»
        let mut n = 0;
        loop {
            match slow.rx.recv_timeout(Duration::from_millis(50)) {
                Ok(_) => n += 1,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => panic!("канал должен быть закрыт"),
            }
        }
        assert_eq!(n, QUEUE);
    }

    #[test]
    fn scenes_are_stored_and_announced() {
        let hub = Hub::new();
        assert!(hub.scenes().is_empty());
        let sub = hub.subscribe().unwrap();
        hub.set_scenes(vec![Scene {
            slug: "a".into(),
            json: "{}".into(),
        }]);
        assert!(matches!(
            sub.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Scenes
        ));
        assert_eq!(hub.scenes().len(), 1);
        let later = hub.subscribe().unwrap();
        assert_eq!(later.snapshot.scenes[0].slug, "a");
    }

    #[test]
    fn hidden_flag_reaches_live_and_new_pages_and_repeats_are_silent() {
        let hub = Hub::new();
        let a = hub.subscribe().unwrap();
        assert!(!a.snapshot.hidden);
        hub.set_hidden(true);
        assert!(matches!(
            a.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Hidden(true)
        ));
        hub.set_hidden(true); // то же значение — ничего не рассылаем
        assert!(matches!(
            a.rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));
        assert!(hub.hidden());
        let late = hub.subscribe().unwrap();
        assert!(
            late.snapshot.hidden,
            "новая страница сразу узнаёт, что оверлей скрыт"
        );
        hub.set_hidden(false);
        assert!(matches!(
            a.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Hidden(false)
        ));
        assert!(matches!(
            late.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Hidden(false)
        ));
    }

    #[test]
    fn music_state_reaches_live_pages_and_is_kept_for_new_ones() {
        let hub = Hub::new();
        assert!(hub.music().is_none());
        let a = hub.subscribe().unwrap();
        hub.set_music("{\"status\":\"playing\"}".into());
        assert!(matches!(
            a.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Music
        ));
        assert_eq!(hub.music().unwrap().as_ref(), "{\"status\":\"playing\"}");
        hub.set_music("2".into());
        assert_eq!(hub.music().unwrap().as_ref(), "2", "всегда самое свежее");
        // страница с полной очередью не отключается из-за музыки: это лишь повод перечитать
        for _ in 0..(QUEUE + 5) {
            hub.set_music("x".into());
        }
        assert_eq!(hub.clients(), 1);
    }

    #[test]
    fn ordered_track_wins_over_pc_music_and_pc_returns_after_it() {
        let hub = Hub::new();
        let a = hub.subscribe().unwrap();
        hub.set_music("{\"status\":\"playing\",\"title\":\"pc\"}".into());
        assert!(matches!(
            a.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Music
        ));
        hub.set_order_music(Some(("{\"title\":\"order\"}".into(), false)));
        assert!(matches!(
            a.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Music
        ));
        assert_eq!(hub.music().unwrap().as_ref(), "{\"title\":\"order\"}");
        // музыка с ПК обновляется, но заказанный трек остаётся на экране
        hub.set_music("{\"status\":\"playing\",\"title\":\"pc2\"}".into());
        assert_eq!(hub.music().unwrap().as_ref(), "{\"title\":\"order\"}");
        // даже если заказ на паузе, выбранная музыка ПК не должна его перебивать
        hub.set_order_music(Some(("{\"title\":\"order-paused\"}".into(), true)));
        assert_eq!(
            hub.music().unwrap().as_ref(),
            "{\"title\":\"order-paused\"}"
        );
        // заказанной музыки больше нет — выбранный источник ПК возвращается
        hub.set_order_music(None);
        assert_eq!(
            hub.music().unwrap().as_ref(),
            "{\"status\":\"playing\",\"title\":\"pc2\"}"
        );
    }

    #[test]
    fn alert_reaches_live_pages_once_and_is_not_kept() {
        let hub = Hub::new();
        let a = hub.subscribe().unwrap();
        hub.publish_alert("{\"title\":\"x\"}".into());
        match a.rx.recv_timeout(Duration::from_secs(1)).unwrap() {
            Event::Alert(t) => assert_eq!(t.as_ref(), "{\"title\":\"x\"}"),
            _ => panic!("ожидали алерт"),
        }
        // страница, открытая позже, старых алертов не получает
        let b = hub.subscribe().unwrap();
        assert!(b.rx.recv_timeout(Duration::from_millis(100)).is_err());
        // страница с полной очередью не отключается из-за алертов
        for _ in 0..(QUEUE + 5) {
            hub.publish_alert("{}".into());
        }
        assert_eq!(hub.clients(), 2);
    }

    fn fx_text(sub: &Subscription) -> Option<String> {
        match sub.rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::Fx(t)) => Some(t.to_string()),
            Ok(other) => panic!("ждали показ из сценария, пришло {:?}", other),
            Err(_) => None,
        }
    }

    #[test]
    fn sound_is_played_by_exactly_one_page() {
        let hub = Hub::new();
        let a = hub.subscribe().unwrap();
        let b = hub.subscribe().unwrap();
        let c = hub.subscribe().unwrap();
        hub.publish_fx_audio("{\"k\":\"sound\"}".into(), None);
        let got: Vec<Option<String>> = vec![fx_text(&a), fx_text(&b), fx_text(&c)];
        assert_eq!(
            got.iter().filter(|x| x.is_some()).count(),
            1,
            "звук должен прийти одной странице, пришло: {:?}",
            got
        );
        assert!(
            got[0].is_some(),
            "без OBS-источника звук играет самая ранняя страница"
        );
    }

    #[test]
    fn obs_source_wins_over_earlier_browser_tab() {
        let hub = Hub::new();
        let tab = hub.subscribe().unwrap();
        let obs = hub.subscribe().unwrap();
        hub.mark_obs(obs.id());
        hub.publish_fx_audio("{\"k\":\"sound\"}".into(), None);
        assert_eq!(
            fx_text(&tab),
            None,
            "вкладка браузера не должна играть звук, когда есть OBS-источник"
        );
        assert_eq!(fx_text(&obs).as_deref(), Some("{\"k\":\"sound\"}"));
    }

    #[test]
    fn video_is_shown_everywhere_but_loud_only_on_one_page() {
        let hub = Hub::new();
        let a = hub.subscribe().unwrap();
        let b = hub.subscribe().unwrap();
        hub.publish_fx_audio("{\"vol\":80}".into(), Some("{\"vol\":0}".into()));
        assert_eq!(fx_text(&a).as_deref(), Some("{\"vol\":80}"));
        assert_eq!(
            fx_text(&b).as_deref(),
            Some("{\"vol\":0}"),
            "остальные страницы показывают то же видео, но без звука"
        );
    }

    #[test]
    fn sound_owner_moves_on_when_the_obs_page_closes() {
        let hub = Hub::new();
        let tab = hub.subscribe().unwrap();
        let obs = hub.subscribe().unwrap();
        hub.mark_obs(obs.id());
        drop(obs);
        hub.publish_fx_audio("{\"k\":\"sound\"}".into(), None);
        assert_eq!(
            fx_text(&tab).as_deref(),
            Some("{\"k\":\"sound\"}"),
            "OBS закрылся — звук играет оставшаяся страница"
        );
        hub.mark_obs(9999); // чужой номер не должен ничего ломать
    }

    #[test]
    fn fx_reaches_live_pages_once_and_is_not_kept() {
        let hub = Hub::new();
        let a = hub.subscribe().unwrap();
        hub.publish_fx("{\"k\":\"sound\"}".into());
        match a.rx.recv_timeout(Duration::from_secs(1)).unwrap() {
            Event::Fx(t) => assert_eq!(t.as_ref(), "{\"k\":\"sound\"}"),
            _ => panic!("ожидали показ из сценария"),
        }
        let b = hub.subscribe().unwrap();
        assert!(b.rx.recv_timeout(Duration::from_millis(100)).is_err());
        for _ in 0..(QUEUE + 5) {
            hub.publish_fx("{}".into());
        }
        assert_eq!(hub.clients(), 2);
    }

    #[test]
    fn media_files_get_stable_codes_and_the_list_is_bounded() {
        let hub = Hub::new();
        let a = hub.media_register("C:\\Звуки\\a.mp3").unwrap();
        assert_eq!(
            hub.media_register("C:\\Звуки\\a.mp3").unwrap(),
            a,
            "тот же файл — тот же код"
        );
        let b = hub.media_register("C:\\Звуки\\b.mp3").unwrap();
        assert_ne!(a, b);
        assert_eq!(hub.media_path(&a).unwrap(), "C:\\Звуки\\a.mp3");
        assert!(hub.media_path("m999").is_none() && hub.media_path("").is_none());
        for i in 0..(MEDIA_MAX + 10) {
            hub.media_register(&format!("C:\\f{}.png", i)).unwrap();
        }
        assert!(hub.media_path(&a).is_none(), "самые старые вытесняются");
        hub.close();
        assert!(hub.media_register("C:\\x.png").is_none());
    }

    #[test]
    fn inter_reaches_live_pages_and_is_kept_for_new_ones() {
        let hub = Hub::new();
        assert!(hub.inter().is_none());
        let a = hub.subscribe().unwrap();
        hub.set_inter("{\"a\":{}}".into());
        assert!(matches!(
            a.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Inter
        ));
        assert_eq!(hub.inter().unwrap().as_ref(), "{\"a\":{}}");
        for _ in 0..(QUEUE + 5) {
            hub.set_inter("{}".into());
        }
        assert_eq!(hub.clients(), 1);
        hub.close();
    }

    #[test]
    fn viewers_reach_live_pages_and_are_kept_for_new_ones() {
        let hub = Hub::new();
        assert!(hub.viewers().is_none());
        let a = hub.subscribe().unwrap();
        hub.set_viewers("{\"twitch\":{\"live\":true}}".into());
        assert!(matches!(
            a.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Viewers
        ));
        assert_eq!(
            hub.viewers().unwrap().as_ref(),
            "{\"twitch\":{\"live\":true}}"
        );
        // страница с полной очередью не отключается: это лишь повод перечитать
        for _ in 0..(QUEUE + 5) {
            hub.set_viewers("{}".into());
        }
        assert_eq!(hub.clients(), 1);
        hub.close();
        hub.set_viewers("{\"late\":1}".into());
        assert_eq!(
            hub.viewers().unwrap().as_ref(),
            "{}",
            "после закрытия шины ничего не меняется"
        );
    }

    #[test]
    fn goal_reaches_live_pages_and_is_kept_for_new_ones() {
        let hub = Hub::new();
        assert!(hub.goal().is_none());
        let a = hub.subscribe().unwrap();
        hub.set_goal("{\"goalAmount\":1000}".into());
        assert!(matches!(
            a.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Goal
        ));
        assert_eq!(hub.goal().unwrap().as_ref(), "{\"goalAmount\":1000}");
        hub.set_goal("null".into());
        assert_eq!(
            hub.goal().unwrap().as_ref(),
            "null",
            "«цели нет» тоже запоминается, чтобы новая страница не ждала"
        );
        // страница с полной очередью не отключается из-за цели: это лишь повод перечитать
        for _ in 0..(QUEUE + 5) {
            hub.set_goal("null".into());
        }
        assert_eq!(hub.clients(), 1);
    }

    #[test]
    fn levels_are_wanted_only_with_an_open_page_and_a_live_player_layer() {
        let scene = |c: &str| {
            Scene {
            slug: "a".into(),
            json: format!("{{\"slug\":\"a\",\"w\":1920,\"h\":1080,\"layers\":[{{\"k\":\"Чат\",\"c\":{{}}}},{{\"k\":\"Плеер\",\"c\":{}}}]}}", c),
        }
        };
        let hub = Hub::new();
        hub.set_scenes(vec![scene("{}")]);
        assert!(!hub.levels_wanted(), "страница не открыта");
        let a = hub.subscribe().unwrap();
        assert!(hub.levels_wanted(), "виджет живой по умолчанию");
        hub.set_scenes(vec![scene("{\"vReact\":\"anim\"}")]);
        assert!(!hub.levels_wanted(), "выбрана простая анимация");
        hub.set_scenes(vec![scene("{\"showVis\":false}")]);
        assert!(!hub.levels_wanted(), "визуализатор выключен");
        hub.set_scenes(vec![scene("{\"vReact\":\"live\"}")]);
        assert!(hub.levels_wanted());
        drop(a);
    }

    #[test]
    fn levels_reach_pages_as_the_latest_value() {
        let hub = Hub::new();
        let a = hub.subscribe().unwrap();
        hub.set_levels("[1,2]".into());
        assert!(matches!(
            a.rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Levels
        ));
        hub.set_levels("null".into());
        assert_eq!(hub.levels().unwrap().as_ref(), "null");
        for _ in 0..(QUEUE + 5) {
            hub.set_levels("[0]".into());
        }
        assert_eq!(hub.clients(), 1, "полная очередь не отключает страницу");
    }

    #[test]
    fn close_disconnects_everyone_and_refuses_new_pages() {
        let hub = Hub::new();
        let seen = Arc::new(AtomicUsize::new(99));
        let s2 = Arc::clone(&seen);
        hub.on_clients(move |n| s2.store(n, Ordering::SeqCst));
        let a = hub.subscribe().unwrap();
        hub.close();
        hub.close(); // повторно безопасно
        assert!(matches!(
            a.rx.recv_timeout(Duration::from_secs(1)),
            Err(RecvTimeoutError::Disconnected)
        ));
        assert!(hub.subscribe().is_none());
        assert_eq!(seen.load(Ordering::SeqCst), 0);
        hub.publish_chat("после закрытия".into()); // не падает и ничего не копит
        drop(a);
    }
}
