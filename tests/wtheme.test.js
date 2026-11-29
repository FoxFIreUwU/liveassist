// Проверки общих эффектов (wfx.js) и общего стиля (wtheme.js). Запуск: npm run test:js
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
require('../frontend/js/wlooks.js');
const chat = require('../frontend/js/wchat.js');
const player = require('../frontend/js/wplayer.js');
const goal = require('../frontend/js/wgoal.js');
require('../frontend/js/winter.js');
const THEME = require('../frontend/js/wtheme.js');
const mods = { chat, player, goal, auction: SAW.auction, wheel: SAW.wheel };

test('эффекты: по умолчанию всё выключено, а вид виджетов не меняется', () => {
  for (const id of ['chat', 'player', 'goal']) {
    const c = mods[id].compile({}, { mode: 'obs' });
    assert.equal(c.vars['--fx-anim'], 'none', id);
    assert.ok(!/glow|fx-gk/.test(c.vars['--shadow']), id);
    assert.deepEqual(SAW.fx.layers(c.values), [], id);
    assert.ok(c.classes.includes('fx-root') && !c.classes.includes('is-goo'));
  }
});

test('свечение дописывается к тени, пульсация — через --fx-gk и анимацию корня', () => {
  const c = chat.compile({ bxShOn: true, fxGlowOn: true, fxGlowPulse: true }, { mode: 'obs' });
  assert.match(c.vars['--shadow'], /^0px 6px 18px 0px rgba\(0,0,0,0\.45\),0 0 calc\(24px \* var\(--fx-gk,1\)\)/);
  assert.match(c.vars['--fx-anim'], /^sawfx-gk /);
});

test('жидкая форма заменяет скругление восемью анимируемыми радиусами', () => {
  const c = player.compile({ fxBlobOn: true }, { mode: 'obs' });
  assert.match(c.vars['--rad'], /var\(--fx-r1\)/);
  assert.equal((c.vars['--fx-anim'].match(/sawfx-r\d/g) || []).length, 8);
});

test('слияние капель включается только у чата в режиме «Отдельные блоки»', () => {
  assert.ok(chat.compile({ fxGooOn: true }, {}).classes.includes('is-goo'));
  assert.ok(!chat.compile({ fxGooOn: true, layout: 'panel' }, {}).classes.includes('is-goo'));
  assert.ok(!SAW.allFields(player.schema).some((f) => f.key === 'fxGooOn'));
  const c = chat.compile({ fxGooOn: true, fxAurOn: true, bxShOn: true }, {});
  assert.deepEqual(SAW.fx.layers(c.values), [], 'у слитых блоков слоёв нет');
  assert.match(c.vars['--fx-goo-ds'], /^drop-shadow\(/);
  const p = SAW.fx.goo.params({ fxGooBlur: 10, fxGooMerge: 100 }, 1);
  assert.equal(p.sd, 10); assert.ok(p.b > -12 && p.b < -3);
});

test('бегущая рамка: список остановок без var() (угол крутится на слое)', () => {
  const c = goal.compile({ fxRingOn: true, fxRingLen: 100 }, {});
  assert.ok(!/var\(/.test(c.vars['--fx-rg']));
  assert.ok(!/var\(/.test(goal.compile({ fxRingOn: true, fxRingLen: 40 }, {}).vars['--fx-rg']));
});

test('образы: все ключи есть в схеме общего стиля и проходят проверку', () => {
  const keys = new Set(SAW.allFields(THEME.schema).map((f) => f.key));
  THEME.presets.forEach((p) => {
    Object.keys(p.values).forEach((k) => assert.ok(keys.has(k), p.id + ': ' + k));
    const cl = THEME.clean(p.values);
    Object.keys(p.values).forEach((k) => assert.deepEqual(cl[k], p.values[k], p.id + ': ' + k));
  });
});

test('готовые стили виджетов из образов компилируются; tcol переименован под виджет', () => {
  assert.equal(SAW.get('chat').presets.find((p) => p.id === 'fx-terminal').values.textColor, '#86efac');
  assert.equal(SAW.get('player').presets.find((p) => p.id === 'fx-terminal').values.tColor, '#86efac');
  assert.equal(SAW.get('goal').presets.find((p) => p.id === 'fx-terminal').values.nColor, '#86efac');
  for (const id of ['chat', 'player', 'goal', 'auction', 'wheel']) SAW.get(id).presets.filter((p) => /^fx-/.test(p.id)).forEach((p) => {
    const keys = new Set(SAW.allFields(SAW.get(id).schema).map((f) => f.key));
    Object.keys(p.values).forEach((k) => assert.ok(keys.has(k), id + '/' + p.id + ': ' + k));
    assert.doesNotThrow(() => mods[id].compile(p.values, { mode: 'obs' }));
  });
});

test('общий стиль: тема под своими настройками; чужие ключи отбрасываются; tcol → ключ виджета', () => {
  const th = { bxR: 30, tcol: '#111111', fxGooOn: true, ac: '#00ff00', nonsense: 1 };
  const r = THEME.resolve(SAW.get('player'), th, { bxR: 5 }, true);
  assert.deepEqual(r, { bxR: 5, tColor: '#111111', ac: '#00ff00' });       // fxGooOn у плеера нет; bxR — свой
  assert.equal(THEME.resolve(SAW.get('chat'), th, {}, true).textColor, '#111111');
  assert.equal(THEME.resolve(SAW.get('goal'), th, {}, true).nColor, '#111111');
  assert.equal(THEME.resolve(SAW.get('auction'), th, {}, true).lColor, '#111111');
  assert.equal(THEME.resolve(SAW.get('wheel'), th, {}, true).wColor, '#111111');
  assert.deepEqual(THEME.resolve(SAW.get('chat'), th, { fs: 9 }, false), { fs: 9 });   // отвязан
  assert.deepEqual(THEME.resolve(SAW.get('chat'), {}, { fs: 9 }), { fs: 9 });          // пустая тема ничего не меняет
});

test('общий стиль: хранит явные значения (даже равные умолчанию) и чистит мусор', () => {
  const c = THEME.clean({ bxR: 16, bxFillOp: 9999, ac: 'red', zzz: 1, fxBlobOn: 'true' });
  assert.equal(c.bxR, 16);                       // равно умолчанию схемы, но задано явно
  assert.equal(c.bxFillOp, 100);                 // зажато в диапазон
  assert.equal(c.ac, '#ff7a1a');                 // не #RRGGBB — умолчание
  assert.ok(!('zzz' in c));
  assert.equal(c.fxBlobOn, true);
  assert.deepEqual(THEME.overridden(SAW.get('chat'), { bxR: 20, ac: '#ffffff' }, { bxR: 5, fs: 9 }), ['bxR']);
});

test('перенос общего стиля сохраняет явные значения', () => {
  const doc = SAW.exportDoc('theme', THEME.schema, { bxR: 16 }, true);
  assert.deepEqual(doc.values, { bxR: 16 });
  assert.deepEqual(SAW.importDoc('theme', THEME.schema, doc, true).values, { bxR: 16 });
});

test('итог общего стиля попадает в compile виджета', () => {
  const v = THEME.resolve(SAW.get('goal'), THEME.clean({ fxGlowOn: true, fxGlowColor: '#ff0000' }), {}, true);
  assert.match(goal.compile(v, {}).vars['--shadow'], /rgba\(255,0,0,0\.6\)/);
});
