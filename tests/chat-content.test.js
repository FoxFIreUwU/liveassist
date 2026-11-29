// Проверки содержимого сообщений чата: единый формат (v2), защита, образцы каждого вида. Запуск: npm run test:js (нужен только Node 18+).
// Образцы лежат в tests/chat-samples/: messages.json (готовые сообщения, как их отдаёт Rust), hostile.json (враждебные),
// twitch-irc.txt и youtube-items.json (сырые данные площадок — их читают тесты Rust). Рисование — tests/browser-chat-content.py.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
require('../frontend/js/wlooks.js');
const chat = require('../frontend/js/wchat.js');
const F = chat.fmt;
const S = path.join(__dirname, 'chat-samples');
const messages = JSON.parse(fs.readFileSync(path.join(S, 'messages.json'), 'utf8'));
const hostile = JSON.parse(fs.readFileSync(path.join(S, 'hostile.json'), 'utf8'));
const D = SAW.defaults(chat.schema);

test('образцы: каждый вид сообщения проходит normMsg и остаётся читаемым', () => {
  const names = Object.keys(messages);
  assert.ok(names.length >= 20, 'образцов мало: ' + names.length);
  names.forEach((n) => {
    const m = F.normMsg(messages[n]);
    assert.ok(m, n + ': сообщение отброшено');
    assert.equal(m.seq, messages[n].seq);
    assert.ok(Array.isArray(m.parts), n);
    // повторная нормализация ничего не меняет (идемпотентность)
    assert.deepEqual(F.normMsg(m), m, n + ': normMsg не идемпотентна');
  });
});

test('образцы: поля формата v2 сохраняются', () => {
  const g = (n) => F.normMsg(messages[n]);
  assert.equal(g('action').action, true);
  assert.deepEqual(g('reply').reply, { author: 'Anna', text: 'как дела' });
  assert.deepEqual(g('first_and_highlight').flags, ['first', 'highlighted']);
  assert.equal(g('gigantified').parts[0].big, true);
  assert.equal(g('cheer').parts[0].type, 'cheer');
  assert.equal(g('cheer').parts[0].amount, 100);
  assert.equal(g('cheer').bits, 100);
  assert.deepEqual(g('mention_and_link').parts.map((p) => p.type), ['text', 'link', 'text', 'mention']);
  assert.equal(g('gif').parts[0].type, 'gif');
  assert.equal(g('emote_7tv_with_alt').parts[0].alts[0].src, 'bttv');
  assert.equal(g('event_sub').kind, 'event');
  assert.equal(g('event_sub').event.type, 'sub');
  assert.equal(g('event_sub').event.paid, true);
  assert.equal(g('event_raid').event.viewers, 42);
  assert.equal(g('event_announcement').tint, '#00a1ff');
  assert.equal(g('superchat_tint').tint, '#00bfa5');
  assert.equal(g('sticker').parts[0].type, 'sticker');
  assert.equal(g('member_milestone').event.months, 6);
  assert.equal(g('member_gift').event.count, 5);
  assert.equal(g('member_new').kind, 'member');
});

test('старый формат (только parts «текст / картинка») читается как раньше', () => {
  const old = { seq: 1, id: 'a', platform: 'twitch', kind: 'message', author: 'Fox', color: '#ff0000', badges: [{ role: 'moderator', label: 'Модератор' }],
    parts: [{ text: 'hi ' }, { text: 'Kappa', image: 'https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/2.0' }], ts: 5, amount: null };
  const m = F.normMsg(old);
  assert.equal(m.parts[1].type, 'emote');
  assert.equal(m.parts[1].src, 'twitch');
  assert.equal(m.parts[0].text, 'hi ');
  assert.equal(m.color, '#ff0000');
  assert.equal(m.badges[0].role, 'moderator');
  // демо-сообщения виджета (kind: 'chat') тоже проходят
  chat.demo(Date.now()).forEach((d) => assert.ok(F.normMsg(d), 'демо ' + d.seq));
});

test('защита: чужой сервер, http, javascript: — картинка становится текстом', () => {
  ['foreign_image_host', 'http_image', 'javascript_image'].forEach((n) => {
    const m = F.normMsg(hostile[n]);
    assert.equal(m.parts[0].image, undefined, n);
    assert.equal(m.parts[0].type, 'text', n);
    assert.equal(m.parts[0].text, 'x');
  });
});

test('защита: белый список адресов картинок', () => {
  const ok = ['https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/2.0', 'https://cdn.7tv.app/emote/a/2x.webp', 'https://cdn.betterttv.net/emote/a/2x',
    'https://cdn.frankerfacez.com/emote/1/2', 'https://media2.giphy.com/media/x/giphy.gif', 'https://i.giphy.com/x.gif', 'https://media.tenor.com/a/b.gif',
    'https://www.gstatic.com/youtube/img/emojis/x.png', 'https://lh3.googleusercontent.com/a=s88'];
  ok.forEach((u) => assert.equal(F.imageOk(u), true, u));
  const bad = ['http://static-cdn.jtvnw.net/a.png', 'https://evil.example/a.png', 'https://static-cdn.jtvnw.net.evil.example/a.png', 'https://static-cdn.jtvnw.net:8443/a.png',
    'https://user@static-cdn.jtvnw.net/a.png', 'https://www.gstatic.com/other/a.png', 'https://mediax.giphy.com/a.gif', 'https://media.giphy.com.evil.example/a.gif',
    'javascript:alert(1)', 'data:image/png;base64,AAAA', 'https://static-cdn.jtvnw.net/a b.png', 'https://static-cdn.jtvnw.net/a"b.png', '//static-cdn.jtvnw.net/a.png',
    'https://static-cdn.jtvnw.net/' + 'a'.repeat(400), '', null, undefined, 42, {}];
  bad.forEach((u) => assert.equal(F.imageOk(u), false, String(u).slice(0, 60)));
});

test('защита: «странный» текст и лимиты', () => {
  assert.equal(F.cleanText('a\u202eb\u200bc\u0000d', 50), 'abcd');
  assert.equal(F.cleanText('раз\nдва\tтри', 50), 'раз два три');
  assert.equal(F.cleanText('a\u0300\u0301\u0302\u0303\u0304b', 50), 'a\u0300\u0301b');
  assert.equal(F.cleanText('!'.repeat(100), 200).length, 16);
  assert.equal(F.cleanText('ab'.repeat(75), 500).length, 100);
  assert.equal(F.cleanText('abcdef', 3), 'abc');
  assert.equal(F.cleanText('Привет, мир! 😀👍🏽', 50), 'Привет, мир! 😀👍🏽');
  assert.equal(F.cleanText(null, 5), '');
  assert.equal(F.cleanText('😀'.repeat(10), 3).length, 2, 'не режем эмодзи пополам');
  const m = F.normMsg(hostile.bidi_and_zalgo);
  assert.equal(m.parts[0].text.indexOf('\u202e'), -1);
  assert.ok(F.normMsg(hostile.flood).parts[0].text.length <= 200);
  const huge = F.normMsg(hostile.huge_parts);
  assert.ok(huge.parts.length <= 60);
  assert.ok(huge.parts.reduce((s, p) => s + p.text.length, 0) <= 800);
  assert.ok(F.normMsg({ seq: 1, platform: 'twitch', kind: 'message', author: 'N'.repeat(500) + 'x'.repeat(0), parts: [], ts: 1 }).author.length <= 40);
});

test('защита: разметка в тексте остаётся текстом, цвета и виды проверяются', () => {
  const m = F.normMsg(hostile.html_in_text);
  assert.equal(m.parts[0].text, '<img src=x onerror=alert(1)>');       // это текст: страница строит его через textContent
  assert.equal(m.author, '<b>Evil</b>');
  assert.equal(F.normMsg(hostile.unknown_part_type).parts[0].type, 'text');
  const e = F.normMsg(hostile.bad_event);
  assert.equal(e.event, undefined);
  assert.equal(e.kind, 'message', 'событие без допустимого вида — обычное сообщение');
  const c = F.normMsg(hostile.bad_colors);
  assert.equal(c.color, null);
  assert.equal(c.tint, undefined);
  assert.equal(F.normMsg(null), null);
  assert.equal(F.normMsg({ parts: 'x' }), null);
  assert.equal(F.normMsg({ seq: 1, parts: [], kind: 'weird', platform: 'Bad Platform!' }).kind, 'message');
  assert.equal(F.normMsg({ seq: 1, parts: [], platform: 'Bad Platform!' }).platform, 'twitch');
});

test('источники эмоутов: запасной берётся, когда основной выключен', () => {
  const p = F.normMsg(messages.emote_7tv_with_alt).parts[0];
  assert.equal(F.pickImage(p, { em7tv: true, emBttv: true }).src, '7tv');
  assert.equal(F.pickImage(p, { em7tv: false, emBttv: true }).src, 'bttv');
  assert.equal(F.pickImage(p, { em7tv: false, emBttv: false }), null);
  // свои эмоуты Twitch переключателями не выключаются
  const tw = F.normMsg(messages.emote_twitch).parts[0];
  assert.equal(F.pickImage(tw, { em7tv: false, emBttv: false, emFfz: false }).src, 'twitch');
});

test('сообщения только из эмодзи и эмоутов', () => {
  const v = { showEmotes: true, em7tv: true, emBttv: true, emFfz: true };
  const mk = (parts) => F.normMsg({ seq: 1, platform: 'twitch', kind: 'message', author: 'a', parts: parts, ts: 1 });
  assert.equal(F.emojiOnly(mk([{ text: '😀😀' }]), v), true);
  assert.equal(F.emojiOnly(mk([{ text: '👍🏽 ' }, { text: '❤️' }]), v), true);
  assert.equal(F.emojiOnly(mk([{ text: 'привет 😀' }]), v), false);
  assert.equal(F.emojiOnly(mk([{ text: '123' }]), v), false, 'цифры — не эмодзи');
  assert.equal(F.emojiOnly(mk([{ text: '😀'.repeat(9) }]), v), false, 'больше 8 — обычный размер');
  assert.equal(F.emojiOnly(F.normMsg(messages.emote_twitch), v), false, 'есть текст рядом');
  assert.equal(F.emojiOnly(F.normMsg(messages.emote_old_format), v), true);
  assert.equal(F.emojiOnly(F.normMsg(messages.emote_old_format), { showEmotes: false }), false);
  assert.equal(F.emojiOnly(mk([]), v), false);
});

test('цвет cheermote по ступеням', () => {
  assert.equal(F.cheerColor(1), '#979797');
  assert.equal(F.cheerColor(100), '#9c3ee8');
  assert.equal(F.cheerColor(1500), '#1db2a5');
  assert.equal(F.cheerColor(10000), '#f43021');
});

test('фильтр: события, команды, «первое сообщение»', () => {
  const v = SAW.clean(chat.schema, {});
  const n = (name) => F.normMsg(messages[name]);
  assert.equal(chat.accept(n('event_sub'), v), true);
  assert.equal(chat.accept(n('event_sub'), Object.assign({}, v, { showEvents: false })), false);
  // подписки YouTube (kind member) переключатель событий не трогает — это «платные»
  assert.equal(chat.accept(n('member_new'), Object.assign({}, v, { showEvents: false })), true);
  const cmd = F.normMsg({ seq: 99, platform: 'twitch', kind: 'message', author: 'a', parts: [{ text: '!song' }], ts: 1 });
  assert.equal(chat.accept(cmd, v), false);
  const evCmd = F.normMsg({ seq: 98, platform: 'twitch', kind: 'event', author: 'a', parts: [{ text: '!song' }], ts: 1, event: { type: 'sub', title: 'x', text: 'y' } });
  assert.equal(chat.accept(evCmd, v), true, 'у события текст, начинающийся с «!», не прячем');
});

test('настройки показа: умолчания и сохранение при выборе готового стиля', () => {
  ['always', 'showEvents', 'showReply', 'showFirst', 'links', 'paidTint', 'em7tv', 'emBttv', 'emFfz', 'showGifs', 'gifAnim', 'gifMax', 'bigEmoji', 'bigEmojiK', 'bots', 'hideCmd'].forEach((k) => {
    assert.ok(chat.schema.sections.some((s) => s.fields.some((f) => f.key === k)), 'нет настройки ' + k);
    assert.ok(chat.keep.indexOf(k) >= 0, k + ' должна сохраняться при смене стиля');
  });
  assert.equal(D.always, false);
  assert.equal(D.showGifs, true);
  assert.equal(D.links, 'show');
  assert.equal(D.gifMax, 20);
  const c = SAW.clean(chat.schema, { links: 'evil', gifMax: 99999, bigEmojiK: 'x', em7tv: 'no' });
  assert.equal(c.links, 'show');
  assert.equal(c.gifMax, 100);
  assert.equal(c.bigEmojiK, 2);
});

test('нет innerHTML и других путей для чужой разметки в коде чата', () => {
  ['frontend/js/wchat.js', 'frontend/js/chat.js', 'src-tauri/overlay/overlay.js'].forEach((f) => {
    const src = fs.readFileSync(path.join(__dirname, '..', f), 'utf8');
    assert.doesNotMatch(src, /\.innerHTML\s*=|insertAdjacentHTML|\.outerHTML\s*=|document\.write\s*\(|new Function\s*\(|\beval\s*\(/, f);
  });
});

test('образцы YouTube и Twitch на месте (их разбирают тесты Rust)', () => {
  const yt = JSON.parse(fs.readFileSync(path.join(S, 'youtube-items.json'), 'utf8'));
  assert.ok(Object.keys(yt).length >= 8);
  const irc = fs.readFileSync(path.join(S, 'twitch-irc.txt'), 'utf8').split('\n').filter((l) => l && l[0] !== '#');
  assert.ok(irc.length >= 20);
  irc.forEach((l) => assert.match(l, /^(message|event|system|room|notice|ignore)\|/, l.slice(0, 40)));
});
