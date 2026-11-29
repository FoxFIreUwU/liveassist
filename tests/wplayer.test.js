// Проверки виджета «Плеер» (общий формат стиля, состояние трека, правила показа).
// Запуск: npm run test:js (нужен только Node 18+). Отрисовку в настоящем браузере проверяет tests/browser-player.py.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
require('../frontend/js/wlooks.js');
const P = require('../frontend/js/wplayer.js');
const def = SAW.get('player');
const S = P.schema;
const D = SAW.defaults(S);

test('схема плеера: ключи уникальны, умолчания внутри допустимого, список разрешён', () => {
  const seen = new Set();
  SAW.allFields(S).forEach((f) => {
    assert.ok(!seen.has(f.key), 'повтор ключа ' + f.key); seen.add(f.key);
    if (f.type === 'num') assert.ok(f.def >= f.min && f.def <= f.max, f.key + ': умолчание вне диапазона');
    if (f.type === 'select') assert.ok(f.options.some((o) => o[0] === f.def), f.key + ': умолчания нет в списке');
    if (f.type === 'color') assert.match(f.def, /^#[0-9a-f]{6}$/);
    assert.doesNotThrow(() => SAW.fieldVisible(f, D));
  });
  assert.ok(S.sections.some((s) => s.lvl === 'g') && S.sections.some((s) => s.lvl === 'a'));
  assert.equal(def.kind, 'Плеер');
  assert.equal(SAW.forKind('Плеер').id, 'player');
});

test('готовые стили: каждый ключ есть в схеме и значение проходит проверку без изменений', () => {
  const keys = new Set(SAW.allFields(S).map((f) => f.key));
  P.presets.forEach((p) => {
    Object.keys(p.values).forEach((k) => assert.ok(keys.has(k), p.id + ': неизвестный ключ ' + k));
    const cleaned = SAW.clean(S, p.values);
    Object.keys(p.values).forEach((k) => assert.deepEqual(cleaned[k], p.values[k], p.id + ': ' + k + ' испорчен проверкой'));
    assert.doesNotThrow(() => P.compile(p.values, { mode: 'obs' }));
  });
  assert.ok(P.presets.length >= 4);
});

test('применение готового стиля не трогает настройки поведения (KEEP)', () => {
  const cur = { idle: 'show', popup: true, popSec: 33, marquee: false, bxR: 3 };
  const out = SAW.applyPreset(def, cur, P.presets[0]);
  assert.equal(out.idle, 'show'); assert.equal(out.popup, true); assert.equal(out.popSec, 33); assert.equal(out.marquee, false);
  assert.notEqual(out.bxR, 3, 'оформление заменено стилем');
});

test('compile: все переменные заданы, в режиме OBS нет размытия фона, масштаб применяется', () => {
  const c = P.compile({ bxBlur: 20, scale: 200, tFs: 20 }, { mode: 'obs' });
  assert.equal(c.vars['--blur'], 'none');
  assert.equal(c.vars['--tfs'], '40px');
  Object.keys(c.vars).forEach((k) => {
    assert.ok(!/undefined|NaN/.test(c.vars[k]), k + ' = ' + c.vars[k]);
  });
  assert.match(P.compile({ bxBlur: 10 }, { mode: 'app' }).vars['--blur'], /blur\(10px\)/);
  assert.ok(!P.css.includes('url(http'), 'внешних адресов в стилях нет');
});

test('compile: чужие значения не попадают в CSS как есть', () => {
  const c = P.compile({ tColor: 'red;}body{x:y', bxFill: 'url(http://evil)', ffCustom: 'a";}x{', ff: 'custom', vColorMode: 'fixed', vColor: 'expression(1)' }, { mode: 'obs' });
  assert.equal(c.vars['--ttc'], D.tColor);
  Object.keys(c.vars).forEach((k) => assert.ok(!/evil|expression|[{}<>;]/.test(c.vars[k]), k + ' = ' + c.vars[k]));
});

test('compile: цвет визуализатора — по выбранному режиму', () => {
  assert.equal(P.compile({ vColorMode: 'text', tColor: '#112233' }).vars['--vbg'], '#112233');
  assert.equal(P.compile({ vColorMode: 'accent', ac: '#ff0000' }).vars['--vbg'], '#ff0000');
  assert.equal(P.compile({ vColorMode: 'fixed', vColor: '#00ff00' }).vars['--vbg'], '#00ff00');
  assert.match(P.compile({ vColorMode: 'gradient', vColor: '#00ff00', vColor2: '#0000ff' }).vars['--vbg'], /linear-gradient\(to top,#00ff00,#0000ff\)/);
});

test('sanitize: статус только из списка, текст без управляющих символов, обложка только из data:image', () => {
  const ok = 'data:image/png;base64,iVBORw0KGgo=';
  assert.equal(P.sanitize({ status: 'hack' }).status, 'none');
  assert.equal(P.sanitize(null).status, 'none');
  const s = P.sanitize({ status: 'playing', title: 'A<script>\u0000B', artist: 'X'.repeat(1000), cover: ok, pos: 5000, dur: 1000 });
  assert.equal(s.title, 'AscriptB');
  assert.equal(s.artist.length, 300);
  assert.equal(s.cover, ok);
  assert.equal(s.pos, 1000, 'позиция не больше длины');
  ['javascript:alert(1)', 'data:text/html;base64,AAAA', 'https://evil/x.png', 'data:image/svg+xml;base64,AAAA', 'data:image/png;base64,AA" onerror="x'].forEach((bad) => {
    assert.equal(P.sanitize({ status: 'playing', title: 't', cover: bad }).cover, null, bad);
  });
  assert.equal(P.sanitize({ status: 'playing', cover: 'data:image/png;base64,' + 'A'.repeat(3000001) }).cover, null, 'слишком большая обложка');
  assert.equal(P.sanitize({ status: 'none', title: 'не должно остаться' }).title, '');
  assert.equal(P.sanitize({ status: 'playing', pos: -5, dur: 'abc' }).pos, 0);
});

test('fmtTime и progressAt', () => {
  assert.equal(P.fmtTime(0), '0:00'); assert.equal(P.fmtTime(65000), '1:05'); assert.equal(P.fmtTime(3725000), '1:02:05');
  assert.equal(P.fmtTime(-1), '0:00'); assert.equal(P.fmtTime(NaN), '0:00');
  const pl = { status: 'playing', pos: 10000, dur: 20000 }, pa = { status: 'paused', pos: 10000, dur: 20000 };
  assert.equal(P.progressAt(pl, 3000), 13000);
  assert.equal(P.progressAt(pl, 99000), 20000, 'не дальше конца');
  assert.equal(P.progressAt(pa, 5000), 10000, 'на паузе не растёт');
  assert.equal(P.progressAt({ status: 'playing', pos: 5000, dur: 0 }, 1000), 6000, 'длина неизвестна — просто растёт');
});

test('visibility: ничего не играет → по настройке; пауза → показать / приглушить / скрыть через N сек', () => {
  const v = (o) => SAW.clean(S, o);
  const none = { status: 'none' }, pl = { status: 'playing' }, pa = { status: 'paused' };
  assert.equal(P.visibility(none, v({ idle: 'hide' })).show, false);
  assert.equal(P.visibility(none, v({ idle: 'show' })).show, true);
  assert.equal(P.visibility({ status: 'stopped' }, v({ idle: 'hide' })).show, false);
  assert.equal(P.visibility(pl, v({})).show, true);
  assert.equal(P.visibility(pa, v({ pause: 'show' })).dim, false);
  assert.equal(P.visibility(pa, v({ pause: 'dim' })).dim, true);
  const h = P.visibility(pa, v({ pause: 'hide', pauseDelay: 5 }), { pausedFor: 2000 });
  assert.equal(h.show, true); assert.equal(h.next, 3000, 'через 3 с надо проверить снова');
  assert.equal(P.visibility(pa, v({ pause: 'hide', pauseDelay: 5 }), { pausedFor: 5000 }).show, false);
  assert.equal(P.visibility(pa, v({ pause: 'hide', pauseDelay: 0 }), { pausedFor: 0 }).show, false);
});

test('visibility: режим «только при смене трека»', () => {
  const v = SAW.clean(S, { popup: true, popSec: 10 });
  const r1 = P.visibility({ status: 'playing' }, v, { sinceChange: 2000 });
  assert.equal(r1.show, true); assert.equal(r1.next, 8000);
  assert.equal(P.visibility({ status: 'playing' }, v, { sinceChange: 10000 }).show, false);
  const both = SAW.clean(S, { popup: true, popSec: 10, pause: 'hide', pauseDelay: 3 });
  assert.equal(P.visibility({ status: 'paused' }, both, { sinceChange: 2000, pausedFor: 1000 }).next, 2000, 'берётся ближайшее событие');
});

test('previewValues: в редакторе виджет не прячется', () => {
  const v = def.previewValues(SAW.clean(S, { idle: 'hide', pause: 'hide', popup: true }));
  assert.equal(v.idle, 'show'); assert.equal(v.pause, 'show'); assert.equal(v.popup, false);
  assert.equal(P.visibility({ status: 'none' }, v).show, true);
});

test('migrate: старые настройки плеера переезжают на новый формат', () => {
  const m = def.migrate({ st: 'Плоский', cover: 0, sz: 120, ac: 'Фиолетовый', dur: 1 });
  assert.equal(m.showCover, false); assert.equal(m.scale, 120); assert.equal(m.ac, '#8b5cf6');
  assert.equal(m.st, undefined); assert.equal(m.cover, undefined); assert.equal(m.sz, undefined);
  assert.equal(m.bxFillType, 'none', 'стиль «Плоский» принёс своё оформление');
  assert.deepEqual(def.migrate({}), {});
  assert.equal(def.migrate({ showCover: true, cover: 0 }).showCover, true, 'новое значение сильнее старого');
});

test('экспорт и импорт стиля плеера; стиль чата в плеер не принимается', () => {
  const doc = SAW.exportDoc('player', S, { tFs: 30, vCount: 8 });
  assert.equal(doc.widget, 'player');
  const back = SAW.importDoc('player', S, JSON.stringify(doc));
  assert.ok(back.ok); assert.equal(back.values.tFs, 30);
  const bad = SAW.importDoc('player', S, { format: SAW.FORMAT, v: 1, widget: 'chat', values: {} });
  assert.equal(bad.ok, false); assert.match(bad.error, /другого виджета/);
});

test('образец для предпросмотра проходит собственную проверку', () => {
  const d = P.demo();
  const s = P.sanitize(d);
  assert.equal(s.status, 'playing'); assert.ok(s.title && s.artist && s.dur > s.pos);
});

test('уровни звука: проверка входа и пересчёт полос в столбики', () => {
  assert.deepEqual(P.sanitizeLevels([0, 255, 127.5]), [0, 1, 0.5]);
  assert.deepEqual(P.sanitizeLevels([-5, 999]), [0, 1], 'за пределами — обрезается');
  ['x', null, undefined, {}, [], new Array(65).fill(1), [1, 'a'], [1, NaN], [1, Infinity]].forEach((bad) => assert.equal(P.sanitizeLevels(bad), null, String(bad)));
  // 4 полосы → 2 столбика: каждому достаётся пара полос, берётся наибольшая
  assert.equal(P.barLevel([0, 0.5, 1, 0], 0, 2, 1, 0.2), 0.6);
  assert.equal(P.barLevel([0, 0.5, 1, 0], 1, 2, 1, 0.2), 1);
  // столбиков больше, чем полос: каждому достаётся хотя бы одна
  assert.equal(P.barLevel([0.5], 3, 5, 1, 0), 0.5);
  // чувствительность и нижний предел
  assert.equal(P.barLevel([0.25], 0, 1, 2, 0), 0.5);
  assert.equal(P.barLevel([1], 0, 1, 3, 0), 1, 'выше единицы не бывает');
  assert.equal(P.barLevel([0], 0, 1, 1, 0.22), 0.22, 'в тишине столбик не исчезает совсем');
});

test('compile: класс живого режима только когда визуализатор включён и режим «Реагируют на звук»', () => {
  assert.ok(P.compile({}).classes.includes('react'), 'по умолчанию живой');
  assert.ok(!P.compile({ vReact: 'anim' }).classes.includes('react'));
  assert.ok(!P.compile({ showVis: false }).classes.includes('react'));
  assert.equal(P.compile({ vSmooth: 200 }).vars['--vsm'], '200ms');
  assert.ok(SAW.clean(S, { vSens: 99 }).vSens <= 3 && SAW.clean(S, { vSmooth: 1 }).vSmooth >= 20);
});

test('настройки живого режима видны только в живом режиме, скорость анимации — только в анимации', () => {
  const f = (k) => SAW.allFields(S).find((x) => x.key === k);
  assert.equal(SAW.fieldVisible(f('vSens'), SAW.clean(S, {})), true);
  assert.equal(SAW.fieldVisible(f('vSens'), SAW.clean(S, { vReact: 'anim' })), false);
  assert.equal(SAW.fieldVisible(f('vSpeed'), SAW.clean(S, {})), false);
  assert.equal(SAW.fieldVisible(f('vSpeed'), SAW.clean(S, { vReact: 'anim' })), true);
  // режим движения — поведение, а не оформление: готовый стиль его не меняет
  const out = SAW.applyPreset(def, { vReact: 'anim', vSens: 2 }, P.presets[0]);
  assert.equal(out.vReact, 'anim'); assert.equal(out.vSens, 2);
});

test('авточувствительность: усиление тянет среднее к цели, в тишине не растёт, границы соблюдены', () => {
  const g = P.autoGain;
  // первый кадр: сразу к цели
  let s = g(null, 0.2, 0, 0.5, 4);
  assert.ok(Math.abs(s.gain - 2.5) < 1e-9 && s.avg === 0.2);
  // тихая музыка долго: усиление остаётся около 2.5; громкая: усиление снижается к 0.5/0.9
  for (let i = 0; i < 200; i++) s = g(s, 0.2, 0.04, 0.5, 4);
  assert.ok(Math.abs(s.gain - 2.5) < 0.01);
  for (let i = 0; i < 400; i++) s = g(s, 0.9, 0.04, 0.5, 4);
  assert.ok(Math.abs(s.gain - 0.5 / 0.9) < 0.02, String(s.gain));
  // скорость: за время, равное tau, усреднённое значение проходит ~63% пути
  let q = { avg: 0.2, gain: 2.5 };
  for (let i = 0; i < 100; i++) q = g(q, 0.6, 0.04, 0.5, 4);   // 4 секунды
  assert.ok(q.avg > 0.2 + 0.4 * 0.55 && q.avg < 0.2 + 0.4 * 0.72, String(q.avg));
  // тишина: ничего не меняется
  const before = { avg: 0.3, gain: 1.6 };
  assert.deepEqual(g(before, 0.01, 0.04, 0.5, 4), before);
  assert.deepEqual(g(before, NaN, 0.04, 0.5, 4), before);
  // границы усиления
  assert.equal(g(null, 0.04, 0, 0.85, 4).gain, 6 > 0.85 / 0.04 ? 0.85 / 0.04 : 6);
  assert.equal(g(null, 1, 0, 0.15, 4).gain, 0.3 > 0.15 ? 0.3 : 0.15);
  assert.equal(g({ avg: 0.04, gain: 1 }, 0.04, 0, 0.85, 4).gain, 6, 'не больше 6');
});

test('настройки авточувствительности: видны только в живом режиме с включённой автоподстройкой, готовые стили их не трогают', () => {
  const f = (k) => SAW.allFields(S).find((x) => x.key === k);
  assert.equal(SAW.fieldVisible(f('vTarget'), SAW.clean(S, {})), true, 'по умолчанию включена');
  assert.equal(SAW.fieldVisible(f('vTarget'), SAW.clean(S, { vAuto: false })), false);
  assert.equal(SAW.fieldVisible(f('vAutoSpeed'), SAW.clean(S, { vReact: 'anim' })), false);
  const out = SAW.applyPreset(def, { vAuto: false, vTarget: 70 }, P.presets[0]);
  assert.equal(out.vAuto, false); assert.equal(out.vTarget, 70);
});
