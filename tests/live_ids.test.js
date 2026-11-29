// live.js может писать только в свои элементы блока «Счётчики» и шапки; чужие id (например, переключатель «Оверлея» #vw) трогать нельзя.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('fs');
const html = fs.readFileSync(__dirname + '/../frontend/index.html', 'utf8');
const js = fs.readFileSync(__dirname + '/../frontend/js/live.js', 'utf8');

test('id, которые ищет live.js, есть в разметке ровно один раз', () => {
  const used = new Set([...js.matchAll(/\$\('([a-z]+)'\)/g)].map((m) => m[1]));
  for (const id of ['lvw', 'vwl', 'lvs', 'vdot', 'livechip', 'ltl', 'lt']) assert.ok(used.has(id), id);
  for (const id of used) assert.equal((html.match(new RegExp('id="' + id + '"', 'g')) || []).length, 1, id);
});

test('переключатель «Редактор / Настройки виджетов» (#vw) не используется live.js', () => {
  assert.ok(!/\$\('vw'\)/.test(js));
  assert.ok(/id="vw"[^>]*><button class="on" data-v="ed">Редактор<\/button>/.test(html));
});
