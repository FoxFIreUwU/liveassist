// Проверки виджета «Свой текст» (wtext.js): содержимое, стиль, старые настройки. Запуск: npm run test:js
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
require('../frontend/js/wlooks.js');
const W = require('../frontend/js/wtext.js');
const THEME = require('../frontend/js/wtheme.js');

const val = (o) => SAW.clean(W.schema, o);

test('зарегистрирован под именем «Свой текст» и берёт общий формат', () => {
  const def = SAW.forKind('Свой текст');
  assert.ok(def && def.id === 'text');
  assert.equal(def.themeMap.tcol, 'tColor');
  assert.equal(val({}).txt, 'Ваш текст');
  assert.ok(W.presets.length >= 5);
});

test('разделы виджета не теряются в «Основном» молча', () => {
  const groups = new Set(W.schema.sections.map((s) => SAW.groupOf(s)));
  for (const g of ['main', 'text', 'bg', 'fx', 'anim', 'pos']) assert.ok(groups.has(g), g);
});

test('текст очищается от разметки и управляющих символов', () => {
  assert.equal(val({ txt: 'a<b>\u0000c' }).txt, 'abc');
  assert.equal(val({ txt: '<img src=x onerror=alert(1)>' }).txt, 'img src=x onerror=alert(1)');
});

test('compile: размеры, масштаб, выравнивание и безопасность', () => {
  const c = W.compile({}, { mode: 'obs' });
  assert.equal(c.vars['--tfs'], '40px');
  assert.equal(c.vars['--ta'], 'center');
  assert.ok(c.classes.includes('fx-root'));
  const big = W.compile({ scale: 200, tFs: 20, tAlign: 'right' }, { mode: 'obs' });
  assert.equal(big.vars['--tfs'], '40px');
  assert.equal(big.vars['--ta'], 'right');
  assert.equal(W.compile({ bxBlur: 10 }, { mode: 'obs' }).vars['--blur'], 'none');
  assert.equal(W.compile({ bxBlur: 10 }, { mode: 'app' }).vars['--blur'], 'blur(10px)');
});

test('вредные значения не попадают в стиль', () => {
  const c = W.compile({ ff: 'custom', ffCustom: 'x";}body{display:none', tColor: 'red;}', tAlign: 'evil' }, { mode: 'obs' });
  assert.ok(!/[;{}<>]/.test(c.vars['--ff']));
  assert.equal(c.vars['--tcol'], '#ffffff');
  assert.equal(c.values.tAlign, 'center');
});

test('готовые стили проходят проверку и не меняют надпись', () => {
  W.presets.forEach((p) => {
    const v = val(p.values);
    assert.ok(v, p.id);
    W.compile(p.values, { mode: 'obs' });
  });
  const out = SAW.applyPreset(SAW.forKind('Свой текст'), { txt: 'Привет, стрим!', scale: 150 }, W.presets[0]);
  assert.equal(out.txt, 'Привет, стрим!');
  assert.equal(out.scale, 150);
});

test('старые настройки txt переносятся без потерь', () => {
  const def = SAW.forKind('Свой текст');
  const m = def.migrate({ txt: 'Заголовок' });
  assert.equal(m.txt, 'Заголовок');
  assert.equal(SAW.clean(W.schema, m).txt, 'Заголовок');
});

test('общий стиль: цвет текста идёт в надпись', () => {
  const def = SAW.forKind('Свой текст');
  const out = THEME.resolve(def, { tcol: '#112233', ac: '#778899' }, {}, undefined);
  assert.equal(out.tColor, '#112233');
  assert.equal(out.ac, '#778899');
});
