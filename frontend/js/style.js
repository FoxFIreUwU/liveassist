/* style.js — стиль интерфейса «Строгий / Мягкий».
   Ставит атрибут data-style="strict" или "soft" на <html>. Сами углы и цвета лежат в переменных css/app.css
   (--r-sm, --r-md, --tx-main). Подключён в <head> первым скриптом, чтобы окно не мигало при запуске.
   Без Tauri и без сети. Выбор помнит localStorage, ключ 'ffla-style'.
   Для оверлея OBS и виджетов не используется. */
(function () {
  'use strict';
  var KEY = 'ffla-style';
    var root = document.documentElement;

  function valid(v) { return v === 'strict' || v === 'soft'; }

  function read() {
    var v = null;
    try { v = localStorage.getItem(KEY); } catch (e) { /* хранилище недоступно */ }
    return valid(v) ? v : 'strict';
  }

  function current() { return valid(root.getAttribute('data-style')) ? root.getAttribute('data-style') : 'strict'; }

  // Плитки «Строгий / Мягкий» на странице «Настройки» (index.html, #styleSw): подсвечивают выбранный стиль.
  function paint() {
    var cur = current();
    var sw = document.getElementById('styleSw');
    if (!sw) return;
    [].slice.call(sw.querySelectorAll('button[data-s]')).forEach(function (b) {
      var on = b.getAttribute('data-s') === cur;
      b.classList.toggle('on', on);
      b.setAttribute('aria-checked', on ? 'true' : 'false');
    });
  }

  function setStyle(v) {
    if (!valid(v)) v = 'strict';
    root.setAttribute('data-style', v);
    try { localStorage.setItem(KEY, v); } catch (e) { /* не сохранилось */ }
    paint();
    return v;
  }

  // Сразу, до показа окна
  root.setAttribute('data-style', read());

  function init() {
    // api.js позже создаёт общий объект window.SA заново, поэтому подключаем setStyle к нему уже после загрузки всех скриптов
    window.SA = window.SA || {};
    window.SA.setStyle = setStyle;
    window.SA.getStyle = current;

    var sw = document.getElementById('styleSw');
    if (sw) {
      sw.addEventListener('click', function (e) {
        var b = e.target.closest ? e.target.closest('button[data-s]') : null;
        if (!b || !sw.contains(b)) return;
        setStyle(b.getAttribute('data-s'));
      });
    }
    paint();
    // выбор сделан в другом окне (например, в главном при открытом выносном окне чата) — подхватываем сразу
    window.addEventListener('storage', function (e) {
      if (e.key !== KEY) return;
      root.setAttribute('data-style', valid(e.newValue) ? e.newValue : 'strict');
      paint();
    });
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
