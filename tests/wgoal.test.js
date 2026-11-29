// Проверки виджета «Цель донатов» (общий формат стиля, данные цели, форматирование, правила показа).
// Запуск: npm run test:js (нужен только Node 18+). Отрисовку в настоящем браузере проверяет tests/browser-goal.py.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
require('../frontend/js/wlooks.js');
const G = require('../frontend/js/wgoal.js');
const def = SAW.get('goal');
const S = G.schema;
const D = SAW.defaults(S);
const V = (o) => SAW.clean(S, o || {});

test('схема цели: ключи уникальны, умолчания внутри допустимого, список разрешён', () => {
  const seen = new Set();
  SAW.allFields(S).forEach((f) => {
    assert.ok(!seen.has(f.key), 'повтор ключа ' + f.key); seen.add(f.key);
    if (f.type === 'num') assert.ok(f.def >= f.min && f.def <= f.max, f.key + ': умолчание вне диапазона');
    if (f.type === 'select') assert.ok(f.options.some((o) => o[0] === f.def), f.key + ': умолчания нет в списке');
    if (f.type === 'color') assert.match(f.def, /^#[0-9a-f]{6}$/);
    assert.doesNotThrow(() => SAW.fieldVisible(f, D));
  });
  assert.ok(S.sections.some((s) => s.lvl === 'g') && S.sections.some((s) => s.lvl === 'a'));
  assert.equal(def.kind, 'Цель донатов');
  assert.equal(SAW.forKind('Цель донатов').id, 'goal');
});

test('готовые стили: каждый ключ есть в схеме и значение проходит проверку без изменений', () => {
  const keys = new Set(SAW.allFields(S).map((f) => f.key));
  G.presets.forEach((p) => {
    Object.keys(p.values).forEach((k) => assert.ok(keys.has(k), p.id + ': неизвестный ключ ' + k));
    const cleaned = SAW.clean(S, p.values);
    Object.keys(p.values).forEach((k) => assert.deepEqual(cleaned[k], p.values[k], p.id + ': ' + k + ' испорчен проверкой'));
    assert.doesNotThrow(() => G.compile(p.values, { mode: 'obs' }));
  });
  assert.ok(G.presets.length >= 5);
  assert.equal(new Set(G.presets.map((p) => p.id)).size, G.presets.length);
  // все три вида цели представлены в готовых стилях
  assert.deepEqual([...new Set(G.presets.map((p) => p.values.kind))].sort(), ['bar', 'ring', 'segments']);
});

test('KEEP: каждый ключ есть в схеме; готовый стиль не трогает суммы, валюту и правила показа', () => {
  const keys = new Set(SAW.allFields(S).map((f) => f.key));
  G.keep.forEach((k) => assert.ok(keys.has(k), 'KEEP: неизвестный ключ ' + k));
  const cur = { amtMode: 'left', curSym: 'code', onDone: 'hide', doneSec: 5, noGoal: 'show', scale: 130, kind: 'ring' };
  const out = SAW.applyPreset(def, cur, G.presets[0]);
  assert.equal(out.amtMode, 'left'); assert.equal(out.curSym, 'code'); assert.equal(out.onDone, 'hide');
  assert.equal(out.doneSec, 5); assert.equal(out.noGoal, 'show'); assert.equal(out.scale, 130);
  assert.notEqual(out.kind, 'ring');                     // вид цели — оформление: стал значением стиля («полоса»), а не остался «кольцом»
  assert.equal(SAW.clean(S, out).kind, 'bar');
  const ring = SAW.applyPreset(def, cur, G.presets.filter((p) => p.id === 'ring')[0]);
  assert.equal(ring.kind, 'ring'); assert.equal(ring.amtMode, 'left');
});

test('sanitizeGoal: принимает формат DonateX, чинит и отбрасывает чужое', () => {
  const ok = G.sanitizeGoal({ id: 'a19b', name: 'Новый микрофон', currentAmount: 12450, goalAmount: 20000, currency: 'RUB', progressPercent: 62.25, isCompleted: false });
  assert.deepEqual(ok, { name: 'Новый микрофон', current: 12450, goal: 20000, done: false });
  assert.equal(G.sanitizeGoal(null), null);
  assert.equal(G.sanitizeGoal('x'), null);
  assert.equal(G.sanitizeGoal({ goalAmount: 0, currentAmount: 5 }), null);        // без целевой суммы цели нет
  assert.equal(G.sanitizeGoal({ goalAmount: -3 }), null);
  assert.equal(G.sanitizeGoal({ goalAmount: NaN }), null);
  const bad = G.sanitizeGoal({ name: '<b>Хак</b>\u0007', currentAmount: -50, goalAmount: '1000' });
  assert.equal(bad.name, 'bХак/b'); assert.equal(bad.current, 0); assert.equal(bad.goal, 1000);
  assert.equal(G.sanitizeGoal({ goalAmount: 1000, currentAmount: 1000 }).done, true);   // собрано столько же — достигнута
  assert.equal(G.sanitizeGoal({ goalAmount: 1000, currentAmount: 10, isCompleted: true }).done, true);
  assert.equal(G.sanitizeGoal({ goalAmount: 1e15 }).goal, 1e12);                  // потолок суммы
  assert.equal(G.sanitizeGoal({ name: 'x'.repeat(500), goalAmount: 1 }).name.length, 120);
});

test('calc: доля не выходит за край, процент может быть больше 100', () => {
  assert.deepEqual(G.calc({ current: 5000, goal: 20000 }), { frac: 0.25, pct: 25, left: 15000 });
  const over = G.calc({ current: 30000, goal: 20000 });
  assert.equal(over.frac, 1); assert.equal(over.pct, 150); assert.equal(over.left, 0);
});

test('fmtNum / money: разделители, знаки после запятой, сокращения, валюта', () => {
  assert.equal(G.fmtNum(12450, {}), '12\u00a0450');
  assert.equal(G.fmtNum(1234567, { sep: 'comma' }), '1,234,567');
  assert.equal(G.fmtNum(1234567, { sep: 'dot' }), '1.234.567');
  assert.equal(G.fmtNum(1234567, { sep: 'none' }), '1234567');
  assert.equal(G.fmtNum(999, {}), '999');
  assert.equal(G.fmtNum(12450.5, { dec: 2 }), '12\u00a0450,50');
  assert.equal(G.fmtNum(12450.5, { dec: 2, sep: 'comma' }), '12,450.50');
  assert.equal(G.fmtNum(12450, { compact: true }), '12,5к');
  assert.equal(G.fmtNum(12000, { compact: true }), '12к');
  assert.equal(G.fmtNum(1200000, { compact: true }), '1,2\u00a0млн');
  assert.equal(G.fmtNum(850, { compact: true }), '850');
  assert.equal(G.fmtNum(-5, {}), '0');
  assert.equal(G.money(12450, {}), '12\u00a0450\u00a0₽');
  assert.equal(G.money(12450, { curSym: 'rub2' }), '12\u00a0450\u00a0руб.');
  assert.equal(G.money(12450, { curSym: 'code' }), '12\u00a0450\u00a0RUB');
  assert.equal(G.money(12450, { curSym: 'none' }), '12\u00a0450');
});

test('pctText: без округления вверх до 100, знаки после запятой, потолок при выключенном «выше 100%»', () => {
  assert.equal(G.pctText(62.25, V()), '62%');
  assert.equal(G.pctText(99.9, V()), '99%');                       // «100%» — только когда цель правда достигнута
  assert.equal(G.pctText(100, V()), '100%');
  assert.equal(G.pctText(150, V()), '150%');
  assert.equal(G.pctText(150, V({ overflow: false })), '100%');
  assert.equal(G.pctText(62.25, V({ pDec: 1 })), '62,2%');
  assert.equal(G.pctText(62.25, V({ pDec: 2 })), '62,25%');
  assert.equal(G.pctText(62.25, V({ pDec: 1, sep: 'comma' })), '62.2%');
});

test('amountText: все режимы и свой шаблон', () => {
  const g = { name: 'Микрофон', current: 12450, goal: 20000, done: false };
  const t = (o) => G.amountText(g, V(o));
  assert.equal(t({}), '12\u00a0450 / 20\u00a0000\u00a0₽');
  assert.equal(t({ amtMode: 'cur' }), '12\u00a0450\u00a0₽');
  assert.equal(t({ amtMode: 'goal' }), '20\u00a0000\u00a0₽');
  assert.equal(t({ amtMode: 'left' }), 'Осталось 7\u00a0550\u00a0₽');
  assert.equal(t({ amtMode: 'custom', tpl: '{cur} из {goal} ({pct}) — {name}, ещё {left}' }),
    '12\u00a0450\u00a0₽ из 20\u00a0000\u00a0₽ (62%) — Микрофон, ещё 7\u00a0550\u00a0₽');
  assert.equal(t({ amtMode: 'custom', tpl: '{нет} {cur}' }), '{нет} 12\u00a0450\u00a0₽');   // чужие метки остаются как есть
  assert.equal(t({ amtMode: 'custom', tpl: '<img src=x onerror=1> {cur}' }).indexOf('<'), -1);
});

test('mix и segFill', () => {
  assert.equal(G.mix('#000000', '#ffffff', 0.5), '#808080');
  assert.equal(G.mix('#ff0000', '#0000ff', 0), '#ff0000');
  assert.equal(G.mix('#ff0000', '#0000ff', 1), '#0000ff');
  assert.equal(G.mix('плохо', '#ffffff', 0), '#000000');
  assert.equal(G.segFill(0.25, 0, 10), 1); assert.equal(G.segFill(0.25, 1, 10), 1);
  assert.equal(G.segFill(0.25, 2, 10), 0.5); assert.equal(G.segFill(0.25, 3, 10), 0);
  assert.equal(G.segFill(1, 9, 10), 1); assert.equal(G.segFill(0, 0, 10), 0);
});

test('visibility: нет цели, достигнута, скрыть через время', () => {
  const g = (done) => ({ name: 'x', current: 1, goal: 2, done });
  assert.equal(G.visibility(null, V(), {}).show, false);
  assert.equal(G.visibility(null, V({ noGoal: 'show' }), {}).show, true);
  assert.equal(G.visibility(g(false), V({ onDone: 'hide' }), {}).show, true);
  assert.equal(G.visibility(g(true), V({ onDone: 'keep' }), { doneFor: 99999999 }).show, true);
  assert.equal(G.visibility(g(true), V({ onDone: 'celebrate' }), { doneFor: 99999999 }).show, true);
  const mid = G.visibility(g(true), V({ onDone: 'hide', doneSec: 30 }), { doneFor: 10000 });
  assert.equal(mid.show, true); assert.equal(mid.next, 20000); assert.equal(mid.done, true);
  assert.equal(G.visibility(g(true), V({ onDone: 'hide', doneSec: 30 }), { doneFor: 30000 }).show, false);
});

test('compile: размеры считаются с учётом масштаба, режимы заполнения и вид попадают в классы и переменные', () => {
  const a = G.compile({ scale: 200, nFs: 20 }, { mode: 'obs' });
  assert.equal(a.vars['--nfs'], '40px');
  assert.ok(a.classes.includes('k-bar') && a.classes.includes('lay-head'));
  const g = G.compile({ fm: 'gradient', fc: '#ff0000', fc2: '#0000ff', fOp: 100 }, {});
  assert.match(g.vars['--fill'], /^linear-gradient\(90deg,rgba\(255,0,0,1\),rgba\(0,0,255,1\)\)$/);
  assert.equal(G.compile({ fm: 'accent', ac: '#123456', fOp: 100 }, {}).vars['--fill'], 'rgba(18,52,86,1)');
  assert.ok(G.compile({ stripes: true }, {}).classes.includes('stripes'));
  assert.ok(!G.compile({ stripes: true, kind: 'ring' }, {}).classes.includes('stripes'));     // полоски только у полосы
  assert.ok(G.compile({}, {}).classes.includes('recolor'));
  assert.ok(!G.compile({ onDone: 'keep' }, {}).classes.includes('recolor'));
  assert.equal(G.compile({ glow: true, kind: 'segments' }, {}).vars['--glow'], 'none');       // у сегментов свечения нет
  assert.notEqual(G.compile({ glow: true }, {}).vars['--glow'], 'none');
  assert.equal(G.compile({ bxBlur: 10 }, { mode: 'obs' }).vars['--blur'], 'none');            // в OBS размытия фона нет
  assert.equal(G.compile({ bxBlur: 10 }, { mode: 'app' }).vars['--blur'], 'blur(10px)');
  assert.equal(G.compile({ wMode: 'fit' }, {}).vars['--cardw'], 'auto');
  assert.equal(G.compile({ an: 'none' }, {}).vars['--adur'], '0ms');
});

test('compile: свободный текст и мусор не попадают в CSS', () => {
  const c = G.compile({ ffCustom: 'x"};evil{', ff: 'custom', fc: 'url(javascript:1)', kind: 'zzz', tpl: '<script>' }, {});
  const all = Object.keys(c.vars).map((k) => c.vars[k]).join('|');
  assert.ok(!/javascript|<script|url\(/.test(all), all);
  assert.match(c.vars['--ff'], /^"xevil",system-ui/);       // из названия шрифта остались только буквы и цифры: из кавычек не выйти
  assert.ok(!/[{};]/.test(c.vars['--ff']));
  assert.ok(c.classes.includes('k-bar'));                    // неизвестный вид → умолчание
});

test('перенос стиля: туда-обратно, чужой виджет не принимается', () => {
  const vals = { kind: 'ring', fc: '#00ff00', rSize: 200 };
  const doc = SAW.exportDoc('goal', S, vals);
  assert.equal(doc.widget, 'goal');
  const back = SAW.importDoc('goal', S, JSON.stringify(doc));
  assert.ok(back.ok); assert.equal(back.values.kind, 'ring'); assert.equal(back.values.rSize, 200);
  assert.equal(SAW.importDoc('goal', S, JSON.stringify(Object.assign({}, doc, { widget: 'chat' }))).ok, false);
});

test('migrate: старые настройки цели (goal, bar, ac, an) переносятся без поломок', () => {
  const m = def.migrate({ goal: 150000, bar: 0, ac: 'Фиолетовый', an: 'Снизу' });
  assert.equal(m.goal, undefined);
  assert.equal(m.showBar, false); assert.equal(m.bar, undefined);
  assert.equal(m.ac, '#8b5cf6'); assert.equal(m.an, 'up');
  assert.equal(V(m).showBar, false);
  assert.equal(def.migrate({ bar: 1 }).showBar, true);
  assert.deepEqual(def.migrate(null), {});
});

test('previewValues: в редакторе виджет всегда виден', () => {
  const p = def.previewValues({ noGoal: 'hide', onDone: 'hide' });
  assert.equal(p.noGoal, 'show'); assert.equal(p.onDone, 'celebrate');
});

test('demo и demoSteps: образец проходит проверку, «проигрывание» растёт и заканчивается достижением цели', () => {
  const d = G.sanitizeGoal(G.demo());
  assert.ok(d && d.goal > d.current && !d.done);
  const steps = G.demoSteps();
  assert.ok(steps.length >= 4);
  let last = -1, prevSum = -1;
  steps.forEach((s) => {
    const g = G.sanitizeGoal(s.goal);
    assert.ok(g, 'шаг не проходит проверку');
    assert.ok(s.at > last || last === -1); last = s.at;
    assert.ok(g.current >= prevSum); prevSum = g.current;
  });
  assert.equal(G.sanitizeGoal(steps[steps.length - 1].goal).done, true);
  assert.equal(G.sanitizeGoal(steps[0].goal).done, false);
});
