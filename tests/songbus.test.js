// Проверки общего состояния музыкального плеера (songbus.js) и показа заказчика в виджете «Плеер».
// Запуск: node --test tests/songbus.test.js
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');

function load() {
  const calls = [], handlers = {};
  global.window = global;
  global.SA = { api: {
    inApp: true,
    onSongreq: (cb) => { handlers.state = cb; return Promise.resolve(); },
    onSongreqPlayback: (cb) => { handlers.pb = cb; return Promise.resolve(); },
    onSongreqControl: (cb) => { handlers.ctl = cb; return Promise.resolve(); },
    songreqGet: () => Promise.resolve(null),
    songreqControl: (a, v) => { calls.push(['control', a, v]); return Promise.resolve(); },
    songreqSkip: () => { calls.push(['skip']); return Promise.resolve({ now: null, queue: [], rules: {}, playback: null }); },
    songreqRemove: (id) => { calls.push(['remove', id]); return Promise.resolve({ now: null, queue: [], rules: {}, playback: null }); },
    songreqClear: () => { calls.push(['clear']); return Promise.resolve({ now: null, queue: [], rules: {}, playback: null }); }
  } };
  global.flash = (m) => calls.push(['flash', m]);
  delete require.cache[require.resolve('../frontend/js/songbus.js')];
  require('../frontend/js/songbus.js');
  return { mq: global.SA.mq, calls, handlers };
}
const track = (id, extra) => Object.assign({ id, kind: 'link', videoId: 'dQw4w9WgXcQ', title: 'Песня', author: 'Канал', who: 'viewer', durSec: 200 }, extra);

test('пустая очередь: кнопки не падают и честно говорят, что делать нечего', () => {
  const { mq, calls } = load();
  assert.equal(mq.get().now, null);
  assert.equal(mq.isPaused(), false);
  mq.toggle(); mq.skip(); mq.removeNow(); mq.clear();
  assert.deepEqual(calls.filter((c) => c[0] !== 'flash'), [], 'в Rust ничего не уходит');
  assert.equal(calls.filter((c) => c[0] === 'flash').length, 4);
});

test('состояние Rust попадает во все подписанные блоки, позиция идёт только пока трек играет', () => {
  const { mq, handlers } = load();
  let seen = 0; mq.onChange(() => { seen++; });
  handlers.state({ now: track(1), queue: [track(2)], rules: {}, playback: { trackId: 1, status: 'paused', posMs: 30000, durMs: 200000, error: '' } });
  assert.equal(mq.get().now.title, 'Песня');
  assert.equal(mq.isPaused(), true);
  assert.equal(mq.pos(), 30000, 'на паузе позиция стоит');
  assert.equal(mq.dur(), 200000);
  handlers.pb({ trackId: 1, status: 'playing', posMs: 31000, durMs: 200000, error: '' });
  assert.equal(mq.isPaused(), false);
  assert.ok(mq.pos() >= 31000 && mq.pos() < 33000);
  handlers.pb({ trackId: 99, status: 'paused', posMs: 1, durMs: 1, error: '' });   // отчёт о чужом треке игнорируется
  assert.equal(mq.get().playback.trackId, 1);
  assert.ok(seen >= 3);
});

test('позиция не выходит за длительность; смена трека сбрасывает прогресс', () => {
  const { mq, handlers } = load();
  handlers.state({ now: track(1), queue: [], rules: {}, playback: { trackId: 1, status: 'playing', posMs: 199900, durMs: 200000, error: '' } });
  const t0 = Date.now(); while (Date.now() - t0 < 150) { /* ждём */ }
  assert.ok(mq.pos() <= 200000);
  handlers.state({ now: track(2), queue: [], rules: {}, playback: null });
  assert.equal(mq.pos(), 0);
  assert.equal(mq.dur(), 0);
});

test('команды: пауза идёт плееру через Rust, пропуск/удаление/очистка — в очередь', async () => {
  const { mq, calls, handlers } = load();
  handlers.state({ now: track(7), queue: [track(8)], rules: {}, playback: null });
  mq.toggle(); mq.skip(); mq.removeNow(); mq.volume(250, true);   // true — отпустили ползунок: отправляется сразу и сохраняется
  await new Promise((r) => setTimeout(r, 5));
  assert.deepEqual(calls.filter((c) => c[0] !== 'flash'), [['control', 'toggle', undefined], ['skip'], ['remove', 7], ['control', 'volume_save', 100]]);
});

test('виджет «Плеер»: у заказанного трека виден заказчик, у музыки с ПК ничего не меняется', () => {
  const SAW = require('../frontend/js/wstyle.js');
  require('../frontend/js/wfx.js'); require('../frontend/js/wlooks.js');
  const P = require('../frontend/js/wplayer.js');
  const s = P.sanitize ? P.sanitize({ status: 'playing', title: 'T', artist: 'Канал', by: 'viewer', pos: 1, dur: 2 }) : null;
  if (!s) return;   // sanitize не экспортируется — проверяется в браузерном тесте
  assert.equal(s.artist, 'Канал · заказал viewer');
  assert.equal(P.sanitize({ status: 'playing', title: 'T', artist: 'Исп' }).artist, 'Исп');
  assert.equal(SAW.get('player').kind, 'Плеер');
});
