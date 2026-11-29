// Проверки виджета «Счётчик зрителей» (wviewers.js): логика площадок, числа, стиль. Запуск: npm run test:js
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
require('../frontend/js/wlooks.js');
const W = require('../frontend/js/wviewers.js');
const THEME = require('../frontend/js/wtheme.js');

const D = (t, y) => ({ twitch: { live: !!t, viewers: t === null ? null : t, since: t === undefined ? null : 1 }, youtube: { live: !!y || y === 0, viewers: y === undefined ? null : y, since: 1 } });
const val = (o) => SAW.clean(W.schema, o);
const live = (n) => ({ live: true, viewers: n, since: 1700000000000 });
const off = () => ({ live: false, viewers: null, since: null });

test('зарегистрирован под именем «Счётчик зрителей» и берёт общий формат', () => {
  const def = SAW.forKind('Счётчик зрителей');
  assert.ok(def && def.id === 'viewers');
  assert.equal(def.themeMap.tcol, 'nColor');
  const v = val({});
  assert.equal(v.src, 'both');
  assert.ok(W.presets.length >= 5);
});

test('разделы виджета не теряются в «Основном» молча', () => {
  const groups = new Set(W.schema.sections.map((s) => SAW.groupOf(s)));
  for (const g of ['main', 'text', 'elem', 'bg', 'fx', 'anim', 'pos', 'logic']) assert.ok(groups.has(g), g);
});

test('вместе: сумма площадок, где идёт эфир; площадка без эфира в сумму не входит', () => {
  const m = W.model({ twitch: live(87), youtube: live(41) }, val({ src: 'both' }));
  assert.equal(m.live, true);
  assert.equal(m.cells.length, 1);
  assert.equal(m.cells[0].text, '128');
  const only = W.model({ twitch: live(87), youtube: off() }, val({ src: 'both' }));
  assert.equal(only.cells[0].text, '87');
});

test('вместе: если YouTube скрывает число, считается то, что известно; если неизвестно ничего — прочерк', () => {
  const m = W.model({ twitch: live(10), youtube: live(null) }, val({ src: 'both' }));
  assert.equal(m.cells[0].text, '10');
  const none = W.model({ twitch: live(null), youtube: off() }, val({ src: 'both', unk: '?' }));
  assert.equal(none.live, true);
  assert.equal(none.cells[0].text, '?');
});

test('по одной площадке: чужая не учитывается', () => {
  const d = { twitch: live(87), youtube: live(41) };
  assert.equal(W.model(d, val({ src: 'twitch' })).cells[0].text, '87');
  assert.equal(W.model(d, val({ src: 'youtube' })).cells[0].text, '41');
  const dead = W.model({ twitch: live(87), youtube: off() }, val({ src: 'youtube' }));
  assert.equal(dead.live, false);
});

test('по отдельности: у каждой площадки своё число, сумма — по просьбе, без эфира — по просьбе', () => {
  const d = { twitch: live(87), youtube: live(41) };
  const m = W.model(d, val({ src: 'split' }));
  assert.deepEqual(m.cells.map((c) => c.id + ':' + c.text), ['twitch:87', 'youtube:41']);
  const t = W.model(d, val({ src: 'split', showTotal: true }));
  assert.deepEqual(t.cells.map((c) => c.id + ':' + c.text), ['twitch:87', 'youtube:41', 'all:128']);
  const one = W.model({ twitch: live(5), youtube: off() }, val({ src: 'split' }));
  assert.deepEqual(one.cells.map((c) => c.id), ['twitch']);
  const both = W.model({ twitch: live(5), youtube: off() }, val({ src: 'split', splitOff: true }));
  assert.deepEqual(both.cells.map((c) => c.id + ':' + c.text), ['twitch:5', 'youtube:—']);
  const nowhere = W.model({ twitch: off(), youtube: off() }, val({ src: 'split' }));
  assert.equal(nowhere.live, false);
  assert.equal(nowhere.cells.length, 1);
});

test('разбивка под общим числом только когда просили и есть эфир', () => {
  const d = { twitch: live(87), youtube: live(41) };
  assert.equal(W.model(d, val({ src: 'both' })).parts.length, 0);
  assert.deepEqual(W.model(d, val({ src: 'both', showBreak: true })).parts.map((p) => p.text), ['87', '41']);
  assert.equal(W.model({ twitch: off(), youtube: off() }, val({ src: 'both', showBreak: true })).parts.length, 0);
});

test('когда эфира нет: скрыть / прочерк / ноль / надпись', () => {
  const m = W.model(null, val({}));
  assert.equal(m.live, false);
  assert.equal(W.visibility(m, val({ offMode: 'hide' })).show, false);
  for (const mode of ['dash', 'zero', 'text']) assert.equal(W.visibility(m, val({ offMode: mode })).show, true, mode);
  assert.equal(W.offCellText(val({ offMode: 'zero' })), '0');
  assert.equal(W.offCellText(val({ offMode: 'text', offText: 'Тишина' })), 'Тишина');
  assert.equal(W.offCellText(val({ offMode: 'dash' })), '—');
});

test('числа: разделитель тысяч и сокращения', () => {
  assert.equal(W.fmtNum(12450, { sep: 'space' }), '12\u00a0450');
  assert.equal(W.fmtNum(12450, { sep: 'comma' }), '12,450');
  assert.equal(W.fmtNum(12450, { sep: 'none' }), '12450');
  assert.equal(W.fmtNum(999, { sep: 'space' }), '999');
  assert.equal(W.fmtNum(12500, { compact: true, sep: 'space' }), '12,5к');
  assert.equal(W.fmtNum(1200000, { compact: true, sep: 'space' }), '1,2\u00a0млн');
  assert.equal(W.fmtNum(9999, { compact: true, sep: 'none' }), '9999');
});

test('чужие данные приводятся к безопасному виду', () => {
  assert.equal(W.sanitizeViewers(null), null);
  assert.equal(W.sanitizeViewers('x'), null);
  const s = W.sanitizeViewers({ twitch: { live: true, viewers: '99', since: 5 }, youtube: { live: false, viewers: 7 } });
  assert.equal(s.twitch.viewers, null, 'строка вместо числа отбрасывается');
  assert.equal(s.youtube.viewers, null, 'число без эфира не показывается');
  const big = W.sanitizeViewers({ twitch: { live: true, viewers: 1e15 } });
  assert.ok(big.twitch.viewers <= 1e9);
  const neg = W.sanitizeViewers({ twitch: { live: true, viewers: -5 } });
  assert.equal(neg.twitch.viewers, null);
});

test('compile: переменные и классы; общий стиль и эффекты подключены', () => {
  const c = W.compile({}, { mode: 'obs' });
  assert.equal(c.vars['--fx-anim'], 'none');
  assert.ok(c.classes.includes('lay-stack') && c.classes.includes('fx-root'));
  assert.equal(c.vars['--nfs'], '54px');
  const big = W.compile({ scale: 200, lay: 'row', src: 'split', colorNum: true }, { mode: 'obs' });
  assert.equal(big.vars['--nfs'], '108px');
  assert.ok(big.classes.includes('lay-row') && big.classes.includes('numcol'));
  assert.equal(W.compile({ bxBlur: 10 }, { mode: 'obs' }).vars['--blur'], 'none');
});

test('вредные значения не попадают в стиль', () => {
  const c = W.compile({ ff: 'custom', ffCustom: 'x";}body{display:none', nColor: 'red;}', label: '<b>x</b>', src: 'evil' }, { mode: 'obs' });
  assert.ok(!/[;{}<>]/.test(c.vars['--ff']), 'из названия шрифта вырезаны все служебные знаки');
  assert.equal(c.vars['--nc'], '#ffffff');
  assert.ok(!/[<>]/.test(c.values.label));
  assert.equal(c.values.src, 'both');
});

test('готовые стили проходят проверку и не ломают выбор площадок', () => {
  for (const p of W.presets) {
    const v = val(p.values);
    assert.ok(v, p.id);
    W.compile(Object.assign({ src: 'split' }, p.values), { mode: 'obs' });
  }
  const applied = SAW.applyPreset ? SAW.applyPreset(SAW.forKind('Счётчик зрителей'), { src: 'twitch', sep: 'dot' }, W.presets[1]) : null;
  if (applied) { assert.equal(applied.src, 'twitch'); assert.equal(applied.sep, 'dot'); }
});

test('старые настройки макета переносятся', () => {
  const def = SAW.forKind('Счётчик зрителей');
  const m = def.migrate({ ic: 0, ac: 'Фиолетовый', an: 'Снизу' });
  assert.equal(m.showIcon, false);
  assert.equal(m.ac, '#8b5cf6');
  assert.equal(m.an, 'up');
  assert.equal(m.ic, undefined);
});

test('общий стиль: цвет текста идёт в число, второй — в подпись', () => {
  const def = SAW.forKind('Счётчик зрителей');
  const out = THEME.resolve(def, { tcol: '#112233', tcol2: '#445566', ac: '#778899' }, {}, undefined);
  assert.equal(out.nColor, '#112233');
  assert.equal(out.lColor, '#445566');
  assert.equal(out.ac, '#778899');
});
