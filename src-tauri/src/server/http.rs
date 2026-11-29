//! Минимальный HTTP/1.1 для локального сервера: разбор запроса, проверки безопасности, ответы.
//! Только GET, одно соединение — один запрос (`Connection: close`).
use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

/// Заголовки запроса длиннее — отказ (оверлею нужны сотни байт).
pub const MAX_HEAD: usize = 16 * 1024;
const MAX_HEADERS: usize = 64;

#[derive(Debug, PartialEq)]
pub enum ReadError {
    /// Клиент закрыл соединение, ничего не прислав.
    Closed,
    /// Не уложился во время или сокет вернул ошибку.
    Slow,
    TooLarge,
    Malformed,
}

#[derive(Debug)]
pub struct Request {
    pub method: String,
    /// Путь с запросом, как пришёл: `/overlay/chat?x=1`.
    pub target: String,
    /// Имена заголовков в нижнем регистре.
    pub headers: Vec<(String, String)>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

fn find_head_end(data: &[u8]) -> Option<usize> {
    data.windows(4).position(|w| w == b"\r\n\r\n")
}

/// Читает заголовки запроса. `limit` — сколько времени есть у клиента на всё (защита от
/// медленной отправки по байту).
pub fn read_request<R: Read>(r: &mut R, limit: Duration) -> Result<Request, ReadError> {
    let start = Instant::now();
    let mut data: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    loop {
        if let Some(end) = find_head_end(&data) {
            if end > MAX_HEAD {
                return Err(ReadError::TooLarge);
            }
            return parse_head(&data[..end]);
        }
        if data.len() > MAX_HEAD {
            return Err(ReadError::TooLarge);
        }
        if start.elapsed() > limit {
            return Err(ReadError::Slow);
        }
        match r.read(&mut chunk) {
            Ok(0) => {
                return Err(if data.is_empty() {
                    ReadError::Closed
                } else {
                    ReadError::Malformed
                });
            }
            Ok(n) => data.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(ReadError::Slow),
        }
    }
}

fn token_ok(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

pub fn parse_head(head: &[u8]) -> Result<Request, ReadError> {
    let text = String::from_utf8_lossy(head);
    let mut lines = text.split("\r\n");
    let first = lines.next().ok_or(ReadError::Malformed)?;
    let mut parts = first.split(' ');
    let (method, target, version) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(m), Some(t), Some(v), None) => (m, t, v),
        _ => return Err(ReadError::Malformed),
    };
    if !token_ok(method) || !version.starts_with("HTTP/1.") || !target.starts_with('/') {
        return Err(ReadError::Malformed);
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if headers.len() >= MAX_HEADERS {
            return Err(ReadError::TooLarge);
        }
        let (name, value) = line.split_once(':').ok_or(ReadError::Malformed)?;
        if !token_ok(name) {
            return Err(ReadError::Malformed);
        }
        headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
    }
    // Два заголовка Host — попытка обмануть проверку адреса.
    if headers.iter().filter(|(k, _)| k == "host").count() > 1 {
        return Err(ReadError::Malformed);
    }
    Ok(Request {
        method: method.to_string(),
        target: target.to_string(),
        headers,
    })
}

/// Делит `/путь?запрос` на путь и запрос.
pub fn split_target(t: &str) -> (&str, &str) {
    match t.split_once('?') {
        Some((p, q)) => (p, q),
        None => (t, ""),
    }
}

/// Раскрывает `%XX` в пути. `None` — если запись испорчена, получилась не UTF-8 строка или в пути
/// есть то, чего там быть не должно: NUL, обратный слэш, сегмент `..` (попытка выйти из папки).
pub fn decode_path(raw: &str) -> Option<String> {
    let b = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hi = b.get(i + 1).and_then(|c| (*c as char).to_digit(16))?;
            let lo = b.get(i + 2).and_then(|c| (*c as char).to_digit(16))?;
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    let s = String::from_utf8(out).ok()?;
    if s.contains('\0') || s.contains('\\') || s.split('/').any(|seg| seg == "..") {
        return None;
    }
    Some(s)
}

/// `Host` должен быть нашим адресом: так чужой сайт не сможет достучаться до сервера через
/// подмену DNS (DNS-rebinding).
pub fn host_ok(host: &str, port: u16) -> bool {
    let h = host.to_ascii_lowercase();
    h == format!("127.0.0.1:{}", port) || h == format!("localhost:{}", port)
}

/// `Origin` WebSocket-подключения: страница оверлея, открытая с нашего же адреса. Чужие сайты
/// WebSocket к 127.0.0.1 открыть могут (браузер этого не запрещает), поэтому проверка обязательна.
pub fn origin_ok(origin: &str, port: u16) -> bool {
    let o = origin.to_ascii_lowercase();
    o == format!("http://127.0.0.1:{}", port) || o == format!("http://localhost:{}", port)
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    pub headers: Vec<(&'static str, String)>,
}

impl Response {
    pub fn text(status: u16, body: &str) -> Response {
        Response {
            status,
            content_type: "text/plain; charset=utf-8",
            body: body.as_bytes().to_vec(),
            headers: Vec::new(),
        }
    }
    pub fn html(body: &str, csp: String) -> Response {
        Response {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: body.as_bytes().to_vec(),
            headers: vec![("Content-Security-Policy", csp)],
        }
    }
    pub fn js(body: &str) -> Response {
        Response {
            status: 200,
            content_type: "text/javascript; charset=utf-8",
            body: body.as_bytes().to_vec(),
            headers: Vec::new(),
        }
    }
    /// Файл с диска (картинка, видео, звук из сценария).
    pub fn bytes(content_type: &'static str, body: Vec<u8>) -> Response {
        Response {
            status: 200,
            content_type,
            body,
            headers: Vec::new(),
        }
    }
    pub fn empty(status: u16) -> Response {
        Response {
            status,
            content_type: "text/plain; charset=utf-8",
            body: Vec::new(),
            headers: Vec::new(),
        }
    }
    pub fn with(mut self, name: &'static str, value: &str) -> Response {
        self.headers.push((name, value.to_string()));
        self
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        101 => "Switching Protocols",
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

/// Заголовки, которые ставятся на каждый ответ.
fn common_headers() -> &'static str {
    "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nConnection: close\r\n"
}

pub fn write_response<W: Write>(w: &mut W, r: &Response) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {} {}\r\n", r.status, reason(r.status));
    head.push_str(common_headers());
    if r.status != 204 {
        head.push_str(&format!(
            "Content-Type: {}\r\nContent-Length: {}\r\n",
            r.content_type,
            r.body.len()
        ));
    }
    for (k, v) in &r.headers {
        // значения собираем только мы сами, но перевод строки в заголовке не должен пройти никогда
        if !v.contains('\r') && !v.contains('\n') {
            head.push_str(&format!("{}: {}\r\n", k, v));
        }
    }
    head.push_str("\r\n");
    w.write_all(head.as_bytes())?;
    w.write_all(&r.body)?;
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn parse(s: &str) -> Result<Request, ReadError> {
        read_request(
            &mut Cursor::new(s.as_bytes().to_vec()),
            Duration::from_secs(1),
        )
    }

    #[test]
    fn parses_request_line_and_lowercases_header_names() {
        let r = parse("GET /overlay/chat?x=1 HTTP/1.1\r\nHost: 127.0.0.1:47800\r\nSec-Fetch-Site: none\r\n\r\n").unwrap();
        assert_eq!(r.method, "GET");
        assert_eq!(r.target, "/overlay/chat?x=1");
        assert_eq!(r.header("host"), Some("127.0.0.1:47800"));
        assert_eq!(r.header("sec-fetch-site"), Some("none"));
        assert_eq!(r.header("origin"), None);
        assert_eq!(split_target(&r.target), ("/overlay/chat", "x=1"));
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse("").unwrap_err(), ReadError::Closed);
        assert_eq!(parse("GET /").unwrap_err(), ReadError::Malformed);
        assert_eq!(
            parse("GET / HTTP/1.1 extra\r\n\r\n").unwrap_err(),
            ReadError::Malformed
        );
        assert_eq!(
            parse("GET http://evil/ HTTP/1.1\r\n\r\n").unwrap_err(),
            ReadError::Malformed
        );
        assert_eq!(
            parse("GET / FTP/1.0\r\n\r\n").unwrap_err(),
            ReadError::Malformed
        );
        assert_eq!(
            parse("GET / HTTP/1.1\r\nбезДвоеточия\r\n\r\n").unwrap_err(),
            ReadError::Malformed
        );
        assert_eq!(
            parse("GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n").unwrap_err(),
            ReadError::Malformed
        );
    }

    #[test]
    fn oversized_head_is_refused() {
        let big = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEAD + 10));
        assert_eq!(parse(&big).unwrap_err(), ReadError::TooLarge);
        let many: String = (0..100).map(|i| format!("H{}: 1\r\n", i)).collect();
        assert_eq!(
            parse(&format!("GET / HTTP/1.1\r\n{}\r\n", many)).unwrap_err(),
            ReadError::TooLarge
        );
    }

    /// Читатель, который отдаёт по одному байту (запрос приходит кусками).
    struct Drip(Vec<u8>, usize);
    impl Read for Drip {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.1 >= self.0.len() {
                return Ok(0);
            }
            buf[0] = self.0[self.1];
            self.1 += 1;
            Ok(1)
        }
    }

    #[test]
    fn request_can_arrive_in_pieces() {
        let mut d = Drip(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n".to_vec(), 0);
        assert_eq!(
            read_request(&mut d, Duration::from_secs(1))
                .unwrap()
                .header("host"),
            Some("x")
        );
    }

    #[test]
    fn slow_client_is_cut_off() {
        struct Stall;
        impl Read for Stall {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                std::thread::sleep(Duration::from_millis(30));
                buf[0] = b'G';
                Ok(1)
            }
        }
        assert_eq!(
            read_request(&mut Stall, Duration::from_millis(100)).unwrap_err(),
            ReadError::Slow
        );
    }

    #[test]
    fn path_decoding_blocks_escapes() {
        assert_eq!(
            decode_path("/overlay/chat").as_deref(),
            Some("/overlay/chat")
        );
        assert_eq!(decode_path("/a%20b").as_deref(), Some("/a b"));
        assert_eq!(decode_path("/%D1%87%D0%B0%D1%82").as_deref(), Some("/чат"));
        assert_eq!(decode_path("/overlay/../secret"), None);
        assert_eq!(decode_path("/overlay/%2e%2e/secret"), None);
        assert_eq!(decode_path("/overlay/%2E%2E%2fsecret"), None);
        assert_eq!(decode_path("/..%5csecret"), None);
        assert_eq!(decode_path("/a%00b"), None);
        assert_eq!(decode_path("/a%zz"), None);
        assert_eq!(decode_path("/a%4"), None);
        assert_eq!(decode_path("/a%"), None);
        assert_eq!(decode_path("/%ff%fe"), None);
        // «..» внутри имени — не выход из папки
        assert_eq!(decode_path("/a..b").as_deref(), Some("/a..b"));
    }

    #[test]
    fn host_and_origin_checks() {
        assert!(host_ok("127.0.0.1:47800", 47800));
        assert!(host_ok("LOCALHOST:47800", 47800));
        assert!(!host_ok("127.0.0.1:47801", 47800));
        assert!(!host_ok("127.0.0.1", 47800));
        assert!(!host_ok("evil.com:47800", 47800));
        assert!(!host_ok("127.0.0.1.evil.com:47800", 47800));
        assert!(origin_ok("http://127.0.0.1:47800", 47800));
        assert!(origin_ok("http://localhost:47800", 47800));
        assert!(!origin_ok("https://evil.com", 47800));
        assert!(!origin_ok("null", 47800));
        assert!(!origin_ok("http://127.0.0.1:47801", 47800));
    }

    #[test]
    fn response_has_security_headers_and_correct_length() {
        let mut out = Vec::new();
        write_response(
            &mut out,
            &Response::html("<p>привет</p>", "default-src 'none'".into()),
        )
        .unwrap();
        let s = String::from_utf8(out).unwrap();
        assert!(s.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(s.contains("Content-Length: 19\r\n"), "{}", s);
        assert!(s.contains("Content-Security-Policy: default-src 'none'\r\n"));
        assert!(s.contains("X-Content-Type-Options: nosniff\r\n"));
        assert!(s.contains("Cache-Control: no-store\r\n"));
        assert!(s.ends_with("<p>привет</p>"));

        let mut out = Vec::new();
        write_response(&mut out, &Response::empty(204)).unwrap();
        let s = String::from_utf8(out).unwrap();
        assert!(s.starts_with("HTTP/1.1 204 No Content\r\n") && !s.contains("Content-Length"));

        // перевод строки в значении заголовка не проходит
        let mut out = Vec::new();
        write_response(
            &mut out,
            &Response::text(200, "x").with("X-Test", "a\r\nInjected: 1"),
        )
        .unwrap();
        assert!(!String::from_utf8(out).unwrap().contains("Injected"));
    }
}
