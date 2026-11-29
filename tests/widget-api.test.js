// Проверка общего договора виджетов: редактор вызывает у предпросмотра update/fit/destroy.
// Именно отсутствие fit у новых виджетов ломало перетаскивание слоёв в app.js. Запуск: npm run test:js
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const SAW = require('../frontend/js/wstyle.js');
require('../frontend/js/wfx.js');
require('../frontend/js/wlooks.js');
const CLOCK = require('../frontend/js/wclock.js');
const TEXT = require('../frontend/js/wtext.js');
require('../frontend/js/winter.js');
const SAW2 = require('../frontend/js/wstyle.js');
const AUCTION = SAW2.auction;
const WHEEL = SAW2.wheel;

// Минимальная замена DOM: виджетам нужны createElement, style.setProperty, classList и вставка узлов.
function El(tag, doc) {
  const self = this;
  this.tagName = String(tag).toUpperCase(); this.className = ''; this.id = ''; this.textContent = '';
  this.children = []; this.ownerDocument = doc;
  this.width = 0; this.height = 0;
  this.style = { setProperty: function (k, v) { this[k] = v; } };
  this.classList = {
    add: function (c) { const a = self.className ? self.className.split(/\s+/) : []; if (a.indexOf(c) < 0) a.push(c); self.className = a.join(' '); },
    remove: function (c) { self.className = (self.className ? self.className.split(/\s+/) : []).filter((x) => x && x !== c).join(' '); },
    toggle: function (c, on) { const has = self.classList.contains(c); const want = on === undefined ? !has : !!on; if (want && !has) self.classList.add(c); else if (!want && has) self.classList.remove(c); return want; },
    contains: function (c) { return (self.className ? self.className.split(/\s+/) : []).indexOf(c) >= 0; }
  };
}
El.prototype.appendChild = function (n) { this.children.push(n); return n; };
El.prototype.insertBefore = function (n) { this.children.unshift(n); return n; };
El.prototype.replaceChildren = function () { this.children = [].slice.call(arguments); };
El.prototype.remove = function () { };
El.prototype.getAttribute = function () { return null; };
El.prototype.setAttribute = function () { };
El.prototype.querySelector = function () { return null; };
// Колесо сразу рисуется на canvas (winter.js drawWheel): нужен контекст 2D — заглушка, что принимает любые вызовы/свойства.
El.prototype.getContext = function () {
  return new Proxy({}, { get: function () { return function () { return { addColorStop: function () { } }; }; } });
};

function Doc() {
  this.head = new El('head', this);
  this.documentElement = new El('html', this);
}
Doc.prototype.createElement = function (tag) { return new El(tag, this); };
Doc.prototype.getElementById = function (id) { return this.head.children.filter((x) => x.id === id)[0] || null; };

test('у «Часов» и «Своего текста» есть update/fit/destroy, как у остальных виджетов', () => {
  [CLOCK, TEXT].forEach((mod) => {
    const doc = new Doc();
    global.document = doc;
    try {
      const host = doc.createElement('div');
      const api = mod.create(host, {}, { mode: 'obs' });
      assert.equal(typeof api.update, 'function');
      assert.equal(typeof api.fit, 'function');
      assert.equal(typeof api.destroy, 'function');
      // draw() в app.js зовёт fit, pvFit при перетаскивании/ресайзе — update
      assert.doesNotThrow(() => api.fit());
      assert.doesNotThrow(() => api.update({}, { mode: 'obs', w: 100, h: 100, k: 1 }));
      assert.doesNotThrow(() => api.fit());
      api.destroy();
    } finally {
      delete global.document;
    }
  });
});

test('у «Аукциона» и «Колеса» есть update/fit/destroy, как у остальных виджетов', () => {
  [AUCTION, WHEEL].forEach((mod) => {
    const doc = new Doc();
    global.document = doc;
    try {
      const host = doc.createElement('div');
      const api = mod.create(host, {}, { mode: 'obs' });
      assert.equal(typeof api.update, 'function');
      assert.equal(typeof api.fit, 'function');
      assert.equal(typeof api.destroy, 'function');
      // draw() в app.js зовёт fit, pvFit при перетаскивании/ресайзе — update
      assert.doesNotThrow(() => api.fit());
      assert.doesNotThrow(() => api.update({}, { mode: 'obs', w: 100, h: 100, k: 1 }));
      assert.doesNotThrow(() => api.fit());
      // fillPv в app.js для этих виджетов зовёт setInter с демо-данными
      assert.doesNotThrow(() => api.setInter(mod.demo()));
      assert.doesNotThrow(() => api.fit());
      // а настройки виджета — showSample; колесо должно перестать быть скрытым (иначе пусто в «Оверлее»)
      assert.doesNotThrow(() => api.showSample());
      const rootEl = host.children[0];
      assert.ok(rootEl && !rootEl.classList.contains('off'), 'после showSample виджет должен быть виден');
      api.destroy();
    } finally {
      delete global.document;
    }
  });
});
