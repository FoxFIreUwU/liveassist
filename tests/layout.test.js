// Проверки чистой части раскладки «Окна стримера» (frontend/js/layout.js, объект Core): перенос старой раскладки в дерево,
// докинг (слева / справа / сверху / снизу / вкладкой), уборка пустых панелей, нижние пределы размеров, проверка чужого дерева.
// Запуск: node --test tests/layout.test.js (нужен только Node 18+). Рисование в настоящем браузере — tests/stress-layout.py.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const C = require('../frontend/js/layout.js');

const ORDER = ['stats', 'player', 'alerts', 'auction', 'chat', 'events', 'mixer', 'systems', 'scenes'];
const SPAN = { stats: 6, player: 3, alerts: 3, auction: 3, chat: 3, events: 3, mixer: 3, systems: 3, scenes: 3 };
const ROWSPAN = { player: 2 };
const MIN = { a: { w: 100, h: 50 }, b: { w: 120, h: 60 }, c: { w: 80, h: 40 }, d: { w: 90, h: 30 } };
const sumTo1 = (z) => Math.abs(z.reduce((s, v) => s + v, 0) - 1) < 1e-9;
// короткая запись дерева для сравнения: l(a) — лист, c[...] — друг под другом, r[...] — рядом
const show = (n) => n.t === 'l' ? (n.tabs.length > 1 ? 'l(' + n.tabs.join('+') + ')' : n.tabs[0])
  : (n.d === 'col' ? 'c[' : 'r[') + n.c.map(show).join(',') + ']';
const L = (...t) => C.leaf(t);
const check = (n) => {   // дерево в порядке: доли дают 1, нет пустых листов и разделителей с одним ребёнком
  if (n.t === 'l') { assert.ok(n.tabs.length > 0 && n.tabs.includes(n.a)); return; }
  assert.ok(n.c.length >= 2 && n.z.length === n.c.length && sumTo1(n.z));
  n.c.forEach((k) => { if (k.t === 's') assert.notEqual(k.d, n.d); check(k); });
};

test('старая раскладка пользователя (плеер слева, scenes убран) строится так же, как складывала сетка', () => {
  const hidden = ['scenes'], order = ['stats', 'player', 'alerts', 'auction', 'chat', 'events', 'mixer', 'systems', 'scenes'];
  const t = C.fromLegacy(order, SPAN, hidden, null, ROWSPAN);
  assert.equal(show(t), 'c[stats,r[player,c[alerts,auction]],r[chat,events],r[mixer,systems]]');
  check(t);
});

test('раскладка по умолчанию из девяти блоков: scenes внизу на всю ширину', () => {
  const t = C.fromLegacy(['stats', 'player', 'alerts', 'chat', 'auction', 'events', 'mixer', 'systems', 'scenes'], SPAN, [], null, ROWSPAN);
  assert.equal(show(t), 'c[stats,r[player,c[alerts,chat]],r[auction,events],r[mixer,systems],scenes]');
  check(t);
});

test('старая раскладка: ширина колонок даёт доли, пустые места растягиваются', () => {
  const t = C.fromLegacy(['a', 'b', 'c'], { a: 2, b: 4, c: 3 }, [], null, null);
  assert.equal(show(t), 'c[r[a,b],c]');
  assert.ok(Math.abs(t.c[0].z[0] - 1 / 3) < 1e-9);
  check(t);
});

test('убранные и повторяющиеся блоки не попадают в дерево, пусто даёт null', () => {
  assert.equal(C.fromLegacy(['a', 'b', 'a'], {}, ['b'], null, null).tabs[0], 'a');
  assert.equal(C.fromLegacy(['a'], {}, ['a'], null, null), null);
  assert.equal(C.fromLegacy([], {}, [], null, null), null);
});

test('блоки, которые не режутся насквозь, ставятся друг под другом (раскладка не теряется)', () => {
  const rs = C.place(['a', 'b', 'c', 'd'], { a: 2, b: 4, c: 3, d: 3 }, { a: 2 });
  const t = C.fromLegacy(['a', 'b', 'c', 'd'], { a: 2, b: 4, c: 3, d: 3 }, [], null, { a: 2 });
  assert.equal(rs.length, 4);
  assert.deepEqual(C.ids(t).sort(), ['a', 'b', 'c', 'd']);
  check(t);
});

test('вертикальные доли берутся из желаемой высоты блоков', () => {
  const pref = { stats: { h: 100 }, chat: { h: 300 } };
  const t = C.fromLegacy(['stats', 'chat'], { stats: 6, chat: 6 }, [], pref, null);
  assert.ok(Math.abs(t.z[0] - 0.25) < 1e-9 && Math.abs(t.z[1] - 0.75) < 1e-9, 'доли пропорциональны 100 : 300, а не равны: ' + t.z);
});

test('докинг слева: блок встаёт рядом, панель делится пополам', () => {
  let t = C.tidy(C.split('col', [L('a'), L('b')]));
  t = C.dock(t, 'a', C.findLeaf(t, 'b'), 'left');
  // a была над b; теперь a слева от b, а сверху ничего не осталось: корень — разделитель «рядом»
  assert.equal(show(t), 'r[a,b]');
  check(t);
});

test('докинг: четыре стороны', () => {
  const base = () => { const t = C.split('col', [L('a'), L('b'), L('c')]); return t; };
  let t = base(); t = C.dock(t, 'a', C.findLeaf(t, 'c'), 'right'); assert.equal(show(t), 'c[b,r[c,a]]');
  t = base(); t = C.dock(t, 'a', C.findLeaf(t, 'c'), 'top'); assert.equal(show(t), 'c[b,a,c]');
  t = base(); t = C.dock(t, 'a', C.findLeaf(t, 'b'), 'bottom'); assert.equal(show(t), 'c[b,a,c]');
  t = base(); t = C.dock(t, 'c', C.findLeaf(t, 'a'), 'left'); assert.equal(show(t), 'c[r[c,a],b]');
  t = base(); check(C.dock(t, 'a', C.findLeaf(t, 'c'), 'bottom'));
});

test('докинг в сторону того же направления делит долю соседа, а не вкладывает разделитель', () => {
  let t = C.split('col', [L('a'), L('b')], [0.6, 0.4]);
  t = C.dock(t, 'b', C.findLeaf(t, 'a'), 'bottom');   // b встаёт под a — то же, что было
  assert.equal(show(t), 'c[a,b]');
  t = C.split('col', [L('a'), L('b'), L('c')], [0.5, 0.25, 0.25]);
  t = C.dock(t, 'c', C.findLeaf(t, 'a'), 'bottom');
  assert.equal(show(t), 'c[a,c,b]');
  // место c достаётся предыдущему соседу (b: 0,5), потом доля a (0,5) делится пополам с c
  assert.ok(Math.abs(t.z[0] - 0.25) < 1e-9 && Math.abs(t.z[1] - 0.25) < 1e-9 && Math.abs(t.z[2] - 0.5) < 1e-9, 'доли: ' + t.z);
  check(t);
});

test('докинг в середину: блок становится вкладкой, панель-источник исчезает', () => {
  let t = C.split('row', [L('a'), L('b'), L('c')]);
  t = C.dock(t, 'a', C.findLeaf(t, 'b'), 'center');
  assert.equal(show(t), 'r[l(b+a),c]');
  assert.equal(C.findLeaf(t, 'b').a, 'a', 'перенесённая вкладка открыта');
  assert.ok(sumTo1(t.z));
  check(t);
});

test('вкладку можно вынуть из панели и поставить рядом', () => {
  let t = C.split('row', [C.leaf(['a', 'b']), L('c')]);
  t = C.dock(t, 'b', C.findLeaf(t, 'c'), 'bottom');
  assert.equal(show(t), 'r[a,c[c,b]]');
  check(t);
});

test('бросить блок на самого себя или на единственную вкладку своей панели нельзя', () => {
  let t = C.split('row', [L('a'), L('b')]);
  const s = show(t);
  t = C.dock(t, 'a', C.findLeaf(t, 'a'), 'left'); assert.equal(show(t), s);
  t = C.dock(t, 'a', C.findLeaf(t, 'a'), 'center'); assert.equal(show(t), s);
});

test('деление собственной панели с вкладками: одна вкладка уходит в новую панель рядом', () => {
  let t = C.leaf(['a', 'b']);
  t = C.dock(t, 'b', t, 'right');
  assert.equal(show(t), 'r[a,b]');
  check(t);
});

test('край всего окна: панель на всю ширину или высоту', () => {
  let t = C.split('col', [L('a'), L('b')]);
  t = C.dockRoot(t, 'b', 'right');
  assert.equal(show(t), 'r[a,b]');
  t = C.split('col', [L('a'), L('b'), L('c')]);
  t = C.dockRoot(t, 'a', 'bottom');
  assert.equal(show(t), 'c[b,c,a]');
  assert.ok(sumTo1(t.z));
  t = C.split('row', [L('a'), L('b')]);
  t = C.dockRoot(t, 'a', 'top');
  assert.equal(show(t), 'c[a,b]');
  check(t);
});

test('убрать блок: пустая панель исчезает, разделитель с одним ребёнком схлопывается', () => {
  let t = C.split('col', [L('a'), C.split('row', [L('b'), L('c')])]);
  t = C.detach(t, 'b');
  assert.equal(show(t), 'c[a,c]');
  t = C.detach(t, 'a'); assert.equal(show(t), 'c');
  t = C.detach(t, 'c'); assert.equal(t, null);
});

test('убрать открытую вкладку: открывается соседняя', () => {
  let t = C.leaf(['a', 'b', 'c'], 'b');
  t = C.detach(t, 'b');
  assert.deepEqual(t.tabs, ['a', 'c']);
  assert.equal(t.a, 'a');
});

test('вернуть блок: он встаёт рядом с выбранной панелью, а в пустое окно — одним листом', () => {
  assert.equal(show(C.insert(null, 'a', null, 'center')), 'a');
  let t = C.split('col', [L('a'), L('b')]);
  t = C.insert(t, 'x', C.findLeaf(t, 'b'), 'right');
  assert.equal(show(t), 'c[a,r[b,x]]');
  check(t);
});

test('нижний предел размера: вместе с границами, у вкладок — самый требовательный блок плюс полоса вкладок', () => {
  const G = C.GUT;
  assert.deepEqual(C.minSize(L('a'), MIN), { w: 100, h: 50 });
  assert.deepEqual(C.minSize(C.split('row', [L('a'), L('b')]), MIN), { w: 100 + 120 + G, h: 60 });
  assert.deepEqual(C.minSize(C.split('col', [L('a'), L('b')]), MIN), { w: 120, h: 50 + 60 + G });
  assert.deepEqual(C.minSize(C.leaf(['a', 'b']), MIN), { w: 120, h: 60 + C.TABH });
  const deep = C.split('col', [L('a'), C.split('row', [L('b'), L('c')]), L('d')]);
  assert.deepEqual(C.minSize(deep, MIN), { w: Math.max(100, 120 + 80 + G, 90), h: 50 + 60 + 30 + 2 * G });
});

test('какую зону выбирает указатель', () => {
  assert.equal(C.zoneAt(0.5, 0.5), 'center');
  assert.equal(C.zoneAt(0.05, 0.5), 'left');
  assert.equal(C.zoneAt(0.95, 0.5), 'right');
  assert.equal(C.zoneAt(0.5, 0.05), 'top');
  assert.equal(C.zoneAt(0.5, 0.95), 'bottom');
  assert.equal(C.zoneAt(0.1, 0.2), 'left', 'в углу выигрывает ближайший край');
  assert.equal(C.zoneAt(0.2, 0.1), 'top');
});

test('проверка дерева из чужого источника: лишнее уходит, нужное остаётся', () => {
  const known = ['a', 'b', 'c'];
  const bad = { t: 's', d: 'row', z: [1, 'x', -3], c: [
    { t: 'l', tabs: ['a', 'zzz', 'a', 5], a: 'qqq' },
    { t: 'l', tabs: ['b'] }, { t: 'l', tabs: [] }, 7, null] };
  const t = C.sanitize(bad, known);
  assert.equal(show(t), 'r[a,b]');
  assert.equal(t.c[0].a, 'a');
  assert.ok(sumTo1(t.z));
  assert.equal(C.sanitize({ t: 'zzz' }, known), null);
  assert.equal(C.sanitize('мусор', known), null);
  assert.equal(C.sanitize({ t: 'l', tabs: ['a'] }, known).a, 'a');
  // повтор блока в разных панелях: остаётся только первый
  assert.equal(show(C.sanitize(C.split('row', [L('a'), L('a'), L('b')]), known)), 'r[a,b]');
});

test('глубокая вложенность не ломает проверку', () => {
  let n = { t: 'l', tabs: ['a'] };
  for (let i = 0; i < 40; i++) n = { t: 's', d: i % 2 ? 'row' : 'col', z: [1, 1], c: [n, { t: 'l', tabs: ['b'] }] };
  assert.doesNotThrow(() => C.sanitize(n, ['a', 'b']));
});

test('любые случайные переносы оставляют дерево в порядке и не теряют блоки', () => {
  let seed = 12345; const rnd = () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff;
  const names = ['a', 'b', 'c', 'd', 'e', 'f'], zones = ['left', 'right', 'top', 'bottom', 'center'];
  let t = C.fromLegacy(names, { a: 2, b: 4, c: 3, d: 3, e: 6, f: 3 }, [], null, { a: 2 });
  for (let i = 0; i < 400; i++) {
    const id = names[Math.floor(rnd() * names.length)], all = C.leaves(t), target = all[Math.floor(rnd() * all.length)];
    t = rnd() < 0.15 ? C.dockRoot(t, id, zones[Math.floor(rnd() * 4)]) : C.dock(t, id, target, zones[Math.floor(rnd() * 5)]);
    assert.deepEqual(C.ids(t).sort(), names.slice().sort(), 'шаг ' + i);
    check(t);
    if (rnd() < 0.1) { const x = names[Math.floor(rnd() * names.length)]; t = C.detach(t, x); t = C.insert(t, x, C.leaves(t)[0], 'bottom'); assert.equal(C.ids(t).length, 6); check(t); }
  }
});

test('убрать блок и вернуть обратно: размеры соседей возвращаются (место уходит предыдущему соседу)', () => {
  let t = C.split('row', [L('a'), L('b')], [0.5, 0.5]);
  t = C.insert(t, 'x', C.findLeaf(t, 'a'), 'right');     // a: 0,25, x: 0,25, b: 0,5
  assert.deepEqual(t.z.map((v) => +v.toFixed(6)), [0.25, 0.25, 0.5]);
  t = C.detach(t, 'x');
  assert.deepEqual(t.z.map((v) => +v.toFixed(6)), [0.5, 0.5]);
  t = C.insert(t, 'x', C.findLeaf(t, 'a'), 'left');      // x встаёт первым — место вернётся следующему соседу
  t = C.detach(t, 'x');
  assert.deepEqual(t.z.map((v) => +v.toFixed(6)), [0.5, 0.5]);
});
