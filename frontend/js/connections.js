/* connections.js — раздел «Подключения»: Twitch, YouTube, донаты (DonateX), MemeAlerts (неофициальный способ).
   Показывает РЕАЛЬНОЕ состояние из Rust (SA.api.connections*) и больше ничего не придумывает:
   пока данных нет, всё «не подключено». Секреты (API-ключ, токен) сюда не приходят вообще —
   только маска «••••1234»; поля ввода после отправки очищаются.
   Загружается последним, работает через SA.api (api.js). */
(function () {
  'use strict';
  var SA = window.SA, api = SA.api;
  var $id = function (id) { return document.getElementById(id); };
  var say = function (m) { if (typeof flash === 'function') flash(m); };

  var view = null;          // последнее состояние от Rust
  var rev = -1;             // номер последнего применённого состояния
  var busy = false;         // идёт запрос — кнопки временно недоступны
  var open = { tw: false, yt: false, dn: false, ma: false };   // раскрыта ли форма карточки
  var ytMode = 'nokey';

  // Дизайн: зелёная точка — работает, красная — не подключено / ошибка, серая — проверяем.
  var DOT = { ok: 'dot ok', off: 'dot off', error: 'dot off', checking: 'dot' };
  // На карточках раздела «Подключения»: «не подключено» — нейтрально-серая точка, красная только для настоящей ошибки.
  var CDOT = { ok: 'dot ok', off: 'dot', error: 'dot off', checking: 'dot' };
  var SHORT = { ok: 'Подключён', off: 'Не подключён', error: 'Ошибка', checking: 'Проверка…' };
  var BAR = { ok: 'подключено', off: 'не подключено', error: 'ошибка', checking: 'проверка…' };
  // Нижняя строка состояния: четыре сетевых подключения и их короткие состояния.
  var STATUS_SERVICES = [['twitch', 'Twitch'], ['youtube', 'YouTube'], ['donations', 'Донаты'], ['memealerts', 'MemeAlerts']];
  var ST_LABEL = { off: 'не подключено', error: 'ошибка', checking: 'проверка…' };

  function text(st, whenOff, whenOk) {
    if (st.state === 'ok') return whenOk;
    if (st.state === 'error') return st.message || 'Не удалось подключиться.';
    if (st.state === 'checking') return st.detail || 'Проверяем подключение…';
    return whenOff;
  }

  function button(label, cls, onClick) {
    var b = document.createElement('button');
    b.textContent = label;
    if (cls) b.className = cls;
    if (busy) b.disabled = true;
    b.addEventListener('click', onClick);
    return b;
  }
  function fill(box, buttons) {
    var nodes = [];
    buttons.forEach(function (b, i) {
      if (i) nodes.push(document.createTextNode(' '));
      nodes.push(b);
    });
    box.replaceChildren.apply(box, nodes);
  }

  // Выполняет запрос к Rust: на время запроса блокирует кнопки, ошибки показывает по-русски.
  function run(promise) {
    busy = true; render();
    return promise.then(apply, function (e) { say(e && e.message ? e.message : 'Что-то пошло не так.'); })
      .then(function () { busy = false; render(); });
  }

  function openForm(key, input, value) {
    open[key] = true;
    render();
    var el = $id(input);
    el.value = value || '';
    el.focus();
  }
  function closeForm(key) { open[key] = false; render(); }

  // ---------------- Twitch ----------------
  function renderTwitch() {
    var v = view.twitch, st = v.status, box = $id('twBtns');
    $id('twDot').className = CDOT[st.state];
    var msg = text(st, 'Достаточно имени канала', st.detail || 'Подключено');
    // Без входа в Twitch чат читается, но аватарки зрителей Twitch не загружаются (их отдаёт только аккаунт, вошедший в Twitch).
    var ta = view.twitchAuth, signed = ta && (ta.state === 'in' || ta.state === 'checking' || ta.state === 'offline');
    if (st.state === 'ok' && !signed) {
      msg += ' Вход в Twitch не выполнен: аватарки зрителей Twitch загружаться не будут. Войдите в карточке «Twitch: баллы».';
    }
    $id('twMsg').textContent = msg;
    $id('twForm').hidden = !open.tw;
    var b = [];
    if (open.tw) {
      b = [button('Подключить', 'pri', twSubmit), button('Отмена', '', function () { closeForm('tw'); })];
    } else if (!v.channel) {
      b = [button('Подключить', 'pri', function () { openForm('tw', 'twIn', ''); })];
    } else {
      if (st.state === 'error') b.push(button('Повторить', 'pri', function () { run(api.twitchConnect(v.channel)); }));
      b.push(button('Выйти', '', function () { run(api.twitchDisconnect()); }));
      if (st.state === 'ok') {
        b.push(button('Тест в чат', '', function () {
          say('Тест в чат пока недоступен: подключение только читает чат, а для отправки нужен вход в Twitch.');
        }));
      }
    }
    fill(box, b);
  }
  function twSubmit() {
    var value = $id('twIn').value;
    run(api.twitchConnect(value).then(function (v) { open.tw = false; return v; }));
  }

  // ---------------- Twitch: аккаунт стримера (баллы канала) ----------------
  // Токены сюда не приходят никогда: только состояние, ник и код, который вводят на twitch.tv/activate.
  var TA_DOT = { 'in': 'dot ok', waiting: 'dot', requesting: 'dot', checking: 'dot', offline: 'dot', out: 'dot', relogin: 'dot off', error: 'dot off' };
  function clock(ms) {
    var d = new Date(ms);
    return d.toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit' });
  }
  function renderTwitchAuth() {
    var a = view.twitchAuth;
    if (!a) return;
    var box = $id('taBtns'), codeEl = $id('taCode'), msg, b = [];
    var login = function (label, cls) { return button(label, cls, function () { run(api.twitchLoginStart()); }); };
    var logout = function () { return button('Выйти', '', function () { run(api.twitchLogout()); }); };
    $id('taDot').className = TA_DOT[a.state] || 'dot off';
    codeEl.hidden = a.state !== 'waiting' || !a.userCode;
    codeEl.textContent = a.state === 'waiting' && a.userCode ? a.userCode : '';
    switch (a.state) {
      case 'in':
        msg = 'Вы вошли как ' + (a.login || '…') + '. Выкупы за баллы принимаются.';
        b = [logout()];
        break;
      case 'requesting':
        msg = 'Запрашиваем код у Twitch…';
        b = [button('Отмена', '', function () { run(api.twitchLoginCancel()); })];
        break;
      case 'waiting':
        msg = 'Откройте Twitch и подтвердите вход этим кодом' +
          (a.expiresAt ? ' (код действует до ' + clock(a.expiresAt) + ')' : '') + '. Окно программы можно не закрывать.';
        b = [button('Открыть Twitch', 'pri', function () {
          api.twitchLoginOpen().catch(function (e) { say(e && e.message ? e.message : 'Не удалось открыть Twitch.'); });
        }), button('Отмена', '', function () { run(api.twitchLoginCancel()); })];
        break;
      case 'checking':
        msg = 'Проверяем вход' + (a.login ? ' (' + a.login + ')' : '') + '…';
        break;
      case 'relogin':
        msg = 'Нужно войти снова: доступ к Twitch закончился или был отозван' + (a.login ? ' (' + a.login + ')' : '') + '.';
        b = [login('Войти', 'pri'), logout()];
        break;
      case 'offline':
        msg = (a.login ? 'Вход как ' + a.login + ' сохранён. ' : '') + (a.message || 'Не удалось проверить вход.');
        b = [button('Повторить', 'pri', function () { run(api.twitchAuthRecheck()); }), logout()];
        break;
      case 'error':
        msg = a.message || 'Не удалось войти в Twitch.';
        b = [login('Войти', 'pri')];
        break;
      default:
        msg = a.message || 'Войдите, чтобы принимать выкупы за баллы канала.';
        b = [login('Войти', 'pri')];
    }
    $id('taMsg').textContent = msg;
    renderPoints(a);
    fill(box, b);
  }

  // События за баллы канала: показываем, только когда стример вошёл.
  function renderPoints(a) {
    var p = view.twitchPoints, el = $id('taPts');
    var line = '';
    if (p && a.state === 'in') {
      if (p.state === 'connecting') line = 'События за баллы: подключаемся…';
      else if (p.state === 'on') line = 'События за баллы: принимаем выкупы наград.';
      else if (p.state === 'retry') line = 'События за баллы: ' + (p.message || 'связь потеряна, переподключаемся…');
      else if (p.state === 'error') line = 'События за баллы: ' + (p.message || 'не удалось включить.');
    }
    el.hidden = !line;
    el.textContent = line;
  }

  // ---------------- YouTube ----------------
  function setMode(m) {
    ytMode = m;
    [].slice.call($id('ytMode').children).forEach(function (b) {
      b.classList.toggle('on', b.getAttribute('data-m') === m);
    });
    $id('ytKey').hidden = m !== 'apikey';
  }
  function renderYoutube() {
    var v = view.youtube, st = v.status, box = $id('ytBtns');
    $id('ytDot').className = CDOT[st.state];
    var how = v.mode === 'apikey' ? 'API-ключ' : 'без ключа';
    $id('ytMsg').textContent = text(st, 'Достаточно ссылки или @имени канала',
      (v.channel || '') + ' · ' + how + ' — ' + (st.detail || 'подключено'));
    $id('ytForm').hidden = !open.yt;
    $id('ytKey').placeholder = v.hasKey
      ? 'Ключ сохранён (' + v.keyHint + ') — оставьте пустым, чтобы не менять'
      : 'API-ключ YouTube';
    var b = [];
    if (open.yt) {
      b = [button('Подключить', 'pri', ytSubmit), button('Отмена', '', function () { closeForm('yt'); })];
    } else if (!v.channel) {
      b = [button('Подключить', 'pri', function () { setMode(v.mode === 'apikey' ? 'apikey' : 'nokey'); openForm('yt', 'ytIn', ''); })];
    } else {
      if (st.state === 'error') b.push(button('Повторить', 'pri', function () { run(api.youtubeConnect(v.channel, v.mode, null)); }));
      b.push(button('Изменить', '', function () { setMode(v.mode); openForm('yt', 'ytIn', v.channel); }));
      b.push(button('Выйти', '', function () { run(api.youtubeDisconnect()); }));
    }
    fill(box, b);
  }
  function ytSubmit() {
    var channel = $id('ytIn').value, key = $id('ytKey').value;
    run(api.youtubeConnect(channel, ytMode, ytMode === 'apikey' ? key : null).then(function (v) {
      open.yt = false; $id('ytKey').value = ''; return v;
    }));
  }

  // ---------------- Донаты ----------------
  function renderDonations() {
    var v = view.donations, st = v.status, box = $id('dnBtns');
    $id('dnDot').className = CDOT[st.state];
    $id('dnMsg').textContent = text(st, 'Нужен токен из кабинета ' + v.service + ' (Настройки → Api)',
      v.service + ' · ' + (st.detail || 'токен принят'));
    $id('dnForm').hidden = !open.dn;
    var b = [];
    if (open.dn) {
      b = [button('Подключить', 'pri', dnSubmit), button('Отмена', '', function () { closeForm('dn'); })];
    } else if (!v.hasToken) {
      b = [button('Подключить', 'pri', function () { openForm('dn', 'dnIn', ''); })];
    } else if (st.state !== 'checking') {
      if (st.state === 'error') b.push(button('Новый токен', 'pri', function () { openForm('dn', 'dnIn', ''); }));
      b.push(button('Отключить', '', function () { run(api.donatexDisconnect()); }));
    }
    fill(box, b);
  }
  function dnSubmit() {
    var token = $id('dnIn').value;
    run(api.donatexConnect(token).then(function (v) { open.dn = false; $id('dnIn').value = ''; return v; }));
  }

  // ---------------- MemeAlerts (неофициальный способ) ----------------
  // Токен и ID стримера сюда не приходят: только маска и флаги. Поля ввода после отправки очищаются.
  var MA_NOTE = 'Неофициальный способ, официального пока нет; MemeAlerts может изменить его без предупреждения.';
  var maHelpOpen = false;   // раскрыта ли инструкция «Где это взять?»
  function renderMemealerts() {
    var v = view.memealerts, box = $id('maBtns');
    if (!v) return;
    var st = v.status;
    var lg = v.login || { state: 'idle' };
    // Форма ручного ввода открыта сама, когда автоматически не вышло (или не нашёлся ID): запасной способ всегда под рукой.
    var formOpen = open.ma || lg.state === 'needId' || lg.state === 'manual';
    $id('maDot').className = CDOT[st.state];
    $id('maNote').textContent = v.note || MA_NOTE;
    $id('maMsg').textContent = text(st, 'Нужны токен аккаунта и ID стримера из MemeAlerts',
      v.service + ' · ' + (st.detail || 'токен принят'));
    // Ход входа через сайт: тексты приходят из Rust (в них нет токена и ID).
    var lgBox = $id('maLogin');
    lgBox.hidden = lg.state === 'idle';
    lgBox.textContent = lg.state === 'idle' ? '' : (lg.message || '') + (lg.detail ? ' ' + lg.detail : '');
    $id('maHelp').hidden = !(formOpen && maHelpOpen);
    $id('maForm').hidden = !formOpen;
    $id('maTok').placeholder = v.hasToken ? 'Токен сохранён (' + v.tokenHint + ') — пусто, чтобы не менять' : 'Токен аккаунта MemeAlerts';
    $id('maId').placeholder = v.hasStreamerId ? 'ID сохранён (' + v.streamerIdHint + ') — пусто, чтобы не менять' : 'ID стримера в MemeAlerts';
    var b = [];
    if (lg.state === 'waiting') {
      b = [button('Вставить вручную', '', function () { maManualInstead(); }),
           button('Отмена', '', function () { run(api.memealertsLoginCancel()); })];
    } else if (formOpen) {
      b = [button('Подключить', 'pri', maSubmit),
           button('Где это взять?', '', function () { maHelpOpen = !maHelpOpen; render(); }),
           button('Отмена', '', maCancel)];
    } else if (!v.hasToken) {
      b = [button('Войти через MemeAlerts', 'pri', maLogin), button('Ввести вручную', '', function () { openMa(); })];
    } else if (st.state !== 'checking') {
      if (st.state === 'error') {
        // токен не приняли (401/403) — предлагаем войти заново; остальные ошибки (сеть и т. п.) токен не обесценивают
        if (v.reauth) b.push(button('Войти заново', 'pri', maLogin));
        b.push(button('Изменить', v.reauth ? '' : 'pri', function () { openMa(); }));
      }
      b.push(button('Отключить', '', function () { run(api.memealertsDisconnect()); }));
    }
    fill(box, b);
  }
  function openMa() {
    open.ma = true;
    render();
    $id('maTok').value = ''; $id('maId').value = '';
    $id('maTok').focus();
  }
  function maLogin() { maHelpOpen = false; run(api.memealertsLoginStart()); }
  // «Вставить вручную» во время входа: окно входа закрывается, открывается обычная форма.
  function maManualInstead() {
    run(api.memealertsLoginCancel()).then(function () { openMa(); });
  }
  // «Отмена» в форме: закрывает форму и сбрасывает «нужен ID» / «вставьте вручную» (в Rust ход входа возвращается в «нет»).
  function maCancel() {
    maHelpOpen = false;
    open.ma = false;
    $id('maTok').value = ''; $id('maId').value = '';
    var lg = view && view.memealerts && view.memealerts.login;
    if (lg && lg.state !== 'idle') run(api.memealertsLoginCancel()); else render();
  }
  function maSubmit() {
    var tok = $id('maTok').value, id = $id('maId').value;
    maHelpOpen = false;
    run(api.memealertsConnect(tok, id).then(function (v) { open.ma = false; $id('maTok').value = ''; $id('maId').value = ''; return v; }));
  }

  // ---------------- Индикаторы в «Обзоре», «Состоянии систем» и строке состояния ----------------
  function renderIndicators() {
    var map = { twitch: view.twitch.status, donations: view.donations.status };
    [].slice.call(document.querySelectorAll('[data-cs]')).forEach(function (el) {
      var st = map[el.getAttribute('data-cs')];
      if (!st) return;
      var dot = el.querySelector('.dot');
      if (dot) dot.className = DOT[st.state];
      var label = el.querySelector('.mu');
      if (label) { label.textContent = SHORT[st.state]; return; }
      // строка состояния внизу: «Twitch: подключено»
      if (el.lastChild) el.lastChild.nodeValue = 'Twitch: ' + BAR[st.state];
    });
  }

  // Нижняя строка состояния: «Подключения 4/4», а при проблемах — что именно не работает.
  // Один сбой — «Twitch: ошибка»; несколько — списком «Twitch: ошибка, YouTube: не подключено».
  function renderStatusBar() {
    var el = $id('stConn'), lbl = el && el.querySelector('.stc'), dot = el && el.querySelector('.dot');
    if (!el || !lbl || !dot) return;
    if (!view) return;   // состояние ещё не пришло — оставляем «Подключения: проверка…»
    var rows = STATUS_SERVICES.map(function (s) {
      var st = view[s[0]] && view[s[0]].status;
      return { name: s[1], state: st && st.state ? st.state : 'checking' };
    });
    var ok = rows.filter(function (r) { return r.state === 'ok'; }).length;
    var bad = rows.filter(function (r) { return r.state === 'off' || r.state === 'error'; });
    var text, cls;
    if (!bad.length && ok === rows.length) { cls = 'dot ok'; text = 'Подключения ' + ok + '/' + rows.length; }
    else if (!bad.length) { cls = 'dot'; text = 'Подключения: проверка…'; }
    else { cls = 'dot off'; text = bad.map(function (r) { return r.name + ': ' + ST_LABEL[r.state]; }).join(', '); }
    dot.className = cls; lbl.textContent = text;
    el.title = text; el.setAttribute('aria-label', text);
  }

  // Одна главная (оранжевая) кнопка на странице: открытая форма, иначе первое неподключённое действие.
  // Остальные «Подключить» становятся контурными. Карточку наград (rewards.js) не трогаем.
  function markMain() {
    var btns = [].slice.call(document.querySelectorAll('#conn .card:not(#cRw) button.pri'));
    var formCard = open.tw ? 'cTw' : open.yt ? 'cYt' : open.dn ? 'cDn' : open.ma ? 'cMa' : null;
    var main = formCard ? $id(formCard).querySelector('button.pri') : btns[0];
    btns.forEach(function (b) { if (b !== main) b.classList.remove('pri'); });
  }

  // «Подключено N из 7»: считаем по точкам на карточках; музыка считается подключённой, когда доступна (даже если пауза).
  function countConnected() {
    var n = 0;
    ['twDot', 'taDot', 'ytDot', 'dnDot', 'maDot', 'srvDot'].forEach(function (id) {
      var d = $id(id); if (d && d.classList.contains('ok')) n++;
    });
    var mu = $id('muDot'), mf = $id('muForm');
    if (mu && mf && !mf.hidden && !mu.classList.contains('off')) n++;
    var el = $id('connCount'); if (el) el.textContent = 'Подключено ' + n + ' из 7';
  }

  function render() {
    if (!view) return;
    renderTwitch(); renderTwitchAuth(); renderYoutube(); renderDonations(); renderMemealerts(); renderIndicators(); renderStatusBar();
    markMain(); countConnected();
  }

  // Применяем состояние от Rust; более старое (по номеру rev) отбрасываем.
  function apply(v) {
    if (!v || typeof v.rev !== 'number' || v.rev < rev) return;
    rev = v.rev; view = v;
    render();
  }

  // Режим YouTube и Enter в полях
  $id('ytMode').addEventListener('click', function (e) {
    var m = e.target && e.target.getAttribute && e.target.getAttribute('data-m');
    if (m) setMode(m);
  });
  [['twIn', function () { if (!busy) twSubmit(); }], ['ytIn', function () { if (!busy) ytSubmit(); }],
   ['ytKey', function () { if (!busy) ytSubmit(); }], ['dnIn', function () { if (!busy) dnSubmit(); }],
   ['maTok', function () { if (!busy) maSubmit(); }], ['maId', function () { if (!busy) maSubmit(); }]]
    .forEach(function (p) {
      $id(p[0]).addEventListener('keydown', function (e) { if (e.key === 'Enter') p[1](); });
    });

  // Счётчик следит за точками и формой музыки (их ставят shell.js и music.js) — по событию, без таймеров.
  if (window.MutationObserver) {
    var mo = new MutationObserver(countConnected);
    ['twDot', 'taDot', 'ytDot', 'dnDot', 'maDot', 'srvDot', 'muDot', 'muForm'].forEach(function (id) {
      var el = $id(id); if (el) mo.observe(el, { attributes: true, attributeFilter: ['class', 'hidden'] });
    });
  }
  countConnected();

  // Сначала подписка, потом запрос текущего состояния: ничего не потеряется.
  // Rust не ответил на запрос состояния: вместо вечного «Проверяем…» показываем ошибку и «Повторить»,
  // индикаторы в «Обзоре», «Состоянии систем» и строке состояния переводим в «ошибка» (а не оставляем «проверка»).
  function loadFailed(e) {
    if (view) return;   // состояние уже пришло событием — показывать ошибку незачем
    var msg = 'Не удалось получить состояние подключений.';
    [['twMsg', 'twDot', 'twBtns'], ['taMsg', 'taDot', 'taBtns'], ['ytMsg', 'ytDot', 'ytBtns'], ['dnMsg', 'dnDot', 'dnBtns'], ['maMsg', 'maDot', 'maBtns']]
      .forEach(function (ids) {
        var m = $id(ids[0]), d = $id(ids[1]), b = $id(ids[2]);
        if (m) m.textContent = msg;
        if (d) d.className = CDOT.error;
        if (b) { b.textContent = ''; b.appendChild(button('Повторить', null, load)); }
      });
    [].slice.call(document.querySelectorAll('[data-cs]')).forEach(function (el) {
      var dot = el.querySelector('.dot'); if (dot) dot.className = DOT.error;
      var label = el.querySelector('.mu');
      if (label) label.textContent = SHORT.error;
        else if (el.lastChild) el.lastChild.nodeValue = 'Twitch: ' + BAR.error;
      });
    var c = $id('stConn'), cl = c && c.querySelector('.stc'), cd = c && c.querySelector('.dot');
    if (c && cl && cd) { cd.className = 'dot off'; cl.textContent = 'Подключения: ошибка'; c.title = 'Не удалось получить состояние подключений.'; c.setAttribute('aria-label', cl.textContent); }
    if (e && e.message) console.warn('connections_get:', e.message);
  }
  function load() {
    return api.connectionsGet().then(apply, loadFailed);
  }
  api.onConnections(apply).then(load, loadFailed);
})();
