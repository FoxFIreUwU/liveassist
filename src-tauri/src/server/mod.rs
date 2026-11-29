//! Локальный сервер StreamAssist для OBS.
//!
//! Порты: 47800–47810 с автоподбором свободного (у FoxFire Hub диапазон 47821–47830).
//! Слушает ТОЛЬКО 127.0.0.1 — снаружи компьютера он недоступен.
//!
//! Что он раздаёт (пункт 3.3 плана):
//!   GET /overlay/<сцена>         страница оверлея сцены — её открывает «Браузерный источник» в OBS
//!   GET /overlay-assets/<файл>   скрипты оверлея (вшиты в программу)
//!   GET /ws/<сцена>              WebSocket: сцена, последние сообщения чата, затем новые по мере прихода
//!   GET /flow-media/<код>        файл с диска, который стример сам указал в ноде сценария («Медиа», «Звук»)
//!
//! Защита (сервер слушает только loopback, но открытые в браузере сайты тоже могут обращаться
//! к 127.0.0.1, поэтому):
//!   * `Host` должен быть `127.0.0.1:порт` или `localhost:порт` (защита от DNS-rebinding);
//!   * запросы с `Sec-Fetch-Site: cross-site` (то есть с чужого сайта) отклоняются;
//!   * у WebSocket `Origin`, если он есть, должен быть наш же адрес;
//!   * с диска читаются ТОЛЬКО файлы, которые стример указал в сохранённых сценариях (по коду, а не по пути из адреса),
//!     с разрешёнными расширениями и не больше 100 МБ; остальное вшито в программу, а путь `..` отвергается;
//!   * ограничены число одновременных соединений, размер и время чтения запроса.
//!
//! Модуль не зависит от Tauri: сообщения и сцены ему передаёт `Hub` (hub.rs).
mod assets;
mod http;
pub mod hub;
mod info;
pub mod scene;
pub(crate) mod ws;

pub use info::ServerInfo;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use http::{Request, Response};
use hub::{Event, Hub, Scene};

pub const PORT_FIRST: u16 = 47800;
pub const PORT_LAST: u16 = 47810;

/// Сколько соединений обслуживается одновременно (страницы оверлея держат своё открытым).
const MAX_CONNECTIONS: usize = 32;
/// На чтение запроса даётся не больше этого времени.
const REQUEST_TIME: Duration = Duration::from_secs(5);
const WRITE_TIME: Duration = Duration::from_secs(5);
/// Как часто проверяем, что страница жива (ping), когда сообщений нет. Это единственное,
/// что просыпается в простое.
const PING_EVERY: Duration = Duration::from_secs(15);

/// Работающий сервер: порт, флаг остановки и поток, который принимает соединения.
pub struct ServerHandle {
    pub port: u16,
    stop: Arc<AtomicBool>,
    hub: Arc<Hub>,
    live: Arc<AtomicUsize>,
    pending: Pending,
    thread: Option<JoinHandle<()>>,
}

/// Соединения, которые ещё не прислали запрос. Остановка закрывает их сама, не дожидаясь,
/// пока клиент заговорит или истечёт время ожидания.
type Pending = Arc<Mutex<HashMap<u64, TcpStream>>>;

/// Сервер вместе с описанием для интерфейса.
pub struct ServerRuntime {
    pub handle: Option<ServerHandle>,
    pub info: ServerInfo,
}

/// Подбирает и занимает порт: сначала `preferred` (прошлый порт), потом весь диапазон по порядку.
pub fn pick_and_bind(preferred: Option<u16>) -> Result<TcpListener, String> {
    let mut candidates: Vec<u16> = Vec::new();
    if let Some(p) = preferred {
        if (PORT_FIRST..=PORT_LAST).contains(&p) {
            candidates.push(p);
        }
    }
    for p in PORT_FIRST..=PORT_LAST {
        if !candidates.contains(&p) {
            candidates.push(p);
        }
    }
    for p in candidates {
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, p)) {
            return Ok(listener);
        }
    }
    Err(format!(
        "Не удалось запустить сервер для OBS: все порты {}–{} заняты другими программами.",
        PORT_FIRST, PORT_LAST
    ))
}

/// Всё, что нужно обработчику соединения.
struct Ctx {
    port: u16,
    hub: Arc<Hub>,
    stop: Arc<AtomicBool>,
    live: Arc<AtomicUsize>,
    pending: Pending,
    next_id: AtomicU64,
}

impl Ctx {
    fn forget(&self, id: u64) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }
}

/// Счётчик живых соединений: уменьшается сам, когда поток соединения заканчивается.
struct ConnGuard {
    ctx: Arc<Ctx>,
    id: u64,
}
impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.ctx.forget(self.id);
        self.ctx.live.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ServerHandle {
    /// Запускает поток, принимающий соединения на уже занятом порту.
    pub fn spawn(listener: TcpListener, hub: Arc<Hub>) -> Result<ServerHandle, String> {
        let port = listener
            .local_addr()
            .map_err(|e| format!("Не удалось узнать порт сервера: {}", e))?
            .port();
        let stop = Arc::new(AtomicBool::new(false));
        let live = Arc::new(AtomicUsize::new(0));
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let ctx = Arc::new(Ctx {
            port,
            hub: Arc::clone(&hub),
            stop: Arc::clone(&stop),
            live: Arc::clone(&live),
            pending: Arc::clone(&pending),
            next_id: AtomicU64::new(1),
        });
        let thread = thread::Builder::new()
            .name("streamassist-http".to_string())
            .spawn(move || run(listener, ctx))
            .map_err(|e| format!("Не удалось запустить поток сервера: {}", e))?;
        Ok(ServerHandle {
            port,
            stop,
            hub,
            live,
            pending,
            thread: Some(thread),
        })
    }

    /// Останавливает сервер: страницы отключаются, поток приёма и потоки соединений завершаются.
    /// Безопасно вызывать повторно.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.hub.close();
        // Поток стоит на accept() и без опросов по таймеру сам не проснётся —
        // будим его одним коротким соединением к самому себе.
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(500));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // Соединения, которые так и не прислали запрос, закрываем — их потоки сразу проснутся.
        let waiting: Vec<TcpStream> = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .map(|(_, s)| s)
            .collect();
        for s in waiting {
            let _ = s.shutdown(Shutdown::Both);
        }
        // Остальные заканчиваются сами: страницы оверлея — потому что шина закрыта.
        for _ in 0..300 {
            if self.live.load(Ordering::SeqCst) == 0 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn run(listener: TcpListener, ctx: Arc<Ctx>) {
    for incoming in listener.incoming() {
        if ctx.stop.load(Ordering::SeqCst) {
            break;
        }
        let mut stream = match incoming {
            Ok(s) => s,
            Err(_) => continue,
        };
        if ctx.live.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
            reply(
                &mut stream,
                &Response::text(
                    503,
                    "Слишком много подключений. Закройте лишние источники и повторите.",
                ),
            );
            continue;
        }
        let id = ctx.next_id.fetch_add(1, Ordering::SeqCst);
        if let Ok(copy) = stream.try_clone() {
            ctx.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id, copy);
        }
        ctx.live.fetch_add(1, Ordering::SeqCst);
        let guard = ConnGuard {
            ctx: Arc::clone(&ctx),
            id,
        };
        let ctx2 = Arc::clone(&ctx);
        let spawned = thread::Builder::new()
            .name("streamassist-conn".to_string())
            .spawn(move || {
                let _guard = guard;
                handle(stream, &ctx2, id);
            });
        // не удалось создать поток — замыкание вместе с `guard` уже удалено, счётчик не потеряется
        let _ = spawned;
    }
}

fn reply(stream: &mut TcpStream, r: &Response) {
    let _ = stream.set_write_timeout(Some(WRITE_TIME));
    let _ = http::write_response(stream, r);
    let _ = stream.shutdown(Shutdown::Both);
}

/// Самый большой файл, который отдаём странице (видео для показа): читается целиком, поэтому предел есть.
const MEDIA_MAX_BYTES: u64 = 100 * 1024 * 1024;

/// Тип содержимого по расширению. `None` — такой файл не отдаём никогда (svg, html и прочее).
fn media_type(path: &str) -> Option<&'static str> {
    let ext = path.rsplit('.').next()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        _ => return None,
    })
}

/// `/flow-media/<код>`: файл, который стример указал в сценарии. Код выдаёт `Hub::media_register`, путь из адреса не берётся.
fn flow_media(stream: &mut TcpStream, ctx: &Ctx, code: &str) {
    if code.is_empty() || code.len() > 12 || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return reply(stream, &Response::text(404, "Файл не найден."));
    }
    let Some(path) = ctx.hub.media_path(code) else {
        return reply(stream, &Response::text(404, "Файл не найден."));
    };
    let Some(kind) = media_type(&path) else {
        return reply(stream, &Response::text(403, "Такой тип файла не отдаётся."));
    };
    match std::fs::metadata(&path) {
        Ok(m) if m.is_file() && m.len() <= MEDIA_MAX_BYTES => {}
        Ok(m) if m.is_file() => return reply(stream, &Response::text(403, "Файл больше 100 МБ.")),
        _ => {
            return reply(
                stream,
                &Response::text(404, "Файл не найден: его переместили или удалили."),
            )
        }
    }
    match std::fs::read(&path) {
        Ok(bytes) => reply(stream, &Response::bytes(kind, bytes)),
        Err(_) => reply(stream, &Response::text(404, "Файл не удалось прочитать.")),
    }
}

fn csp(port: u16) -> String {
    format!(
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' https: data:; media-src 'self' https:; \
         connect-src ws://127.0.0.1:{p} ws://localhost:{p}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        p = port
    )
}

/// Сцена по ссылке или `None`.
fn find<'a>(scenes: &'a [Scene], slug: &str) -> Option<&'a Scene> {
    scenes.iter().find(|s| s.slug == slug)
}

/// JSON сцены для страницы или `null`, если такой сцены нет.
fn scene_json(scenes: &[Scene], slug: &str) -> String {
    find(scenes, slug)
        .map(|s| s.json.clone())
        .unwrap_or_else(|| "null".to_string())
}

fn handle(mut stream: TcpStream, ctx: &Ctx, id: u64) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(REQUEST_TIME));
    let _ = stream.set_write_timeout(Some(WRITE_TIME));
    let read = http::read_request(&mut stream, REQUEST_TIME);
    ctx.forget(id); // запрос получен (или не получен) — остановка этому соединению больше не мешает
    let req = match read {
        Ok(r) => r,
        Err(http::ReadError::Closed) => return, // например, «будильник» при остановке
        Err(http::ReadError::TooLarge) => {
            return reply(&mut stream, &Response::text(431, "Слишком длинный запрос."))
        }
        Err(http::ReadError::Slow) => return, // клиент молчит — просто закрываем
        Err(http::ReadError::Malformed) => {
            return reply(&mut stream, &Response::text(400, "Непонятный запрос."))
        }
    };
    if ctx.stop.load(Ordering::SeqCst) {
        return;
    }
    if req.method != "GET" {
        return reply(
            &mut stream,
            &Response::text(405, "Разрешён только GET.").with("Allow", "GET"),
        );
    }
    match req.header("host") {
        Some(h) if http::host_ok(h, ctx.port) => {}
        _ => {
            return reply(
                &mut stream,
                &Response::text(403, "Недопустимый адрес (Host)."),
            )
        }
    }
    if req
        .header("sec-fetch-site")
        .map(|v| v.eq_ignore_ascii_case("cross-site"))
        .unwrap_or(false)
    {
        return reply(
            &mut stream,
            &Response::text(403, "Запросы с других сайтов не принимаются."),
        );
    }
    let (raw_path, _query) = http::split_target(&req.target);
    let path = match http::decode_path(raw_path) {
        Some(p) => p,
        None => return reply(&mut stream, &Response::text(400, "Недопустимый путь.")),
    };

    if path == "/" {
        return reply(
            &mut stream,
            &Response::text(
                200,
                "Live Assist: сервер для OBS работает.\nСсылка для каждой сцены — в программе: «Оверлей» → «Копировать ссылку».",
            ),
        );
    }
    if path == "/favicon.ico" {
        return reply(&mut stream, &Response::empty(204));
    }
    if let Some(name) = path.strip_prefix("/overlay-assets/") {
        return match assets::script(name) {
            Some(src) => reply(&mut stream, &Response::js(src)),
            None => reply(&mut stream, &Response::text(404, "Файл не найден.")),
        };
    }
    if let Some(code) = path.strip_prefix("/flow-media/") {
        return flow_media(&mut stream, ctx, code);
    }
    if let Some(rest) = path.strip_prefix("/overlay/") {
        let slug = rest.trim_end_matches('/');
        if !scene::slug_ok(slug) {
            return reply(
                &mut stream,
                &Response::text(404, "Сцена не найдена: проверьте ссылку."),
            );
        }
        // Пока программа не передала ни одной сцены (она только запускается), страницу отдаём:
        // OBS сам не перезагружает страницу с ошибкой, а страница подождёт сцену по WebSocket.
        let scenes = ctx.hub.scenes();
        if !scenes.is_empty() && find(&scenes, slug).is_none() {
            return reply(
                &mut stream,
                &Response::text(
                    404,
                    "Такой сцены нет. Скопируйте ссылку заново: «Оверлей» → «Копировать ссылку».",
                ),
            );
        }
        return reply(
            &mut stream,
            &Response::html(assets::OVERLAY_HTML, csp(ctx.port)),
        );
    }
    if let Some(rest) = path.strip_prefix("/ws/") {
        let slug = rest.trim_end_matches('/');
        if !scene::slug_ok(slug) {
            return reply(&mut stream, &Response::text(404, "Сцена не найдена."));
        }
        return websocket(stream, &req, ctx, slug);
    }
    reply(&mut stream, &Response::text(404, "Не найдено."));
}

fn websocket(mut stream: TcpStream, req: &Request, ctx: &Ctx, slug: &str) {
    let upgrade = req
        .header("upgrade")
        .map(|v| v.eq_ignore_ascii_case("websocket"))
        .unwrap_or(false);
    let conn_ok = req
        .header("connection")
        .map(|v| {
            v.split(',')
                .any(|t| t.trim().eq_ignore_ascii_case("upgrade"))
        })
        .unwrap_or(false);
    let key = req.header("sec-websocket-key").unwrap_or("");
    if !upgrade || !conn_ok || req.header("sec-websocket-version") != Some("13") || !ws::key_ok(key)
    {
        return reply(
            &mut stream,
            &Response::text(400, "Это адрес для WebSocket."),
        );
    }
    // Браузер всегда присылает Origin страницы, которая открывает соединение. Чужая страница
    // здесь не пройдёт, иначе любой сайт мог бы читать ваш чат через 127.0.0.1.
    if let Some(origin) = req.header("origin") {
        if !http::origin_ok(origin, ctx.port) {
            return reply(
                &mut stream,
                &Response::text(403, "Подключение с другого сайта не принимается."),
            );
        }
    }
    let sub = match ctx.hub.subscribe() {
        Some(s) => s,
        None => return reply(&mut stream, &Response::text(503, "Программа закрывается.")),
    };
    // «Браузерный источник» OBS сам добавляет `?obs=1`: звук из сценариев играет он, а не случайная вкладка (см. `Hub::publish_fx_audio`).
    if http::split_target(&req.target)
        .1
        .split('&')
        .any(|p| p == "obs=1")
    {
        ctx.hub.mark_obs(sub.id());
    }
    let accept = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        ws::accept_key(key)
    );
    if stream.write_all(accept.as_bytes()).is_err() {
        return;
    }
    // Для WebSocket нельзя трактовать таймаут чтения как закрытие страницы.
    // На Windows сокет может вернуть TimedOut/WouldBlock даже после сброса таймаута;
    // читатель ниже опрашивает его раз в секунду и продолжает ждать.
    let writer = match stream.try_clone() {
        Ok(w) => Arc::new(Mutex::new(w)),
        Err(_) => return,
    };

    // Читатель: сидит на чтении сокета и сразу замечает, что страницу закрыли (OBS убрал источник,
    // вкладка закрыта). Тогда он отписывает страницу от шины — поток записи просыпается и заканчивается,
    // а счётчик «источников в OBS» обновляется сразу, а не через 15 секунд.
    let reader = {
        let hub = Arc::clone(&ctx.hub);
        let id = sub.id();
        let writer = Arc::clone(&writer);
        thread::Builder::new()
            .name("streamassist-ws-read".to_string())
            .spawn(move || {
                let mut stream = stream;
                // Таймаут здесь нужен только для периодического пробуждения. Сам по себе он
                // не означает, что OBS закрыл источник. Это особенно важно на Windows.
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let mut frames = ws::FrameReader::new();
                let mut buf = [0u8; 1024];
                'read: loop {
                    match stream.read(&mut buf) {
                        Ok(0) => break,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::TimedOut
                                || e.kind() == std::io::ErrorKind::WouldBlock =>
                        {
                            continue
                        }
                        Err(_) => break,
                        Ok(n) => {
                            for item in frames.feed(&buf[..n]) {
                                match item {
                                    ws::Incoming::Close => break 'read,
                                    ws::Incoming::Ping(p) => {
                                        if send_shared(&writer, &ws::pong_frame(&p)).is_err() {
                                            break 'read;
                                        }
                                    }
                                    ws::Incoming::Other => {}
                                }
                            }
                        }
                    }
                }
                hub.kick(id);
            })
    };
    let reader = match reader {
        Ok(r) => r,
        Err(_) => return,
    };

    let mut last = scene_json(&sub.snapshot.scenes, slug);
    let hello = format!(
        "{{\"t\":\"hello\",\"scene\":{},\"messages\":[{}]}}",
        last,
        sub.snapshot
            .recent
            .iter()
            .map(|m| m.as_ref())
            .collect::<Vec<&str>>()
            .join(",")
    );
    // Оверлей уже скрыт — страница узнаёт об этом сразу после «hello».
    let hidden_now = sub.snapshot.hidden;
    let hello_ok = send_shared(&writer, &ws::text_frame(&hello)).is_ok()
        && (!hidden_now || send_shared(&writer, &ws::text_frame("{\"t\":\"hidden\",\"v\":true}")).is_ok())
        // что играет сейчас — сразу после «hello», чтобы только что открытая страница не ждала смены трека
        && ctx
            .hub
            .music()
            .map_or(true, |m| send_shared(&writer, &ws::text_frame(&format!("{{\"t\":\"music\",\"s\":{}}}", m))).is_ok())
        // активная цель сбора — тоже сразу: полоса не должна ждать следующего доната
        && ctx
            .hub
            .goal()
            .map_or(true, |g| send_shared(&writer, &ws::text_frame(&format!("{{\"t\":\"goal\",\"g\":{}}}", g))).is_ok())
        // зрители и время эфира — тоже сразу, счётчик не должен ждать следующего опроса
        && ctx
            .hub
            .viewers()
            .map_or(true, |v| send_shared(&writer, &ws::text_frame(&format!("{{\"t\":\"viewers\",\"v\":{}}}", v))).is_ok())
        // аукцион и колесо — тоже сразу
        && ctx
            .hub
            .inter()
            .map_or(true, |i| send_shared(&writer, &ws::text_frame(&format!("{{\"t\":\"inter\",\"s\":{}}}", i))).is_ok());
    if hello_ok {
        loop {
            let out: Option<Vec<u8>> = match sub.rx.recv_timeout(PING_EVERY) {
                Ok(Event::Chat(m)) => {
                    Some(ws::text_frame(&format!("{{\"t\":\"msg\",\"m\":{}}}", m)))
                }
                Ok(Event::Alert(a)) => {
                    Some(ws::text_frame(&format!("{{\"t\":\"alert\",\"a\":{}}}", a)))
                }
                Ok(Event::Fx(a)) => Some(ws::text_frame(&format!("{{\"t\":\"fx\",\"a\":{}}}", a))),
                Ok(Event::Hidden(v)) => {
                    Some(ws::text_frame(&format!("{{\"t\":\"hidden\",\"v\":{}}}", v)))
                }
                // «Музыка изменилась»: берём самое свежее состояние (если их накопилось несколько, лишние пропускаются)
                Ok(Event::Music) => ctx
                    .hub
                    .music()
                    .map(|m| ws::text_frame(&format!("{{\"t\":\"music\",\"s\":{}}}", m))),
                // «Цель изменилась»: берём самую свежую (если их накопилось несколько, лишние пропускаются)
                Ok(Event::Goal) => ctx
                    .hub
                    .goal()
                    .map(|g| ws::text_frame(&format!("{{\"t\":\"goal\",\"g\":{}}}", g))),
                // «Зрители изменились»: берём самое свежее
                Ok(Event::Viewers) => ctx
                    .hub
                    .viewers()
                    .map(|v| ws::text_frame(&format!("{{\"t\":\"viewers\",\"v\":{}}}", v))),
                // «Аукцион или колесо изменились»: берём самое свежее состояние
                Ok(Event::Inter) => ctx
                    .hub
                    .inter()
                    .map(|i| ws::text_frame(&format!("{{\"t\":\"inter\",\"s\":{}}}", i))),
                // уровни визуализатора: в страницу уходит только самое свежее значение
                Ok(Event::Levels) => ctx
                    .hub
                    .levels()
                    .map(|l| ws::text_frame(&format!("{{\"t\":\"lv\",\"b\":{}}}", l))),
                Ok(Event::Scenes) => {
                    let now = scene_json(&ctx.hub.scenes(), slug);
                    if now != last {
                        let frame =
                            ws::text_frame(&format!("{{\"t\":\"scene\",\"scene\":{}}}", now));
                        last = now;
                        Some(frame)
                    } else {
                        None
                    }
                }
                // тишина — проверяем, что страница жива
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Some(ws::ping_frame()),
                // шина закрыта (остановка программы) или страницу отписал читатель
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = send_shared(&writer, &ws::close_frame(1001));
                    break;
                }
            };
            if let Some(bytes) = out {
                if send_shared(&writer, &bytes).is_err() {
                    break;
                }
            }
        }
    }
    // Закрываем сокет — читатель просыпается и заканчивается.
    if let Ok(w) = writer.lock() {
        let _ = w.shutdown(Shutdown::Both);
    }
    let _ = reader.join();
}

fn send_shared(stream: &Mutex<TcpStream>, bytes: &[u8]) -> std::io::Result<()> {
    let mut s = stream.lock().unwrap_or_else(|e| e.into_inner());
    s.write_all(bytes)?;
    s.flush()
}

/// Сервер намеренно не запущен (безопасный режим или выключен пользователем).
pub fn stopped(message: &str) -> ServerRuntime {
    ServerRuntime {
        info: ServerInfo {
            status: "error",
            port: None,
            address: None,
            message: Some(message.to_string()),
            port_changed: false,
        },
        handle: None,
    }
}

/// Запускает сервер и описывает результат для интерфейса. Не паникует: при неудаче
/// возвращает `status: "error"` с понятным текстом, а программа всё равно открывается.
pub fn start(saved_port: Option<u16>, hub: Arc<Hub>) -> ServerRuntime {
    let preferred = saved_port.filter(|p| (PORT_FIRST..=PORT_LAST).contains(p));
    let started = pick_and_bind(preferred).and_then(|l| ServerHandle::spawn(l, hub));
    match started {
        Ok(handle) => {
            let port = handle.port;
            let changed = preferred.map_or(false, |p| p != port);
            let message = if changed {
                Some(format!(
                    "Порт сервера изменился с {} на {} (прежний занят). Обновите ссылку в OBS.",
                    preferred.unwrap_or(0),
                    port
                ))
            } else {
                None
            };
            ServerRuntime {
                info: ServerInfo {
                    status: "ok",
                    port: Some(port),
                    address: Some(format!("127.0.0.1:{}", port)),
                    message,
                    port_changed: changed,
                },
                handle: Some(handle),
            }
        }
        Err(message) => ServerRuntime {
            handle: None,
            info: ServerInfo {
                status: "error",
                port: None,
                address: None,
                message: Some(message),
                port_changed: false,
            },
        },
    }
}

#[cfg(test)]
mod tests;
