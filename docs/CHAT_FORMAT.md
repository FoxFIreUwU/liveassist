# Формат сообщения чата (v2)

Одно сообщение — один JSON-объект. Его строит Rust (`src-tauri/src/chat/`), отдаёт окну, оверлею и виджету «Чат»; читает
`frontend/js/wchat.js` (`SAW.chat.fmt.normMsg`) и лента окна `chat.js`. **Все поля v2 необязательны**: сообщение старого вида
(только `parts` из «текст / картинка») читается как раньше.

```jsonc
{
  "seq": 17, "id": "…", "platform": "twitch" | "youtube",
  "kind": "message" | "superchat" | "member" | "event" | "system",
  "author": "Fox", "color": "#RRGGBB", "badges": [{"role": "moderator", "label": "Модератор"}],
  "parts": [ /* части, см. ниже */ ],
  "ts": 1700000000000, "amount": "500 ₽" | "100 бит", "avatar": "https://…",

  // v2 (необязательно):
  "action": true,                       // /me — курсивом цветом ника
  "reply": {"author": "Anna", "text": "…"},   // «в ответ на…»
  "flags": ["first", "highlighted", "gigantified", "animated"],
  "bits": 100,                          // сколько битов отправлено
  "tint": "#00bfa5",                    // цвет от площадки: суперчат YouTube, объявление Twitch
  "event": {"type": "sub", "title": "Подписка", "text": "…", "paid": true,
            "count": 5, "months": 12, "viewers": 42, "streak": 6, "tier": "1", "to": "Lucky", "color": "#RRGGBB"}
}
```

## Части (`parts`)

У обычного текста только `text`. Остальное необязательно; **`text` читаем всегда** (подпись или сам текст) — если картинка не нужна
или запрещена, показывается он.

| `type` | Что это | Дополнительные поля |
|---|---|---|
| (нет) / `text` | обычный текст | — |
| `emote` | эмоут (картинка без `type`, но с `image`, тоже эмоут) | `image`, `src` (`twitch`·`7tv`·`bttv`·`ffz`·`youtube`), `alts` (запасные источники `[{src, image}]`), `big` (гигантский) |
| `cheer` | cheermote Twitch (`Cheer100`) | `amount`, `image` (необязательно) |
| `mention` | `@имя` | — |
| `link` | ссылка (только показ, не кликается) | — |
| `sticker` | суперстикер YouTube | `image` |
| `gif` | гифка из чата Twitch | `image` |

Неизвестный `type` читается как текст.

## События (`event`)

`type`: Twitch — `sub`, `resub`, `subgift`, `submysterygift`, `giftpaidupgrade`, `primepaidupgrade`, `raid`, `ritual`,
`bitsbadgetier`, `announcement`, `milestone`, а также любой другой `msg-id` (показывается подпись самого Twitch);
YouTube — `member_new`, `member_milestone`, `member_gift`, `member_gift_received`.
`title` и `text` — готовые русские подписи; числа — для тех, кто оформляет событие сам. `paid: true` — событие с деньгами:
виджет рисует его как платное сообщение. Текст зрителя (сообщение к подписке, объявление) — в `parts`, он может быть пустым.
Событие без допустимого `type` читается как обычное сообщение.

Twitch: `kind: "event"`. YouTube: `kind: "member"` (платное, как раньше) + `event`.

## Защита (всё, что приходит снаружи)

Два замка — `sanitize` в Rust (`chat/mod.rs`, вызывается в `ChatHub::push`) и `normMsg` в JS; правила одинаковые:

- Картинки: только `https://`, только серверы из списка (`IMG_HOSTS` в `wchat.js` и `chat/mod.rs` — **менять в обоих местах**):
  `static-cdn.jtvnw.net`, `cdn.7tv.app`, `cdn.betterttv.net`, `cdn.frankerfacez.com`, `d3aqoihi2n8ty8.cloudfront.net` (cheermote),
  `yt3.ggpht.com`, `yt4.ggpht.com`, `lh3.googleusercontent.com`, `www.gstatic.com` (только `/youtube/`), `i.giphy.com`, `media*.giphy.com`,
  `media.tenor.com`, `c.tenor.com`. Без порта, без пробелов и кавычек, не длиннее 400 знаков. Иначе картинка → обычный текст.
- Текст: переводы строк → пробел; управляющие знаки и «перевороты» направления письма убираются; значков над буквой не больше двух;
  один знак подряд не больше 16 раз; слово не длиннее 100; часть не длиннее 200; всё сообщение не длиннее 800; частей не больше 60;
  ник 40, подпись значка 40, сумма 24, `reply.text` 100, `event.text` 200.
- Цвета (`color`, `tint`, `event.color`) — только `#RRGGBB`.
- В страницу всё попадает через `createElement` / `textContent`; `innerHTML` с чужими данными нет (проверяет `tests/chat-content.test.js`).

## Twitch: откуда что берётся

PRIVMSG: `\u0001ACTION` → `action`; `reply-parent-*` → `reply` (приставка `@имя ` из текста убирается); `first-msg=1` → `first`;
`msg-id=highlighted-message` / `gigantified-emote-message` / `animated-message` → флаги; `bits` → `bits`, `amount` и cheermote по словам вида
`Cheer100` (слово считается cheermote, если число не больше ещё не «израсходованных» битов); `gifs` → части `gif`.
Тег `gifs`: записи `начало-конец|id|адрес` через запятую, позиции в символах, как у `emotes`;
при равном начале гифка выигрывает у эмоута. USERNOTICE → `event`; подарки из раздачи (`msg-param-community-gift-id`) по одному не
показываются — итог в событии `submysterygift`. ROOMSTATE: ID канала (`room-id`) запускает загрузку каналовых эмоутов, о смене **одного** режима чата —
служебная строка (полный набор при входе молчит). NOTICE: известные `msg-id` → служебная строка; переключения режимов пропускаются (их показывает ROOMSTATE).

## Эмоуты

Приоритет: эмоуты самого Twitch → каналовые → глобальные; внутри уровня 7TV → BTTV → FFZ. Для слова выбирается первый найденный, остальные
источники идут в `alts` — выключив источник в настройках виджета, зритель увидит эмоут из следующего, а не пустое место.

## Образцы и тесты

`tests/chat-samples/`: `messages.json` (готовые сообщения), `hostile.json` (враждебные), `twitch-irc.txt` (сырые строки IRC с ожидаемым видом),
`youtube-items.json` (сырые элементы чата). Новый вид сообщения: сначала образец, потом разбор. Проверки: `npm run test:chat` (Node + Chromium),
`cargo test` (Rust читает те же образцы; в среде разработки Rust не запускался).
