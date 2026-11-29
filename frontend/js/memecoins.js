/* memecoins.js — вкладка «Мемкоины»: таблица «награда Twitch → N мемкоинов MemeAlerts».
   Окно только показывает таблицу и отправляет две команды (memecoins_set / memecoins_remove). Выдачу монет при выкупе делает Rust
   (src-tauri/src/memecoins): он же решает, что будет с выкупом. Токен MemeAlerts сюда не приходит (только флаг «подключено»).
   MemeAlerts — неофициальный способ: пометка приходит из Rust (поле note) и показывается всегда.
   Награда из таблицы не запускает сценарии раздела «Баллы» и «действие награды»: редактор сценариев (points.js) помечает такие награды
   по списку SA.coins.titles, который заполняется здесь.
   Названия наград пишутся только через textContent. Опросов по таймеру нет: список читается при открытии вкладки и после своих действий.
   Загружается после rewards.js и до points.js. */
(function () {
  'use strict';
  var SA = window.SA, api = SA.api;
  var $id = function (id) { return document.getElementById(id); };
  var say = function (m) { if (typeof flash === 'function') flash(m); };
  if (!$id('mcList')) return;

  var data = null;        // последний ответ Rust (memecoins_get) или null
  var errorText = null;
  var busy = false;
  var triedList = false;  // список наград уже запрашивали у Twitch в этом входе
  var vals = {};          // введённые, но ещё не сохранённые числа: { rewardId: 'строка' }
  var armed = null;       // награда, у которой нажали «Убрать» один раз (второй щелчок подтверждает)

  SA.coins = { titles: [] };   // названия наград, которые выдают мемкоины (читает редактор сценариев)

  function el(tag, props, kids) {
    var n = document.createElement(tag);
    Object.keys(props || {}).forEach(function (k) { n[k] = props[k]; });
    (kids || []).forEach(function (c) { n.appendChild(typeof c === 'string' ? document.createTextNode(c) : c); });
    return n;
  }
  function btn(label, onClick, disabled) {
    var b = el('button', { textContent: label });
    b.disabled = !!(busy || disabled);
    b.addEventListener('click', onClick);
    return b;
  }
  function coinsWord(n) {
    var m10 = n % 10, m100 = n % 100;
    return (m10 === 1 && m100 !== 11) ? 'мемкоин' : ((m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) ? 'мемкоина' : 'мемкоинов');
  }
  // Тост — только если вкладка «Мемкоины» открыта: фоновая загрузка при запуске не должна всплывать на чужих страницах
  function onPage() { var p = $id('memecoins'); return !!(p && p.classList.contains('on')); }
  function fail(e) { errorText = e && e.message ? e.message : 'Что-то пошло не так.'; if (onPage()) say(errorText); }
  function failLoad(e) { errorText = 'Не удалось загрузить таблицу мемкоинов' + (e && e.message ? ': ' + e.message : '.'); if (onPage()) say(errorText); }

  function publishTitles() {
    var t = [];
    ((data && data.rows) || []).forEach(function (r) { if (r.coins != null && r.present && r.title) t.push(r.title); });
    SA.coins.titles = t;
    SA.coins.note = (data && data.note) || '';   // та же пометка про неофициальный способ, что и во вкладке (текст из Rust)
    window.dispatchEvent(new CustomEvent('sa-memecoins'));
  }
  function apply(d) {
    data = d || null;
    publishTitles();
  }

  // Одно предложение о состоянии: что с подключением и что делать дальше. level: ok | warn | err | load.
  function status() {
    if (!api.inApp) return { level: 'warn', text: 'Таблица работает только в программе, а не в браузере.' };
    if (errorText) return { level: 'err', text: errorText };
    if (!data) return { level: 'load', text: 'Загружаем…' };
    if (!data.signedIn) return { level: 'warn', text: 'Войдите в Twitch («Подключения»), чтобы увидеть награды за баллы.', fix: true };
    if (!data.rewardsLoaded) return { level: 'warn', text: 'Список наград ещё не загружен. Нажмите «Обновить список».' };
    var parts = [], level = 'ok';
    if (!data.connected) {
      level = 'warn';
      parts.push('MemeAlerts не подключён: пока он не подключён, выкупы наград из таблицы будут отменяться, а баллы возвращаться.');
    } else if (data.status && data.status.state === 'error') {
      level = 'err';
      parts.push('MemeAlerts: ' + (data.status.message || 'ошибка подключения') + ' Проверьте подключение.');
    } else {
      parts.push('MemeAlerts подключён' + (data.status && data.status.detail ? ' (' + data.status.detail + ')' : '') + '.');
    }
    var n = data.rows.filter(function (r) { return r.coins != null; }).length;
    parts.push(n ? 'В таблице наград: ' + n + ' из ' + data.maxRules + '.' : 'В таблице пока пусто: выберите награду и впишите число мемкоинов.');
    if (data.pending) parts.push('Выдач в очереди: ' + data.pending + '.');
    return { level: level, text: parts.join(' '), fix: !data.connected || level === 'err' };
  }

  // Поле «сколько»: монета слева, справа слово, которое склоняется по введённому числу.
  function amountBox(r, shown) {
    var input = el('input', { type: 'number', min: 1, max: data.coinsMax, step: 1, value: shown, placeholder: 'сколько' });
    input.setAttribute('aria-label', 'Сколько мемкоинов выдавать за награду «' + r.title + '»');
    var word = el('small', { textContent: coinsWord(parseInt(shown, 10) || 0) });
    var box = el('label', { className: 'mc-amt' }, [el('span', { className: 'mc-coin', textContent: 'M' }), input, word]);
    box.querySelector('.mc-coin').setAttribute('aria-hidden', 'true');
    return { box: box, input: input, word: word };
  }

  function nameBlock(r, metaKids) {
    var meta = el('span', { className: 'mc-meta' }, metaKids);
    return el('span', { className: 'mc-nm' }, [el('b', { textContent: r.present ? r.title : 'Награды больше нет на канале' }), meta]);
  }
  
  // Строка награды: название | цена | сколько мемкоинов | кнопки. kind: 'on' (уже выдаёт), 'add' (можно добавить), 'gone' (удалена на Twitch), 'locked' (чужая).
  function priceCell(r) {
    return el('span', { className: 'mc-cost' }, [el('b', { textContent: String(r.cost) }), el('span', { className: 'mu', textContent: ' баллов' })]);
  }
  function row(r, kind) {
    if (kind === 'locked') {
      return el('div', { className: 'mc-row locked' }, [
        nameBlock(r, [el('span', { textContent: r.enabled ? 'создана на сайте Twitch' : 'создана на сайте Twitch · выключена' })]),
        priceCell(r), el('span', {}), el('span', {})
      ]);
    }
    if (kind === 'gone') {
      var meta = [el('span', { className: 'tag', textContent: 'выдаёт ' + r.coins + ' ' + coinsWord(r.coins) }),
                  el('span', { textContent: 'Её удалили на сайте Twitch. Строку можно убрать.' })];
      return el('div', { className: 'mc-row gone' }, [nameBlock(r, meta), el('span', {}), el('span', {}), el('span', { className: 'mc-ctl' }, [removeBtn(r)])]);
    }
    var key = r.rewardId;
    var kids = [];
    if (!r.enabled) kids.push(el('span', { className: 'tag off', textContent: 'выключена на Twitch' }));
    var shown = vals[key] != null ? vals[key] : (r.coins != null ? String(r.coins) : '');
    var ab = amountBox(r, shown);
    var save = btn(kind === 'add' ? 'Добавить' : 'Сохранить', function () { saveRow(r, ab.input.value); });
    var mark = function () {   // кнопка выделяется, только когда есть что сохранять
      var changed = kind === 'add' ? ab.input.value !== '' : ab.input.value !== String(r.coins);
      save.className = changed ? 'pri' : '';
    };
    ab.input.addEventListener('input', function () {
      vals[key] = ab.input.value;
      ab.word.textContent = coinsWord(parseInt(ab.input.value, 10) || 0);
      mark();
    });
    ab.input.addEventListener('keydown', function (e) { if (e.key === 'Enter') saveRow(r, ab.input.value); });
    mark();
    var q = el('span', { className: 'mc-q', title: 'Быстрое значение' }, [10, 50, 100, 500].filter(function (v) { return v <= data.coinsMax; }).map(function (v) {
      var b = el('button', { type: 'button', className: 'mc-qb', textContent: String(v) });
      b.setAttribute('aria-label', 'Поставить ' + v + ' мемкоинов');
      b.addEventListener('click', function () { ab.input.value = String(v); ab.input.dispatchEvent(new Event('input')); });
      return b;
    }));
    var right = el('span', { className: 'mc-ctl' }, [save]);
    if (r.coins != null) right.appendChild(removeBtn(r));
    return el('div', { className: 'mc-row' + (r.coins != null ? ' active' : '') }, [nameBlock(r, kids), priceCell(r), el('div', { className: 'mc-amtcell' }, [ab.box, q]), right]);
  }
  function removeBtn(r) {
    var key = r.rewardId;
    var b = btn(armed === key ? 'Точно убрать?' : 'Убрать', function () {
      if (armed !== key) { armed = key; render(); return; }
      armed = null;
      go(api.memecoinsRemove(key), function (d) { delete vals[key]; apply(d); say('Награда убрана из таблицы. Её выкупы снова обрабатывают сценарии.'); });
    });
    return b;
  }

  function group(title, count, note, rows) {
    var head = el('div', { className: 'mc-gh' }, [el('h3', { textContent: title }), el('span', { textContent: String(count) })]);
    var kids = [head];
    if (note) kids.push(el('p', { className: 'mc-gnote', textContent: note }));
    return el('div', { className: 'mc-grp' }, kids.concat(rows));
  }

  function saveRow(r, text) {
    var n = parseInt(text, 10);
    if (!(n >= 1)) { say('Впишите, сколько мемкоинов выдавать: хотя бы 1.'); return; }
    if (n > data.coinsMax) { say('Слишком много: не больше ' + data.coinsMax + ' за один выкуп.'); return; }
    go(api.memecoinsSet(r.rewardId, n), function (d) {
      delete vals[r.rewardId];
      apply(d);
      say('Сохранено: за «' + r.title + '» выдаётся ' + n + ' ' + coinsWord(n) + '. Сценарии на эту награду больше не запускаются.');
    });
  }

  function go(promise, ok) {
    busy = true; errorText = null; render();
    return promise.then(ok || function () {}, fail).then(function () { busy = false; render(); });
  }

  function render() {
    var st = status();
    $id('mcState').setAttribute('data-s', st.level);
    $id('mcNote').textContent = (data && data.note) || 'Неофициальный способ, официального пока нет; MemeAlerts может изменить его без предупреждения.';
    $id('mcMsg').textContent = st.text;
    $id('mcDot').className = st.level === 'ok' ? 'dot ok' : (st.level === 'err' ? 'dot off' : 'dot');
    var n = data && data.rows ? data.rows.filter(function (r) { return r.coins != null; }).length : 0;
    var cnt = $id('mcCnt');
    cnt.textContent = String(n); cnt.hidden = !n;

    var list = $id('mcList'), btns = $id('mcBtns'), fix = $id('mcFix');
    var out = [];
    if (data && data.signedIn && data.rewardsLoaded) {
      var on = [], add = [], locked = [];
      data.rows.forEach(function (r) {
        if (!r.present) on.push(row(r, 'gone'));
        else if (!r.manageable) locked.push(row(r, 'locked'));
        else if (r.coins != null) on.push(row(r, 'on'));
        else add.push(row(r, 'add'));
      });
      if (on.length) out.push(group('Выдают мемкоины', on.length, '', on));
      if (add.length) {
        out.push(group(on.length ? 'Можно добавить' : 'Выберите награду', add.length,
          on.length ? '' : 'Впишите число мемкоинов напротив награды и нажмите «Добавить».', add));
      }
      if (!on.length && !add.length) {
        out.push(el('p', { className: 'mc-empty', textContent: 'На канале нет наград, за которые можно выдавать мемкоины. Создайте их в «Подключениях → Награды за баллы канала» (можно группой «Мемкоины»).' }));
      }
      if (locked.length) {
        var det = el('details', { className: 'mc-lock' }, [
          el('summary', {}, ['Награды с сайта Twitch ', el('span', { textContent: '(' + locked.length + ') — выдавать за них нельзя' })]),
          el('p', { className: 'mc-gnote', textContent: 'Создана на сайте Twitch: программа не сможет закрыть выкуп, поэтому выдавать мемкоины за такие награды нельзя.' })
        ].concat(locked));
        out.push(det);
      }
    }
    list.replaceChildren.apply(list, out);

    var b = [];
    if (api.inApp && data && data.signedIn) b.push(btn('Обновить список', reload));
    btns.replaceChildren.apply(btns, b);
    var f = [];
    if (api.inApp && st.fix) {
      f.push(btn('Открыть «Подключения»', function () {
        var a = document.querySelector('#nav a[data-p="conn"]');
        if (a) a.click();
      }));
      f[0].disabled = false;
    }
    fix.replaceChildren.apply(fix, f);
  }

  // Загрузка: таблица из Rust; если список наград ещё не загружен — один раз просим Twitch и читаем таблицу заново.
  function load() {
    if (!api.inApp || busy) return Promise.resolve();
    busy = true; errorText = null; render();
    return api.memecoinsGet().then(function (d) {
      apply(d);
      if (d && d.signedIn && !d.rewardsLoaded && !triedList) {
        triedList = true;
        return api.twitchRewardsList().then(function () { return api.memecoinsGet(); }).then(apply);
      }
    }).catch(failLoad).then(function () { busy = false; render(); });
  }
  function reload() {
    triedList = false;
    if (!api.inApp || busy) return;
    busy = true; errorText = null; render();
    api.twitchRewardsList().then(function () { return api.memecoinsGet(); }).then(apply).catch(fail)
      .then(function () { busy = false; render(); });
  }

  // Переключатель «За баллы / Вручную»: выбор запоминается (если хранилище доступно).
  var tabs = $id('mcTabs');
  function showTab(t) {
    var give = t === 'give';
    $id('mcCard').hidden = give; $id('mcGive').hidden = !give;
    $id('mcHelp').hidden = give;   // пояснение «как это работает» относится только к выдаче за баллы
    Array.prototype.forEach.call(tabs.querySelectorAll('button'), function (b) {
      var on = b.getAttribute('data-t') === (give ? 'give' : 'rewards');
      b.className = on ? 'on' : ''; b.setAttribute('aria-selected', on ? 'true' : 'false'); b.tabIndex = on ? 0 : -1;
    });
    try { localStorage.setItem('ffla-mctab', give ? 'give' : 'rewards'); } catch (e) {}
  }
  tabs.addEventListener('click', function (e) {
    var b = e.target.closest('button[data-t]');
    if (b) showTab(b.getAttribute('data-t'));
  });
  tabs.addEventListener('keydown', function (e) {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    var next = tabs.querySelector('button:not(.on)');
    if (next) { showTab(next.getAttribute('data-t')); next.focus(); }
  });
  var savedTab = 'rewards';
  try { savedTab = localStorage.getItem('ffla-mctab') || 'rewards'; } catch (e) {}
  showTab(savedTab === 'give' ? 'give' : 'rewards');

  // Открыли вкладку — перечитали. Вышли из Twitch — забыли награды (таблица на диске остаётся).
  var link = document.querySelector('#nav a[data-p="memecoins"]');
  if (link) link.addEventListener('click', function () { load(); });
  api.onConnections(function (v) {
    var now = !!(v && v.twitchAuth && v.twitchAuth.state === 'in');
    var was = !!(data && data.signedIn);
    if (now === was) return;
    if (!now) { triedList = false; vals = {}; armed = null; }
    load();
  });
  // Инструкция для зрителей: готовый текст + копирование
  var gTx = document.getElementById('mcGuideTx'), gCp = document.getElementById('mcGuideCp');
  if (gTx) gTx.value = 'Как получить мемкоины:\n1) Один раз зайди на memealerts.com и войди через Twitch.\n2) Выкупи эту награду за баллы канала.\n3) В поле сообщения напиши СВОЙ НИК с MemeAlerts (без @).\n4) Бот ответит в чате, выдались ли мемкоины. Если ника нет в MemeAlerts, баллы вернутся автоматически.';
  if (gCp) gCp.addEventListener('click', function () {
    var t = gTx.value;
    var ok = function () { say('Инструкция скопирована'); };
    if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(t).then(ok, function () { gTx.select(); say('Выделите текст и нажмите Ctrl+C'); });
    else { gTx.select(); say('Выделите текст и нажмите Ctrl+C'); }
  });
  render();
  load();
})();
