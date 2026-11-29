// Проверки виджетов «Аукцион» и «Колесо» (общий формат стиля, пресеты, масштаб, общий стиль, прокрутка лотов).
// Запуск: npm run test:js (нужен только Node 18+).
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
require('../frontend/js/wlooks.js');
const I = require('../frontend/js/winter.js');
const THEME = require('../frontend/js/wtheme.js');
const A = SAW.auction, W = SAW.wheel;

function schemaTest(id, mod, kind) {
  const def = SAW.get(id), S = mod.schema, D = SAW.defaults(S), seen = new Set();
  SAW.allFields(S).forEach((f) => {
    assert.ok(!seen.has(f.key), 'повтор ключа ' + f.key); seen.add(f.key);
    if (f.type === 'num') assert.ok(f.def >= f.min && f.def <= f.max, f.key + ': умолчание вне диапазона');
    if (f.type === 'select') assert.ok(f.options.some((o) => o[0] === f.def), f.key + ': умолчания нет в списке');
    if (f.type === 'color') assert.match(f.def, /^#[0-9a-f]{6}$/);
    assert.doesNotThrow(() => SAW.fieldVisible(f, D), f.key);
  });
  assert.equal(def.kind, kind);
  assert.equal(SAW.forKind(kind).id, id);
  assert.ok(def.themeMap && Object.keys(def.themeMap).length);
  assert.ok(def.keep.length, 'keep пуст');
  def.keep.forEach((k) => assert.ok(seen.has(k), 'KEEP: неизвестный ключ ' + k));
  assert.ok(S.sections.some((s) => s.lvl === 'g') && S.sections.some((s) => s.lvl === 'a'));
}

test('схема аукциона: общие поля, подложка, эффекты, масштаб и поведение', () => {
  schemaTest('auction', A, 'Аукцион');
  const keys = new Set(SAW.allFields(A.schema).map((f) => f.key));
  for (const k of ['scale', 'bxFill', 'bxR', 'fxGlowOn', 'cycle', 'maxLots', 'tColor', 'lColor', 'vColor']) assert.ok(keys.has(k), k);
  assert.equal(SAW.groupOf(A.schema.sections.find((s) => s.id === 'beh')), 'logic');
});

test('схема колеса: общие поля, подложка, эффекты, цвета и обод, торможение и скрытие', () => {
  schemaTest('wheel', W, 'Колесо');
  const keys = new Set(SAW.allFields(W.schema).map((f) => f.key));
  for (const k of ['scale', 'bxFill', 'bxR', 'fxGlowOn', 'sm', 'rimW', 'rimC', 'gloss', 'bulbs', 'fr', 'hideSec', 'showWin', 'title']) assert.ok(keys.has(k), k);
  for (const k of ['pi', 'ty']) assert.ok(!keys.has(k), 'готовых палитр и видов у колеса больше нет: ' + k);
  assert.equal(SAW.groupOf(W.schema.sections.find((s) => s.id === 'elem')), 'elem');
  assert.equal(SAW.groupOf(W.schema.sections.find((s) => s.id === 'beh')), 'logic');
});

test('пресеты: все ключи есть в схеме, значения проходят проверку, compile не падает', () => {
  [[A, 'auction'], [W, 'wheel']].forEach(([mod, id]) => {
    const def = SAW.get(id), keys = new Set(SAW.allFields(def.schema).map((f) => f.key));
    assert.ok(mod.presets.length >= 40, id + ': пресетов ' + mod.presets.length);
    assert.equal(new Set(mod.presets.map((p) => p.id)).size, mod.presets.length, id + ': id повторяются');
    assert.ok(mod.presets.filter((p) => /^fx-/.test(p.id)).length >= 38, id + ': мало пресетов из образов');
    mod.presets.forEach((p) => {
      Object.keys(p.values).forEach((k) => assert.ok(keys.has(k), id + '/' + p.id + ': неизвестный ключ ' + k));
      const c = SAW.clean(def.schema, p.values);
      Object.keys(p.values).forEach((k) => assert.deepEqual(c[k], p.values[k], id + '/' + p.id + ': ' + k));
      assert.doesNotThrow(() => mod.compile(p.values, { mode: 'obs' }), id + '/' + p.id);
    });
  });
});

test('KEEP: готовый стиль не сбрасывает масштаб и поведение', () => {
  const ac = { title: 'Мой аукцион', scale: 130, cycle: 7, maxLots: 9, vis: 'active', showTimer: false };
  const ao = SAW.applyPreset(SAW.get('auction'), ac, A.presets[0]);
  assert.equal(ao.title, 'Мой аукцион'); assert.equal(ao.scale, 130); assert.equal(ao.cycle, 7);
  assert.equal(ao.maxLots, 9); assert.equal(ao.vis, 'active'); assert.equal(ao.showTimer, false);
  const wc = { title: 'Моё колесо', scale: 120, fr: '2', hideSec: 30, vis: 'always' };
  const wo = SAW.applyPreset(SAW.get('wheel'), wc, W.presets[0]);
  assert.equal(wo.title, 'Моё колесо'); assert.equal(wo.scale, 120);
  assert.equal(wo.fr, '2'); assert.equal(wo.hideSec, 30); assert.equal(wo.vis, 'always');
});

test('compile: масштаб, подложка и эффекты попадают в переменные', () => {
  const a = A.compile({ scale: 150, bxFill: '#123456', bxFillOp: 50, fxGlowOn: true }, { mode: 'obs' });
  assert.ok(a.classes.includes('siw-au') && a.classes.includes('fx-root'));
  assert.match(a.vars['--bg'], /rgba\(18,52,86,0\.5\)/);
  assert.match(a.vars['--tfs'], /px$/);
  assert.ok(parseFloat(a.vars['--tfs']) > parseFloat(A.compile({}, { mode: 'obs' }).vars['--tfs']), 'масштаб увеличивает текст');
  assert.match(a.vars['--shadow'], /rgba/);
  assert.ok(!SAW.allFields(W.schema).some((f) => f.key === 'src'), 'старый src убран');
  const w = W.compile({ scale: 50, bxR: 30 }, { mode: 'obs' });
  assert.ok(w.classes.includes('siw-whl'));
  assert.equal(w.vars['--k'], '0.5');
  assert.equal(w.vars['--rad'], '15px');
});

test('общий стиль: tcol/tcol2/ac попадают в ключи текста и акцента', () => {
  const th = { tcol: '#111111', tcol2: '#222222', ac: '#00ff00', bxR: 30, fxGlowOn: true, fxGlowColor: '#00ff00' };
  const a = THEME.resolve(SAW.get('auction'), th, {}, true);
  assert.equal(a.tColor, '#111111'); assert.equal(a.lColor, '#111111'); assert.equal(a.tmColor, '#111111');
  assert.equal(a.vColor, '#222222'); assert.equal(a.fc, '#222222'); assert.equal(a.ac, '#00ff00');
  const w = THEME.resolve(SAW.get('wheel'), th, {}, true);
  assert.equal(w.tColor, '#111111'); assert.equal(w.wColor, '#111111'); assert.equal(w.lbColor, '#222222');
  assert.equal(w.ac, '#00ff00');
  assert.match(A.compile(a, {}).vars['--shadow'], /rgba\(0,255,0/);
  assert.match(W.compile(w, {}).vars['--shadow'], /rgba\(0,255,0/);
});

test('fitCount: сколько целых лотов помещается по высоте', () => {
  assert.equal(A.fitCount(100, [30, 30, 30, 30], 8), 2);
  assert.equal(A.fitCount(60, [30, 30, 30], 0), 2);
  assert.equal(A.fitCount(20, [30, 30], 8), 0);
  assert.equal(A.fitCount(0, [10], 0), 0);
  assert.equal(A.fitCount(1000, [20, 20, 20], 8), 3);
});

test('миграция старых настроек: bg/bgo/r/fs переносятся на общий формат', () => {
  const ao = SAW.get('auction').migrate({ bg: '#112233', bgo: 70, r: 12, fs: 22 });
  assert.equal(ao.bxFill, '#112233'); assert.equal(ao.bxFillOp, 70); assert.equal(ao.bxR, 12); assert.equal(ao.lFs, 22);
  assert.ok(!('bg' in ao) && !('bgo' in ao) && !('r' in ao) && !('fs' in ao));
  const wo = SAW.get('wheel').migrate({ fs: 40, src: 'own', pi: '2', ty: '1' });
  assert.equal(wo.wFs, 40); assert.ok(!('src' in wo) && !('fs' in wo) && !('pi' in wo) && !('ty' in wo));
});

test('редактор: previewValues показывает виджет, демо-данные пригодны', () => {
  assert.equal(SAW.get('auction').previewValues({ vis: 'active', scale: 100 }).vis, 'always');
  assert.equal(SAW.get('wheel').previewValues({ vis: 'auto' }).vis, 'always');
  assert.equal(A.demo().a.st, 'run');
  assert.ok(A.demo().a.lots.length);
  assert.ok(W.demo().w.segs.length);
  assert.ok(!('PALS' in I) && !('TYPES' in I));
});

test('колесо: цвета секторов идут от акцента общего стиля или свои, подложка по умолчанию прозрачная', () => {
  const v = (o) => W.compile(o, { mode: 'obs' }).values;
  const a = W.cfgOf({ ac: '#00aa55' });
  assert.equal(a.ac, '#00aa55'); assert.equal(a.cols.length, 4); assert.equal(a.cols[0], '#00aa55');
  assert.equal(W.cfgOf({ ac: '#00aa55', sm: 'two' }).cols.length, 2);
  assert.deepEqual(W.cfgOf({ sm: 'custom', sc1: '#111111', sc2: '#222222', sc3: '#333333', sc4: '#444444' }).cols, ['#111111', '#222222', '#333333', '#444444']);
  assert.equal(W.cfgOf({ rimW: 999 }).rimW, 60);
  assert.equal(v({}).bxFillType, 'none'); assert.equal(v({}).showTitle, false);
  assert.equal(W.compile({}, { mode: 'obs' }).vars['--bg'], 'transparent');
});

test('колесо: физика и чистое состояние сегментов', () => {
  const segs = I.clean([{ n: 'A', w: 999 }, { n: 'B', w: 0 }, null]);
  assert.deepEqual(segs, [{ n: 'A', w: 99 }, { n: 'B', w: 1 }, { n: '', w: 1 }]);
  const w = { fr: 1, om: 10, ang: 0 };
  const alive = I.step(w, 0.016);
  assert.equal(alive, true); assert.ok(w.om < 10); assert.ok(w.ang > 0);
  assert.equal(I.total([{ w: 2 }, { w: 3 }]), 5);
  assert.equal(I.tm(65), '01:05');
  assert.equal(I.nf(1200).replace(/\u00a0/g, ' '), '1 200');
});