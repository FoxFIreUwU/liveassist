//! WebSocket (RFC 6455) в минимальном объёме: рукопожатие, отправка текстовых кадров,
//! разбор кадров клиента (закрытие, ping). Без сторонних библиотек: нужны только SHA-1 и base64
//! для ответа на рукопожатие.

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// Кадры клиента длиннее — нарушение: оверлей ничего большого не присылает.
pub const MAX_CLIENT_PAYLOAD: usize = 64 * 1024;

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k): (u32, u32) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18 & 63) as usize] as char);
        out.push(T[(n >> 12 & 63) as usize] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6 & 63) as usize] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Ключ клиента (`Sec-WebSocket-Key`) — 16 случайных байт в base64, то есть ровно 24 символа.
pub fn key_ok(key: &str) -> bool {
    key.len() == 24
        && key.ends_with("==")
        && key[..22]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

/// Ответ на рукопожатие (`Sec-WebSocket-Accept`).
pub fn accept_key(key: &str) -> String {
    let mut s = String::with_capacity(key.len() + GUID.len());
    s.push_str(key);
    s.push_str(GUID);
    base64(&sha1(s.as_bytes()))
}

fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let n = payload.len();
    let mut f = Vec::with_capacity(n + 10);
    f.push(0x80 | opcode);
    if n < 126 {
        f.push(n as u8);
    } else if n <= 65535 {
        f.push(126);
        f.extend_from_slice(&(n as u16).to_be_bytes());
    } else {
        f.push(127);
        f.extend_from_slice(&(n as u64).to_be_bytes());
    }
    f.extend_from_slice(payload);
    f
}

pub fn text_frame(text: &str) -> Vec<u8> {
    frame(0x1, text.as_bytes())
}
pub fn ping_frame() -> Vec<u8> {
    frame(0x9, &[])
}
pub fn pong_frame(payload: &[u8]) -> Vec<u8> {
    frame(0xA, &payload[..payload.len().min(125)])
}
/// Кадр закрытия с кодом 1000 (штатно) или 1001 («сервер останавливается»).
pub fn close_frame(code: u16) -> Vec<u8> {
    frame(0x8, &code.to_be_bytes())
}

/// Что прислал клиент.
#[derive(Debug, PartialEq)]
pub enum Incoming {
    Close,
    Ping(Vec<u8>),
    /// Pong и любые данные: оверлей их не использует, читаем только чтобы не копились в сокете.
    Other,
}

/// Собирает кадры клиента из кусков, пришедших из сокета.
pub struct FrameReader {
    buf: Vec<u8>,
}

impl FrameReader {
    pub fn new() -> FrameReader {
        FrameReader { buf: Vec::new() }
    }

    /// Добавляет принятые байты и возвращает все полностью пришедшие кадры.
    /// Нарушение протокола (кадр без маски, слишком большой) — это `Close`.
    pub fn feed(&mut self, data: &[u8]) -> Vec<Incoming> {
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();
        loop {
            if self.buf.len() < 2 {
                break;
            }
            let b0 = self.buf[0];
            let b1 = self.buf[1];
            let masked = b1 & 0x80 != 0;
            let mut len = (b1 & 0x7F) as usize;
            let mut pos = 2usize;
            if len == 126 {
                if self.buf.len() < 4 {
                    break;
                }
                len = u16::from_be_bytes([self.buf[2], self.buf[3]]) as usize;
                pos = 4;
            } else if len == 127 {
                if self.buf.len() < 10 {
                    break;
                }
                let mut l = [0u8; 8];
                l.copy_from_slice(&self.buf[2..10]);
                let big = u64::from_be_bytes(l);
                if big > MAX_CLIENT_PAYLOAD as u64 {
                    self.buf.clear();
                    out.push(Incoming::Close);
                    return out;
                }
                len = big as usize;
                pos = 10;
            }
            if len > MAX_CLIENT_PAYLOAD || !masked {
                self.buf.clear();
                out.push(Incoming::Close);
                return out;
            }
            let need = pos + 4 + len;
            if self.buf.len() < need {
                break;
            }
            let key = [
                self.buf[pos],
                self.buf[pos + 1],
                self.buf[pos + 2],
                self.buf[pos + 3],
            ];
            let payload: Vec<u8> = self.buf[pos + 4..need]
                .iter()
                .enumerate()
                .map(|(i, b)| b ^ key[i % 4])
                .collect();
            self.buf.drain(..need);
            match b0 & 0x0F {
                0x8 => {
                    self.buf.clear();
                    out.push(Incoming::Close);
                    return out;
                }
                0x9 => out.push(Incoming::Ping(payload)),
                _ => out.push(Incoming::Other),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{:02x}", x)).collect()
    }

    #[test]
    fn sha1_matches_reference_vectors() {
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            hex(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hex(&sha1(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        // длина, при которой дополнение занимает ещё один блок
        let long = vec![b'a'; 1000];
        assert_eq!(
            hex(&sha1(&long)),
            "291e9a6c66994949b57ba5e650361e98fc36b1ba"
        );
    }

    #[test]
    fn base64_matches_reference_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn handshake_key_from_rfc_6455() {
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn key_validation() {
        assert!(key_ok("dGhlIHNhbXBsZSBub25jZQ=="));
        assert!(!key_ok(""));
        assert!(!key_ok("короткий"));
        assert!(!key_ok("dGhlIHNhbXBsZSBub25jZQ=A"));
        assert!(!key_ok("dGhlIHNhbXBsZSBub25jZ!=="));
    }

    #[test]
    fn frame_lengths_use_correct_encoding() {
        assert_eq!(text_frame("hi"), vec![0x81, 2, b'h', b'i']);
        let mid = "a".repeat(300);
        let f = text_frame(&mid);
        assert_eq!(&f[..4], &[0x81, 126, 1, 44]);
        assert_eq!(f.len(), 4 + 300);
        let big = "a".repeat(70_000);
        let f = text_frame(&big);
        assert_eq!(f[1], 127);
        assert_eq!(
            u64::from_be_bytes([f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[9]]),
            70_000
        );
        assert_eq!(f.len(), 10 + 70_000);
        assert_eq!(close_frame(1001), vec![0x88, 2, 0x03, 0xE9]);
        assert_eq!(ping_frame(), vec![0x89, 0]);
    }

    fn masked(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let key = [1u8, 2, 3, 4];
        let mut f = vec![0x80 | opcode, 0x80 | payload.len() as u8];
        f.extend_from_slice(&key);
        for (i, b) in payload.iter().enumerate() {
            f.push(b ^ key[i % 4]);
        }
        f
    }

    #[test]
    fn reader_handles_split_and_glued_frames() {
        let mut r = FrameReader::new();
        let mut data = masked(0x9, b"abc");
        data.extend(masked(0xA, b""));
        data.extend(masked(0x8, &[3, 232]));
        // по одному байту: кадр собирается только когда пришёл целиком
        let mut got = Vec::new();
        for b in &data {
            got.extend(r.feed(&[*b]));
        }
        assert_eq!(
            got,
            vec![
                Incoming::Ping(b"abc".to_vec()),
                Incoming::Other,
                Incoming::Close
            ]
        );
    }

    #[test]
    fn reader_rejects_unmasked_and_oversized_frames() {
        let mut r = FrameReader::new();
        assert_eq!(r.feed(&[0x81, 0x02, b'h', b'i']), vec![Incoming::Close]);
        let mut r = FrameReader::new();
        let mut huge = vec![0x82, 0x80 | 127];
        huge.extend_from_slice(&(10_000_000u64).to_be_bytes());
        assert_eq!(r.feed(&huge), vec![Incoming::Close]);
    }
}
