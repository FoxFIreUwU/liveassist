//! Чтение музыки из Windows: «медиа-сессии» (SMTC) — тот самый список, который Windows показывает
//! в окошке громкости. Работает только на Windows 10 версии 1809 и новее.
//!
//! Как это устроено (и почему не нагружает компьютер):
//!   • Поток подписывается на события Windows: сменился трек, пауза, перемотка, появилось или
//!     закрылось приложение. Между событиями он ПРОСТО СПИТ — таймера-опроса нет.
//!   • Пришло событие — ждём 150 мс «тишины» (приложения шлют их пачками; но не дольше 0,5 с),
//!     потом читаем всё один раз и отдаём `Shared::report`. Тот сам решает, изменилось ли что-то
//!     настолько, чтобы рассылать.
//!   • Раз в минуту — страховочное перечитывание: вдруг какое-то приложение «потеряло» событие.
//!   • Обложка читается только у того приложения, которое показываем, и только когда сменился трек.
//!     Больше 1,5 МБ или формат, который виджет не понимает (например, bmp), — обложки нет, трек всё равно виден.
//! Поток заканчивается по сигналу `Wake::Stop` (его подаёт `MusicService::stop`).
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::Interface;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession as WSession,
    GlobalSystemMediaTransportControlsSessionManager as WManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as WProps,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as WStatus, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, SessionsChangedEventArgs, TimelinePropertiesChangedEventArgs,
};
use windows::Storage::Streams::{DataReader, IInputStream};

use super::pick::{self, Session, Status};
use super::{Shared, Wake};

/// Страховочное перечитывание, если событий давно не было.
const WATCHDOG: Duration = Duration::from_secs(60);
/// «Тишина» после последнего события, прежде чем читать.
const QUIET: Duration = Duration::from_millis(150);
/// Дольше этого события не копим: читаем, даже если они всё ещё идут.
const MAX_WAIT: Duration = Duration::from_millis(500);
/// Обложка крупнее — не берём (в base64 она вырастет на треть, а виджет принимает до 3 МБ текста).
const COVER_MAX_BYTES: u64 = 1_500_000;
/// Названия длиннее — обрезаем (защита памяти от кривых данных).
const TEXT_MAX: usize = 300;

type Unsub = Box<dyn FnOnce()>;

fn cut(s: String) -> String {
    if s.chars().count() <= TEXT_MAX {
        s
    } else {
        s.chars().take(TEXT_MAX).collect()
    }
}

fn now_ticks() -> i64 {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_secs() as i64) * 10_000_000 + (d.subsec_nanos() as i64) / 100)
        .unwrap_or(0);
    unix + pick::WIN_TO_UNIX_TICKS
}

/// Читает одну сессию: что играет, на паузе ли, где мы в треке. `None` — приложение не ответило.
fn read_session(s: &WSession, current: Option<&str>, now: i64) -> Option<(Session, WProps)> {
    let id = s.SourceAppUserModelId().ok()?.to_string();
    let status = match s.GetPlaybackInfo().ok().and_then(|i| i.PlaybackStatus().ok()) {
        Some(x) if x == WStatus::Playing => Status::Playing,
        // «Changing» — короткий момент смены трека: не считаем это остановкой, чтобы виджет не мигал
        Some(x) if x == WStatus::Paused || x == WStatus::Changing => Status::Paused,
        _ => Status::Stopped,
    };
    let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let text = |r: windows::core::Result<windows::core::HSTRING>| cut(r.map(|h| h.to_string()).unwrap_or_default());
    let title = text(props.Title());
    let artist = text(props.Artist());
    let album = text(props.AlbumTitle());
    let (pos, dur) = match s.GetTimelineProperties() {
        Ok(t) => pick::timeline_ms(
            t.StartTime().map(|d| d.Duration).unwrap_or(0),
            t.EndTime().map(|d| d.Duration).unwrap_or(0),
            t.Position().map(|d| d.Duration).unwrap_or(0),
            t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0),
            now,
            status == Status::Playing,
        ),
        Err(_) => (0, 0),
    };
    let session = Session {
        name: pick::display_name(&id),
        current: current == Some(id.as_str()),
        id,
        status,
        title,
        artist,
        album,
        pos,
        dur,
    };
    Some((session, props))
}

/// Обложка как `data:image/…;base64,…`. `None` — обложки нет, она слишком большая или в незнакомом формате.
fn read_cover(props: &WProps) -> Option<String> {
    let thumb = props.Thumbnail().ok()?;
    let stream = thumb.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > COVER_MAX_BYTES {
        return None;
    }
    let input: IInputStream = stream.cast().ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let got = reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let mut buf = vec![0u8; got as usize];
    reader.ReadBytes(&mut buf).ok()?;
    let mime = pick::sniff_image(&buf)?;
    Some(format!("data:{};base64,{}", mime, crate::server::ws::base64(&buf)))
}

/// Подписывается на события одного приложения. Отписки складываются в `subs`.
fn subscribe_session(s: &WSession, tx: &Sender<Wake>, subs: &mut Vec<Unsub>) {
    let t1 = tx.clone();
    let h1 = TypedEventHandler::<WSession, MediaPropertiesChangedEventArgs>::new(move |_, _| {
        let _ = t1.send(Wake::Refresh);
        Ok(())
    });
    if let Ok(token) = s.MediaPropertiesChanged(&h1) {
        let s2 = s.clone();
        subs.push(Box::new(move || {
            let _ = s2.RemoveMediaPropertiesChanged(token);
        }));
    }
    let t2 = tx.clone();
    let h2 = TypedEventHandler::<WSession, PlaybackInfoChangedEventArgs>::new(move |_, _| {
        let _ = t2.send(Wake::Refresh);
        Ok(())
    });
    if let Ok(token) = s.PlaybackInfoChanged(&h2) {
        let s2 = s.clone();
        subs.push(Box::new(move || {
            let _ = s2.RemovePlaybackInfoChanged(token);
        }));
    }
    let t3 = tx.clone();
    let h3 = TypedEventHandler::<WSession, TimelinePropertiesChangedEventArgs>::new(move |_, _| {
        let _ = t3.send(Wake::Refresh);
        Ok(())
    });
    if let Ok(token) = s.TimelinePropertiesChanged(&h3) {
        let s2 = s.clone();
        subs.push(Box::new(move || {
            let _ = s2.RemoveTimelinePropertiesChanged(token);
        }));
    }
}

/// Ждёт события, а потом ещё немного — пока они перестанут идти. Возвращает (остановиться, пересоздать подписки).
fn gather(rx: &Receiver<Wake>, first: Wake) -> (bool, bool) {
    let mut resub = false;
    match first {
        Wake::Stop => return (true, false),
        Wake::Resub => resub = true,
        Wake::Refresh => {}
    }
    let started = Instant::now();
    while started.elapsed() < MAX_WAIT {
        match rx.recv_timeout(QUIET) {
            Ok(Wake::Stop) => return (true, resub),
            Ok(Wake::Resub) => resub = true,
            Ok(Wake::Refresh) => {}
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => return (true, resub),
        }
    }
    (false, resub)
}

/// Тело потока. `tx` нужен только чтобы раздавать обработчикам событий.
pub fn run(shared: Arc<Shared>, tx: Sender<Wake>, rx: Receiver<Wake>) {
    let manager = match WManager::RequestAsync().and_then(|op| op.get()) {
        Ok(m) => m,
        Err(_) => {
            shared.set_unsupported("Не удалось подключиться к плееру Windows. Нужна Windows 10 версии 1809 или новее.");
            return;
        }
    };

    // События всего списка: приложение появилось / закрылось, сменилась «текущая» сессия.
    let mut manager_unsubs: Vec<Unsub> = Vec::new();
    let t = tx.clone();
    let h = TypedEventHandler::<WManager, SessionsChangedEventArgs>::new(move |_, _| {
        let _ = t.send(Wake::Resub);
        Ok(())
    });
    if let Ok(token) = manager.SessionsChanged(&h) {
        let m2 = manager.clone();
        manager_unsubs.push(Box::new(move || {
            let _ = m2.RemoveSessionsChanged(token);
        }));
    }
    let t = tx.clone();
    let h = TypedEventHandler::<WManager, CurrentSessionChangedEventArgs>::new(move |_, _| {
        let _ = t.send(Wake::Refresh);
        Ok(())
    });
    if let Ok(token) = manager.CurrentSessionChanged(&h) {
        let m2 = manager.clone();
        manager_unsubs.push(Box::new(move || {
            let _ = m2.RemoveCurrentSessionChanged(token);
        }));
    }

    let mut session_unsubs: Vec<Unsub> = Vec::new();
    let mut sessions: Vec<WSession> = Vec::new();
    let mut resub = true;
    // обложка запоминается, пока трек тот же: ключ — приложение, название, исполнитель, альбом
    let mut cover_key = String::new();
    let mut cover_val: Option<String> = None;

    loop {
        if resub {
            for u in session_unsubs.drain(..) {
                u();
            }
            sessions.clear();
            if let Ok(list) = manager.GetSessions() {
                for s in list {
                    subscribe_session(&s, &tx, &mut session_unsubs);
                    sessions.push(s);
                }
            }
            resub = false;
        }

        let now = now_ticks();
        let current = manager
            .GetCurrentSession()
            .ok()
            .and_then(|s| s.SourceAppUserModelId().ok())
            .map(|h| h.to_string());
        let mut list: Vec<Session> = Vec::with_capacity(sessions.len());
        let mut props: Vec<WProps> = Vec::with_capacity(sessions.len());
        for s in &sessions {
            if let Some((sess, p)) = read_session(s, current.as_deref(), now) {
                list.push(sess);
                props.push(p);
            }
        }

        let chosen = shared.choose(&list);
        let cover = match chosen {
            Some(i) if list[i].has_track() => {
                let key = format!("{}\n{}\n{}\n{}", list[i].id, list[i].title, list[i].artist, list[i].album);
                // не нашли обложку сразу — пробуем снова при следующем событии: она часто приходит чуть позже названия
                if key != cover_key || cover_val.is_none() {
                    cover_val = read_cover(&props[i]);
                    cover_key = key;
                }
                cover_val.clone()
            }
            _ => None,
        };
        shared.report(list, chosen, cover);

        let first = match rx.recv_timeout(WATCHDOG) {
            Ok(w) => w,
            Err(RecvTimeoutError::Timeout) => Wake::Refresh,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let (stop, again) = gather(&rx, first);
        if stop {
            break;
        }
        resub = again;
    }

    for u in session_unsubs.drain(..) {
        u();
    }
    for u in manager_unsubs.drain(..) {
        u();
    }
}
