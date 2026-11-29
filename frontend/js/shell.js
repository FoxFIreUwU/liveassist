/* shell.js — «оболочка» приложения: кнопки окна, перетаскивание за заголовок,
   настоящий адрес локального сервера в интерфейсе. Загружается последним.
   Работает через SA.api (api.js), прямых вызовов Tauri здесь нет. */
(function () {
  'use strict';
  var SA = window.SA;
  var api = SA.api;
  var $id = function (id) { return document.getElementById(id); };
  var say = function (m) { if (typeof flash === 'function') flash(m); };
  var fail = function (e) { say(e && e.message ? e.message : 'Что-то пошло не так.'); };

  // ---- Окно без системной рамки: кнопки «–  □  ✕» и перетаскивание за заголовок ----
  var title = document.querySelector('.title');
  if (title && api.inApp) {
    // Атрибут data-tauri-drag-region должен стоять на самом элементе, по которому кликнули.
    var lead = title.firstElementChild;
    [title, lead].concat([].slice.call(lead ? lead.querySelectorAll('*') : [])).forEach(function (el) {
      if (el) el.setAttribute('data-tauri-drag-region', '');
    });
    var actions = {
      min: ['Свернуть', api.winMinimize],
      max: ['Развернуть', api.winToggleMaximize],
      close: ['Закрыть', api.winClose]
    };
    var wc = title.querySelector('.wc');

    // Вынесенное «Окно стримера»: своя панель сверху — название, кнопка «на весь экран», F11, Esc, двойной клик по панели.
    if (window.__POP_STREAM && wc) {
      if (lead && lead.lastChild && lead.lastChild.nodeType === 3) lead.lastChild.nodeValue = 'Окно стримера';
      var fs = document.createElement('span');
      fs.setAttribute('data-act', 'full');
      fs.innerHTML = '<svg viewBox="0 0 12 12"><path d="M1.5 4.5v-3h3M7.5 1.5h3v3M10.5 7.5v3h-3M4.5 10.5h-3v-3"/></svg>';
      wc.insertBefore(fs, wc.firstChild);
      // Признак «на весь экран» на <html>: по нему CSS прячет панель (в обычном окне она видна всегда)
      var setFull = function (on) { document.documentElement.toggleAttribute('data-full', !!on); };
      var toggleFull = function () { return api.winToggleFullscreen().then(setFull); };
      actions.full = ['На весь экран (F11)', toggleFull];
      document.addEventListener('keydown', function (e) {
        if (e.key === 'F11') { e.preventDefault(); toggleFull().catch(fail); }
        else if (e.key === 'Escape') api.winExitFullscreen().then(function () { setFull(false); }, fail); // Esc только выходит из полного экрана
      });
      title.addEventListener('dblclick', function (e) {
        if (e.target.closest && e.target.closest('.wc')) return;
        api.winToggleMaximize().catch(fail);
      });
    }

    [].slice.call(title.querySelectorAll('.wc span[data-act]')).forEach(function (btn) {
      var a = actions[btn.getAttribute('data-act')];
      if (!a) return;
      btn.setAttribute('role', 'button');
      btn.setAttribute('aria-label', a[0]);
      btn.setAttribute('title', a[0]);
      btn.addEventListener('click', function () { a[1]().catch(fail); });
    });
  }

  // ---- Адрес локального сервера для OBS ----
  var dot = $id('srvDot'), addr = $id('srvAddr'), status = $id('stSrv');

  function apply(info) {
    SA.server = info;
    if (info.status === 'ok') {
      dot.className = 'dot ok';
      addr.textContent = info.address + ' — адрес для OBS';
      status.textContent = 'Сервер ' + info.address;
      if (info.message) say(info.message); // например: «Порт изменился …, обновите ссылку в OBS»
    } else {
      dot.className = 'dot off';
      addr.textContent = info.message || 'Сервер для OBS не запущен.';
      status.textContent = 'Сервер: не запущен';
    }
    if (typeof upUrl === 'function') upUrl();
  }

  api.serverInfo().then(apply, function (e) {
    apply({ status: 'error', port: null, address: null, message: 'Не удалось узнать состояние сервера для OBS' + (e && e.message ? ': ' + e.message : '.'), portChanged: false });
  });

  // «Скопировать адрес» в разделе «Подключения»
  $id('srvCopy').addEventListener('click', function () {
    var s = SA.server;
    if (!s || s.status !== 'ok') { say(SA.noServer()); return; }
    api.copyText('http://' + s.address).then(function () { say('Адрес скопирован'); }, fail);
  });

  // «Скопировать ссылку для OBS» в разделе «Обзор»: ссылка на оверлей текущей сцены
  $id('obsCopy').addEventListener('click', function () {
    var link = typeof obsLink === 'function' ? obsLink(S.cur) : null;
    if (!link) { say(SA.noServer()); return; }
    api.copyText(link).then(function () { say('Ссылка скопирована'); }, fail);
  });
})();
