/* obs.js — связь раздела «Оверлей» с локальным сервером для OBS (пункт 3.3).
   Делает две вещи и больше ничего:
   1) после «Сохранить» (и при запуске) передаёт серверу сцены — страницы оверлея в OBS перерисуются
      сами, ссылка остаётся прежней. Сейчас в оверлее показывается только чат.
   2) показывает настоящее число открытых страниц оверлея вместо «1 источник» из макета.
   Работает только в приложении: в обычном браузере сервера нет, и макет остаётся как был.
   Загружается после app.js и connections.js, работает через SA.api (api.js). */
(function () {
  'use strict';
  var SA = window.SA, api = SA.api;
  if (!api.inApp) return;
  var say = function (m) { if (typeof flash === 'function') flash(m); };

  // ---- 1. Сцены → сервер ----
  // S, slugFor — из app.js. Передаём только то, что нужно оверлею; фон кадра и прочее остаётся в окне.
  function payload() {
    return S.ov.map(function (o, i) {
      return {
        slug: slugFor(i),
        name: o.name,
        res: o.res || { w: 1920, h: 1080 },
        theme: S.theme || {},       // общий стиль виджетов (wtheme.js) — один на все сцены
        layers: (o.layers || []).map(function (l) {
          return { k: l.k, x: l.x, y: l.y, w: l.w, h: l.h, o: l.o, off: !!l.off, th: l.th !== false, c: l.c || {} };
        })
      };
    });
  }

  var lastSent = '';
  function publish() {
    var data = payload(), key = JSON.stringify(data);
    if (key === lastSent) return;       // ничего не изменилось — серверу сообщать нечего
    lastSent = key;
    api.overlayPublish(data).catch(function (e) {
      lastSent = '';                    // не дошло — при следующем сохранении отправим снова
      say('Оверлей в OBS не обновлён: ' + (e && e.message ? e.message : 'неизвестная ошибка.'));
    });
  }

  // «Сохранить» в разделе «Оверлей» вызывает persist() из app.js — дополняем его, не меняя его самого.
  var basePersist = window.persist;
  window.persist = function () {
    var r = basePersist.apply(this, arguments);
    publish();
    return r;
  };
  publish();

  // ---- 2. Число источников в OBS ----
  function plural(n) {
    var a = n % 10, b = n % 100;
    if (a === 1 && b !== 11) return 'источник';
    if (a >= 2 && a <= 4 && (b < 12 || b > 14)) return 'источника';
    return 'источников';
  }
  function show(n) {
    n = Number(n) || 0;
    var short = n ? n + ' ' + plural(n) : 'нет источников';
    [].slice.call(document.querySelectorAll('.status .r')).forEach(function (el) {
      el.textContent = 'OBS: ' + short;
    });
    [].slice.call(document.querySelectorAll('.row')).forEach(function (row) {
      var first = row.firstElementChild, label = row.querySelector('.mu');
      if (!first || !label || first.textContent.indexOf('Оверлей в OBS') < 0) return;
      label.textContent = n ? short : 'Нет источников';
      var dot = first.querySelector('.dot');
      if (dot) dot.className = n ? 'dot ok' : 'dot off';
    });
  }
  api.onObsClients(show).then(function () {
    return api.obsClients();
  }).then(show, function () { show(0); });
})();
