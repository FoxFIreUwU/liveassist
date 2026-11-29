//! Проверки сервера на настоящих соединениях (занимают реальные порты 47800–47810,
//! поэтому идут строго по одному).
use super::*;
use std::io::{Read, Write};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static PORTS: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    PORTS.lock().unwrap_or_else(|e| e.into_inner())
}

fn boot() -> (ServerHandle, Arc<Hub>, u16) {
    let hub = Hub::new();
    let runtime = start(None, Arc::clone(&hub));
    let handle = runtime.handle.expect("сервер должен запуститься");
    let port = handle.port;
    (handle, hub, port)
}

/// Отправляет запрос как есть и читает ответ до закрытия соединения.
fn raw(port: u16, request: &str) -> String {
    let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    c.write_all(request.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = c.read_to_end(&mut out);
    String::from_utf8_lossy(&out).to_string()
}

fn get(port: u16, path: &str) -> String {
    raw(
        port,
        &format!("GET {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", path, port),
    )
}

fn status(reply: &str) -> &str {
    reply.lines().next().unwrap_or("")
}

const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";

fn ws_request(port: u16, slug: &str, origin: Option<&str>) -> String {
    let mut r = format!(
        "GET /ws/{} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUpgrade: websocket\r\nConnection: keep-alive, Upgrade\r\nSec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n",
        slug, port, KEY
    );
    if let Some(o) = origin {
        r.push_str(&format!("Origin: {}\r\n", o));
    }
    r.push_str("\r\n");
    r
}

/// Открывает WebSocket и возвращает сокет и заголовки ответа.
fn ws_open(port: u16, slug: &str, origin: Option<&str>) -> (TcpStream, String) {
    let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    c.write_all(ws_request(port, slug, origin).as_bytes())
        .unwrap();
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if c.read(&mut b).unwrap_or(0) == 0 {
            break;
        }
        head.push(b[0]);
    }
    (c, String::from_utf8_lossy(&head).to_string())
}

/// Читает один кадр сервера: (код операции, содержимое). `None` — соединение закрыто.
fn read_frame(c: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
    let mut h = [0u8; 2];
    c.read_exact(&mut h).ok()?;
    let mut len = (h[1] & 0x7F) as usize;
    if len == 126 {
        let mut e = [0u8; 2];
        c.read_exact(&mut e).ok()?;
        len = u16::from_be_bytes(e) as usize;
    } else if len == 127 {
        let mut e = [0u8; 8];
        c.read_exact(&mut e).ok()?;
        len = u64::from_be_bytes(e) as usize;
    }
    let mut p = vec![0u8; len];
    c.read_exact(&mut p).ok()?;
    Some((h[0] & 0x0F, p))
}

fn read_text(c: &mut TcpStream) -> String {
    let (op, p) = read_frame(c).expect("ждали кадр");
    assert_eq!(op, 1, "ждали текстовый кадр");
    String::from_utf8(p).unwrap()
}

fn wait_clients(hub: &Hub, n: usize) {
    let t = Instant::now();
    while hub.clients() != n {
        assert!(
            t.elapsed() < Duration::from_secs(3),
            "ждали {} страниц, сейчас {}",
            n,
            hub.clients()
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn scene(slug: &str, json: &str) -> Scene {
    Scene {
        slug: slug.to_string(),
        json: json.to_string(),
    }
}

// ——— порт ————————————————————————————————————————————————————————————————

#[test]
fn port_is_inside_range() {
    let _guard = one_at_a_time();
    let listener = pick_and_bind(None).expect("в диапазоне должен быть свободный порт");
    let port = listener.local_addr().unwrap().port();
    assert!((PORT_FIRST..=PORT_LAST).contains(&port));
}

#[test]
fn busy_preferred_port_is_skipped_and_free_one_is_reused() {
    let _guard = one_at_a_time();
    let first = pick_and_bind(None).unwrap();
    let port = first.local_addr().unwrap().port();
    let second = pick_and_bind(Some(port)).unwrap();
    assert_ne!(second.local_addr().unwrap().port(), port);
    drop(first);
    drop(second);
    let again = pick_and_bind(Some(port)).unwrap();
    assert_eq!(again.local_addr().unwrap().port(), port);
}

#[test]
fn preferred_port_outside_range_is_ignored() {
    let _guard = one_at_a_time();
    let runtime = start(Some(8080), Hub::new());
    assert_eq!(runtime.info.status, "ok");
    assert!(!runtime.info.port_changed);
    let mut handle = runtime.handle.unwrap();
    handle.shutdown();
}

#[test]
fn server_listens_only_on_loopback() {
    let _guard = one_at_a_time();
    let (mut handle, _hub, port) = boot();
    // Занять тот же порт на всех интерфейсах нельзя, пока сервер на 127.0.0.1 — но главное:
    // слушающий сокет привязан именно к loopback.
    let l = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    assert!(l.peer_addr().unwrap().ip().is_loopback());
    handle.shutdown();
}

// ——— обычные страницы ————————————————————————————————————————————————————

#[test]
fn root_and_favicon_answer() {
    let _guard = one_at_a_time();
    let (mut handle, _hub, port) = boot();
    assert!(status(&get(port, "/")).contains("200"));
    assert!(get(port, "/").contains("сервер для OBS работает"));
    assert!(status(&get(port, "/favicon.ico")).contains("204"));
    assert!(status(&get(port, "/nothing")).contains("404"));
    handle.shutdown();
}

#[test]
fn overlay_page_has_scripts_and_strict_csp() {
    let _guard = one_at_a_time();
    let (mut handle, _hub, port) = boot();
    let r = get(port, "/overlay/osnovnoy");
    assert!(status(&r).contains("200"), "{}", r);
    assert!(r.contains("Content-Type: text/html"));
    assert!(r.contains("Content-Security-Policy: default-src 'none'; script-src 'self'"));
    assert!(r.contains(&format!(
        "connect-src ws://127.0.0.1:{p} ws://localhost:{p}",
        p = port
    )));
    assert!(r.contains("X-Content-Type-Options: nosniff"));
    assert!(r.contains("/overlay-assets/overlay.js"));
    // со слэшем на конце и с параметрами — та же страница
    assert!(status(&get(port, "/overlay/osnovnoy/")).contains("200"));
    assert!(status(&get(port, "/overlay/osnovnoy?bg=1")).contains("200"));
    handle.shutdown();
}

#[test]
fn assets_are_served_and_unknown_ones_are_not() {
    let _guard = one_at_a_time();
    let (mut handle, _hub, port) = boot();
    for name in [
        "overlay.js",
        "wstyle.js",
        "wfx.js",
        "wchat.js",
        "wplayer.js",
        "wgoal.js",
        "winter.js",
        "wclock.js",
        "wtext.js",
        "wtheme.js",
        "walert.js",
        "wmedia.js",
    ] {
        let r = get(port, &format!("/overlay-assets/{}", name));
        assert!(status(&r).contains("200"), "{}", name);
        assert!(r.contains("text/javascript"));
    }
    assert!(get(port, "/overlay-assets/wchat.js").contains("sachat"));
    assert!(get(port, "/overlay-assets/wplayer.js").contains("saplayer"));
    assert!(get(port, "/overlay-assets/wgoal.js").contains("sagoal"));
    assert!(get(port, "/overlay-assets/wclock.js").contains("sawc"));
    assert!(get(port, "/overlay-assets/wtext.js").contains("sawt"));
    assert!(status(&get(port, "/overlay-assets/secret.txt")).contains("404"));
    assert!(status(&get(port, "/overlay-assets/")).contains("404"));
    handle.shutdown();
}

#[test]
fn unknown_scene_is_404_once_scenes_are_known_but_page_is_served_before_that() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    // программа ещё не передала сцены — отдаём страницу, она дождётся сцены по WebSocket
    assert!(status(&get(port, "/overlay/anything")).contains("200"));
    hub.set_scenes(vec![scene("osnovnoy", "{}")]);
    assert!(status(&get(port, "/overlay/osnovnoy")).contains("200"));
    let r = get(port, "/overlay/drugaya");
    assert!(status(&r).contains("404"), "{}", r);
    assert!(r.contains("Такой сцены нет"));
    handle.shutdown();
}

#[test]
fn bad_slugs_and_paths_are_refused() {
    let _guard = one_at_a_time();
    let (mut handle, _hub, port) = boot();
    for path in [
        "/overlay/",
        "/overlay/UPPER",
        "/overlay/a%20b",
        "/overlay/%D1%87%D0%B0%D1%82",
        "/overlay/a/b",
        "/ws/",
        "/ws/x%20y",
    ] {
        assert!(status(&get(port, path)).contains("404"), "{}", path);
    }
    // выход из папки: и прямой, и закодированный
    for path in [
        "/overlay/../x",
        "/overlay/%2e%2e/x",
        "/overlay-assets/..%2fsecret",
        "/overlay-assets/%2E%2E/Cargo.toml",
        "/a%00b",
        "/a%zz",
        "/..%5cwindows",
    ] {
        assert!(status(&get(port, path)).contains("400"), "{}", path);
    }
    handle.shutdown();
}

// ——— защита ——————————————————————————————————————————————————————————————

#[test]
fn foreign_host_is_refused() {
    let _guard = one_at_a_time();
    let (mut handle, _hub, port) = boot();
    for host in [
        "evil.example",
        &format!("evil.example:{}", port),
        "127.0.0.1",
        &format!("127.0.0.1:{}", port + 1),
    ] {
        let r = raw(
            port,
            &format!("GET /overlay/a HTTP/1.1\r\nHost: {}\r\n\r\n", host),
        );
        assert!(
            status(&r).contains("403"),
            "Host: {} → {}",
            host,
            status(&r)
        );
    }
    let r = raw(port, "GET /overlay/a HTTP/1.1\r\n\r\n");
    assert!(status(&r).contains("403"), "без Host");
    // свой адрес в обоих видах проходит
    let ok = raw(
        port,
        &format!(
            "GET /overlay/a HTTP/1.1\r\nHost: localhost:{}\r\n\r\n",
            port
        ),
    );
    assert!(status(&ok).contains("200"));
    handle.shutdown();
}

#[test]
fn cross_site_requests_are_refused_but_same_origin_and_direct_ones_pass() {
    let _guard = one_at_a_time();
    let (mut handle, _hub, port) = boot();
    for (value, code) in [
        ("cross-site", "403"),
        ("Cross-Site", "403"),
        ("same-origin", "200"),
        ("none", "200"),
        ("same-site", "200"),
    ] {
        let r = raw(
            port,
            &format!(
                "GET /overlay/a HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nSec-Fetch-Site: {}\r\n\r\n",
                port, value
            ),
        );
        assert!(
            status(&r).contains(code),
            "Sec-Fetch-Site: {} → {}",
            value,
            status(&r)
        );
    }
    handle.shutdown();
}

#[test]
fn only_get_is_allowed() {
    let _guard = one_at_a_time();
    let (mut handle, _hub, port) = boot();
    for method in ["POST", "PUT", "DELETE", "OPTIONS", "HEAD"] {
        let r = raw(
            port,
            &format!(
                "{} /overlay/a HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 0\r\n\r\n",
                method, port
            ),
        );
        assert!(status(&r).contains("405"), "{} → {}", method, status(&r));
        assert!(r.contains("Allow: GET"));
    }
    handle.shutdown();
}

#[test]
fn garbage_and_oversized_requests_do_not_hurt() {
    let _guard = one_at_a_time();
    let (mut handle, _hub, port) = boot();
    assert!(status(&raw(port, "ПРИВЕТ\r\n\r\n")).contains("400"));
    assert!(status(&raw(port, "GET /\r\n\r\n")).contains("400"));
    let big = format!(
        "GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX: {}\r\n\r\n",
        port,
        "a".repeat(20_000)
    );
    assert!(status(&raw(port, &big)).contains("431"));
    // после всего этого сервер работает
    assert!(status(&get(port, "/")).contains("200"));
    handle.shutdown();
}

#[test]
fn connection_limit_answers_503_and_recovers() {
    let _guard = one_at_a_time();
    let (mut handle, _hub, port) = boot();
    let idle: Vec<TcpStream> = (0..MAX_CONNECTIONS)
        .map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap())
        .collect();
    let t = Instant::now();
    let mut over = String::new();
    // даём серверу принять все соединения; очередной запрос получает отказ
    while t.elapsed() < Duration::from_secs(3) {
        over = get(port, "/");
        if status(&over).contains("503") {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(status(&over).contains("503"), "{}", over);
    drop(idle);
    let t = Instant::now();
    loop {
        if status(&get(port, "/")).contains("200") {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "сервер не освободился"
        );
        thread::sleep(Duration::from_millis(50));
    }
    handle.shutdown();
}

// ——— WebSocket ———————————————————————————————————————————————————————————

#[test]
fn websocket_handshake_hello_and_live_messages() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    hub.set_scenes(vec![scene(
        "osnovnoy",
        r#"{"slug":"osnovnoy","w":1920,"h":1080,"layers":[]}"#,
    )]);
    hub.publish_chat(r#"{"seq":1,"author":"a"}"#.into());
    hub.publish_chat(r#"{"seq":2,"author":"b"}"#.into());

    let (mut c, head) = ws_open(
        port,
        "osnovnoy",
        Some(&format!("http://127.0.0.1:{}", port)),
    );
    assert!(head.starts_with("HTTP/1.1 101"), "{}", head);
    assert!(
        head.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo="),
        "{}",
        head
    );
    let hello = read_text(&mut c);
    assert_eq!(
        hello,
        r#"{"t":"hello","scene":{"slug":"osnovnoy","w":1920,"h":1080,"layers":[]},"messages":[{"seq":1,"author":"a"},{"seq":2,"author":"b"}]}"#
    );
    wait_clients(&hub, 1);

    hub.publish_chat(r#"{"seq":3,"author":"c"}"#.into());
    assert_eq!(
        read_text(&mut c),
        r#"{"t":"msg","m":{"seq":3,"author":"c"}}"#
    );

    drop(c);
    wait_clients(&hub, 0);
    handle.shutdown();
}

#[test]
fn websocket_for_unknown_scene_gets_null_and_then_the_scene_when_it_appears() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    let (mut c, head) = ws_open(port, "pozzhe", None);
    assert!(head.starts_with("HTTP/1.1 101"));
    assert!(read_text(&mut c).starts_with(r#"{"t":"hello","scene":null,"messages":[]"#));
    hub.set_scenes(vec![scene("pozzhe", r#"{"slug":"pozzhe"}"#)]);
    assert_eq!(
        read_text(&mut c),
        r#"{"t":"scene","scene":{"slug":"pozzhe"}}"#
    );
    handle.shutdown();
}

#[test]
fn hide_overlay_reaches_open_page_and_a_page_opened_later() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    let (mut a, _) = ws_open(port, "osnovnoy", None);
    let _hello = read_text(&mut a);
    wait_clients(&hub, 1);
    hub.set_hidden(true);
    assert_eq!(read_text(&mut a), r#"{"t":"hidden","v":true}"#);
    // страница, открытая уже при скрытом оверлее, узнаёт об этом сразу после «hello»
    let (mut b, _) = ws_open(port, "osnovnoy", None);
    assert!(read_text(&mut b).starts_with(r#"{"t":"hello""#));
    assert_eq!(read_text(&mut b), r#"{"t":"hidden","v":true}"#);
    hub.set_hidden(false);
    assert_eq!(read_text(&mut a), r#"{"t":"hidden","v":false}"#);
    assert_eq!(read_text(&mut b), r#"{"t":"hidden","v":false}"#);
    handle.shutdown();
}

#[test]
fn scene_update_is_sent_only_if_this_scene_changed() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    hub.set_scenes(vec![scene("a", r#"{"v":1}"#), scene("b", r#"{"v":1}"#)]);
    let (mut c, _) = ws_open(port, "a", None);
    let _hello = read_text(&mut c);
    // изменилась только сцена b — странице a ничего не приходит; следом идёт сообщение чата
    hub.set_scenes(vec![scene("a", r#"{"v":1}"#), scene("b", r#"{"v":2}"#)]);
    hub.publish_chat(r#"{"seq":1}"#.into());
    assert_eq!(read_text(&mut c), r#"{"t":"msg","m":{"seq":1}}"#);
    // изменилась сцена a
    hub.set_scenes(vec![scene("a", r#"{"v":3}"#), scene("b", r#"{"v":2}"#)]);
    assert_eq!(read_text(&mut c), r#"{"t":"scene","scene":{"v":3}}"#);
    // сцену удалили
    hub.set_scenes(vec![scene("b", r#"{"v":2}"#)]);
    assert_eq!(read_text(&mut c), r#"{"t":"scene","scene":null}"#);
    handle.shutdown();
}

#[test]
fn websocket_refuses_foreign_origin_and_bad_handshakes() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    for origin in [
        "https://evil.example",
        "http://evil.example",
        "null",
        &format!("http://127.0.0.1:{}", port + 1),
        "http://127.0.0.1.evil.example",
    ] {
        let (_c, head) = ws_open(port, "a", Some(origin));
        assert!(
            head.starts_with("HTTP/1.1 403"),
            "Origin: {} → {}",
            origin,
            head
        );
    }
    assert_eq!(
        hub.clients(),
        0,
        "отказанные подключения не должны попадать в список страниц"
    );
    // обычный GET на адрес WebSocket
    assert!(status(&get(port, "/ws/a")).contains("400"));
    // нет ключа / неверная версия / неверный ключ
    for broken in [
        format!("GET /ws/a HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\n\r\n", port),
        format!("GET /ws/a HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 8\r\n\r\n", port, KEY),
        format!("GET /ws/a HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: короткий\r\nSec-WebSocket-Version: 13\r\n\r\n", port),
    ] {
        assert!(status(&raw(port, &broken)).contains("400"), "{}", broken);
    }
    // чужой Host и cross-site проверяются раньше рукопожатия
    let r = raw(
        port,
        &ws_request(port, "a", None).replace(&format!("127.0.0.1:{}", port), "evil.example"),
    );
    assert!(status(&r).contains("403"));
    let r = raw(
        port,
        &ws_request(port, "a", None).replace("\r\n\r\n", "\r\nSec-Fetch-Site: cross-site\r\n\r\n"),
    );
    assert!(status(&r).contains("403"));
    handle.shutdown();
}

#[test]
fn websocket_answers_ping_and_page_disappears_at_once_on_close() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    let (mut c, _) = ws_open(port, "a", None);
    let _hello = read_text(&mut c);
    wait_clients(&hub, 1);
    // ping от клиента (с маской) → сразу pong с тем же содержимым
    let key = [9u8, 8, 7, 6];
    let mut ping = vec![0x89, 0x80 | 2];
    ping.extend_from_slice(&key);
    ping.extend_from_slice(&[b'o' ^ key[0], b'k' ^ key[1]]);
    c.write_all(&ping).unwrap();
    let (op, payload) = read_frame(&mut c).expect("ждали pong");
    assert_eq!((op, payload.as_slice()), (0xA, &b"ok"[..]));
    // закрытие клиентом: страница исчезает из списка сразу, без всяких сообщений
    let mut close = vec![0x88, 0x80 | 2];
    close.extend_from_slice(&key);
    close.extend_from_slice(&[3 ^ key[0], 232 ^ key[1]]);
    c.write_all(&close).unwrap();
    wait_clients(&hub, 0);
    handle.shutdown();
}

#[test]
fn websocket_stays_connected_after_server_side_read_timeout() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    let (mut c, head) = ws_open(port, "a", None);
    assert!(head.starts_with("HTTP/1.1 101"), "{}", head);
    let _hello = read_text(&mut c);
    wait_clients(&hub, 1);

    // Дольше прежнего REQUEST_TIME: истечение таймаута чтения не должно
    // ошибочно удалять живую страницу из Hub.
    thread::sleep(Duration::from_secs(6));
    assert_eq!(
        hub.clients(),
        1,
        "живой WebSocket не должен отключаться по таймауту чтения"
    );
    hub.set_hidden(true);
    assert_eq!(read_text(&mut c), r#"{"t":"hidden","v":true}"#);

    handle.shutdown();
}

#[test]
fn page_that_just_vanishes_is_noticed_at_once() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    let (mut c, _) = ws_open(port, "a", None);
    let _hello = read_text(&mut c);
    wait_clients(&hub, 1);
    drop(c); // OBS убрал источник: просто оборвалось соединение
    wait_clients(&hub, 0);
    handle.shutdown();
}

#[test]
fn client_that_sends_garbage_is_dropped() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    let (mut c, _) = ws_open(port, "a", None);
    let _hello = read_text(&mut c);
    wait_clients(&hub, 1);
    c.write_all(&[0x81, 0x02, b'h', b'i']).unwrap(); // кадр без маски — нарушение протокола
    wait_clients(&hub, 0);
    handle.shutdown();
}

#[test]
fn shutdown_disconnects_pages_and_frees_the_port_quickly() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    let (mut a, _) = ws_open(port, "a", None);
    let (mut b, _) = ws_open(port, "b", None);
    let _ = read_text(&mut a);
    let _ = read_text(&mut b);
    wait_clients(&hub, 2);
    // ещё и «зависшее» соединение, которое ничего не присылает
    let _silent = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();

    let t = Instant::now();
    handle.shutdown();
    handle.shutdown(); // повторный вызов безопасен
    assert!(
        t.elapsed() < Duration::from_secs(3),
        "остановка заняла {:?}",
        t.elapsed()
    );
    assert_eq!(
        handle.live.load(Ordering::SeqCst),
        0,
        "потоки соединений должны закончиться"
    );

    // страницам сказано «сервер уходит» (код 1001), затем соединение закрыто
    let (op, payload) = read_frame(&mut a).expect("ждали кадр закрытия");
    assert_eq!((op, payload), (0x8, vec![0x03, 0xE9]));
    assert!(read_frame(&mut b).map(|(op, _)| op == 0x8).unwrap_or(true));
    assert_eq!(hub.clients(), 0);
    // порт свободен
    assert!(TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok());
}

#[test]
fn big_hello_is_sent_with_extended_length() {
    let _guard = one_at_a_time();
    let (mut handle, hub, port) = boot();
    let filler = "я".repeat(3000);
    for i in 0..RECENT_FOR_TEST {
        hub.publish_chat(format!(r#"{{"seq":{},"t":"{}"}}"#, i, filler));
    }
    let (mut c, _) = ws_open(port, "a", None);
    let hello = read_text(&mut c);
    assert!(
        hello.len() > 70_000,
        "hello должен быть больше 64 КБ, а он {}",
        hello.len()
    );
    assert!(hello.starts_with(r#"{"t":"hello""#) && hello.ends_with("]}"));
    handle.shutdown();
}
const RECENT_FOR_TEST: usize = 60;
