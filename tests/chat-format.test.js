// Проверки единого формата сообщений чата (задача 00): разбор старых и новых сообщений, лимиты, безопасность адресов.
// Запуск: npm run test:js (нужен Node 18+). Отрисовку в браузере проверяют остальные browser-*.py.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
const chat = require('../frontend/js/wchat.js');
const N = chat.normalize;
const ok = (over) => Object.assign({ seq: 1, id: 'a1', platform: 'twitch', kind: 'message', author: 'viewer', parts: [{ text: 'hi' }], ts: 1000 }, over);
const EMOTE = 'https://cdn.7tv.app/emote/1/2x.webp';

test('старое сообщение (text + image) читается как раньше', () => {
  const m = N({ seq: 5, id: 'x', platform: 'twitch', kind: 'message', author: 'Ann', ts: 42,
    parts: [{ text: 'привет ' }, { text: 'Kappa', image: EMOTE }],
    badges: [{ role: 'moderator', label: 'Модератор' }] });
  assert.equal(m.kind, 'message');
  assert.deepEqual(m.parts[0], { type: 'text', text: 'привет ', image: null });
  assert.deepEqual(m.parts[1], { type: 'emote', text: 'Kappa', image: EMOTE });
  assert.equal(m.badges[0].role, 'moderator');
  assert.equal(m.onlyEmotes, false);
  assert.equal(m.ts, 42);
});

test('сообщение только из эмоутов помечается onlyEmotes', () => {
  assert.equal(N(ok({ parts: [{ text: 'A', image: EMOTE }, { text: ' ' }, { text: 'B', image: EMOTE }] })).onlyEmotes, true);
  assert.equal(N(ok({ parts: [{ text: 'A', image: EMOTE }, { text: 'текст' }] })).onlyEmotes, false);
  assert.equal(N(ok({ parts: [{ text: '   ' }] })).onlyEmotes, false);
});

test('небезопасный адрес картинки превращается в текст, а не в эмоут', () => {
  const bad = ['http://cdn.x/a.png', 'javascript:alert(1)', 'https://x.y/a"b.png', 'https://x.y/a b.png',
    'https://x.y/<i>.png', 'data:image/png;base64,AAAA', 42, 'https://' + 'a'.repeat(500)];
  for (const image of bad) {
    const m = N(ok({ parts: [{ type: 'emote', text: 'E', image }] }));
    assert.equal(m.parts[0].type, 'text', 'адрес должен быть отброшен: ' + String(image).slice(0, 30));
    assert.equal(m.parts[0].image, null);
  }
});

test('неизвестный вид вставки становится текстом', () => {
  const m = N(ok({ parts: [{ type: 'hologram', text: 'x' }, { type: 'cheer', text: 'cheer100', bits: 100 }] }));
  assert.equal(m.parts[0].type, 'text');
  assert.equal(m.parts[1].type, 'cheer');
  assert.equal(m.parts[1].bits, 100);
});

test('неизвестный вид сообщения → системная строка, лента не ломается', () => {
  const m = N(ok({ kind: 'something_new', parts: [{ text: 'текст' }] }));
  assert.equal(m.kind, 'system');
  assert.equal(m.parts[0].text, 'текст');
});

test('события сохраняют свой вид и заголовок', () => {
  const m = N(ok({ kind: 'sub', title: 'Новая подписка: Ann', parts: [{ text: 'Спасибо!' }] }));
  assert.equal(m.kind, 'sub');
  assert.equal(m.title, 'Новая подписка: Ann');
  assert.equal(N(ok({ kind: 'raid', parts: [] })).title, '');
});

test('лимиты: вставки, текст, заголовок, ответ, значки', () => {
  const many = Array.from({ length: 300 }, () => ({ text: 'a' }));
  assert.equal(N(ok({ parts: many })).parts.length, 200);
  assert.equal(Array.from(N(ok({ parts: [{ text: 'я'.repeat(1000) }] })).parts[0].text).length, 500);
  assert.equal(Array.from(N(ok({ kind: 'raid', title: 't'.repeat(999), parts: [] })).title).length, 160);
  assert.equal(Array.from(N(ok({ reply: { author: 'a', text: 'b'.repeat(999) } })).reply.text).length, 120);
  assert.equal(N(ok({ badges: Array.from({ length: 20 }, () => ({ role: 'vip', label: 'VIP' })) })).badges.length, 8);
});

test('bits: отрицательные и нечисловые значения → 0, огромное — ограничено', () => {
  assert.equal(N(ok({ bits: -5 })).bits, 0);
  assert.equal(N(ok({ bits: 'много' })).bits, 0);
  assert.equal(N(ok({ bits: NaN })).bits, 0);
  assert.equal(N(ok({ bits: 1e30 })).bits, 10000000);
  assert.equal(N(ok({ bits: 250 })).bits, 250);
});

test('флаги сообщения: /me, первое сообщение, выделенное, ответ', () => {
  const m = N(ok({ action: true, firstMsg: true, highlighted: 1, reply: { author: 'Bob', text: 'вопрос' } }));
  assert.equal(m.action, true);
  assert.equal(m.firstMsg, true);
  assert.equal(m.highlighted, false);   // только строгое true
  assert.deepEqual(m.reply, { author: 'Bob', text: 'вопрос' });
});

test('мусор и неизвестная площадка отбрасываются, остальное не падает', () => {
  assert.equal(N(null), null);
  assert.equal(N('строка'), null);
  assert.equal(N(ok({ platform: 'tiktok' })), null);
  const m = N(ok({ parts: [null, 5, { text: 'ok' }], badges: [null, 'x', { role: 'vip' }] }));
  assert.equal(m.parts.length, 1);
  assert.equal(m.parts[0].text, 'ok');
  assert.equal(m.badges.length, 1);
});

test('текст с разметкой сохраняется как строка (рисуется через textContent, не HTML)', () => {
  const raw = '<img src=x onerror=alert(1)> [ссылка](https://evil)';
  assert.equal(N(ok({ parts: [{ text: raw }] })).parts[0].text, raw);
});

test('событие проходит фильтр «скрывать !команды»', () => {
  const v = SAW.clean(chat.schema, { hideCmd: true });
  assert.equal(chat.accept(N(ok({ kind: 'sub', title: 'Подписка', parts: [{ text: '!cmd' }] })), v), true);
  assert.equal(chat.accept(N(ok({ parts: [{ text: '!cmd' }] })), v), false);
});
