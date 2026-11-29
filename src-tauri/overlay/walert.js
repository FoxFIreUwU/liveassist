/* walert.js — виджет «Алерты Twitch» для оверлея в OBS: показывает по одной карточке из очереди.
   Получает от программы готовые данные { label, title, text, note }, ничего не решает сама.
   Весь текст кладётся через textContent (чужой ник и комментарий зрителя не могут стать разметкой),
   длина ограничена. Время показа берётся из настройки виджета «Время показа, сек» (2–15, по умолчанию 6).
   Если в сцене нет такого виджета, overlay.js показывает алерты в запасном окне сверху по центру. */
(function () {
  'use strict';
  var SAW = window.SAW = window.SAW || {};
  var MAX_QUEUE = 20;      // не копим больше: старые алерты теряют смысл
  var FADE = 350;          // мс на появление и исчезновение

  // Движение карточки: пружинистый въезд, поочерёдное появление строк, блик, мягкий уход.
  // Если браузер не умеет element.animate или в системе включено «уменьшить анимацию», работает прежнее простое затухание.
  function fxOn(el) {
    try {
      if (typeof el.animate !== 'function') return false;
      return !(typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches);
    } catch (e) { return false; }
  }
  // откуда въезжает карточка (настройка «Анимация появления»): по умолчанию сверху, как раньше
  var FROM = { 'Плавно': 'translateY(-26px) scale(.88)', 'Снизу': 'translateY(26px) scale(.88)', 'Слева': 'translateX(-40px) scale(.9)' };
  function enter(c, from) {
    c.animate([
      { opacity: 0, transform: from, filter: 'blur(6px)' },
      { opacity: 1, transform: 'none', filter: 'blur(0)' }
    ], { duration: 560, easing: 'cubic-bezier(.34,1.4,.64,1)', fill: 'backwards' });
    Array.prototype.forEach.call(c.children, function (k, i) {
      k.animate([{ opacity: 0, transform: 'translateY(8px)' }],
        { duration: 420, delay: 140 + i * 70, easing: 'cubic-bezier(.16,1,.3,1)', fill: 'backwards' });
    });
    var sh = document.createElement('i');
    sh.style.cssText = 'position:absolute;top:0;bottom:0;left:0;width:40%;pointer-events:none;' +
      'background:linear-gradient(100deg,transparent,rgba(255,255,255,.35),transparent);transform:translateX(-140%) skewX(-18deg)';
    c.appendChild(sh);
    sh.animate([{ transform: 'translateX(-140%) skewX(-18deg)' }, { transform: 'translateX(380%) skewX(-18deg)' }],
      { duration: 900, delay: 380, easing: 'ease-in-out' }).onfinish = function () { sh.remove(); };
  }
  function leave(c) {
    c.animate([{ opacity: 1, transform: 'none' }, { opacity: 0, transform: 'translateY(-10px) scale(.96)' }],
      { duration: FADE, easing: 'ease-in', fill: 'forwards' });
  }

  // Вид карточки из настроек виджета. Цвет принимается только как #RRGGBB или имя из палитры окна.
  var NAMED = { 'Оранжевый': '#ff7a1a', 'Фиолетовый': '#8b5cf6', 'Белый': '#f5f3f9' };
  function hex(v) { v = NAMED[v] || v; return typeof v === 'string' && /^#[0-9a-f]{6}$/i.test(v) ? v.toLowerCase() : ''; }
  function rgb(h) { return [parseInt(h.substr(1, 2), 16), parseInt(h.substr(3, 2), 16), parseInt(h.substr(5, 2), 16)]; }
  function shade(h, k) { return '#' + rgb(h).map(function (n) { return ('0' + Math.round(n * k).toString(16)).slice(-2); }).join(''); }
  function dark(h) { var c = rgb(h); return (c[0] * 299 + c[1] * 587 + c[2] * 114) / 1000 < 150; }
  function look(values) {
    var ac = hex(values && values.ac), st = values && values.st, k = num(values && values.sz, 100, 60, 160) / 100;
    var L = { k: k, from: FROM[values && values.an] || (values && values.an === 'Без анимации' ? '' : FROM['Плавно']), none: !!values && values.an === 'Без анимации',
      fg: '#fff', bg: 'linear-gradient(135deg,#6d28d9,#9146ff)', bd: '#ffffff55', sh: '0 6px 24px #0008', lb: '' };
    if (!ac && st !== 'Плоский' && st !== 'Тёмный' && st !== 'Светлый') return L;   // ничего не меняли — вид прежний
    ac = ac || '#9146ff';
    if (st === 'Плоский') { L.bg = ac; L.sh = 'none'; L.fg = dark(ac) ? '#fff' : '#111'; }
    else if (st === 'Тёмный') { L.bg = '#17141f'; L.bd = ac; L.fg = '#fff'; L.lb = ac; }
    else if (st === 'Светлый') { L.bg = '#f5f3f9'; L.bd = ac; L.fg = '#1a1a22'; L.lb = shade(ac, .8); L.sh = '0 6px 24px #0005'; }
    else { L.bg = 'linear-gradient(135deg,' + shade(ac, .72) + ',' + ac + ')'; L.fg = dark(ac) ? '#fff' : '#111'; }
    return L;
  }

  function num(v, d, lo, hi) { v = Number(v); if (!isFinite(v)) v = d; return Math.max(lo, Math.min(hi, v)); }
  function str(v, max) {
    return typeof v === 'string' ? v.replace(/[\u0000-\u001f\u007f]/g, '').slice(0, max) : '';
  }
  function clean(a) {
    if (!a || typeof a !== 'object') return null;
    var o = { label: str(a.label, 60), title: str(a.title, 120), text: str(a.text, 160), note: str(a.note, 200) };
    if (a.sec != null) o.sec = num(a.sec, 6, 2, 15);   // нода сценария «Алерт в оверлее» задаёт своё время показа
    return o.title || o.text ? o : null;
  }

  function create(el, values, opts) {
    var hold = num(values && values.dur, 6, 2, 15) * 1000, LK = look(values);
    var queue = [], busy = false, dead = false, timer = 0;
    el.style.containerType = 'size';
    var box = document.createElement('div');
    box.style.cssText = 'position:absolute;left:0;top:0;width:100%;height:100%;display:flex;align-items:center;' +
      'justify-content:center;pointer-events:none;overflow:visible';
    el.appendChild(box);

    function card(a) {
      var c = document.createElement('div');
      c.style.cssText = 'box-sizing:border-box;max-width:100%;padding:.5em 1em;text-align:center;color:' + LK.fg + ';' +
        'background:' + LK.bg + ';border:2px solid ' + LK.bd + ';border-radius:10px;' +
        'box-shadow:' + LK.sh + ';font-family:system-ui,-apple-system,"Segoe UI",sans-serif;' +
        'font-size:28px;font-size:calc(min(4cqw,12cqh)*' + LK.k + ');line-height:1.25;opacity:0;transform:translateY(-12px);' +
        'transition:opacity ' + FADE + 'ms ease,transform ' + FADE + 'ms ease;overflow-wrap:anywhere;position:relative;overflow:hidden';
      if (a.label) { var s = document.createElement('small'); s.style.cssText = 'display:block;opacity:.85;font-size:.6em' + (LK.lb ? ';color:' + LK.lb + ';opacity:1' : ''); s.textContent = a.label; c.appendChild(s); }
      if (a.title) { var b = document.createElement('b'); b.style.cssText = 'display:block'; b.textContent = a.title; c.appendChild(b); }
      if (a.text) { var t = document.createElement('div'); t.style.cssText = 'font-size:.75em'; t.textContent = a.text; c.appendChild(t); }
      if (a.note) { var n = document.createElement('div'); n.style.cssText = 'font-size:.6em;opacity:.9;font-style:italic'; n.textContent = a.note; c.appendChild(n); }
      return c;
    }

    function next() {
      if (dead) return;
      var a = queue.shift();
      if (!a) { busy = false; return; }
      busy = true;
      var c = card(a);
      box.replaceChildren(c);
      var fx = fxOn(c) && !LK.none;
      if (fx && !LK.none) { c.style.transition = 'none'; c.style.opacity = '1'; c.style.transform = 'none'; enter(c, LK.from); }
      else setTimeout(function () { c.style.opacity = '1'; c.style.transform = 'none'; }, 30);
      timer = setTimeout(function () {
        if (fx) leave(c); else c.style.opacity = '0';
        timer = setTimeout(function () { box.replaceChildren(); next(); }, FADE + 50);
      }, a.sec ? a.sec * 1000 : hold);
    }

    return {
      push: function (a) {
        a = clean(a);
        if (!a || dead) return;
        if (queue.length >= MAX_QUEUE) queue.shift();
        queue.push(a);
        if (!busy) next();
      },
      // обычные виджеты получают setState и т. п.; здесь настройки применяются при создании
      destroy: function () { dead = true; clearTimeout(timer); queue = []; box.remove(); }
    };
  }

  SAW.alert = { create: create, clean: clean };
})();
