/* migrate.js — окно «Данные программы переехали в новую папку».
   Появляется только если Rust сообщил, что в старой папке есть данные, а перенос ещё не сделан.
   Кнопки: «Перенести» (копия + побайтная проверка, старая папка остаётся), «Скачать архив настроек» (zip старой папки),
   «Позже» (до следующего запуска ничего не меняется, программа работает со старой папкой).
   Весь текст — через textContent. К Rust обращается только через api.js (window.SA). */
(function () {
  'use strict';
  var box, modal;

  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  function mb(bytes) { return bytes < 1048576 ? Math.max(1, Math.round(bytes / 1024)) + ' КБ' : (bytes / 1048576).toFixed(1) + ' МБ'; }

  function open(info) {
    modal = el('div', 'modal on');
    modal.setAttribute('role', 'dialog');
    modal.setAttribute('aria-modal', 'true');
    box = el('div', 'box mg');
    modal.appendChild(box);
    document.body.appendChild(modal);
    ask(info);
  }
  function close() { if (modal && modal.parentNode) modal.parentNode.removeChild(modal); modal = null; }
  function clear() { while (box.firstChild) box.removeChild(box.firstChild); }

  function ask(info) {
    clear();
    box.appendChild(el('h3', null, 'Данные программы переехали'));
    box.appendChild(el('p', null, 'В новой версии настройки хранятся в другой папке. Ваши настройки, сценарии и входы найдены в старой папке (файлов: ' + info.files + ', ' + mb(info.bytes) + '). Перенести их, чтобы ничего не потерялось?'));
    var p = el('p', 'mu mg-p');
    p.textContent = 'Было: ' + info.old + '\nСтанет: ' + info.new;
    box.appendChild(p);
    box.appendChild(el('p', 'mu', 'Перенос делает копию и сверяет каждый файл с оригиналом. Старая папка не удаляется и не меняется. Пока вы не согласились, программа работает как раньше.'));
    var msg = el('p', 'mg-msg');
    msg.setAttribute('aria-live', 'polite');
    var row = el('div', 'mg-row');
    var go = el('button', 'pri', 'Перенести данные');
    var bk = el('button', null, 'Скачать архив настроек');
    var later = el('button', null, 'Позже');
    row.appendChild(go); row.appendChild(bk); row.appendChild(later);
    box.appendChild(row);
    box.appendChild(msg);
    box.appendChild(el('p', 'mu mg-s', 'В архив входит secrets.json с ключами: храните его у себя и никому не отправляйте.'));
    function busy(on) { go.disabled = bk.disabled = later.disabled = on; }

    later.addEventListener('click', close);
    bk.addEventListener('click', function () {
      busy(true); msg.textContent = 'Выберите, куда сохранить архив…';
      window.SA.api.migrateBackup().then(function (path) {
        msg.textContent = path ? 'Архив сохранён: ' + path : 'Сохранение отменено.';
      }, function (e) { msg.textContent = 'Не получилось: ' + e.message; }).then(function () { busy(false); });
    });
    go.addEventListener('click', function () {
      busy(true); msg.textContent = 'Копирую и проверяю файлы…';
      window.SA.api.migrateRun().then(function (n) { done(n); },
        function (e) { msg.textContent = 'Перенос не выполнен: ' + e.message + ' Старые данные не тронуты.'; busy(false); });
    });
  }

  function done(n) {
    clear();
    box.appendChild(el('h3', null, 'Готово: перенесено файлов — ' + n));
    box.appendChild(el('p', null, 'Каждый файл проверен. Чтобы программа перешла на новую папку, закройте её и запустите снова. Старая папка осталась на месте: удалить её можно вручную, когда убедитесь, что всё в порядке.'));
    var msg = el('p', 'mg-msg');
    var row = el('div', 'mg-row');
    var ex = el('button', 'pri', 'Закрыть программу');
    var stay = el('button', null, 'Остаться');
    row.appendChild(ex); row.appendChild(stay);
    box.appendChild(row); box.appendChild(msg);
    stay.addEventListener('click', close);
    ex.addEventListener('click', function () {
      ex.disabled = true;
      window.SA.api.migrateExit().catch(function (e) { msg.textContent = 'Не удалось закрыть: ' + e.message; ex.disabled = false; });
    });
  }

  function start() {
    if (!window.SA || !window.SA.api.migrateStatus) return;
    var tries = 0;
    (function ask1() {
      window.SA.api.migrateStatus().then(function (info) { if (info) open(info); }, function (e) {
        // окно может открыться раньше, чем Rust закончил запуск («state not managed») — подождать и повторить
        if (/not managed/i.test(String(e && e.message)) && tries++ < 20) setTimeout(ask1, 300);
        /* иначе: вне приложения, нечего переносить */
      });
    })();
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start); else start();
})();
