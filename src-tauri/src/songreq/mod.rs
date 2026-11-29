//! Вкладка «Заказ музыки»: очередь треков YouTube, поступающих через выкупы наград Twitch (и поддержка старой команды !song).
//!
//! Очередь, правила заказа, журнал последних заказов и хранение в `songreq.json` (без секретов: только очередь и числа).
//! Поиск выполняется по публичной странице YouTube без Data API key; воспроизведение — встроенным YouTube IFrame Player.
//! Решает логика в `engine.rs` (без Tauri, с тестами); здесь — файл, запросы окна и события.
//! Окно получает полное состояние командой `songreq_get` и событием `songreq-changed` после каждого изменения.
pub mod engine;

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};

use self::engine::{Book, Role, Rules, Source, Track, Who};
use crate::chat::{ChatCtx, ChatMessage};
use crate::config;
use crate::server::hub::Hub;
use crate::state::SharedState;

const FILE: &str = "songreq.json";
/// Громкость плеера (0–100) хранится отдельным маленьким файлом.
const VOL_FILE: &str = "songvol.json";
/// Сколько последних заказов помним для показа в окне (только в памяти).
const LOG_MAX: usize = 20;
/// Ник для треков, которые добавил сам стример.
const STREAMER: &str = "Стример";

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// Файл на диске
// ---------------------------------------------------------------------------------------------

fn track_to_value(t: &Track) -> Value {
    let (kind, value) = match &t.source {
        Source::Video(id) => ("video", id.as_str()),
        Source::Query(q) => ("query", q.as_str()),
    };
    json!({ "id": t.id, "kind": kind, "value": value, "who": t.who, "addedMs": t.added_ms })
}

fn track_from_value(v: &Value) -> Option<Track> {
    let id = v.get("id")?.as_u64()?;
    let value = v.get("value")?.as_str()?;
    let source = match v.get("kind")?.as_str()? {
        "video" if engine::is_video_id(value) => Source::Video(value.to_string()),
        "query" if !value.trim().is_empty() && value.chars().count() <= engine::INPUT_MAX => Source::Query(value.to_string()),
        _ => return None,
    };
    let who = v.get("who").and_then(Value::as_str).unwrap_or(STREAMER).to_string();
    let added_ms = v.get("addedMs").and_then(Value::as_u64).unwrap_or(0);
    Some(Track { id, source, who, added_ms })
}

fn rules_to_value(r: &Rules) -> Value {
    json!({ "open": r.open, "perViewer": r.per_viewer, "maxLenMin": r.max_len_min, "maxQueue": r.max_queue, "who": r.who.as_str() })
}

fn book_to_value(b: &Book) -> Value {
    json!({
        "rules": rules_to_value(&b.rules),
        "now": b.now.as_ref().map(track_to_value),
        "queue": b.queue.iter().map(track_to_value).collect::<Vec<Value>>(),
        "nextId": b.next_id,
        "redemptions": b.redemptions,
    })
}

/// Читает файл «как есть», но проверяет каждое поле: испорченное или лишнее отбрасывается, числа приводятся к пределам.
fn book_from_value(raw: &Value) -> Book {
    let d = Rules::default();
    let r = raw.get("rules");
    let num = |key: &str, default: u32| -> u32 {
        r.and_then(|r| r.get(key)).and_then(Value::as_u64).map(|n| n.min(u32::MAX as u64) as u32).unwrap_or(default)
    };
    let rules = Rules {
        open: r.and_then(|r| r.get("open")).and_then(Value::as_bool).unwrap_or(d.open),
        per_viewer: num("perViewer", d.per_viewer),
        max_len_min: num("maxLenMin", d.max_len_min),
        max_queue: num("maxQueue", d.max_queue),
        who: r.and_then(|r| r.get("who")).and_then(Value::as_str).and_then(Who::parse).unwrap_or(d.who),
    }
    .clamped();
    let mut book = Book { rules, ..Book::default() };
    if let Some(ids) = raw.get("redemptions").and_then(Value::as_array) {
        for id in ids.iter().filter_map(Value::as_str) {
            if !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !book.redemptions.iter().any(|x| x == id) {
                book.redemptions.push(id.to_string());
                if book.redemptions.len() > 500 { book.redemptions.remove(0); }
            }
        }
    }
    let mut seen: Vec<u64> = Vec::new();
    let mut take = |v: &Value| -> Option<Track> {
        let t = track_from_value(v)?;
        if seen.contains(&t.id) {
            return None;
        }
        seen.push(t.id);
        Some(t)
    };
    book.now = raw.get("now").and_then(|v| take(v));
    if let Some(list) = raw.get("queue").and_then(Value::as_array) {
        for v in list {
            if book.total() >= book.rules.max_queue as usize {
                break;
            }
            if let Some(t) = take(v) {
                book.queue.push(t);
            }
        }
    }
    let top = book.now.iter().chain(book.queue.iter()).map(|t| t.id).max().unwrap_or(0);
    book.next_id = raw.get("nextId").and_then(Value::as_u64).unwrap_or(0).max(top);
    book
}

// ---------------------------------------------------------------------------------------------
// Служба
// ---------------------------------------------------------------------------------------------

/// Строка журнала: что заказывали из чата и чем закончилось.
struct LogRow {
    ts: u64,
    who: String,
    text: String,
    ok: bool,
}

/// Что сейчас делает настоящий плеер (его сообщает окно с YouTube IFrame Player). На диск не пишется:
/// после перезапуска программы плеер ещё не запущен, и заказанный трек никому не показывается как играющий.
#[derive(Clone, Default, PartialEq)]
struct Playback {
    track_id: u64,
    /// `idle` (плеер ещё не начал), `buffering`, `playing`, `paused`, `error`.
    status: String,
    pos_ms: u64,
    dur_ms: u64,
    title: String,
    author: String,
    error: String,
}

pub struct SongreqService {
    book: Mutex<Book>,
    log: Mutex<Vec<LogRow>>,
    play: Mutex<Playback>,
    hub: Mutex<Option<Arc<Hub>>>,
    volume: AtomicU32,
}

impl SongreqService {
    /// Читает `songreq.json` при старте (нет файла — пустая очередь и правила по умолчанию).
    pub fn load(dir: &Path) -> SongreqService {
        let raw: Value = config::load_json(dir, FILE);
        let vraw: Value = config::load_json(dir, VOL_FILE);
        let volume = vraw.get("volume").and_then(Value::as_u64).map(|v| v.min(100) as u32).unwrap_or(70);
        SongreqService { book: Mutex::new(book_from_value(&raw)), log: Mutex::new(Vec::new()), play: Mutex::new(Playback::default()), hub: Mutex::new(None), volume: AtomicU32::new(volume) }
    }

    fn lock_book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_log(&self) -> MutexGuard<'_, Vec<LogRow>> {
        self.log.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_play(&self) -> MutexGuard<'_, Playback> {
        self.play.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Шина оверлея: через неё заказанный трек попадает в OBS-виджет «Плеер». Вызывается один раз при старте.
    pub fn attach_hub(&self, hub: Arc<Hub>) {
        *self.hub.lock().unwrap_or_else(|e| e.into_inner()) = Some(hub);
    }

    /// Номер и заказчик текущего трека. Замок очереди берётся и отпускается здесь: с замком плеера он вместе не держится.
    fn now_ref(&self) -> Option<(u64, String)> {
        self.lock_book().now.as_ref().map(|t| (t.id, t.who.clone()))
    }

    /// Состояние плеера относится к другому (или уже убранному) треку — забываем его.
    fn drop_stale_playback(&self) {
        let now = self.now_ref().map(|n| n.0);
        let mut p = self.lock_play();
        if now != Some(p.track_id) && *p != Playback::default() {
            *p = Playback::default();
        }
    }

    /// То, что покажет OBS: `(JSON для виджета «Плеер», на паузе ли)`.
    /// Пока заказ находится в `book.now`, он всегда имеет приоритет над музыкой с ПК.
    /// Это важно до первого playback-report и при временном отсутствии отчётов.
    fn order_music(&self) -> Option<(String, bool)> {
        let (id, who) = self.now_ref()?;
        let p = self.lock_play().clone();
        // YouTube может ещё не прислать первый report или временно прислать idle.
        // Не отдаём управление Windows-источнику: активный заказ уже является источником.
        let playback_matches = p.track_id == id;
        let fallback_title = self.lock_book().now.as_ref()
            .filter(|t| t.id == id)
            .map(Track::title)?;
        let title = if playback_matches && !p.title.trim().is_empty() { p.title } else { fallback_title };
        let author = if playback_matches { p.author } else { String::new() };
        let status = if playback_matches {
            match p.status.as_str() {
                "paused" => "paused",
                "buffering" => "buffering",
                "playing" => "playing",
                _ => "playing",
            }
        } else {
            "playing"
        };
        let paused = status == "paused";
        let by = if who == STREAMER { Value::Null } else { Value::String(who) };
        let json = json!({
            "status": status,
            "title": title, "artist": author, "album": "", "app": "YouTube", "cover": Value::Null,
            "pos": if playback_matches { p.pos_ms } else { 0 },
            "dur": if playback_matches { p.dur_ms } else { 0 },
            "by": by, "src": "order"
        });
        Some((json.to_string(), paused))
    }

    fn publish_order(&self) {
        let hub = self.hub.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(hub) = hub {
            hub.set_order_music(self.order_music());
        }
    }

    /// Записывает название из oEmbed в общее playback-состояние, чтобы его получили и OBS, и окна приложения.
    fn apply_video_metadata(&self, app: &AppHandle, video_id: &str, title: &str, author: &str) {
        let (id, _) = match self.now_ref() { Some(v) => v, None => return };
        let is_current = self.lock_book().now.as_ref().map(|t| match &t.source {
            Source::Video(id) => id == video_id,
            Source::Query(_) => false,
        }).unwrap_or(false);
        if !is_current { return; }
        {
            let mut p = self.lock_play();
            p.track_id = id;
            if !title.trim().is_empty() { p.title = title.to_string(); }
            if !author.trim().is_empty() { p.author = author.to_string(); }
            if p.status.is_empty() { p.status = "playing".to_string(); }
        }
        emit(app, self);
    }

    /// Правка копии → запись на диск → замена. Ошибка диска не портит очередь в памяти.
    fn change<R>(&self, dir: &Path, f: impl FnOnce(&mut Book) -> Result<R, String>) -> Result<R, String> {
        let mut guard = self.lock_book();
        let mut work: Book = (*guard).clone();
        let result = f(&mut work)?;
        if work != *guard {
            config::save_json(dir, FILE, &book_to_value(&work))?;
            *guard = work;
        }
        Ok(result)
    }

    fn log_push(&self, who: &str, text: String, ok: bool) {
        let mut log = self.lock_log();
        log.push(LogRow { ts: now_ms(), who: who.to_string(), text, ok });
        let extra = log.len().saturating_sub(LOG_MAX);
        if extra > 0 {
            log.drain(..extra);
        }
    }

    /// Полное состояние для окна. Название и длительность берутся из последнего отчёта плеера.
    fn state_json(&self) -> Value {
        let pb = self.lock_play().clone();
        let book = self.lock_book();
        let one = |t: &Track| -> Value {
            let (kind, video_id) = match &t.source {
                Source::Video(id) => ("link", Some(id.clone())),
                Source::Query(_) => ("name", None),
            };
            // Для уже разрешённого видео заголовок из playback важнее технического fallback.
            // Если playback ещё не пришёл, frontend может показать метаданные поиска/oEmbed.
            let own = pb.track_id == t.id;
            let title = if own && !pb.title.is_empty() { pb.title.clone() } else { t.title() };
            let author = if own && !pb.author.is_empty() { Value::String(pb.author.clone()) } else { Value::Null };
            let dur = if own && pb.dur_ms > 0 { json!(pb.dur_ms / 1000) } else { Value::Null };
            json!({ "id": t.id, "kind": kind, "videoId": video_id, "title": title, "author": author, "who": t.who, "durSec": dur })
        };
        let playback = match book.now.as_ref() {
            Some(t) if pb.track_id == t.id => playback_json(&pb),
            _ => Value::Null,
        };
        let log: Vec<Value> = self
            .lock_log()
            .iter()
            .rev()
            .map(|r| json!({ "ts": r.ts, "who": r.who, "text": r.text, "ok": r.ok }))
            .collect();
        json!({
            "rules": rules_to_value(&book.rules),
            "now": book.now.as_ref().map(|t| one(t)),
            "queue": book.queue.iter().map(|t| one(t)).collect::<Vec<Value>>(),
            "playback": playback,
            "log": log,
            "volume": self.volume.load(Ordering::Relaxed),
        })
    }

    /// Заказ из чата: разбор → проверка прав и лимитов → в очередь. Ошибка — короткая причина для журнала.
    fn chat_order(&self, dir: &Path, author: &str, role: Role, arg: &str) -> Result<String, String> {
        if arg.is_empty() {
            return Err("После !song нужна ссылка на YouTube или название.".to_string());
        }
        let source = engine::parse_input(arg)?;
        self.change(dir, |book| {
            book.admit_chat(author, role)?;
            let id = book.add(source, author, now_ms())?;
            let t = book.now.iter().chain(book.queue.iter()).find(|t| t.id == id).map(|t| t.title()).unwrap_or_default();
            Ok(t)
        })
    }
}

fn playback_json(p: &Playback) -> Value {
    json!({ "trackId": p.track_id, "status": p.status, "posMs": p.pos_ms, "durMs": p.dur_ms, "error": p.error })
}

/// Все окна программы получают одно и то же состояние; OBS — заказанный трек (или музыку с ПК, если заказа нет).
fn emit(app: &AppHandle, svc: &SongreqService) {
    svc.drop_stale_playback();
    let _ = app.emit_all("songreq-changed", svc.state_json());
    svc.publish_order();
}

/// Роль автора сообщения в чате (владелец канала считается и модератором, и подписчиком).
fn role_of(msg: &ChatMessage) -> Role {
    let mut role = Role::default();
    for b in &msg.badges {
        match b.role {
            "broadcaster" => { role.moderator = true; role.subscriber = true; }
            "moderator" => role.moderator = true,
            "subscriber" => role.subscriber = true,
            _ => {}
        }
    }
    role
}

/// Совместимость со старой командой !song (если вызывается из обработчика чата).
pub fn on_chat(ctx: &ChatCtx, msg: &ChatMessage) {
    if msg.platform != "twitch" || msg.kind != "message" { return; }
    let text: String = msg.parts.iter().map(|p| p.text.as_str()).collect::<Vec<&str>>().join("");
    let arg = match engine::command_arg(&text) { Some(a) => a, None => return };
    let svc = &ctx.state.songreq;
    match svc.chat_order(&ctx.state.data_dir, &msg.author, role_of(msg), arg) {
        Ok(title) => svc.log_push(&msg.author, format!("Добавлено: {}", title), true),
        Err(why) => svc.log_push(&msg.author, why, false),
    }
    emit(&ctx.app, svc);
}

/// Выкуп награды Twitch превращается в заказ. ID выкупа сохраняется в треке:
/// если Twitch не принял смену статуса с первой попытки, повторная обработка не добавит дубль.
pub fn on_redemption(app: &AppHandle, state: &SharedState, info: &crate::events::RedemptionInfo) -> Result<(), String> {
    if info.user_input.trim().is_empty() {
        return Err("В награде для заказа музыки включите поле комментария: зритель должен указать ссылку YouTube или название трека.".to_string());
    }
    let source = engine::parse_input(&info.user_input)?;
    state.songreq.change(&state.data_dir, |book| {
        if !book.rules.open { return Err("Заказы сейчас закрыты.".to_string()); }
        book.add_redemption(source, &info.user_name, now_ms(), &info.id).map(|_| ())
    })?;
    state.songreq.log_push(&info.user_name, format!("Заказано через награду «{}»", info.title), true);
    emit(app, &state.songreq);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Поиск YouTube без API-ключа
// ---------------------------------------------------------------------------------------------

fn text_value(v: &Value) -> String {
    if let Some(s) = v["simpleText"].as_str() { return s.to_string(); }
    v["runs"].as_array().map(|a| a.iter().filter_map(|x| x["text"].as_str()).collect::<Vec<_>>().join("")).unwrap_or_default()
}

fn extract_json_object_after<'a>(html: &'a str, marker: &str) -> Option<&'a str> {
    let at = html.find(marker)? + marker.len();
    let rest = html[at..].trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    if !rest.starts_with('{') { return None; }
    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (i, b) in bytes.iter().enumerate() {
        if quoted {
            if escaped { escaped = false; }
            else if *b == b'\\' { escaped = true; }
            else if *b == b'"' { quoted = false; }
            continue;
        }
        match *b {
            b'"' => quoted = true,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 { return Some(&rest[..=i]); }
            }
            _ => {}
        }
    }
    None
}

fn collect_video_renderers(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Object(map) => {
            if let Some(video) = map.get("videoRenderer") {
                if video.is_object() { out.push(video.clone()); }
            }
            for child in map.values() { collect_video_renderers(child, out); }
        }
        Value::Array(items) => for child in items { collect_video_renderers(child, out); },
        _ => {}
    }
}

fn parse_search_results(html: &str) -> Result<Value, String> {
    let json = extract_json_object_after(html, "var ytInitialData")
        .or_else(|| extract_json_object_after(html, "ytInitialData"))
        .ok_or_else(|| "YouTube не отдал результаты поиска. Попробуйте ещё раз или вставьте ссылку на видео.".to_string())?;
    let root: Value = serde_json::from_str(json).map_err(|_| "Не удалось разобрать ответ поиска YouTube.".to_string())?;
    let mut renderers = Vec::new();
    collect_video_renderers(&root, &mut renderers);
    let mut seen = std::collections::HashSet::new();
    let mut results = Vec::new();
    for r in renderers {
        let id = match r["videoId"].as_str() { Some(id) if engine::is_video_id(id) => id, _ => continue };
        if !seen.insert(id.to_string()) { continue; }
        let title = text_value(&r["title"]);
        if title.is_empty() { continue; }
        let channel = text_value(&r["ownerText"]);
        let duration = text_value(&r["lengthText"]);
        let thumbnail = r["thumbnail"]["thumbnails"].as_array()
            .and_then(|a| a.last()).and_then(|x| x["url"].as_str()).unwrap_or("");
        results.push(json!({ "videoId": id, "title": title, "channel": channel, "duration": duration, "thumbnail": thumbnail }));
        if results.len() >= 10 { break; }
    }
    if results.is_empty() {
        return Err("По этому запросу YouTube ничего не нашёл. Попробуйте другое название.".to_string());
    }
    Ok(Value::Array(results))
}

#[tauri::command]
pub async fn songreq_search(query: String) -> Result<Value, String> {
    let q = query.trim();
    if q.chars().count() < 2 { return Err("Введите хотя бы два символа для поиска.".to_string()); }
    if q.chars().count() > 200 || q.chars().any(|c| c.is_control()) {
        return Err("Запрос слишком длинный или содержит недопустимые символы.".to_string());
    }
    let client = crate::connections::http_client_secs(12)?;
    let response = client.get("https://www.youtube.com/results")
        .query(&[("search_query", q)])
        .header("Accept-Language", "ru-RU,ru;q=0.9,en;q=0.7")
        .send().await.map_err(|e| crate::connections::net_err(&e))?;
    if !response.status().is_success() {
        return Err(format!("YouTube ответил кодом {} при поиске.", response.status().as_u16()));
    }
    let html = response.text().await.map_err(|e| crate::connections::net_err(&e))?;
    parse_search_results(&html)
}

/// Метаданные отдельного ролика по публичному oEmbed YouTube (не требует API-ключа).
#[tauri::command]
pub async fn songreq_video_info(app: AppHandle, state: State<'_, SharedState>, video_id: String) -> Result<Value, String> {
    if !engine::is_video_id(&video_id) { return Err("Неверный номер видео YouTube.".to_string()); }
    let client = crate::connections::http_client_secs(8)?;
    let response = client.get("https://www.youtube.com/oembed")
        .query(&[("url", format!("https://www.youtube.com/watch?v={}", video_id)), ("format", "json".to_string())])
        .send().await.map_err(|e| crate::connections::net_err(&e))?;
    if !response.status().is_success() { return Err("YouTube не отдал сведения об этом видео.".to_string()); }
    let body = response.text().await.map_err(|e| crate::connections::net_err(&e))?;
    let value: Value = serde_json::from_str(&body).map_err(|_| "Не удалось разобрать сведения о видео YouTube.".to_string())?;
    let result = json!({
        "videoId": video_id,
        "title": value["title"].as_str().unwrap_or("Видео YouTube"),
        "channel": value["author_name"].as_str().unwrap_or(""),
        "thumbnail": value["thumbnail_url"].as_str().unwrap_or("")
    });
    state.songreq.apply_video_metadata(&app, &video_id, result["title"].as_str().unwrap_or(""), result["channel"].as_str().unwrap_or(""));
    Ok(result)
}

/// Если заказали название (например, через награду Twitch), закрепляем найденное видео за текущим треком.
#[tauri::command]
pub fn songreq_resolve_current(app: AppHandle, state: State<'_, SharedState>, current_id: u64, video_id: String) -> Result<Value, String> {
    if !engine::is_video_id(&video_id) { return Err("YouTube вернул неверный номер видео.".to_string()); }
    let shared: &SharedState = state.inner();
    shared.songreq.change(&shared.data_dir, |book| {
        let current = book.now.as_mut().ok_or_else(|| "Заказ уже сменился.".to_string())?;
        if current.id != current_id { return Err("Заказ уже сменился — поиск для старого трека отменён.".to_string()); }
        if matches!(&current.source, Source::Query(_)) { current.source = Source::Video(video_id); }
        Ok(())
    })?;
    emit(&app, &shared.songreq);
    Ok(shared.songreq.state_json())
}

// ---------------------------------------------------------------------------------------------
// Команды окна
// ---------------------------------------------------------------------------------------------

/// Плеер сообщает, что с ним происходит (раз в секунду и при каждой смене состояния). Это единственный источник
/// «пауза / позиция / длительность / настоящее название» для всех окон и OBS. Отчёт о старом треке молча отбрасывается.
#[tauri::command]
pub fn songreq_report(
    app: AppHandle,
    state: State<'_, SharedState>,
    track_id: u64,
    status: String,
    pos_ms: u64,
    dur_ms: u64,
    title: Option<String>,
    author: Option<String>,
    error: Option<String>,
) -> Result<(), String> {
    let shared: &SharedState = state.inner();
    let svc = &shared.songreq;
    let who = match svc.now_ref() {
        Some((id, who)) if id == track_id => who,
        _ => return Ok(()),
    };
    if !matches!(status.as_str(), "idle" | "buffering" | "playing" | "paused" | "error") {
        return Err("Неизвестное состояние плеера.".to_string());
    }
    let clean = |v: Option<String>, max: usize| -> String {
        v.unwrap_or_default().chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(max).collect()
    };
    let (title, author, error) = (clean(title, 150), clean(author, 80), clean(error, 200));
    let dur_ms = dur_ms.min(24 * 3600 * 1000);
    let pos_ms = if dur_ms > 0 { pos_ms.min(dur_ms) } else { pos_ms };
    // Лимит длины: заказ зрителя длиннее допустимого убираем (треки, добавленные самим стримером, не трогаем).
    let max_ms = svc.lock_book().rules.max_len_min as u64 * 60_000;
    if dur_ms > max_ms && who != STREAMER && status != "error" {
        let _ = svc.change(&shared.data_dir, |book| { book.remove(track_id); Ok(()) });
        svc.log_push(&who, format!("Трек длиннее {} мин — пропущен", max_ms / 60_000), false);
        emit(&app, svc);
        return Ok(());
    }
    let big_change = {
        let mut p = svc.lock_play();
        let before = p.clone();
        let fresh = p.track_id != track_id;
        p.track_id = track_id;
        p.status = status;
        p.pos_ms = pos_ms;
        if dur_ms > 0 || fresh { p.dur_ms = dur_ms; }
        if !title.is_empty() { p.title = title; }
        if !author.is_empty() { p.author = author; }
        p.error = error;
        (before.status != p.status) || (before.title != p.title) || (before.author != p.author) || (before.dur_ms != p.dur_ms) || (before.error != p.error) || fresh
    };
    if big_change {
        emit(&app, svc);        // название, длительность и кнопки у всех окон обновляются целиком
    } else {
        let p = svc.lock_play().clone();
        let _ = app.emit_all("songreq-playback", playback_json(&p));
        svc.publish_order();
    }
    Ok(())
}

/// Кнопки «Пауза / Продолжить / Громкость» в любом окне: команда уходит окну с настоящим плеером, итог вернётся отчётом.
#[tauri::command]
pub fn songreq_control(app: AppHandle, state: State<'_, SharedState>, action: String, value: Option<u32>) -> Result<(), String> {
    let shared: &SharedState = state.inner();
    let svc = &shared.songreq;
    let persist = action == "volume_save";
    let action = match action.as_str() {
        "play" | "pause" => action.clone(),
        "toggle" => {
            if svc.now_ref().is_none() { return Err("Очередь пуста: играть нечего.".to_string()); }
            let st = svc.lock_play().status.clone();
            (if matches!(st.as_str(), "playing" | "buffering") { "pause" } else { "play" }).to_string()
        }
        "volume" | "volume_save" => "volume".to_string(),
        _ => return Err("Неизвестная команда плееру.".to_string()),
    };
    if action != "volume" && svc.now_ref().is_none() {
        return Err("Очередь пуста: играть нечего.".to_string());
    }
    let value = value.map(|v| v.min(100));
    if action == "volume" {
        if let Some(v) = value {
            svc.volume.store(v, Ordering::Relaxed);
            if persist { let _ = config::save_json(&shared.data_dir, VOL_FILE, &json!({ "volume": v })); }
        }
    }
    let _ = app.emit_all("songreq-control", json!({ "action": action, "value": value }));
    Ok(())
}

#[tauri::command]
pub fn songreq_get(state: State<'_, SharedState>) -> Value {
    state.songreq.state_json()
}

/// «Проверить трек»: только разбор строки, ничего не добавляется и в сеть не идёт.
#[tauri::command]
pub fn songreq_check(input: String) -> Result<Value, String> {
    let source = engine::parse_input(&input)?;
    let t = Track { id: 0, source, who: STREAMER.to_string(), added_ms: 0 };
    let kind = if matches!(t.source, Source::Video(_)) { "link" } else { "name" };
    Ok(json!({ "kind": kind, "title": t.title() }))
}

/// Стример добавляет трек сам: правила «кто может» и «лимит от зрителя» не применяются, очередь и дубли проверяются.
#[tauri::command]
pub fn songreq_add(app: AppHandle, state: State<'_, SharedState>, input: String) -> Result<Value, String> {
    let shared: &SharedState = state.inner();
    let source = engine::parse_input(&input)?;
    shared.songreq.change(&shared.data_dir, |book| book.add(source, STREAMER, now_ms()).map(|_| ()))?;
    emit(&app, &shared.songreq);
    Ok(shared.songreq.state_json())
}

#[tauri::command]
pub fn songreq_remove(app: AppHandle, state: State<'_, SharedState>, id: u64) -> Result<Value, String> {
    let shared: &SharedState = state.inner();
    shared.songreq.change(&shared.data_dir, |book| {
        book.remove(id);
        Ok(())
    })?;
    emit(&app, &shared.songreq);
    Ok(shared.songreq.state_json())
}

/// «Следующий трек»: текущий считается сыгранным.
#[tauri::command]
pub fn songreq_skip(app: AppHandle, state: State<'_, SharedState>) -> Result<Value, String> {
    let shared: &SharedState = state.inner();
    shared.songreq.change(&shared.data_dir, |book| {
        book.skip();
        Ok(())
    })?;
    emit(&app, &shared.songreq);
    Ok(shared.songreq.state_json())
}

/// «Очистить очередь»: ожидающие убираются, текущий остаётся.
#[tauri::command]
pub fn songreq_clear(app: AppHandle, state: State<'_, SharedState>) -> Result<Value, String> {
    let shared: &SharedState = state.inner();
    shared.songreq.change(&shared.data_dir, |book| {
        book.clear();
        Ok(())
    })?;
    emit(&app, &shared.songreq);
    Ok(shared.songreq.state_json())
}

/// Правила заказа. Числа приводятся к пределам, лишнее в очереди не удаляется (новые заказы просто не примутся).
#[tauri::command]
pub fn songreq_set_rules(
    app: AppHandle,
    state: State<'_, SharedState>,
    open: bool,
    per_viewer: u32,
    max_len_min: u32,
    max_queue: u32,
    who: String,
) -> Result<Value, String> {
    let shared: &SharedState = state.inner();
    let who = Who::parse(&who).ok_or_else(|| "Неизвестное значение «Кто может заказывать».".to_string())?;
    let rules = Rules { open, per_viewer, max_len_min, max_queue, who }.clamped();
    shared.songreq.change(&shared.data_dir, |book| {
        book.rules = rules;
        Ok(())
    })?;
    emit(&app, &shared.songreq);
    Ok(shared.songreq.state_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_music_is_shown_only_for_the_current_playing_track() {
        let dir = std::env::temp_dir().join(format!("ffla-songreq-test-{}", now_ms()));
        let _ = std::fs::create_dir_all(&dir);
        let svc = SongreqService::load(&dir);
        assert!(svc.order_music().is_none(), "очередь пуста");
        svc.change(&dir, |b| b.add(Source::Video("dQw4w9WgXcQ".to_string()), "viewer", 1).map(|_| ())).unwrap();
        let id = svc.now_ref().unwrap().0;
        assert!(svc.order_music().is_none(), "плеер ещё не сообщил, что играет");
        *svc.lock_play() = Playback { track_id: id, status: "playing".into(), pos_ms: 5000, dur_ms: 60000, title: "T".into(), author: "A".into(), error: String::new() };
        let (json, paused) = svc.order_music().unwrap();
        assert!(!paused);
        assert!(json.contains("\"by\":\"viewer\"") && json.contains("\"pos\":5000"));
        let state = svc.state_json();
        assert_eq!(state["now"]["title"], "T");
        assert_eq!(state["now"]["durSec"], 60);
        svc.change(&dir, |b| { b.skip(); Ok(()) }).unwrap();
        svc.drop_stale_playback();
        assert!(svc.order_music().is_none(), "очередь опустела");
        assert!(svc.state_json()["now"].is_null());
        let _ = std::fs::remove_dir_all(&dir);
    }


    #[test]
    fn playing_order_uses_request_title_when_youtube_metadata_is_empty() {
        let dir = std::env::temp_dir().join(format!("ffla-songreq-fallback-test-{}", now_ms()));
        let _ = std::fs::create_dir_all(&dir);
        let svc = SongreqService::load(&dir);
        svc.change(&dir, |b| b.add(Source::Video("dQw4w9WgXcQ".to_string()), "viewer", 1).map(|_| ())).unwrap();
        let id = svc.now_ref().unwrap().0;
        *svc.lock_play() = Playback { track_id: id, status: "playing".into(), pos_ms: 1000, dur_ms: 0, title: String::new(), author: String::new(), error: String::new() };
        let (json, paused) = svc.order_music().expect("играющий заказ не должен уступать музыке ПК из-за пустого title");
        assert!(!paused);
        assert!(json.contains("Видео YouTube dQw4w9WgXcQ"));
        assert!(json.contains("\"by\":\"viewer\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_roundtrip() {
        let mut b = Book::default();
        b.rules.per_viewer = 3;
        b.rules.who = Who::Subs;
        b.add(Source::Video("dQw4w9WgXcQ".to_string()), "mint", 5).unwrap();
        b.add(Source::Query("Nightcall".to_string()), "fox", 6).unwrap();
        b.add_redemption(Source::Query("Reward track".to_string()), "viewer", 7, "redemption-1").unwrap();
        let back = book_from_value(&book_to_value(&b));
        assert_eq!(back, b);
    }

    #[test]
    fn youtube_search_parser_reads_real_video_results() {
        let html = r#"<script>var ytInitialData = {"contents":{"videoRenderer":{"videoId":"dQw4w9WgXcQ","title":{"runs":[{"text":"Never Gonna Give You Up"}]},"ownerText":{"simpleText":"Rick Astley"},"lengthText":{"simpleText":"3:33"},"thumbnail":{"thumbnails":[{"url":"https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"}]}}}};</script>"#;
        let result = parse_search_results(html).unwrap();
        assert_eq!(result[0]["videoId"], "dQw4w9WgXcQ");
        assert_eq!(result[0]["title"], "Never Gonna Give You Up");
        assert_eq!(result[0]["channel"], "Rick Astley");
        assert_eq!(result[0]["duration"], "3:33");
    }

    #[test]
    fn broken_file_is_cleaned() {
        let raw = json!({
            "rules": { "perViewer": 0, "maxQueue": 2, "who": "bogus", "open": "yes" },
            "now": { "id": 1, "kind": "video", "value": "bad id", "who": "a" },
            "queue": [
                { "id": 2, "kind": "query", "value": "ok", "who": "a" },
                { "id": 2, "kind": "query", "value": "dup", "who": "a" },
                { "id": 3, "kind": "query", "value": "second", "who": "b" },
                { "id": 4, "kind": "query", "value": "over limit", "who": "c" },
                { "kind": "query" }
            ],
            "nextId": 1
        });
        let b = book_from_value(&raw);
        assert!(b.now.is_none());
        assert_eq!(b.queue.len(), 2);
        assert_eq!(b.rules.per_viewer, 1);
        assert_eq!(b.rules.who, Who::All);
        assert!(b.rules.open);
        assert_eq!(b.next_id, 3);
    }
}
