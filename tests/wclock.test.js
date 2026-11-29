// Проверки виджета «Часы» (wclock.js): время, формат, стиль, старые настройки. Запуск: npm run test:js
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
require('../frontend/js/wlooks.js');
const C = require('../frontend/js/wclock.js');
const THEME = require('../frontend/js/wtheme.js');

const val = (o) => SAW.clean(C.schema, o);
const at = (h, m, s) => new Date(2024, 0, 2, h, m, s);

test('зарегистрирован под именем «Часы» и берёт общий формат', () => {
  const def = SAW.forKind('Часы');
  assert.ok(def && def.id === 'clock');
  assert.equal(def.themeMap.tcol, 'tColor');
  const v = val({});
  assert.equal(v.sec, false);
  assert.equal(v.h24, true);
  assert.ok(C.presets.length >= 5);
});

test('разделы виджета не теряются в «Основном» молча', () => {
  const groups = new Set(C.schema.sections.map((s) => SAW.groupOf(s)));
  for (const g of ['main', 'text', 'bg', 'fx', 'anim', 'pos']) assert.ok(groups.has(g), g);
});

test('время: 24 часа, секунды, 12 часов и полдень/полночь', () => {
  assert.equal(C.clockText(at(14, 5, 9), val({})), '14:05');
  assert.equal(C.clockText(at(14, 5, 9), val({ sec: true })), '14:05:09');
  assert.equal(C.clockText(at(14, 5, 9), val({ h24: false })), '02:05 PM');
  assert.equal(C.clockText(at(0, 0, 0), val({ h24: false })), '12:00 AM');
  assert.equal(C.clockText(at(12, 0, 0), val({ h24: false })), '12:00 PM');
});

test('время: мусор вместо даты не ломает виджет', () => {
  assert.match(C.clockText(null, val({})), /^\d{2}:\d{2}$/);
  assert.match(C.clockText(new Date('не дата'), val({ sec: true })), /^\d{2}:\d{2}:\d{2}$/);
});

test('compile: размеры, масштаб, шрифт и безопасность', () => {
  const c = C.compile({}, { mode: 'obs' });
  assert.equal(c.vars['--tfs'], '64px');
  assert.equal(c.vars['--tcol'], '#ffffff');
  assert.ok(c.classes.includes('fx-root'));
  const big = C.compile({ scale: 200, tFs: 32, ls: 1.5 }, { mode: 'obs' });
  assert.equal(big.vars['--tfs'], '64px');
  assert.equal(big.vars['--ls'], '3px');
  assert.equal(C.compile({ bxBlur: 10 }, { mode: 'obs' }).vars['--blur'], 'none');
  assert.equal(C.compile({ bxBlur: 10 }, { mode: 'app' }).vars['--blur'], 'blur(10px)');
});

test('вредные значения не попадают в стиль', () => {
  const c = C.compile({ ff: 'custom', ffCustom: 'x";}body{display:none', tColor: 'red;}', an: 'evil' }, { mode: 'obs' });
  assert.ok(!/[;{}<>]/.test(c.vars['--ff']));
  assert.equal(c.vars['--tcol'], '#ffffff');
  assert.equal(c.values.an, 'fade');
});

test('готовые стили проходят проверку и не сбрасывают формат времени', () => {
  C.presets.forEach((p) => {
    const v = val(p.values);
    assert.ok(v, p.id);
    C.compile(p.values, { mode: 'obs' });
  });
  const out = SAW.applyPreset(SAW.forKind('Часы'), { sec: true, h24: false, scale: 150 }, C.presets[0]);
  assert.equal(out.sec, true);
  assert.equal(out.h24, false);
  assert.equal(out.scale, 150);
});

test('старые настройки sec/h24 переносятся без потерь', () => {
  const def = SAW.forKind('Часы');
  const m = def.migrate({ sec: 1, h24: 0 });
  assert.equal(m.sec, 1);
  assert.equal(m.h24, 0);
  assert.equal(SAW.clean(C.schema, m).sec, true);
  assert.equal(SAW.clean(C.schema, m).h24, false);
});

test('общий стиль: цвет текста идёт во время', () => {
  const def = SAW.forKind('Часы');
  const out = THEME.resolve(def, { tcol: '#112233', ac: '#778899' }, {}, undefined);
  assert.equal(out.tColor, '#112233');
  assert.equal(out.ac, '#778899');
});
