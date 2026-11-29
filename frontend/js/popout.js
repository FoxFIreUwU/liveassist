/* popout.js — страница блока «Окна стримера» в отдельном окне (popout.html).
   Какой блок показывать, определяется меткой окна (`pop-chat`, `pop-alerts`), а при открытии в
   браузере для проверки — параметром ?b=chat. Данные приходят от Rust так же, как в главном окне:
   лента чата — chat.js, быстрые действия — quick.js. Своей логики и таймеров здесь нет. */
(function () {
  'use strict';
  var SA = window.SA;
  var BLOCKS = {
    chat: {
      title: 'Чат',
      html: '<div class="feed" id="ch"></div>' +
        '<div style="display:flex;gap:8px"><input type="text" id="ci" placeholder="Написать в чат от бота">' +
        '<button class="pri" id="cs">Отправить</button><button class="qb" style="min-height:0;padding:6px 12px" id="ct">Тест</button></div>',
      scripts: ['js/chat.js'],
      init: function () {
        function send() { flash(SA.chatSendNote); }
        document.getElementById('cs').onclick = send;
        document.getElementById('ct').onclick = send;
        document.getElementById('ci').onkeydown = function (e) { if (e.key === 'Enter') send(); };
      }
    },
    alerts: {
      title: 'Оверлей и алерты',
      html: '<div class="bgrid">' +
        '<button class="qb" data-a="don"><b>Тестовый донат</b><small>Проверить карточку</small></button>' +
        '<button class="qb" data-k="alerts_muted" data-t="Алерты без звука|Выключить звук алертов|Звук алертов выключен|Звук алертов включён"><b>Выключить звук алертов</b><small>Тихий режим</small></button>' +
        '<button class="qb" data-k="overlay_hidden" data-t="Оверлей скрыт|Скрыть оверлей|Оверлей скрыт с экрана|Оверлей снова виден"><b>Скрыть оверлей</b><small>Убрать всё с экрана</small></button></div>',
      scripts: [],
      init: function (box) { SA.quick.bind(box); }
    }
  };

  window.flash = function (m) {
    var t = document.getElementById('toast');
    t.textContent = m; t.style.display = 'block';
    clearTimeout(window.flash.t);
    window.flash.t = setTimeout(function () { t.style.display = 'none'; }, 1800);
  };

  function blockId() {
    var meta = window.__TAURI_METADATA__, label = meta && meta.__currentWindow && meta.__currentWindow.label;
    if (typeof label === 'string' && label.indexOf('pop-') === 0) return label.slice(4);
    var m = /[?&]b=([a-z]+)/.exec(location.search);
    return m ? m[1] : '';
  }
  function loadScripts(list, done) {
    var i = 0;
    (function next() {
      if (i >= list.length) { done(); return; }
      var s = document.createElement('script');
      s.src = list[i++]; s.onload = next;
      s.onerror = function () { flash('Не удалось загрузить часть окна: ' + s.src); next(); };
      document.head.appendChild(s);
    })();
  }

  var id = blockId(), def = BLOCKS[id], root = document.getElementById('root');
  if (!def) {
    root.innerHTML = '<div class="mod"><p class="mu">Этот блок нельзя открыть в отдельном окне.</p></div>';
    return;
  }
  document.title = 'Live Assist — ' + def.title;
  var box = document.createElement('div');
  box.className = 'mod popped'; box.dataset.id = id; box.dataset.title = def.title;
  box.innerHTML = def.html;
  root.appendChild(box);
  loadScripts(def.scripts, function () { def.init(box); });
})();
