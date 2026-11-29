/* mcgive.js — карточка «Выдать мемкоины вручную» на вкладке «Мемкоины».
   Стример сам выдаёт мемкоины зрителям MemeAlerts без выкупа награды: одному (кнопка «Выдать» у строки) или группе (отметки и
   «Выдать отмеченным»). Число — на КАЖДОГО зрителя. Окно только показывает список и отправляет команды; список зрителей хранит и
   читает Rust (в памяти), выдачу делает Rust в фоне, строго по одному зрителю, ход приходит событием «memecoins-run»
   (опросов по таймеру нет). Токен MemeAlerts сюда не приходит. Выдача необратима, поэтому «Выдать» работает со второго щелчка.
   MemeAlerts — неофициальный способ: пометка приходит из Rust (поле note) и показывается в общей плашке вкладки (memecoins.js).
   Имена зрителей пишутся только через textContent. Загружается после memecoins.js. */
(function () {
  'use strict';
  var SA = window.SA, api = SA.api;
  var $id = function (id) { return document.getElementById(id); };
  var say = function (m) { if (typeof flash === 'function') flash(m); };
  if (!$id('mcGList')) return;

  var SHOW_MAX = 200;      // сколько строк рисуем сразу (остальные — через поиск)
  var v = null;            // последний ответ Rust (memecoins_viewers_get) или null
  var errorText = null;
  var busy = null;         // null | 'load' | 'find' | 'give': идёт запрос к Rust
  var filter = '';         // поиск по списку
  var amount = '';         // текст поля «сколько каждому»
  var picked = {};         // отмеченные зрители: { номер: true }
  var armed = null;        // 'group' или 'one:<номер>': первый щелчок «Выдать» сделан, ждём второй
  var ctl = null;          // постоянные элементы управления (создаются один раз)

  function el(tag, props, kids) {
    var n = document.createElement(tag);
    Object.keys(props || {}).forEach(function (k) { n[k] = props[k]; });
    (kids || []).forEach(function (c) { n.appendChild(typeof c === 'string' ? document.createTextNode(c) : c); });
    return n;
  }
  function coinsWord(n) {
    var m10 = n % 10, m100 = n % 100;
    return (m10 === 1 && m100 !== 11) ? 'мемкоин' : ((m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) ? 'мемкоина' : 'мемкоинов');
  }
  function viewersDative(n) { return (n % 10 === 1 && n % 100 !== 11) ? 'зрителю' : 'зрителям'; }
  function fail(e) { errorText = e && e.message ? e.message : 'Что-то пошло не так.'; say(errorText); }

  function running() { return !!(v && v.run && v.run.running); }
  function locked() { return !!busy || running(); }
  function amountValue() { var n = parseInt(amount, 10); return n >= 1 ? n : 0; }
  function pickedIds() {
    if (!v) return [];
    return v.viewers.filter(function (x) { return picked[x.id]; }).map(function (x) { return x.id; });
  }
  function filtered() {
    if (!v) return [];
    var f = filter.trim().toLowerCase();
    if (!f) return v.viewers;
    return v.viewers.filter(function (x) { return x.name.toLowerCase().indexOf(f) >= 0; });
  }
  function btn(label, onClick, disabled) {
    var b = el('button', { textContent: label });
    b.disabled = !!(locked() || disabled);
    b.addEventListener('click', onClick);
    return b;
  }

  function apply(d) {
    v = d || null;
    if (!v) { picked = {}; return; }
    var have = {};
    v.viewers.forEach(function (x) { have[x.id] = true; });
    Object.keys(picked).forEach(function (id) { if (!have[id]) delete picked[id]; });
  }
  function disarm() {
    if (!armed) return;
    armed = null;
    renderList();
    renderButtons();
  }

  function finishText(r) {
    var t = 'Готово: по ' + r.coins + ' ' + coinsWord(r.coins) + ' получили ' + r.granted + ' из ' + r.total + '.';
    var missed = r.total - r.granted;
    if (missed > 0) t += ' Не получили: ' + missed + '.';
    if (r.stopped) t += ' Выдача остановлена: ' + r.stopped;
    return t;
  }

  // ---------- что рисуем ----------

  function renderMsg() {
    var t;
    if (!api.inApp) t = 'Выдача работает только в программе, а не в браузере.';
    else if (errorText) t = errorText;
    else if (!v) t = 'Загружаем…';
    else if (!v.connected) t = 'MemeAlerts не подключён: подключите его в «Подключениях», затем загрузите зрителей.';
    else if (busy === 'load') t = 'Загружаем список зрителей из MemeAlerts… Если зрителей много, это займёт до минуты.';
    else if (!v.loaded) t = 'Список зрителей не загружен. Нажмите «Загрузить зрителей» или найдите одного зрителя по нику.';
    else {
      var n = v.viewers.length, k = pickedIds().length;
      t = 'В списке зрителей: ' + n + '.';
      if (v.truncated) t += ' Список неполный (программа читает не больше ' + n + '): остальных найдите по нику.';
      if (v.loadedAt) {
        var d = new Date(v.loadedAt);
        t += ' Загружен в ' + d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) + '.';
      }
      t += ' Отмечено: ' + k + '.';
    }
    $id('mcGMsg').textContent = t;
  }

  function renderCtl() {
    var host = $id('mcGCtl');
    var show = !!(api.inApp && v && v.connected);
    host.hidden = !show;
    if (!ctl) return;
    ctl.load.textContent = v && v.loaded ? 'Обновить список зрителей' : 'Загрузить зрителей';
    ctl.load.disabled = locked();
    ctl.load.className = v && v.loaded ? '' : 'pri';
    ctl.find.disabled = locked();
    ctl.nick.disabled = locked();
    ctl.amount.disabled = locked();
    ctl.word.textContent = coinsWord(amountValue());
    $id('mcGAside').hidden = !show;
    ctl.presets.forEach(function (b) { b.disabled = locked(); b.className = String(amountValue()) === b.getAttribute('data-n') ? 'on' : ''; });
    if (ctl.amount.max !== String(v ? v.coinsMax : '')) ctl.amount.max = v ? String(v.coinsMax) : '';
  }

  function renderRun() {
    var box = $id('mcGRun');
    var r = v && v.run;
    if (!r || !r.total) { box.replaceChildren(); return; }
    var kids = [];
    if (r.running) {
      kids.push(el('p', { className: 'mu', textContent: 'Выдаём: ' + r.done + ' из ' + r.total + ' (по ' + r.coins + ' ' + coinsWord(r.coins) + ' каждому)…' }));
      var fill = el('i', {}); fill.style.width = Math.round(100 * r.done / r.total) + '%';
      kids.push(el('div', { className: 'mc-prog' }, [fill]));
    } else {
      kids.push(el('p', { textContent: finishText(r) }));
    }
    r.failed.forEach(function (line) { kids.push(el('div', { className: 'mu', style: 'font-size:12px', textContent: line })); });
    if (r.failedMore) kids.push(el('div', { className: 'mu', style: 'font-size:12px', textContent: 'и ещё ' + r.failedMore + '…' }));
    box.replaceChildren.apply(box, kids);
  }

  function viewerRow(x) {
    var cb = el('input', { type: 'checkbox', checked: !!picked[x.id], disabled: locked() });
    cb.style.accentColor = 'var(--ac)';
    cb.setAttribute('aria-label', 'Отметить зрителя ' + (x.name || 'без имени'));
    var line = el('div', { className: 'row mc-vr' + (picked[x.id] ? ' on' : '') });
    cb.addEventListener('change', function () {
      if (cb.checked) picked[x.id] = true; else delete picked[x.id];
      line.classList.toggle('on', cb.checked);
      var wasArmed = !!armed;
      armed = null;
      renderMsg(); renderSum(); renderButtons();
      if (wasArmed) renderList();   // список перерисовываем только чтобы сбросить «Точно выдать?» (иначе он дёргался бы при каждой отметке)
    });
    var left = el('label', {}, [cb, el('b', { textContent: x.name || '(без имени)' })]);
    var key = 'one:' + x.id;
    var n = amountValue();
    var label = armed === key ? 'Точно выдать ' + n + '?' : 'Выдать';
    line.appendChild(left);
    line.appendChild(btn(label, function () { giveOne(x); }));
    return line;
  }

  function renderList() {
    var list = $id('mcGList');
    list.className = '';
    if (!(api.inApp && v && v.connected && v.loaded)) {
      if (api.inApp && v && v.connected && busy !== 'load') {
        list.replaceChildren(el('div', { className: 'mc-blank', textContent: 'Здесь появятся зрители из MemeAlerts: их можно отметить и выдать мемкоины сразу всем.' }));
      } else list.replaceChildren();
      return;
    }
    list.className = 'has';
    var all = filtered();
    var rows = all.slice(0, SHOW_MAX).map(viewerRow);
    if (!all.length) rows = [el('p', { className: 'mu', textContent: filter.trim() ? 'По этому запросу никого нет.' : 'Список пуст.' })];
    if (all.length > SHOW_MAX) rows.push(el('p', { className: 'mu', textContent: 'Показаны первые ' + SHOW_MAX + ' из ' + all.length + '. Уточните поиск, чтобы увидеть остальных.' }));
    list.replaceChildren.apply(list, rows);
  }

  function renderSum() {
    var box = $id('mcGSum');
    if (!(api.inApp && v && v.connected && v.loaded)) { box.replaceChildren(); return; }
    var k = pickedIds().length, n = amountValue();
    if (!k) box.replaceChildren(document.createTextNode('Отметьте зрителей в списке слева.'));
    else if (!n) box.replaceChildren(document.createTextNode('Отмечено: ' + k + '. Впишите, сколько мемкоинов выдать каждому.'));
    else box.replaceChildren(el('b', { textContent: k + ' ' + (k % 10 === 1 && k % 100 !== 11 ? 'зритель' : 'зрителей') }),
      document.createTextNode(' × ' + n + ' = '), el('b', { textContent: (k * n) + ' ' + coinsWord(k * n) }));
  }

  function renderButtons() {
    var box = $id('mcGBtns');
    var b = [];
    if (api.inApp && v && v.connected && v.loaded) {
      var found = filtered().length, k = pickedIds().length, n = amountValue();
      var label = 'Выдать отмеченным (' + k + ')';
      if (armed === 'group') label = 'Точно выдать ' + k + ' ' + viewersDative(k) + ' по ' + n + ' (всего ' + (k * n) + ')?';
      var give = btn(label, giveGroup, !k);
      give.className = 'pri';
      b.push(give);
      b.push(el('div', { className: 'mc-sec' }, [
        btn('Отметить всех найденных (' + found + ')', selectFound, !found),
        btn('Снять отметки', function () { picked = {}; armed = null; renderAll(); }, !k)
      ]));
    }
    box.replaceChildren.apply(box, b);
  }

  function renderAll() {
    renderMsg(); renderCtl(); renderRun(); renderList(); renderSum(); renderButtons();
  }

  // ---------- действия ----------

  function go(what, promise, ok) {
    busy = what; errorText = null; renderAll();
    return promise.then(ok || function () {}, fail).then(function () { busy = null; renderAll(); });
  }

  function loadViewers() {
    go('load', api.memecoinsViewersLoad(), function (d) {
      apply(d);
      say('Список зрителей загружен: ' + d.viewers.length + '.');
    });
  }

  function findViewer() {
    var nick = ctl.nick.value.trim();
    if (!nick) { say('Впишите ник зрителя в MemeAlerts.'); return; }
    go('find', api.memecoinsViewerFind(nick), function (d) {
      apply(d);
      var want = nick.replace(/^@+/, '').trim().toLowerCase();
      var hit = d.viewers.filter(function (x) { return x.name.toLowerCase() === want; })[0];
      if (hit) {
        picked[hit.id] = true;
        filter = hit.name; ctl.q.value = hit.name;   // чтобы найденный не потерялся среди остальных
        ctl.nick.value = '';
        say('Зритель найден, добавлен в список и отмечен.');
      }
    });
  }

  function selectFound() {
    var all = filtered();
    var cap = v.batchMax;
    all.slice(0, cap).forEach(function (x) { picked[x.id] = true; });
    armed = null;
    if (all.length > cap) say('Отмечены первые ' + cap + ': за одну выдачу не больше ' + cap + ' зрителей.');
    renderAll();
  }

  // Число из поля или 0 (с подсказкой, что не так).
  function checkAmount() {
    var n = amountValue();
    if (!n) { say('Впишите, сколько мемкоинов выдать каждому: хотя бы 1.'); return 0; }
    if (n > v.coinsMax) { say('Слишком много: не больше ' + v.coinsMax + ' каждому.'); return 0; }
    return n;
  }

  function start(ids, n, okText) {
    armed = null;
    go('give', api.memecoinsGive(ids, n), function (d) {
      apply(d);
      picked = {};   // чтобы случайно не выдать тем же ещё раз
      say(okText);
    });
  }

  function giveOne(x) {
    var n = checkAmount();
    if (!n) return;
    var key = 'one:' + x.id;
    if (armed !== key) { armed = key; renderAll(); return; }
    start([x.id], n, 'Выдаём ' + n + ' ' + coinsWord(n) + ' зрителю ' + (x.name || '') + '…');
  }

  function giveGroup() {
    var ids = pickedIds();
    if (!ids.length) { say('Отметьте хотя бы одного зрителя.'); return; }
    if (ids.length > v.batchMax) { say('Отмечено ' + ids.length + ': за одну выдачу не больше ' + v.batchMax + ' зрителей.'); return; }
    var n = checkAmount();
    if (!n) return;
    if (armed !== 'group') { armed = 'group'; renderAll(); return; }
    start(ids, n, 'Выдаём по ' + n + ' ' + coinsWord(n) + ' каждому: ' + ids.length + ' ' + (ids.length === 1 ? 'зритель' : 'зрителей') + '…');
  }

  // ---------- постоянные элементы управления ----------

  function build() {
    ctl = {
      load: el('button', { textContent: 'Загрузить зрителей' }),
      nick: el('input', { type: 'text', placeholder: 'Ник зрителя в MemeAlerts', autocomplete: 'off', spellcheck: false }),
      find: el('button', { textContent: 'Найти по нику' }),
      q: el('input', { type: 'text', placeholder: 'Поиск по списку', autocomplete: 'off', spellcheck: false }),
      amount: el('input', { type: 'number', min: 1, step: 1, placeholder: 'сколько' }),
      word: el('small', { textContent: 'мемкоинов' }),
      presets: []
    };
    ctl.nick.setAttribute('aria-label', 'Ник зрителя в MemeAlerts, которого нужно добавить в список');
    ctl.q.setAttribute('aria-label', 'Поиск по списку зрителей');
    ctl.amount.setAttribute('aria-label', 'Сколько мемкоинов выдать каждому зрителю');

    ctl.load.addEventListener('click', loadViewers);
    ctl.find.addEventListener('click', findViewer);
    ctl.nick.addEventListener('keydown', function (e) { if (e.key === 'Enter') findViewer(); });
    ctl.q.addEventListener('input', function () { filter = ctl.q.value; armed = null; renderList(); renderButtons(); });
    ctl.amount.addEventListener('input', function () { amount = ctl.amount.value; renderCtl(); renderSum(); disarm(); renderButtons(); });

    // слева: загрузка и поиск, ниже — «нет в списке? найдите по нику»
    var rowA = el('div', { className: 'mc-tool' }, [ctl.load, ctl.q]);
    var rowB = el('div', { className: 'mc-tool find' }, [ctl.nick, ctl.find]);
    $id('mcGCtl').replaceChildren(rowA, rowB);

    // справа: сколько каждому (число + быстрые значения)
    var coin = el('span', { className: 'mc-coin', textContent: 'M' });
    coin.setAttribute('aria-hidden', 'true');
    var box = el('label', { className: 'mc-amt' }, [coin, ctl.amount, ctl.word]);
    var presets = el('div', { className: 'mc-presets' });
    [10, 50, 100, 500].forEach(function (n) {
      var b = el('button', { type: 'button', textContent: String(n) });
      b.setAttribute('data-n', String(n));
      b.setAttribute('aria-label', 'Каждому по ' + n);
      b.addEventListener('click', function () {
        ctl.amount.value = String(n); amount = String(n);
        renderCtl(); renderSum(); disarm(); renderButtons();
      });
      ctl.presets.push(b); presets.appendChild(b);
    });
    var cap = el('span', { className: 'mu', textContent: 'Сколько каждому' });
    cap.style.fontSize = '12px';
    $id('mcGAmt').replaceChildren(cap, box, presets);
    $id('mcGAmt').style.cssText = 'display:flex;flex-direction:column;gap:8px';
  }

  // ---------- события и загрузка ----------

  // Ход выдачи приходит из Rust после каждого зрителя. Рисуем только строку хода; весь список — когда выдача началась или кончилась.
  api.onMemecoinsRun(function (run) {
    if (!v || !run) return;
    var was = running();
    v.run = run;
    renderRun();
    if (was !== !!run.running) {
      renderAll();
      if (!run.running) say(finishText(run));
    }
  });

  function load() {
    if (!api.inApp) { renderAll(); return Promise.resolve(); }
    return api.memecoinsViewers().then(function (d) { errorText = null; apply(d); }, fail).then(renderAll);   // свежее состояние убирает старую ошибку
  }

  var link = document.querySelector('#nav a[data-p="memecoins"]');
  if (link) link.addEventListener('click', function () { load(); });
  api.onConnections(function (c) {
    var now = !!(c && c.memealerts && c.memealerts.hasToken && c.memealerts.hasStreamerId);
    var was = !!(v && v.connected);
    if (now !== was) load();
  });

  build();
  renderAll();
  load();
})();
