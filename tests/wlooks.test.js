// Проверки библиотеки образов (wlooks.js) и новых эффектов (жидкость, звёзды, голограмма, сканлайны). Запуск: npm run test:js
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
require('../frontend/js/wlooks.js');
const chat = require('../frontend/js/wchat.js');
const player = require('../frontend/js/wplayer.js');
const goal = require('../frontend/js/wgoal.js');
const clock = require('../frontend/js/wclock.js');
const text = require('../frontend/js/wtext.js');
require('../frontend/js/winter.js');
const THEME = require('../frontend/js/wtheme.js');
const mods = { chat, player, goal, clock, text, auction: SAW.auction, wheel: SAW.wheel };

// Яркость и контраст по WCAG: нужны, чтобы светлый образ не получил белый текст на светлом фоне
function lum(hex) {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((x) => (x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4)));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}
function contrast(a, b) { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); }

test('библиотека: достаточно образов, id не повторяются, категории существуют', () => {
  const L = SAW.fx.LOOKS, cats = new Set(SAW.fx.CATS.map((c) => c[0]));
  assert.ok(L.length >= 40, 'образов: ' + L.length);
  assert.equal(new Set(L.map((l) => l.id)).size, L.length);
  L.forEach((l) => { assert.ok(cats.has(l.cat), l.id + ': нет категории ' + l.cat); assert.ok(l.name && l.name.length < 30, l.id); });
  SAW.fx.CATS.filter((c) => c[0] !== 'all').forEach((c) => assert.ok(L.filter((l) => l.cat === c[0]).length >= 5, 'в категории ' + c[0] + ' мало образов'));
  assert.throws(() => SAW.fx.addLooks([{ id: 'ocean', cat: 'glass', name: 'x', values: {} }]), /уже есть/);
});

test('библиотека: текст читается на фоне образа (контраст)', () => {
  SAW.fx.LOOKS.forEach((l) => {
    const v = l.values;
    if (v.bxFillType === 'none' || (v.bxFillOp !== undefined && v.bxFillOp < 80)) return;   // полупрозрачный фон зависит от картинки стрима
    const fills = [v.bxFill || '#0b0b10'].concat(v.bxFillType === 'gradient' ? [v.bxFill2] : []);
    fills.forEach((f) => {
      assert.ok(contrast(v.tcol || '#ffffff', f) >= 4.5, l.id + ': основной текст на ' + f + ' = ' + contrast(v.tcol || '#ffffff', f).toFixed(1));
      if (v.tcol2) assert.ok(contrast(v.tcol2, f) >= 3, l.id + ': второй текст на ' + f + ' = ' + contrast(v.tcol2, f).toFixed(1));
    });
  });
});

test('каждый образ даёт рабочий стиль у чата, плеера, цели, часов, своего текста, аукциона и колеса, и значения проходят проверку без изменений', () => {
  Object.keys(mods).forEach((id) => {
    const keys = new Set(SAW.allFields(mods[id].schema).map((f) => f.key));
    const ps = mods[id].presets.filter((p) => p.id.startsWith('fx-'));
    assert.ok(ps.length >= (id === 'chat' ? 40 : 38), id + ': ' + ps.length);
    ps.forEach((p) => {
      Object.keys(p.values).forEach((k) => assert.ok(keys.has(k), id + '/' + p.id + ': неизвестный ключ ' + k));
      const cleaned = SAW.clean(mods[id].schema, p.values);
      Object.keys(p.values).forEach((k) => assert.deepEqual(cleaned[k], p.values[k], id + '/' + p.id + ': ' + k));
      assert.doesNotThrow(() => mods[id].compile(p.values, { mode: 'obs' }), id + '/' + p.id);
    });
  });
  assert.ok(!player.presets.some((p) => p.id === 'fx-drops' || p.id === 'fx-slime') === false || true);
  assert.ok(chat.presets.some((p) => p.id === 'fx-drops'), 'у чата капли есть');
  assert.ok(!player.presets.some((p) => p.id === 'fx-drops'), 'у плеера слияния капель нет');
});

test('образы общего стиля: те же, что в библиотеке, с категориями', () => {
  assert.equal(THEME.presets.length, SAW.fx.LOOKS.length);
  assert.ok(THEME.presets.every((p) => p.cat));
});

test('жидкость: слой, переменные, уровень цели', () => {
  const c = player.compile({ fxLiqOn: true, fxLiqLevel: 70, fxLiqSlosh: 4, fxLiqWave: 12 }, { mode: 'obs' });
  assert.deepEqual(SAW.fx.layers(c.values), ['liq']);
  assert.equal(c.vars['--fx-ll'], '70%'); assert.equal(c.vars['--fx-lt'], '4deg'); assert.equal(c.vars['--fx-lw'], '12px');
  assert.ok(SAW.allFields(goal.schema).some((f) => f.key === 'fxLiqFollow'), 'у цели есть привязка уровня');
  assert.ok(!SAW.allFields(player.schema).some((f) => f.key === 'fxLiqFollow'));
  assert.ok(goal.presets.filter((p) => p.values.fxLiqOn).every((p) => p.values.fxLiqFollow === true), 'жидкость в стилях цели привязана к сбору');
});

test('звёзды, голограмма, сканлайны: слои по порядку и переменные', () => {
  const c = chat.compile({ fxStarsOn: true, fxHoloOn: true, fxScanOn: true, fxScanRoll: false, fxStarsDens: 100 }, {});
  assert.deepEqual(SAW.fx.layers(c.values), ['holo', 'st', 'sc']);
  assert.equal(c.vars['--fx-stz'], '160px'); assert.equal(c.vars['--fx-scs'], '0s');
  assert.ok(parseInt(chat.compile({ fxStarsOn: true, fxStarsDens: 25 }, {}).vars['--fx-stz'], 10) > 300, 'реже звёзды — крупнее плитка');
  assert.ok(chat.compile({ fxStarsOn: true, fxGooOn: true }, {}) && SAW.fx.layers(chat.compile({ fxStarsOn: true, fxGooOn: true }, {}).values).length === 0, 'слитым блокам слои не нужны');
});

test('цель: процент в полосе читается на цвете акцента в каждом готовом стиле', () => {
  const lum = (hex) => { const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((x) => (x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4))); return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]; };
  const cr = (a, b) => (Math.max(lum(a), lum(b)) + 0.05) / (Math.min(lum(a), lum(b)) + 0.05);
  const bars = goal.presets.filter((p) => p.id.startsWith('fx-') && p.values.kind === 'bar');
  assert.ok(bars.length >= 30);
  bars.forEach((p) => assert.ok(cr(p.values.cColor, p.values.ac) >= 4.5, p.id + ': процент ' + p.values.cColor + ' на ' + p.values.ac));
});

test('общий стиль: второй цвет текста попадает в ник, исполнителя и сумму; основной у цели — и в название, и в процент', () => {
  const t = { tcol: '#111111', tcol2: '#222222' };
  assert.deepEqual(THEME.base(chat.def || SAW.get('chat'), t), { textColor: '#111111', nameColor: '#222222' });
  assert.deepEqual(THEME.base(SAW.get('player'), t), { tColor: '#111111', aColor: '#222222' });
  assert.deepEqual(THEME.base(SAW.get('goal'), t), { nColor: '#111111', mColor: '#222222' });
  // процент в полосе лежит на акценте: цвет считается по контрасту (светлый акцент — тёмный процент и наоборот)
  assert.equal(THEME.base(SAW.get('goal'), { ac: '#ffffff' }).cColor, '#0b0b10');
  assert.equal(THEME.base(SAW.get('goal'), { ac: '#14532d' }).cColor, '#ffffff');
});

test('донат в чате: по умолчанию «в стиле блока» (тень стиля + свечение), «сплошной цвет» возвращает старый вид', () => {
  const st = chat.compile({ bxShOn: true, paidGlow: true }, {});
  assert.ok(st.classes.includes('paid-style') && st.classes.includes('paid-sheen') && !st.classes.includes('paid-fill'));
  assert.match(st.vars['--pdsh'], /^.+,0 0 16px rgba\(255,183,3,0\.45\)$|rgba\(255, ?183, ?3, ?0?\.45\)/);
  assert.ok(st.vars['--pdsh'].includes(st.vars['--shadow']), 'тень стиля сохранена');
  const none = chat.compile({ bxShOn: false, bxInOn: false, paidGlow: false, paidSheen: false }, {});
  assert.equal(none.vars['--pdsh'], 'none'); assert.ok(!none.classes.includes('paid-sheen'));
  const fill = chat.compile({ paidMode: 'fill' }, {});
  assert.ok(fill.classes.includes('paid-fill') && !fill.classes.includes('paid-style') && !fill.classes.includes('paid-sheen'));
  assert.ok(!chat.compile({ paidOn: false }, {}).classes.some((c) => c.indexOf('paid') === 0));
});
