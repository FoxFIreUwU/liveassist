// Проверки чистой части микшера (frontend/js/mixer.js): разбор состояния от Rust, подписи, «виден ли микшер»,
// ограничитель частоты отправки. Запуск: node --test tests/mixer.test.js (нужен только Node 18+).
// Отрисовку в настоящем браузере проверяет tests/browser-mixer.py.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const M = require('../frontend/js/mixer.js');

const good = () => ({
  rev: 5, supported: true, note: null,
  device: { selected: '', activeName: 'Наушники', list: [
    { id: 'a', name: 'Наушники', isDefault: true }, { id: 'b', name: 'Динамики', isDefault: false }] },
  master: { volume: 70, muted: false },
  apps: [{ key: 'chrome', name: 'Google Chrome', pid: 1204, count: 2, volume: 80, muted: false }],
  limiter: { enabled: true, threshold: 90, maxCut: 40 }
});

test('normalize: хорошее состояние проходит без изменений', () => {
  const n = M.normalize(good());
  assert.equal(n.rev, 5);
  assert.deepEqual(n.apps[0], { key: 'chrome', name: 'Google Chrome', pid: 1204, count: 2, volume: 80, muted: false });
  assert.deepEqual(n.limiter, { enabled: true, threshold: 90, maxCut: 40, attack: 50, release: 2000 });
  assert.equal(n.device.list.length, 2);
  assert.deepEqual(n.master, { volume: 70, muted: false });
});

test('normalize: мусор отбрасывается, числа вводятся в диапазон', () => {
  assert.equal(M.normalize(null), null);
  assert.equal(M.normalize({}), null);
  assert.equal(M.normalize({ rev: 'x' }), null);
  const bad = good();
  bad.apps = [null, { key: '', name: 'x' }, { key: 'a', name: 5 }, { key: 'ok', name: 'Ok', pid: -4, volume: 250, count: 0, muted: 1 }];
  bad.limiter = { enabled: 1, threshold: 3, maxCut: 999 };
  bad.master = { volume: -5, muted: 0 };
  bad.device.list = [{ id: '', name: 'x' }, { id: 'z' }, { id: 'ok', name: 'Ok' }];
  const n = M.normalize(bad);
  assert.equal(n.apps.length, 1);
  assert.deepEqual(n.apps[0], { key: 'ok', name: 'Ok', pid: 0, count: 1, volume: 100, muted: true });
  assert.deepEqual(n.limiter, { enabled: true, threshold: 50, maxCut: 90, attack: 50, release: 2000 });
  assert.deepEqual(n.master, { volume: 0, muted: false });
  assert.deepEqual(n.device.list, [{ id: 'ok', name: 'Ok', isDefault: false }]);
});

test('normalize: пустое имя заменяется ключом, длинные строки обрезаются, список ограничен', () => {
  const v = good();
  v.apps = [{ key: 'game', name: '', volume: 10 }];
  assert.equal(M.normalize(v).apps[0].name, 'game');
  v.apps = Array.from({ length: 100 }, (_, i) => ({ key: 'k' + i, name: 'n' + i, volume: 1 }));
  assert.equal(M.normalize(v).apps.length, 60);
  v.apps = [{ key: 'a', name: 'я'.repeat(500), volume: 1 }];
  assert.equal(M.normalize(v).apps[0].name.length, 80);
  v.note = 'я'.repeat(1000);
  assert.equal(M.normalize(v).note.length, 300);
});

test('имя программы с разметкой остаётся обычным текстом (в HTML не вставляется)', () => {
  const v = good();
  v.apps = [{ key: 'x', name: '<img src=x onerror=alert(1)>', volume: 1 }];
  assert.equal(M.normalize(v).apps[0].name, '<img src=x onerror=alert(1)>'); // строка как есть; в DOM попадает через textContent
});

test('appHue / initial / cutLabel / fillPct', () => {
  assert.ok(['t', 'y', 'd', 'm', 's'].includes(M.appHue('Discord')));
  assert.equal(M.appHue('Discord'), M.appHue('Discord'));
  assert.equal(M.initial('discord'), 'D');
  assert.equal(M.initial('яндекс'), 'Я');
  assert.equal(M.initial('😀 fun'), '😀');
  assert.equal(M.initial(''), '?');
  assert.equal(M.cutLabel(0), '');
  assert.equal(M.cutLabel(2), '');
  assert.equal(M.cutLabel(3), 'приглушено на 3%');
  assert.equal(M.cutLabel(50), 'приглушено на 50%');
  assert.equal(M.fillPct(95, 50, 100), '90%');
  assert.equal(M.fillPct(50, 10, 90), '50%');
  assert.equal(M.fillPct(0, 0, 100), '0%');
});

test('deviceItems: «по умолчанию» первым, недоступное выбранное не теряется', () => {
  const n = M.normalize(good());
  assert.deepEqual(M.deviceItems(n.device), [{ v: '', t: 'Наушники (по умолчанию)' }, { v: 'b', t: 'Динамики' }]);
  n.device.selected = 'gone';
  const items = M.deviceItems(n.device);
  assert.equal(items[items.length - 1].v, 'gone');
  assert.match(items[items.length - 1].t, /недоступно/);
  assert.equal(M.deviceItems({ selected: '', activeName: null, list: [] })[0].t, 'Устройство (по умолчанию)');
});

test('shouldWatch: измерять звук только когда микшер виден', () => {
  const base = { hidden: false, mixerOn: false, homeOn: false, modPresent: true, modHidden: false };
  assert.equal(M.shouldWatch(base), false);
  assert.equal(M.shouldWatch({ ...base, mixerOn: true }), true);
  assert.equal(M.shouldWatch({ ...base, homeOn: true }), true);
  assert.equal(M.shouldWatch({ ...base, homeOn: true, modHidden: true }), false, 'блок убран с «Обзора»');
  assert.equal(M.shouldWatch({ ...base, homeOn: true, modPresent: false }), false);
  assert.equal(M.shouldWatch({ ...base, mixerOn: true, hidden: true }), false, 'окно свёрнуто');
  assert.equal(M.shouldWatch({ ...base, homeOn: true, hidden: true }), false);
});

function fakeClock() {
  let t = 1000, id = 0; const timers = new Map();
  return {
    now: () => t, set: (fn, ms) => { timers.set(++id, { at: t + ms, fn }); return id; }, clear: (i) => timers.delete(i),
    advance(ms) { const end = t + ms; for (;;) { let n = null; for (const [i, x] of timers) if (x.at <= end && (!n || x.at < n[1].at)) n = [i, x]; if (!n) break; timers.delete(n[0]); t = n[1].at; n[1].fn(); } t = end; },
    pending: () => timers.size
  };
}

test('makeThrottle: первое значение сразу, поток значений — не чаще раза в 50 мс, последнее всегда доходит', () => {
  const c = fakeClock(), sent = [];
  const th = M.makeThrottle((k, v) => sent.push([k, v, c.now()]), 50, c);
  th.push('a', 1);
  assert.deepEqual(sent, [['a', 1, 1000]]);
  c.advance(10); th.push('a', 2); c.advance(10); th.push('a', 3); c.advance(10); th.push('a', 4);
  assert.equal(sent.length, 1, 'пока не прошло 50 мс — ничего лишнего');
  c.advance(30);
  assert.deepEqual(sent.slice(1), [['a', 4, 1050]], 'в конце уходит только последнее значение');
  assert.equal(c.pending(), 0);
});

test('makeThrottle: flush отправляет ожидающее сразу, ключи независимы, повторный flush ничего не шлёт', () => {
  const c = fakeClock(), sent = [];
  const th = M.makeThrottle((k, v) => sent.push([k, v]), 50, c);
  th.push('a', 1); th.push('b', 7);
  assert.deepEqual(sent, [['a', 1], ['b', 7]]);
  c.advance(5); th.push('a', 2);
  th.flush('a');
  assert.deepEqual(sent.slice(2), [['a', 2]]);
  assert.equal(c.pending(), 0, 'таймер после flush снят');
  th.flush('a'); th.flush('zzz');
  assert.equal(sent.length, 3);
  c.advance(500);
  assert.equal(sent.length, 3);
});

test('clampInt', () => {
  assert.equal(M.clampInt('42', 0, 100, 7), 42);
  assert.equal(M.clampInt('x', 0, 100, 7), 7);
  assert.equal(M.clampInt(NaN, 0, 100, 7), 7);
  assert.equal(M.clampInt(Infinity, 0, 100, 7), 7);
  assert.equal(M.clampInt(-1, 0, 100, 7), 0);
  assert.equal(M.clampInt(100.6, 0, 100, 7), 100);
  assert.equal(M.clampInt(49.5, 0, 100, 7), 50);
});

test('normalize: скорость ограничителя и личные настройки программ', () => {
  const g = good();
  g.limiter = { enabled: true, threshold: 90, maxCut: 40, attack: 250, release: 4000 };
  g.rules = { obs64: { mode: 'ignore', threshold: 80, maxCut: 30 }, game: { mode: 'custom', threshold: 70, maxCut: 60 } };
  const n = M.normalize(g);
  assert.equal(n.limiter.attack, 250);
  assert.equal(n.limiter.release, 4000);
  assert.deepEqual(n.rules.obs64, { mode: 'ignore', threshold: 80, maxCut: 30 });
  assert.deepEqual(n.rules.game, { mode: 'custom', threshold: 70, maxCut: 60 });
});

test('normalize: мусор в скорости и правилах приводится к допустимому', () => {
  const g = good();
  g.limiter = { enabled: true, threshold: 90, maxCut: 40, attack: 1, release: 999999 };
  g.rules = { a: { mode: 'hack', threshold: 3, maxCut: 999 }, b: 5, '': { mode: 'off' }, ['__proto__']: { mode: 'off' } };
  const n = M.normalize(g);
  assert.equal(n.limiter.attack, 20);
  assert.equal(n.limiter.release, 8000);
  assert.deepEqual(n.rules.a, { mode: 'global', threshold: 50, maxCut: 90 });
  assert.equal('b' in n.rules, false);
  assert.equal(Object.keys(n.rules).length, 1);
  assert.deepEqual(M.normalize(good()).rules, {});
});

test('ruleOf: нет своих настроек — «как у всех»', () => {
  assert.equal(M.ruleOf({}, 'chrome').mode, 'global');
  assert.equal(M.ruleOf(undefined, 'chrome').mode, 'global');
  assert.equal(M.ruleOf({ chrome: { mode: 'off', threshold: 95, maxCut: 50 } }, 'chrome').mode, 'off');
  assert.equal(M.ruleOf({}, 'constructor').mode, 'global');
});

test('presetFor и fmtMs', () => {
  assert.equal(M.presetFor(50, 2000), 'std');
  assert.equal(M.presetFor(250, 4000), 'soft');
  assert.equal(M.presetFor(20, 800), 'hard');
  assert.equal(M.presetFor(51, 2000), 'custom');
  assert.equal(M.fmtMs(50), '50 мс');
  assert.equal(M.fmtMs(2000), '2 с');
  assert.equal(M.fmtMs(2500), '2,5 с');
  assert.equal(M.fmtMs(8000), '8 с');
});
