/* quick.js — быстрые действия блока «Оверлей и алерты»: «Тестовый донат», «Выключить звук алертов»,
   «Скрыть оверлей». Общий код главного окна и вынесенного окна блока (popout.html).
   Состояние переключателей хранит Rust и сообщает всем окнам событием `ui-flags`, поэтому кнопки
   в обоих окнах всегда показывают одно и то же. Работает через SA.api (api.js).
   Кнопка-переключатель помечена data-k (имя переключателя) и data-t = «вкл|выкл|сообщение вкл|сообщение выкл». */
(function () {
  'use strict';
  var SA = window.SA, api = SA.api;
  var FLAG = { overlay_hidden: 'overlayHidden', alerts_muted: 'alertsMuted' };
  var SET = {
    overlay_hidden: function (v) { return api.overlaySetHidden(v); },
    alerts_muted: function (v) { return api.alertsSetMuted(v); }
  };
  var flags = { overlayHidden: false, alertsMuted: false };
  var roots = [];

  function say(text) { if (typeof window.flash === 'function') window.flash(text); }
  function fail(e) { say(e && e.message ? e.message : 'Не получилось. Попробуйте ещё раз.'); }

  function paint(root) {
    root.querySelectorAll('button[data-k]').forEach(function (b) {
      var on = !!flags[FLAG[b.dataset.k]], p = (b.dataset.t || '').split('|');
      b.classList.toggle('on', on);
      var t = b.querySelector('b');
      if (t && p.length > 1) t.textContent = on ? p[0] : p[1];
    });
  }
  function apply(f) {
    if (!f || typeof f !== 'object') return;
    flags = { overlayHidden: !!f.overlayHidden, alertsMuted: !!f.alertsMuted };
    roots.forEach(paint);
  }

  // Подключает кнопки внутри блока. Можно вызывать для нескольких блоков (главное окно, вынесенное окно).
  function bind(root) {
    if (!root) return;
    roots.push(root);
    root.querySelectorAll('button[data-k]').forEach(function (b) {
      b.onclick = function () {
        var k = b.dataset.k, next = !flags[FLAG[k]], p = (b.dataset.t || '').split('|');
        if (!SET[k]) return;
        SET[k](next).then(function (f) {
          apply(f);
          var msg = next ? p[2] : p[3];
          if (typeof window.ev === 'function') window.ev('hub', msg); else say(msg);
        }, fail);
      };
    });
    root.querySelectorAll('button[data-a="don"]').forEach(function (b) {
      b.onclick = function () {
        api.eventsTestDonation().then(function () {
          // в главном окне подпись и счётчик обновит событие `events-new`; в вынесенном — просто подтверждаем
          if (typeof window.ev !== 'function') say('Тестовый донат отправлен');
        }, fail);
      };
    });
    paint(root);
  }

  SA.quick = { bind: bind };
  api.uiFlagsGet().then(apply, function () { /* в браузере без приложения состояния нет */ });
  api.onUiFlags(apply);
})();
