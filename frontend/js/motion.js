/* motion.js — поведение слоя движения интерфейса программы (css/motion.css). Не для виджетов и оверлея OBS.
   Что делает:
   • выключатель «Анимации» на странице «Настройки» (#motionTg); выбор помнит localStorage, ключ 'ffla-motion';
   • расставляет индексы для поочерёдного появления блоков на страницах;
   • скользящий индикатор активного пункта левой панели и плавное раскрытие группы «Интерактив»;
   • плавный пересчёт чисел в крупных показателях (.big): 3 850 ₽ → 4 350 ₽ докручивается, а не прыгает.
   Всё необязательное: если что-то не поддерживается, интерфейс остаётся рабочим и выглядит как раньше.
   Подключён в <head> после style.js: атрибут data-motion ставится до показа окна. */
(function () {
  'use strict';
  var KEY = 'ffla-motion';
  var root = document.documentElement;

  function valid(v) { return v === 'on' || v === 'off'; }
  function read() {
    var v = null;
    try { v = localStorage.getItem(KEY); } catch (e) { /* хранилище недоступно */ }
    return valid(v) ? v : 'on';
  }
  function reduced() {
    try { return !!(window.matchMedia && matchMedia('(prefers-reduced-motion: reduce)').matches); } catch (e) { return false; }
  }
  function off() { return root.getAttribute('data-motion') === 'off' || reduced(); }

  root.setAttribute('data-motion', read());

  function paint() {
    var tg = document.getElementById('motionTg');
    if (tg) tg.checked = root.getAttribute('data-motion') !== 'off';
  }
  function setMotion(v) {
    if (!valid(v)) v = 'on';
    root.setAttribute('data-motion', v);
    try { localStorage.setItem(KEY, v); } catch (e) { /* не сохранилось */ }
    paint();
    return v;
  }

  // Выключатель на странице «Настройки» (index.html, #motionTg)
  function addSwitch() {
    var tg = document.getElementById('motionTg');
    if (!tg) return;
    tg.addEventListener('change', function () { setMotion(tg.checked ? 'on' : 'off'); });
    paint();
  }

  // Индексы для лесенки: у каждой страницы первые 10 блоков получают свою задержку
  function indexPages() {
    [].forEach.call(document.querySelectorAll('.page'), function (pg) {
      [].forEach.call(pg.children, function (c, i) { c.style.setProperty('--i', Math.min(i, 9)); });
    });
  }

  // Положение элемента относительно левой панели (offsetTop не зависит от transform, поэтому не дёргается при запуске)
  function topIn(el, nav) {
    var y = 0;
    while (el && el !== nav) { y += el.offsetTop; el = el.offsetParent; }
    return y;
  }

  function setupRail() {
    var nav = document.getElementById('nav');
    if (!nav) return;

    // 1) Группа: детей .gb заворачиваем в .gi, чтобы высоту можно было плавно менять через grid-template-rows
    [].forEach.call(nav.querySelectorAll('.gb'), function (gb) {
      if (gb.firstElementChild && gb.firstElementChild.classList.contains('gi')) return;
      var gi = document.createElement('div');
      gi.className = 'gi';
      while (gb.firstChild) gi.appendChild(gb.firstChild);
      gb.appendChild(gi);
    });
    nav.classList.add('has-gi');

    // 2) Скользящий индикатор активного пункта
    var ind = document.createElement('i');
    ind.className = 'rail-ind no-tr';
    ind.setAttribute('aria-hidden', 'true');
    nav.insertBefore(ind, nav.firstChild);
    nav.classList.add('has-ind');

    function place() {
      var a = nav.querySelector('a.on');
      if (!a) { ind.style.opacity = '0'; return; }
      var g = a.closest('.ng');
      ind.style.opacity = g && !g.classList.contains('open') ? '0' : '1';
      ind.style.height = a.offsetHeight + 'px';
      ind.style.transform = 'translateY(' + topIn(a, nav) + 'px)';
    }
    var raf = 0;
    function track(ms) {          // пока раскрывается группа или сворачивается панель, индикатор следует за пунктом
      cancelAnimationFrame(raf);
      var t0 = performance.now();
      (function f(t) { place(); if (t - t0 < ms) raf = requestAnimationFrame(f); })(t0);
    }

    place();
    void ind.offsetWidth;
    ind.classList.remove('no-tr');   // первая постановка без анимации, дальше плавно

    nav.addEventListener('click', function () { track(500); });
    if (window.MutationObserver) {
      new MutationObserver(function () { track(500); }).observe(nav, { subtree: true, attributes: true, attributeFilter: ['class'] });
      var app = document.querySelector('.app');
      if (app) new MutationObserver(function () { track(500); }).observe(app, { attributes: true, attributeFilter: ['class'] });
    }
    if (window.ResizeObserver) new ResizeObserver(function () { place(); }).observe(nav);
    window.addEventListener('resize', place);
  }

  // Запуск: левая панель собирается по очереди (один раз)
  function boot() {
    var nav = document.getElementById('nav');
    if (!nav || off()) return;
    [].forEach.call(nav.children, function (c, i) { c.style.setProperty('--ri', i); });
    root.classList.add('m-boot');
    setTimeout(function () { root.classList.remove('m-boot'); }, 1400);
  }

  // Числа в .big докручиваются к новому значению. Время (12:40) и всё, где менялся текст, а не число, не трогаем.
  function setupNumbers() {
    var main = document.querySelector('main');
    if (!main || !window.MutationObserver || !window.WeakMap) return;
    var RE = /^(\D*?)(\d+(?:[\s\u00a0]\d{3})*)(\D*)$/;
    function parse(t) {
      if (!t || t.indexOf(':') >= 0) return null;
      var m = RE.exec(t.trim());
      if (!m) return null;
      var sp = /[\s\u00a0]/.exec(m[2]);
      return { pre: m[1], n: +m[2].replace(/[\s\u00a0]/g, ''), suf: m[3], sep: sp ? sp[0] : '\u00a0' };
    }
    function fmt(n, sep) { return String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, sep); }
    var last = new WeakMap();
    [].forEach.call(document.querySelectorAll('.big'), function (el) { last.set(el, el.textContent); });

    function tween(el, from, to, p, finalText) {
      cancelAnimationFrame(el._r);
      var t0 = performance.now(), D = 650;
      (function f(t) {
        var x = Math.min(1, (t - t0) / D), y = x === 1 ? 1 : 1 - Math.pow(2, -10 * x);
        el._v = from + (to - from) * y;
        el._w = x === 1 ? finalText : p.pre + fmt(el._v, p.sep) + p.suf;
        el.textContent = el._w;
        if (x < 1) el._r = requestAnimationFrame(f); else el._v = undefined;
      })(t0);
    }

    new MutationObserver(function (recs) {
      var seen = [];
      recs.forEach(function (r) {
        var n = r.target, el = n.nodeType === 3 ? n.parentNode : n;
        var b = el && el.closest ? el.closest('.big') : null;
        if (b && seen.indexOf(b) < 0) seen.push(b);
      });
      seen.forEach(function (el) {
        var now = el.textContent;
        if (el._w !== undefined && now === el._w) return;      // это наша же запись
        var old = last.get(el);
        last.set(el, now);
        if (old === undefined || off()) return;
        var a = parse(old), b = parse(now);
        if (!a || !b || a.pre !== b.pre || a.suf !== b.suf || a.n === b.n) return;
        tween(el, el._v !== undefined ? el._v : a.n, b.n, b, now);
      });
    }).observe(main, { subtree: true, childList: true, characterData: true });
  }

  function init() {
    window.SA = window.SA || {};
    window.SA.setMotion = setMotion;
    window.SA.getMotion = function () { return root.getAttribute('data-motion'); };
    addSwitch();
    indexPages();
    // под заставкой вкладки не показываем: index.html запустит их, когда заставка начнёт растворяться
    if (window.__laSplashOn) window.__laBoot = boot; else boot();
    setupRail();
    setupNumbers();
    window.addEventListener('storage', function (e) {      // выбор сделан в другом окне
      if (e.key !== KEY) return;
      root.setAttribute('data-motion', valid(e.newValue) ? e.newValue : 'on');
      paint();
    });
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
