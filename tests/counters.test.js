// counters.js: подпись под «Новые фоллоу» честно говорит, почему число может не расти; id есть в разметке ровно один раз.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('fs');
const vm = require('vm');
const src = fs.readFileSync(__dirname + '/../frontend/js/counters.js', 'utf8');
const html = fs.readFileSync(__dirname + '/../frontend/index.html', 'utf8');

function load(els) {
  const win = { SA: {} };
  const doc = { getElementById: (id) => els[id] || null };
  vm.runInNewContext(src, { window: win, document: doc, Number });
  return win.SA.counters;
}
const el = () => ({ textContent: '', title: '', classList: { toggle(c, on) { this.warn = on; } }, parentNode: { title: '', classList: { toggle(c, on) { this.warn = on; } } } });

test('id, которые ищет counters.js, есть в разметке ровно один раз', () => {
  for (const id of ['fl', 'fls', 'lvs', 'vdot']) assert.equal((html.match(new RegExp('id="' + id + '"', 'g')) || []).length, 1, id);
  assert.ok(/<script src="js\/counters\.js"><\/script>/.test(html), 'скрипт подключён');
});

test('подпись: обычная, не вошли, нужен перевход, ошибка, потеря связи', () => {
  const c = load({});
  assert.equal(c.caption(null).text, 'Twitch · с начала эфира');
  const ok = { twitchAuth: { state: 'in' }, twitchFollows: { state: 'on' } };
  const n = c.caption(ok);
  assert.equal(n.text, 'Twitch · с начала эфира'); assert.equal(n.tip, ''); assert.equal(n.warn, false);
  assert.equal(c.caption({ twitchAuth: { state: 'out' }, twitchFollows: { state: 'off' } }).text, 'Войдите в Twitch');
  assert.equal(c.caption({ twitchAuth: { state: 'in' }, twitchFollows: { state: 'relogin', message: 'нужно новое право' } }).text, 'Войдите в Twitch заново');
  assert.equal(c.caption({ twitchAuth: { state: 'relogin' }, twitchFollows: { state: 'off' } }).text, 'Войдите в Twitch заново');
  const err = c.caption({ twitchAuth: { state: 'in' }, twitchFollows: { state: 'error', message: 'причина' } });
  assert.equal(err.text, 'Фоллоу недоступны'); assert.equal(err.tip, 'причина'); assert.ok(err.warn);
  assert.equal(c.caption({ twitchAuth: { state: 'in' }, twitchFollows: { state: 'retry' } }).text, 'Связь с Twitch потеряна');
  assert.equal(c.caption({ twitchAuth: { state: 'in' }, twitchFollows: { state: 'connecting' } }).warn, false);
});

test('число выводится по-русски и только из числа', () => {
  const fl = el(), fls = el();
  const c = load({ fl, fls });
  assert.equal(fl.textContent, '0');
  c.set({ donations: 0, follows: 1234 });
  assert.equal(fl.textContent, (1234).toLocaleString('ru-RU'));
  c.set({ follows: 'много' }); c.set(null); c.set({});
  assert.equal(fl.textContent, (1234).toLocaleString('ru-RU'), 'мусор число не портит');
  c.set({ follows: 0 });
  assert.equal(fl.textContent, '0');
});
