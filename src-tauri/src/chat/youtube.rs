//! Чтение чата YouTube.
//!
//! Режим «без ключа» (как в виджете `unified-chat`, тот же приём, что у pytchat): страница
//! `youtube.com/live_chat?v=ID` → служебные данные → запросы `get_live_chat` с интервалом,
//! который называет сам YouTube. Это НЕОФИЦИАЛЬНЫЙ интерфейс: YouTube может его изменить,
//! тогда правится только этот файл, а в «Подключениях» будет понятная ошибка.
//!
//! Режим «API-ключ»: официальный YouTube Data API v3 (`videos.list` + `liveChat/messages`).
//! Надёжнее, но тратит суточную квоту ключа (в среднем ~3000 единиц в час эфира из 10000).
//! Эфир в обоих режимах ищется по странице `youtube.com/<канал>/live` (без квоты).
//!
//! Один читатель на канал — асинхронная задача. Ошибки не останавливают её: она повторяет
//! попытки с нарастающей паузой (5 → 120 с), пока её не остановят.
use serde_json::{json, Value};
use std::time::Duration;

use super::live;
use super::{backoff_secs, clean_image, now_ms, Badge, ChatCtx, ChatHub, ChatMessage, Event, Part};
use crate::connections::youtube as yt;
use crate::connections::{net_err, Status};

const COOKIE: &str = "CONSENT=YES+1; SOCS=CAI";
/// В режиме API при подключении показываем только последние сообщения, а не всю историю.
const API_BACKLOG: usize = 20;

// ---------------------------------------------------------------------------
// Разбор данных (чистые функции)
// ---------------------------------------------------------------------------

/// Текст между `start` и следующим `end`.
pub fn between(html: &str, start: &str, end: &str) -> Option<String> {
    let i = html.find(start)? + start.len();
    let rest = &html[i..];
    let j = rest.find(end)?;
    Some(rest[..j].to_string())
}

/// Достаёт JSON `ytInitialData = {…};` из страницы (замена регулярному выражению виджета).
pub fn extract_initial_data(html: &str) -> Option<&str> {
    let marker = "ytInitialData";
    let mut from = 0usize;
    while let Some(pos) = html[from..].find(marker) {
        let abs = from + pos;
        let after = &html[abs + marker.len()..];
        let after = after.trim_start_matches('"').trim_start_matches(']').trim_start();
        if let Some(rest) = after.strip_prefix('=') {
            let rest = rest.trim_start();
            if rest.starts_with('{') {
                let end = rest.find("</script>")?;
                let json = rest[..end].trim().trim_end_matches(';').trim();
                return Some(json);
            }
        }
        from = abs + marker.len();
    }
    None
}

/// `(токен, пауза_мс)` для следующего запроса.
pub fn extract_continuation(arr: &Value) -> Option<(String, u64)> {
    for c in arr.as_array()? {
        for kind in [
            "invalidationContinuationData",
            "timedContinuationData",
            "reloadContinuationData",
        ] {
            if let Some(token) = c[kind]["continuation"].as_str() {
                let timeout = c[kind]["timeoutMs"].as_u64().unwrap_or(3000);
                return Some((token.to_string(), timeout));
            }
        }
    }
    None
}

fn parse_runs(message: &Value) -> Vec<Part> {
    let mut out = Vec::new();
    if let Some(runs) = message["runs"].as_array() {
        for r in runs {
            if let Some(t) = r["text"].as_str() {
                // ссылка: у куска есть переход по адресу (в оверлее она не кликается, только показ)
                if r["navigationEndpoint"]["urlEndpoint"].is_object() {
                    out.push(Part::of("link", t));
                } else {
                    out.push(Part::text(t));
                }
            } else if r["emoji"].is_object() {
                let e = &r["emoji"];
                let id = e["emojiId"].as_str().unwrap_or("");
                if e["isCustomEmoji"].as_bool().unwrap_or(false) {
                    let shortcut = e["shortcuts"][0].as_str().unwrap_or(id);
                    let url = e["image"]["thumbnails"]
                        .as_array()
                        .and_then(|t| t.last())
                        .and_then(|t| t["url"].as_str())
                        .unwrap_or("");
                    match clean_image(url) {
                        Some(ok) => out.push(Part::emote(shortcut, ok, "youtube")),
                        None => out.push(Part::text(shortcut)),
                    }
                } else {
                    out.push(Part::text(id)); // обычный эмодзи: emojiId — сам символ
                }
            }
        }
    }
    out
}

/// Весь текст из `runs`/`simpleText` одной строкой.
fn runs_text(v: &Value) -> String {
    if let Some(s) = v["simpleText"].as_str() {
        return s.to_string();
    }
    let mut s = String::new();
    if let Some(runs) = v["runs"].as_array() {
        for r in runs {
            if let Some(t) = r["text"].as_str() {
                s.push_str(t);
            }
        }
    }
    s
}

/// Первое целое число в строке («Member for 6 months» → 6).
fn first_number(s: &str) -> Option<u64> {
    let digits: String = s.chars().skip_while(|c: &char| !c.is_ascii_digit()).take_while(|c: &char| c.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 9 {
        None
    } else {
        digits.parse().ok()
    }
}

/// Цвет YouTube приходит числом 0xAARRGGBB — берём `#RRGGBB`.
fn argb_hex(v: &Value) -> Option<String> {
    let n = v.as_u64().or_else(|| v.as_i64().map(|x| x as u64))?;
    Some(format!("#{:06x}", n & 0x00ff_ffff))
}

/// Цвет суперчата по ступени (`tier` в API). Ступени 7–11 — красные. Оттенки приблизительные: в режиме без ключа берутся настоящие из самого сообщения.
fn tier_color(tier: u64) -> Option<String> {
    let c = match tier {
        1 => "#1565c0",
        2 => "#00b8d4",
        3 => "#00bfa5",
        4 => "#ffb300",
        5 => "#e65100",
        6 => "#c2185b",
        7..=11 => "#d00000",
        _ => return None,
    };
    Some(c.to_string())
}

/// Стикер суперстикера: картинка (только с известных серверов) или, если её нет, текстовая метка.
fn sticker_parts(r: &Value) -> Vec<Part> {
    let label = r["sticker"]["accessibility"]["accessibilityData"]["label"].as_str().unwrap_or("");
    let url = r["sticker"]["thumbnails"]
        .as_array()
        .and_then(|t| t.iter().rev().find_map(|x| x["url"].as_str().and_then(clean_image)));
    match url {
        Some(u) => {
            let mut p = Part::of("sticker", if label.is_empty() { "стикер" } else { label });
            p.image = Some(u);
            p.src = Some("youtube");
            vec![p]
        }
        None => vec![Part::text(&sticker_label(label))],
    }
}

fn sticker_label(alt: &str) -> String {
    if alt.is_empty() {
        "[стикер]".to_string()
    } else {
        format!("[стикер: {}]", alt)
    }
}

fn parse_badges(r: &Value) -> Vec<Badge> {
    let mut out = Vec::new();
    if let Some(list) = r["authorBadges"].as_array() {
        for b in list {
            let br = &b["liveChatAuthorBadgeRenderer"];
            match br["icon"]["iconType"].as_str() {
                Some("OWNER") => out.push(Badge { role: "broadcaster", label: "Владелец канала".to_string() }),
                Some("MODERATOR") => out.push(Badge { role: "moderator", label: "Модератор".to_string() }),
                Some("VERIFIED") => out.push(Badge { role: "partner", label: "Подтверждён".to_string() }),
                _ => {
                    if br["customThumbnail"].is_object() {
                        out.push(Badge { role: "subscriber", label: "Спонсор канала".to_string() });
                    }
                }
            }
        }
    }
    out
}

/// Аватарка автора из `authorPhoto.thumbnails`: берём самую крупную из подходящих (адреса проверяет `clean_avatar`).
fn parse_photo(photo: &Value) -> Option<String> {
    let list = photo["thumbnails"].as_array()?;
    list.iter().rev().find_map(|t| t["url"].as_str().and_then(super::clean_avatar))
}

/// Один `item` из `addChatItemAction` → сообщение. Виды: текст, суперчат, суперстикер, членство (новый, веха), подарки членства.
/// Вид, которого здесь нет, даёт `None` (его не теряет `parse_action`: он превращается в служебную строку).
pub fn parse_item(item: &Value) -> Option<ChatMessage> {
    let mut event: Option<Event> = None;
    let mut tint: Option<String> = None;
    // r — сам элемент (id, время, автор-канал); a — откуда брать имя, аватарку и значки (у подарков членства это заголовок)
    let (r, a, kind, amount, parts): (&Value, &Value, &'static str, Option<String>, Vec<Part>) =
        if item["liveChatTextMessageRenderer"].is_object() {
            let r = &item["liveChatTextMessageRenderer"];
            (r, r, "message", None, parse_runs(&r["message"]))
        } else if item["liveChatPaidMessageRenderer"].is_object() {
            let r = &item["liveChatPaidMessageRenderer"];
            let amount = r["purchaseAmountText"]["simpleText"].as_str().map(|s| s.to_string());
            tint = argb_hex(&r["headerBackgroundColor"]).or_else(|| argb_hex(&r["bodyBackgroundColor"]));
            (r, r, "superchat", amount, parse_runs(&r["message"]))
        } else if item["liveChatPaidStickerRenderer"].is_object() {
            let r = &item["liveChatPaidStickerRenderer"];
            let amount = r["purchaseAmountText"]["simpleText"].as_str().map(|s| s.to_string());
            tint = argb_hex(&r["moneyChipBackgroundColor"]).or_else(|| argb_hex(&r["backgroundColor"]));
            (r, r, "superchat", amount, sticker_parts(r))
        } else if item["liveChatMembershipItemRenderer"].is_object() {
            let r = &item["liveChatMembershipItemRenderer"];
            if r["headerPrimaryText"].is_object() {
                // веха: «Участник канала уже N мес.» + необязательный комментарий зрителя
                let head = runs_text(&r["headerPrimaryText"]);
                let months = first_number(&head);
                let text = match months {
                    Some(n) => format!("участник канала уже {} мес.", n),
                    None => if head.is_empty() { "веха участника канала".to_string() } else { head },
                };
                let mut e = Event::new("member_milestone", "Веха участника", text, true);
                e.months = months;
                event = Some(e);
                (r, r, "member", None, parse_runs(&r["message"]))
            } else {
                event = Some(Event::new("member_new", "Новый участник", "стал(а) участником канала".to_string(), true));
                (r, r, "member", None, Vec::new())
            }
        } else if item["liveChatSponsorshipsGiftPurchaseAnnouncementRenderer"].is_object() {
            let r = &item["liveChatSponsorshipsGiftPurchaseAnnouncementRenderer"];
            let h = &r["header"]["liveChatSponsorshipsHeaderRenderer"];
            let count = first_number(&runs_text(&h["primaryText"]));
            let text = match count {
                Some(n) => format!("подарил(а) членств канала: {}", n),
                None => "подарил(а) членства канала".to_string(),
            };
            let mut e = Event::new("member_gift", "Подарок: членство", text, true);
            e.count = count;
            event = Some(e);
            (r, h, "member", None, Vec::new())
        } else if item["liveChatSponsorshipsGiftRedemptionAnnouncementRenderer"].is_object() {
            let r = &item["liveChatSponsorshipsGiftRedemptionAnnouncementRenderer"];
            let gifter = r["message"]["runs"]
                .as_array()
                .and_then(|a| a.last())
                .and_then(|x| x["text"].as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let text = if gifter.is_empty() { "получил(а) членство в подарок".to_string() } else { format!("получил(а) членство в подарок от {}", gifter) };
            event = Some(Event::new("member_gift_received", "Членство в подарок", text, true));
            (r, r, "member", None, Vec::new())
        } else {
            return None;
        };
    let id = r["id"].as_str()?.to_string();
    let ts = r["timestampUsec"]
        .as_str()
        .and_then(|s| s.parse::<i64>().ok())
        .map(|us| us / 1000)
        .unwrap_or_else(now_ms);
    let author = a["authorName"]["simpleText"].as_str().unwrap_or("YouTube").to_string();
    let mut m = ChatMessage::base("youtube", kind, id, author, ts);
    m.badges = parse_badges(a);
    m.parts = parts;
    m.amount = amount;
    m.avatar = parse_photo(&a["authorPhoto"]);
    m.author_id = r["authorExternalChannelId"].as_str().map(|s| s.to_string());
    m.tint = tint;
    m.event = event;
    Some(m)
}

/// Элемент чата неизвестного вида: не теряем молча, а показываем одну служебную строку на вид (повтор отсекает лента по `id`).
/// Служебные элементы без пользы для зрителя (заглушка, приветствие чата) пропускаются.
fn unknown_item(item: &Value) -> Option<ChatMessage> {
    let key = item.as_object()?.keys().next()?.to_string();
    if matches!(key.as_str(), "liveChatPlaceholderItemRenderer" | "liveChatViewerEngagementMessageRenderer") {
        return None;
    }
    if key.len() > 60 || !key.chars().all(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    let ts = now_ms();
    Some(ChatMessage::system("youtube", format!("unk-{}", key), format!("неизвестный тип сообщения YouTube: {}", key), ts))
}

/// Одно действие из чата: новое сообщение или действие модератора.
pub fn parse_action(action: &Value, hub: &ChatHub) -> Option<ChatMessage> {
    if action["addChatItemAction"]["item"].is_object() {
        let item = &action["addChatItemAction"]["item"];
        return parse_item(item).or_else(|| unknown_item(item));
    }
    if let Some(target) = action["removeChatItemAction"]["targetItemId"].as_str() {
        let text = match hub.author_by_message_id("youtube", target) {
            Some(name) => format!("сообщение от {} удалено модератором", name),
            None => "сообщение удалено модератором".to_string(),
        };
        return Some(ChatMessage::system("youtube", format!("rm-{}", target), text, now_ms()));
    }
    if let Some(channel) = action["markChatItemsByAuthorAsDeletedAction"]["externalChannelId"].as_str() {
        let text = match hub.author_by_author_id("youtube", channel) {
            Some(name) => format!("сообщения {} удалены модератором (бан или таймаут)", name),
            None => "сообщения пользователя удалены модератором (бан или таймаут)".to_string(),
        };
        let ts = now_ms();
        return Some(ChatMessage::system("youtube", format!("ban-{}-{}", channel, ts), text, ts));
    }
    None
}

fn deliver_actions(ctx: &ChatCtx, actions: &Value) {
    if let Some(list) = actions.as_array() {
        for a in list {
            if let Some(m) = parse_action(a, &ctx.state.chat.hub) {
                ctx.deliver(m);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Режим API: разбор ответа liveChat/messages
// ---------------------------------------------------------------------------

/// Время RFC 3339 (`2024-01-02T03:04:05.123456+00:00`, `…Z`) → unix-миллисекунды.
pub fn parse_rfc3339_ms(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 {
        return None;
    }
    let num = |a: usize, z: usize| -> Option<i64> { s.get(a..z)?.parse::<i64>().ok() };
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, se) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    let mut idx = 19usize;
    let mut ms = 0i64;
    if b[idx] == b'.' {
        let start = idx + 1;
        let mut end = start;
        while end < b.len() && b[end].is_ascii_digit() {
            end += 1;
        }
        let frac = &s[start..end];
        let take = &frac[..frac.len().min(3)];
        ms = take.parse::<i64>().ok()?;
        for _ in take.len()..3 {
            ms *= 10;
        }
        idx = end;
    }
    let offset_min = if idx < b.len() {
        match b[idx] {
            b'Z' | b'z' => 0,
            b'+' | b'-' => {
                let sign = if b[idx] == b'+' { 1 } else { -1 };
                let oh = s.get(idx + 1..idx + 3)?.parse::<i64>().ok()?;
                let om = s.get(idx + 4..idx + 6)?.parse::<i64>().ok()?;
                sign * (oh * 60 + om)
            }
            _ => return None,
        }
    } else {
        0
    };
    let days = days_from_civil(y, mo, d);
    Some((days * 86_400 + h * 3_600 + mi * 60 + se - offset_min * 60) * 1000 + ms)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn api_badges(author: &Value) -> Vec<Badge> {
    let mut out = Vec::new();
    if author["isChatOwner"].as_bool().unwrap_or(false) {
        out.push(Badge { role: "broadcaster", label: "Владелец канала".to_string() });
    }
    if author["isChatModerator"].as_bool().unwrap_or(false) {
        out.push(Badge { role: "moderator", label: "Модератор".to_string() });
    }
    if author["isChatSponsor"].as_bool().unwrap_or(false) {
        out.push(Badge { role: "subscriber", label: "Спонсор канала".to_string() });
    }
    if author["isVerified"].as_bool().unwrap_or(false) {
        out.push(Badge { role: "partner", label: "Подтверждён".to_string() });
    }
    out
}

fn parse_api_item(item: &Value, hub: &ChatHub) -> Option<ChatMessage> {
    let id = item["id"].as_str()?.to_string();
    let sn = &item["snippet"];
    let au = &item["authorDetails"];
    let ts = sn["publishedAt"].as_str().and_then(parse_rfc3339_ms).unwrap_or_else(now_ms);
    let author = au["displayName"].as_str().unwrap_or("YouTube").to_string();
    let make = |kind: &'static str, text: &str, amount: Option<String>| {
        let mut m = ChatMessage::base("youtube", kind, id.clone(), author.clone(), ts);
        m.badges = api_badges(au);
        m.parts = vec![Part::text(text)];
        m.amount = amount;
        m.avatar = au["profileImageUrl"].as_str().and_then(super::clean_avatar);
        m.author_id = au["channelId"].as_str().map(|s| s.to_string());
        m
    };
    // событие членства: текст зрителя (если есть) — в parts, описание — в event
    let member = |e: Event, comment: &str| {
        let mut m = make("member", comment, None);
        if comment.is_empty() {
            m.parts.clear();
        }
        m.event = Some(e);
        m
    };
    match sn["type"].as_str().unwrap_or("") {
        "textMessageEvent" => {
            let text = sn["displayMessage"]
                .as_str()
                .or_else(|| sn["textMessageDetails"]["messageText"].as_str())?;
            Some(make("message", text, None))
        }
        "superChatEvent" => {
            let d = &sn["superChatDetails"];
            let text = d["userComment"].as_str().unwrap_or("");
            let mut m = make("superchat", text, d["amountDisplayString"].as_str().map(|s| s.to_string()));
            m.tint = d["tier"].as_u64().and_then(tier_color);
            Some(m)
        }
        "superStickerEvent" => {
            let d = &sn["superStickerDetails"];
            // в API у суперстикера нет адреса картинки — только подпись
            let alt = d["superStickerMetadata"]["altText"].as_str().unwrap_or("");
            let mut m = make("superchat", &sticker_label(alt), d["amountDisplayString"].as_str().map(|s| s.to_string()));
            m.tint = d["tier"].as_u64().and_then(tier_color);
            Some(m)
        }
        "newSponsorEvent" => {
            let level = sn["newSponsorDetails"]["memberLevelName"].as_str().unwrap_or("");
            let text = if level.is_empty() { "стал(а) участником канала".to_string() } else { format!("стал(а) участником канала ({})", level) };
            Some(member(Event::new("member_new", "Новый участник", text, true), ""))
        }
        "memberMilestoneChatEvent" => {
            let d = &sn["memberMilestoneChatDetails"];
            let months = d["memberMonth"].as_u64();
            let text = match months {
                Some(n) => format!("участник канала уже {} мес.", n),
                None => "веха участника канала".to_string(),
            };
            let mut e = Event::new("member_milestone", "Веха участника", text, true);
            e.months = months;
            Some(member(e, d["userComment"].as_str().unwrap_or("")))
        }
        "membershipGiftingEvent" => {
            let count = sn["membershipGiftingDetails"]["giftMembershipsCount"].as_u64();
            let text = match count {
                Some(n) => format!("подарил(а) членств канала: {}", n),
                None => "подарил(а) членства канала".to_string(),
            };
            let mut e = Event::new("member_gift", "Подарок: членство", text, true);
            e.count = count;
            Some(member(e, ""))
        }
        "giftMembershipReceivedEvent" => Some(member(
            Event::new("member_gift_received", "Членство в подарок", "получил(а) членство в подарок".to_string(), true),
            "",
        )),
        "messageDeletedEvent" => {
            let target = sn["messageDeletedDetails"]["deletedMessageId"].as_str()?;
            let text = match hub.author_by_message_id("youtube", target) {
                Some(name) => format!("сообщение от {} удалено модератором", name),
                None => "сообщение удалено модератором".to_string(),
            };
            Some(ChatMessage::system("youtube", format!("rm-{}", target), text, ts))
        }
        "userBannedEvent" => {
            let d = &sn["userBannedDetails"];
            let name = d["bannedUserDetails"]["displayName"].as_str().unwrap_or("пользователь");
            let text = match d["banDurationSeconds"].as_str().or_else(|| d["banType"].as_str()) {
                Some(s) if s.chars().all(|c: char| c.is_ascii_digit()) && !s.is_empty() => {
                    format!("{} получил(а) таймаут ({} сек)", name, s)
                }
                _ => format!("{} забанен(а)", name),
            };
            Some(ChatMessage::system("youtube", format!("ban-{}", id), text, ts))
        }
        other => {
            // неизвестный вид не теряем: одна служебная строка на вид (повтор отсекает лента по id)
            if other.is_empty() || other.len() > 60 || !other.chars().all(|c: char| c.is_ascii_alphanumeric()) {
                return None;
            }
            Some(ChatMessage::system("youtube", format!("unk-{}", other), format!("неизвестный тип сообщения YouTube: {}", other), ts))
        }
    }
}

/// Страница ответа API: сообщения, токен следующей страницы, пауза до следующего запроса.
#[derive(Debug)]
pub struct ApiPage {
    pub messages: Vec<ChatMessage>,
    pub next: Option<String>,
    pub interval_ms: u64,
}

pub fn parse_api_page(body: &str, hub: &ChatHub) -> Result<ApiPage, String> {
    let v: Value = serde_json::from_str(body)
        .map_err(|_| "YouTube API вернул непонятный ответ.".to_string())?;
    let messages: Vec<ChatMessage> = v["items"]
        .as_array()
        .map(|a| a.iter().filter_map(|i| parse_api_item(i, hub)).collect())
        .unwrap_or_default();
    Ok(ApiPage {
        messages,
        next: v["nextPageToken"].as_str().map(|s| s.to_string()),
        interval_ms: v["pollingIntervalMillis"].as_u64().unwrap_or(6000),
    })
}

/// Причина ошибки Data API (`liveChatEnded`, `quotaExceeded`, …) или пустая строка.
fn api_reason(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    v["error"]["errors"][0]["reason"].as_str().unwrap_or("").to_string()
}

fn live_chat_id_from(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v["items"][0]["liveStreamingDetails"]["activeLiveChatId"]
        .as_str()
        .map(|s| s.to_string())
}

// ---------------------------------------------------------------------------
// Читатель (асинхронная задача)
// ---------------------------------------------------------------------------

/// Запущенный читатель одного канала.
pub struct YoutubeReader {
    task: tauri::async_runtime::JoinHandle<()>,
}

impl YoutubeReader {
    pub fn start(ctx: ChatCtx, channel: String, mode: String, key: Option<String>) -> YoutubeReader {
        let task = tauri::async_runtime::spawn(run(ctx, channel, mode, key));
        YoutubeReader { task }
    }

    /// Останавливает задачу (она прерывается на ближайшем ожидании).
    pub fn stop(&self) {
        self.task.abort();
    }
}

enum Outcome {
    /// Эфира сейчас нет.
    Offline,
    /// Эфир шёл и закончился.
    Ended,
}

/// Передаёт статус в «Подключения», пропуская повторы.
struct Reporter<'a> {
    ctx: &'a ChatCtx,
    channel: &'a str,
    mode: &'a str,
    last: Option<Status>,
}

impl<'a> Reporter<'a> {
    fn set(&mut self, status: Status) {
        if self.last.as_ref() == Some(&status) {
            return;
        }
        self.last = Some(status.clone());
        crate::connections::report_youtube(&self.ctx.app, &self.ctx.state, self.channel, self.mode, status);
    }
}

/// Сколько секунд терпим обрыв, продолжая с того же места (токен продолжения), прежде чем начать сессию заново.
const GIVE_UP_SECS: u64 = 600;

fn offline_secs(n: u32) -> u64 {
    [20u64, 30, 45, 60][(n as usize).min(3)]
}

async fn run(ctx: ChatCtx, channel: String, mode: String, key: Option<String>) {
    let mut rep = Reporter { ctx: &ctx, channel: &channel, mode: &mode, last: None };
    let client = match crate::connections::http_client_secs(20) {
        Ok(c) => c,
        Err(message) => {
            rep.set(Status::error(message));
            return;
        }
    };
    let mut fails = 0u32;
    let mut offline = 0u32;
    let mut validated = false;
    rep.set(Status::checking_with("Ищу трансляцию…".to_string()));
    loop {
        let step = session(&ctx, &client, &channel, &mode, key.as_deref(), &mut validated, &mut rep).await;
        let wait = match step {
            Ok(Outcome::Offline) => {
                ctx.link_up("youtube", 0);
                fails = 0;
                let w = offline_secs(offline);
                offline += 1;
                rep.set(Status::ok(Some("Эфира сейчас нет — жду начала".to_string())));
                w
            }
            Ok(Outcome::Ended) => {
                ctx.link_up("youtube", 0);
                fails = 0;
                offline = 0;
                rep.set(Status::ok(Some("Эфир закончился — жду следующий".to_string())));
                10
            }
            Err(message) => {
                fails += 1;
                if fails >= 2 {
                    ctx.link_down("youtube");
                }
                offline = 0;
                let w = backoff_secs(fails);
                rep.set(Status::error(format!("{} Повтор через {} с.", message, w)));
                w
            }
        };
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}

async fn session(
    ctx: &ChatCtx,
    client: &reqwest::Client,
    channel: &str,
    mode: &str,
    key: Option<&str>,
    validated: &mut bool,
    rep: &mut Reporter<'_>,
) -> Result<Outcome, String> {
    if mode == "apikey" && !*validated {
        yt::probe_apikey(client, channel, key.unwrap_or("")).await?;
        *validated = true;
    }
    let video = match yt::resolve_live(client, channel).await? {
        Some(id) => id,
        None => return Ok(Outcome::Offline),
    };
    rep.set(Status::checking_with("Эфир найден, подключаю чат…".to_string()));
    // зрители и время начала эфира: опрос живёт, пока идёт эта сессия (при выходе из неё — останавливается, числа YouTube гаснут)
    let _live = live::YoutubeStats::start(
        ctx.clone(),
        client.clone(),
        video.clone(),
        if mode == "apikey" { key.map(|k| k.to_string()) } else { None },
    );
    if mode == "apikey" {
        run_chat_api(ctx, client, &video, key.unwrap_or(""), rep).await
    } else {
        run_chat_nokey(ctx, client, &video, rep).await
    }
}

async fn fetch_chat_page(client: &reqwest::Client, endpoint: &str, body: String) -> Result<Value, String> {
    let r = client
        .post(endpoint)
        .header("Cookie", COOKIE)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| net_err(&e))?;
    if !r.status().is_success() {
        return Err(format!("HTTP {}", r.status().as_u16()));
    }
    let text = r.text().await.map_err(|e| net_err(&e))?;
    serde_json::from_str(&text).map_err(|_| "Непонятный ответ чата YouTube.".to_string())
}

async fn run_chat_nokey(
    ctx: &ChatCtx,
    client: &reqwest::Client,
    video: &str,
    rep: &mut Reporter<'_>,
) -> Result<Outcome, String> {
    let url = format!("https://www.youtube.com/live_chat?is_popout=1&v={}", video);
    let html = client
        .get(&url)
        .header("Cookie", COOKIE)
        .header("Accept-Language", "ru,en;q=0.8")
        .send()
        .await
        .map_err(|e| net_err(&e))?
        .text()
        .await
        .map_err(|e| net_err(&e))?;

    let api_key = between(&html, "\"INNERTUBE_API_KEY\":\"", "\"")
        .ok_or("Не найден служебный ключ страницы чата — YouTube изменил страницу.")?;
    let version = between(&html, "\"INNERTUBE_CONTEXT_CLIENT_VERSION\":\"", "\"")
        .unwrap_or_else(|| "2.20240101.00.00".to_string());
    let init = extract_initial_data(&html)
        .ok_or("Не найдены данные чата — у трансляции нет чата или YouTube изменил страницу.")?;
    let data: Value = serde_json::from_str(init)
        .map_err(|_| "Не удалось разобрать данные чата YouTube.".to_string())?;
    let lcr = &data["contents"]["liveChatRenderer"];
    if lcr.is_null() {
        return Err("У этой трансляции нет чата (или он выключен).".to_string());
    }

    let seq0 = ctx.state.chat.hub.last_seq();
    deliver_actions(ctx, &lcr["actions"]);
    let mut cont = extract_continuation(&lcr["continuations"]);
    // после обрыва свежая страница отдаёт последние сообщения чата: дубли отсекает лента, новые считаем как подтянутые
    ctx.link_up("youtube", ctx.state.chat.hub.last_seq().saturating_sub(seq0));
    rep.set(Status::ok(Some("Эфир идёт — чат подключён".to_string())));

    let endpoint = format!(
        "https://www.youtube.com/youtubei/v1/live_chat/get_live_chat?key={}&prettyPrint=false",
        api_key
    );
    let mut fails = 0u32;
    let mut lost = std::time::Instant::now();
    let mut before_seq = 0u64;
    while let Some((token, timeout)) = cont.take() {
        tokio::time::sleep(Duration::from_millis(timeout.clamp(1500, 8000))).await;
        let body = json!({
            "context": { "client": { "clientName": "WEB", "clientVersion": version, "hl": "ru" } },
            "continuation": token,
        })
        .to_string();
        match fetch_chat_page(client, &endpoint, body).await {
            Err(e) => {
                fails += 1;
                if fails == 1 {
                    lost = std::time::Instant::now();
                    before_seq = ctx.state.chat.hub.last_seq();
                }
                if fails >= 2 {
                    ctx.link_down("youtube");
                }
                if lost.elapsed().as_secs() >= GIVE_UP_SECS {
                    return Err(format!("Чат YouTube не отвечает: {}.", e));
                }
                // тот же токен пробуем снова: когда связь вернётся, YouTube отдаст накопившееся
                cont = Some((token, (3000 * fails as u64).min(15_000)));
            }
            Ok(v) => {
                let was_down = fails >= 2;
                fails = 0;
                let lc = &v["continuationContents"]["liveChatContinuation"];
                if lc.is_null() {
                    if was_down {
                        // токен продолжения протух за время обрыва: начинаем сессию заново, страница отдаст последние сообщения
                        return Err("Токен чата YouTube устарел после обрыва.".to_string());
                    }
                    return Ok(Outcome::Ended); // чат закрыт — эфир закончился
                }
                deliver_actions(ctx, &lc["actions"]);
                if was_down {
                    ctx.link_up("youtube", ctx.state.chat.hub.last_seq().saturating_sub(before_seq));
                }
                cont = extract_continuation(&lc["continuations"]);
            }
        }
    }
    Ok(Outcome::Ended)
}

/// Неудача запроса в режиме API-ключа: запоминает начало обрыва, предупреждает со второй подряд.
/// `true` — терпеть больше нельзя (обрыв дольше `GIVE_UP_SECS`).
fn api_fail(ctx: &ChatCtx, fails: u32, lost: &mut std::time::Instant, before_seq: &mut u64) -> bool {
    if fails == 1 {
        *lost = std::time::Instant::now();
        *before_seq = ctx.state.chat.hub.last_seq();
    }
    if fails >= 2 {
        ctx.link_down("youtube");
    }
    lost.elapsed().as_secs() >= GIVE_UP_SECS
}

async fn run_chat_api(
    ctx: &ChatCtx,
    client: &reqwest::Client,
    video: &str,
    key: &str,
    rep: &mut Reporter<'_>,
) -> Result<Outcome, String> {
    let key = yt::validate_key(key)?;
    let resp = client
        .get("https://www.googleapis.com/youtube/v3/videos")
        .query(&[("part", "liveStreamingDetails"), ("id", video), ("key", key.as_str())])
        .send()
        .await
        .map_err(|e| net_err(&e))?;
    let status = resp.status();
    let body = resp.text().await.map_err(|e| net_err(&e))?;
    if !status.is_success() {
        return Err(yt::api_error_message(&body, status.as_u16()));
    }
    let chat_id = live_chat_id_from(&body).ok_or("У трансляции нет активного чата.")?;
    ctx.link_up("youtube", 0);
    rep.set(Status::ok(Some("Эфир идёт — чат подключён (API-ключ)".to_string())));

    let mut page_token: Option<String> = None;
    let mut first = true;
    let mut fails = 0u32;
    let mut lost = std::time::Instant::now();
    let mut before_seq = 0u64;
    loop {
        let mut query: Vec<(&str, &str)> = vec![
            ("liveChatId", chat_id.as_str()),
            ("part", "snippet,authorDetails"),
            ("key", key.as_str()),
        ];
        if let Some(t) = page_token.as_deref() {
            query.push(("pageToken", t));
        }
        let sent = client
            .get("https://www.googleapis.com/youtube/v3/liveChat/messages")
            .query(&query)
            .send()
            .await;
        let (code, text) = match sent {
            Ok(r) => {
                let code = r.status().as_u16();
                match r.text().await {
                    Ok(t) => (code, t),
                    Err(e) => {
                        fails += 1;
                        if api_fail(ctx, fails, &mut lost, &mut before_seq) {
                            return Err(net_err(&e));
                        }
                        tokio::time::sleep(Duration::from_secs((5 * fails as u64).min(20))).await;
                        continue;
                    }
                }
            }
            Err(e) => {
                fails += 1;
                if api_fail(ctx, fails, &mut lost, &mut before_seq) {
                    return Err(net_err(&e));
                }
                tokio::time::sleep(Duration::from_secs((5 * fails as u64).min(20))).await;
                continue;
            }
        };
        if !(200..300).contains(&code) {
            let reason = api_reason(&text);
            if reason == "liveChatEnded" || reason == "liveChatNotFound" || code == 404 {
                return Ok(Outcome::Ended);
            }
            if reason == "liveChatDisabled" {
                return Err("У этой трансляции выключен чат.".to_string());
            }
            return Err(yt::api_error_message(&text, code));
        }
        let was_down = fails >= 2;
        fails = 0;
        let page = parse_api_page(&text, &ctx.state.chat.hub)?;
        let mut messages = page.messages;
        if first && messages.len() > API_BACKLOG {
            let cut = messages.len() - API_BACKLOG;
            messages.drain(..cut);
        }
        first = false;
        for m in messages {
            ctx.deliver(m);
        }
        if was_down {
            ctx.link_up("youtube", ctx.state.chat.hub.last_seq().saturating_sub(before_seq));
        }
        page_token = page.next.or(page_token);
        tokio::time::sleep(Duration::from_millis(page.interval_ms.max(5000))).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hub() -> ChatHub {
        ChatHub::new()
    }

    #[test]
    fn finds_initial_data_without_regex() {
        let page = r#"var ytInitialDataFoo;<script>window["ytInitialData"] = {"contents":{"a":1}};</script>"#;
        assert_eq!(extract_initial_data(page).unwrap(), r#"{"contents":{"a":1}}"#);
        assert!(extract_initial_data("<html>нет данных</html>").is_none());
        let spaced = "ytInitialData  =   {\"k\":2} ;\n</script>";
        assert_eq!(extract_initial_data(spaced).unwrap(), "{\"k\":2}");
    }

    #[test]
    fn between_works() {
        let html = r#"..."INNERTUBE_API_KEY":"AIzaPublic","next":1..."#;
        assert_eq!(between(html, "\"INNERTUBE_API_KEY\":\"", "\"").unwrap(), "AIzaPublic");
        assert!(between(html, "нет", "\"").is_none());
    }

    #[test]
    fn continuation_is_found_among_kinds() {
        let v = json!([{"timedContinuationData": {"continuation": "TOKEN", "timeoutMs": 4500}}]);
        assert_eq!(extract_continuation(&v).unwrap(), ("TOKEN".to_string(), 4500));
        let v2 = json!([{"invalidationContinuationData": {"continuation": "T2"}}]);
        assert_eq!(extract_continuation(&v2).unwrap(), ("T2".to_string(), 3000));
        assert!(extract_continuation(&json!([])).is_none());
        assert!(extract_continuation(&json!(null)).is_none());
    }

    #[test]
    fn parses_text_message_with_badges_and_custom_emoji() {
        let item = json!({"liveChatTextMessageRenderer": {
            "id": "abc", "timestampUsec": "1700000000000000",
            "authorName": {"simpleText": "Зритель"}, "authorExternalChannelId": "UCzzz",
            "message": {"runs": [
                {"text": "привет "},
                {"emoji": {"emojiId": "x/y", "isCustomEmoji": true, "shortcuts": [":kek:"],
                    "image": {"thumbnails": [{"url": "https://yt3.ggpht.com/a"}, {"url": "//yt3.ggpht.com/b"}]}}},
                {"emoji": {"emojiId": "😀"}}
            ]},
            "authorBadges": [
                {"liveChatAuthorBadgeRenderer": {"icon": {"iconType": "MODERATOR"}}},
                {"liveChatAuthorBadgeRenderer": {"customThumbnail": {"thumbnails": []}}}
            ]}});
        let m = parse_item(&item).unwrap();
        assert_eq!(m.platform, "youtube");
        assert_eq!(m.kind, "message");
        assert_eq!(m.author, "Зритель");
        assert_eq!(m.ts, 1_700_000_000_000);
        assert_eq!(m.author_id.as_deref(), Some("UCzzz"));
        assert_eq!(
            m.badges.iter().map(|b| b.role).collect::<Vec<_>>(),
            vec!["moderator", "subscriber"]
        );
        assert_eq!(m.parts[0], Part::text("привет "));
        assert_eq!(m.parts[1].text, ":kek:");
        assert_eq!(m.parts[1].image.as_deref(), Some("https://yt3.ggpht.com/b"));
        assert_eq!(m.parts[2], Part::text("😀"));
    }

    #[test]
    fn parses_superchat_sticker_and_membership() {
        let paid = json!({"liveChatPaidMessageRenderer": {
            "id": "p1", "authorName": {"simpleText": "Щедрый"},
            "purchaseAmountText": {"simpleText": "₽500.00"},
            "message": {"runs": [{"text": "спасибо"}]}}});
        let m = parse_item(&paid).unwrap();
        assert_eq!(m.kind, "superchat");
        assert_eq!(m.amount.as_deref(), Some("₽500.00"));
        assert_eq!(m.parts, vec![Part::text("спасибо")]);

        // без картинки — прежняя текстовая метка
        let sticker = json!({"liveChatPaidStickerRenderer": {
            "id": "s1", "authorName": {"simpleText": "A"}, "purchaseAmountText": {"simpleText": "$5.00"}}});
        let m = parse_item(&sticker).unwrap();
        assert_eq!((m.kind, m.parts[0].text.as_str()), ("superchat", "[стикер]"));

        let member = json!({"liveChatMembershipItemRenderer": {"id": "m1", "authorName": {"simpleText": "Новичок"}}});
        let m = parse_item(&member).unwrap();
        assert_eq!(m.kind, "member");
        assert!(m.parts.is_empty());
        let e = m.event.unwrap();
        assert_eq!((e.kind.as_str(), e.text.as_str(), e.paid), ("member_new", "стал(а) участником канала", true));
    }

    #[test]
    fn superchat_gets_color_from_message() {
        let paid = json!({"liveChatPaidMessageRenderer": {
            "id": "p1", "authorName": {"simpleText": "Щедрый"}, "purchaseAmountText": {"simpleText": "$5.00"},
            "headerBackgroundColor": 4278239141u64, "message": {"runs": [{"text": "hi"}]}}});
        // 4278239141 = 0xFF00BFA5
        assert_eq!(parse_item(&paid).unwrap().tint.as_deref(), Some("#00bfa5"));
        let none = json!({"liveChatPaidMessageRenderer": {"id": "p2", "authorName": {"simpleText": "A"}}});
        assert_eq!(parse_item(&none).unwrap().tint, None);
    }

    #[test]
    fn sticker_with_image_becomes_sticker_part() {
        let sticker = json!({"liveChatPaidStickerRenderer": {
            "id": "s2", "authorName": {"simpleText": "A"}, "purchaseAmountText": {"simpleText": "$5.00"},
            "moneyChipBackgroundColor": 4294198070u64,
            "sticker": {"thumbnails": [{"url": "//lh3.googleusercontent.com/small=s40"}, {"url": "//lh3.googleusercontent.com/big=s88"}],
                        "accessibility": {"accessibilityData": {"label": "Кот машет лапой"}}}}});
        let m = parse_item(&sticker).unwrap();
        assert_eq!(m.parts[0].kind, Some("sticker"));
        assert_eq!(m.parts[0].image.as_deref(), Some("https://lh3.googleusercontent.com/big=s88"));
        assert_eq!(m.parts[0].text, "Кот машет лапой");
        assert_eq!(m.parts[0].src, Some("youtube"));
        assert!(m.tint.is_some());
        // адрес с чужого сервера не принимается: остаётся текстовая метка
        let evil = json!({"liveChatPaidStickerRenderer": {
            "id": "s3", "authorName": {"simpleText": "A"},
            "sticker": {"thumbnails": [{"url": "https://evil.example/s.png"}], "accessibility": {"accessibilityData": {"label": "x"}}}}});
        let m = parse_item(&evil).unwrap();
        assert_eq!((m.parts[0].image.is_none(), m.parts[0].text.as_str()), (true, "[стикер: x]"));
    }

    #[test]
    fn membership_milestone_and_gifts() {
        let mile = json!({"liveChatMembershipItemRenderer": {
            "id": "m2", "authorName": {"simpleText": "Старожил"},
            "headerPrimaryText": {"runs": [{"text": "Member for "}, {"text": "6"}, {"text": " months"}]},
            "message": {"runs": [{"text": "люблю канал"}]}}});
        let m = parse_item(&mile).unwrap();
        let e = m.event.clone().unwrap();
        assert_eq!((e.kind.as_str(), e.months), ("member_milestone", Some(6)));
        assert_eq!(m.parts, vec![Part::text("люблю канал")]);

        let gift = json!({"liveChatSponsorshipsGiftPurchaseAnnouncementRenderer": {
            "id": "g1", "authorExternalChannelId": "UCg",
            "header": {"liveChatSponsorshipsHeaderRenderer": {
                "authorName": {"simpleText": "Дарящий"},
                "primaryText": {"runs": [{"text": "Gifted "}, {"text": "5"}, {"text": " memberships"}]}}}}});
        let m = parse_item(&gift).unwrap();
        assert_eq!((m.kind, m.author.as_str()), ("member", "Дарящий"));
        assert_eq!(m.event.unwrap().count, Some(5));

        let got = json!({"liveChatSponsorshipsGiftRedemptionAnnouncementRenderer": {
            "id": "g2", "authorName": {"simpleText": "Счастливчик"},
            "message": {"runs": [{"text": "received a gift membership by "}, {"text": "Дарящий"}]}}});
        let m = parse_item(&got).unwrap();
        let e = m.event.unwrap();
        assert_eq!(e.kind, "member_gift_received");
        assert!(e.text.ends_with("Дарящий"));
    }

    #[test]
    fn custom_emoji_and_links_in_runs() {
        let msg = json!({"runs": [
            {"text": "см. "},
            {"text": "example.com", "navigationEndpoint": {"urlEndpoint": {"url": "https://example.com"}}},
            {"emoji": {"emojiId": "UC/abc", "isCustomEmoji": true, "shortcuts": [":kot:"],
                       "image": {"thumbnails": [{"url": "https://yt3.ggpht.com/emoji=w48"}]}}},
            {"emoji": {"emojiId": "UC/evil", "isCustomEmoji": true, "shortcuts": [":evil:"],
                       "image": {"thumbnails": [{"url": "https://evil.example/e.png"}]}}}]});
        let parts = parse_runs(&msg);
        assert_eq!(parts[1].kind, Some("link"));
        assert_eq!((parts[2].kind, parts[2].src), (Some("emote"), Some("youtube")));
        assert!(parts[2].image.is_some());
        assert_eq!(parts[3], Part::text(":evil:"));
    }

    /// Образцы из tests/chat-samples/youtube-items.json: каждый вид разбирается в ожидаемый вид сообщения.
    #[test]
    fn sample_file_items_parse_as_expected() {
        let all: Value = serde_json::from_str(include_str!("../../../tests/chat-samples/youtube-items.json")).unwrap();
        let h = hub();
        let expect = [
            ("text_with_custom_emoji_and_link", "message", None),
            ("superchat", "superchat", None),
            ("supersticker", "superchat", None),
            ("member_new", "member", Some("member_new")),
            ("member_milestone", "member", Some("member_milestone")),
            ("gift_purchase", "member", Some("member_gift")),
            ("gift_redemption", "member", Some("member_gift_received")),
            ("unknown", "system", None),
        ];
        for (name, kind, event) in expect {
            let action = json!({"addChatItemAction": {"item": all[name].clone()}});
            let m = parse_action(&action, &h).unwrap_or_else(|| panic!("образец {} не разобран", name));
            assert_eq!(m.kind, kind, "образец {}", name);
            assert_eq!(m.event.as_ref().map(|e| e.kind.as_str()), event, "образец {}", name);
        }
    }

    #[test]
    fn unknown_renderer_becomes_one_system_line() {
        let h = hub();
        let act = json!({"addChatItemAction": {"item": {"liveChatNewThingRenderer": {"id": "x"}}}});
        let m = parse_action(&act, &h).unwrap();
        assert_eq!(m.kind, "system");
        assert_eq!(m.id, "unk-liveChatNewThingRenderer");
        // заглушка и приветствие чата — не событие
        let ph = json!({"addChatItemAction": {"item": {"liveChatPlaceholderItemRenderer": {"id": "x"}}}});
        assert!(parse_action(&ph, &h).is_none());
    }

    #[test]
    fn unknown_or_idless_items_are_skipped() {
        assert!(parse_item(&json!({"somethingElse": {}})).is_none());
        assert!(parse_item(&json!({"liveChatTextMessageRenderer": {"authorName": {"simpleText": "A"}}})).is_none());
    }

    #[test]
    fn moderator_actions_use_known_authors() {
        let h = hub();
        let item = json!({"liveChatTextMessageRenderer": {
            "id": "m9", "authorName": {"simpleText": "Спамер"}, "authorExternalChannelId": "UCspam",
            "message": {"runs": [{"text": "купи слона"}]}}});
        h.push(parse_item(&item).unwrap());

        let removed = parse_action(&json!({"removeChatItemAction": {"targetItemId": "m9"}}), &h).unwrap();
        assert_eq!(removed.kind, "system");
        assert_eq!(removed.parts[0].text, "сообщение от Спамер удалено модератором");
        let unknown = parse_action(&json!({"removeChatItemAction": {"targetItemId": "zzz"}}), &h).unwrap();
        assert_eq!(unknown.parts[0].text, "сообщение удалено модератором");

        let banned = parse_action(
            &json!({"markChatItemsByAuthorAsDeletedAction": {"externalChannelId": "UCspam"}}),
            &h,
        )
        .unwrap();
        assert!(banned.parts[0].text.contains("Спамер"));

        let added = parse_action(&json!({"addChatItemAction": {"item": item.clone()}}), &h).unwrap();
        assert_eq!(added.id, "m9");
        assert!(parse_action(&json!({"addLiveChatTickerItemAction": {}}), &h).is_none());
    }

    #[test]
    fn rfc3339_matches_reference_values() {
        assert_eq!(parse_rfc3339_ms("2024-01-02T03:04:05.123+00:00"), Some(1_704_164_645_123));
        assert_eq!(parse_rfc3339_ms("2024-01-02T03:04:05.123456Z"), Some(1_704_164_645_123));
        assert_eq!(parse_rfc3339_ms("2024-01-02T05:04:05+02:00"), Some(1_704_164_645_000));
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339_ms("2000-02-29T23:59:59.5Z"), Some(951_868_799_500));
        assert_eq!(parse_rfc3339_ms("2024-03-10T12:00:00-05:00"), Some(1_710_090_000_000));
        assert_eq!(parse_rfc3339_ms("не время"), None);
        assert_eq!(parse_rfc3339_ms("2024-13-xxT00:00:00Z"), None);
    }

    #[test]
    fn parses_api_page_with_all_event_types() {
        let h = hub();
        let body = r#"{
          "nextPageToken": "NEXT", "pollingIntervalMillis": 7000,
          "items": [
            {"id": "a1", "snippet": {"type": "textMessageEvent", "publishedAt": "2024-01-02T03:04:05.123Z",
               "displayMessage": "привет"},
             "authorDetails": {"displayName": "Зритель", "channelId": "UC1", "isChatModerator": true}},
            {"id": "a2", "snippet": {"type": "superChatEvent", "publishedAt": "2024-01-02T03:04:06Z",
               "superChatDetails": {"amountDisplayString": "₽100.00", "userComment": "держи"}},
             "authorDetails": {"displayName": "Щедрый", "channelId": "UC2"}},
            {"id": "a3", "snippet": {"type": "newSponsorEvent", "publishedAt": "2024-01-02T03:04:07Z"},
             "authorDetails": {"displayName": "Новый", "channelId": "UC3"}},
            {"id": "a4", "snippet": {"type": "messageDeletedEvent", "publishedAt": "2024-01-02T03:04:08Z",
               "messageDeletedDetails": {"deletedMessageId": "a1"}}, "authorDetails": {"displayName": "Мод"}},
            {"id": "a5", "snippet": {"type": "userBannedEvent", "publishedAt": "2024-01-02T03:04:09Z",
               "userBannedDetails": {"bannedUserDetails": {"displayName": "Плохой"}, "banType": "temporary", "banDurationSeconds": "300"}},
             "authorDetails": {"displayName": "Мод"}},
            {"id": "a6", "snippet": {"type": "fanFundingEvent"}, "authorDetails": {}}
          ]}"#;
        let page = parse_api_page(body, &h).unwrap();
        assert_eq!(page.next.as_deref(), Some("NEXT"));
        assert_eq!(page.interval_ms, 7000);
        assert_eq!(page.messages.len(), 6); // неизвестный тип — служебная строка
        assert_eq!(page.messages[0].parts[0].text, "привет");
        assert_eq!(page.messages[0].ts, 1_704_164_645_123);
        assert_eq!(page.messages[0].badges[0].role, "moderator");
        assert_eq!(page.messages[1].kind, "superchat");
        assert_eq!(page.messages[1].amount.as_deref(), Some("₽100.00"));
        assert_eq!(page.messages[2].kind, "member");
        assert_eq!(page.messages[2].event.as_ref().unwrap().kind, "member_new");
        assert_eq!(page.messages[5].kind, "system");
        assert_eq!(page.messages[5].id, "unk-fanFundingEvent");
        assert_eq!(page.messages[3].kind, "system");
        assert_eq!(page.messages[4].parts[0].text, "Плохой получил(а) таймаут (300 сек)");
    }

    #[test]
    fn text_message_gets_largest_safe_avatar() {
        let item = json!({"liveChatTextMessageRenderer": {
            "id": "av1", "timestampUsec": "1700000000000000",
            "authorName": {"simpleText": "Зритель"}, "authorExternalChannelId": "UCzzz",
            "authorPhoto": {"thumbnails": [
                {"url": "https://yt4.ggpht.com/a=s32-c-k", "width": 32, "height": 32},
                {"url": "//yt4.ggpht.com/a=s64-c-k", "width": 64, "height": 64}]},
            "message": {"runs": [{"text": "привет"}]}}});
        let m = parse_item(&item).unwrap();
        assert_eq!(m.avatar.as_deref(), Some("https://yt4.ggpht.com/a=s64-c-k"));
        // самая крупная небезопасная пропускается — берётся предыдущая годная
        let item2 = json!({"liveChatTextMessageRenderer": {
            "id": "av2", "authorName": {"simpleText": "Зритель"},
            "authorPhoto": {"thumbnails": [{"url": "https://yt4.ggpht.com/ok"}, {"url": "javascript:alert(1)"}]},
            "message": {"runs": [{"text": "x"}]}}});
        assert_eq!(parse_item(&item2).unwrap().avatar.as_deref(), Some("https://yt4.ggpht.com/ok"));
        // нет фото — нет аватарки, сообщение всё равно разобрано
        let item3 = json!({"liveChatTextMessageRenderer": {
            "id": "av3", "authorName": {"simpleText": "Зритель"}, "message": {"runs": [{"text": "x"}]}}});
        assert_eq!(parse_item(&item3).unwrap().avatar, None);
        let item4 = json!({"liveChatTextMessageRenderer": {
            "id": "av4", "authorName": {"simpleText": "Зритель"}, "authorPhoto": {"thumbnails": []},
            "message": {"runs": [{"text": "x"}]}}});
        assert_eq!(parse_item(&item4).unwrap().avatar, None);
    }

    #[test]
    fn api_item_takes_profile_image_url() {
        let h = hub();
        let body = r#"{"items": [
            {"id": "p1", "snippet": {"type": "textMessageEvent", "publishedAt": "2024-01-02T03:04:05Z", "displayMessage": "привет"},
             "authorDetails": {"displayName": "Зритель", "channelId": "UC1", "profileImageUrl": "https://yt3.ggpht.com/me=s88-c-k"}},
            {"id": "p2", "snippet": {"type": "textMessageEvent", "publishedAt": "2024-01-02T03:04:06Z", "displayMessage": "и я"},
             "authorDetails": {"displayName": "Без фото", "channelId": "UC2", "profileImageUrl": "http://insecure.example/a.png"}}
          ]}"#;
        let page = parse_api_page(body, &h).unwrap();
        assert_eq!(page.messages[0].avatar.as_deref(), Some("https://yt3.ggpht.com/me=s88-c-k"));
        assert_eq!(page.messages[1].avatar, None);
    }

    #[test]
    fn api_page_errors_and_reasons() {
        assert!(parse_api_page("не json", &hub()).is_err());
        let empty = parse_api_page("{}", &hub()).unwrap();
        assert!(empty.messages.is_empty() && empty.next.is_none() && empty.interval_ms == 6000);
        assert_eq!(api_reason(r#"{"error":{"errors":[{"reason":"liveChatEnded"}]}}"#), "liveChatEnded");
        assert_eq!(api_reason("мусор"), "");
        assert_eq!(
            live_chat_id_from(r#"{"items":[{"liveStreamingDetails":{"activeLiveChatId":"CHAT1"}}]}"#).unwrap(),
            "CHAT1"
        );
        assert!(live_chat_id_from(r#"{"items":[]}"#).is_none());
    }

    #[test]
    fn offline_waits_grow_and_stop_growing() {
        let v: Vec<u64> = (0..6).map(offline_secs).collect();
        assert_eq!(v, vec![20, 30, 45, 60, 60, 60]);
    }
}
