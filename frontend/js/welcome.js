/* welcome.js — первая настройка при первом запуске: приветствие → вход в Twitch (или «без входа») → выбор вкладок → предложение экскурсии с лисом.
   Показывается один раз (ключ ffla-setup). Выбранные вкладки хранит ffla-tabs-off; вернуть их можно в «Настройки → Вкладки меню».
   «Настройки → Режим разработчика → Экран первой настройки → Проверить» сбрасывает настройку и перезапускает окно: всё как при самом первом запуске.
   Загружается перед mascot.js: лис не должен перебивать эту настройку своим знакомством (window.__SETUP_PENDING). */
(function () {
  'use strict';
  var SA = window.SA || (window.SA = {});
  var api = SA.api;
  var DONE = 'ffla-setup', OFF = 'ffla-tabs-off';
  var reduce = !!(window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches);
  var say = function (m) { if (typeof flash === 'function') flash(m); };

  // Вкладки, которые можно убрать. «Обзор», «Подключения» и «Настройки» есть всегда; неготовые («Музыка», «Бот») включаются в режиме разработчика.
  var TABS = [
    { id: 'stream', n: 'Окно стримера', d: 'Чат, донаты и музыка в одном окне' },
    { id: 'vr', n: 'VR-виджет', d: 'Чат в шлеме SteamVR' },
    { id: 'overlay', n: 'Оверлей', d: 'Сцены и виджеты для OBS' },
    { id: 'mixer', n: 'Микшер', d: 'Громкость каждого приложения' },
    { id: 'auction', n: 'Аукцион', d: 'Лоты и ставки зрителей' },
    { id: 'wheel', n: 'Колесо фортуны', d: 'Розыгрыши с весами сегментов' },
    { id: 'ptset', n: 'Баллы: награды', d: 'Награды канала Twitch' },
    { id: 'points', n: 'Баллы: ноды', d: 'Что происходит при выкупе' },
    { id: 'memecoins', n: 'Мемкоины', d: 'Награда → мемкоины MemeAlerts' }
  ];
  function $(s, r) { return (r || document).querySelector(s); }
  function el(tag, cls, txt) { var e = document.createElement(tag); if (cls) e.className = cls; if (txt) e.textContent = txt; return e; }
  function store(k, v) { try { localStorage.setItem(k, v); } catch (e) { /* не сохранилось */ } }

  // ---- вкладки меню ----
  function readOff() {
    try { var r = JSON.parse(localStorage.getItem(OFF)); if (Array.isArray(r)) return r.filter(function (x) { return TABS.some(function (t) { return t.id === x; }); }); } catch (e) { /* пусто */ }
    return [];
  }
  function applyTabs(off) {
    TABS.forEach(function (t) { var a = $('#nav a[data-p="' + t.id + '"]'); if (a) a.hidden = off.indexOf(t.id) >= 0; });
    ['ngI', 'ngP'].forEach(function (id) { var g = document.getElementById(id); if (g) g.hidden = !g.querySelector('.gb a:not([hidden])'); });
    var on = $('#nav a.on'), home = $('#nav a[data-p="home"]');
    if (on && on.hidden && home) home.click();   // открытую вкладку убрали: уходим в «Обзор»
  }

  // ---- нужна ли настройка ----
  var pending = false;
  try {
    pending = !window.__SAFE_MODE && !window.__POP_STREAM && localStorage.getItem(DONE) !== '1';
    if (pending && localStorage.getItem('ffla-fox-intro')) { store(DONE, '1'); pending = false; }   // программой уже пользовались до этого экрана
  } catch (e) { pending = false; }
  window.__SETUP_PENDING = pending;
  if (!window.__SAFE_MODE) applyTabs(readOff());

  // ---- экран ----
  var S = null;   // состояние открытого экрана

  function open() {
    if (S || !$('#nav')) return;
    var off = readOff();
    S = { step: 0, off: off, waiting: false, unlisten: null };
    var root = el('div', 'wz');
    root.setAttribute('role', 'dialog'); root.setAttribute('aria-modal', 'true'); root.setAttribute('aria-labelledby', 'wzT');
    root.innerHTML = '<div class="wz-card">' +
      '<img class="wz-fox" alt="" width="120" height="120"><div class="wz-dots" aria-hidden="true"></div>' +
      '<h2 id="wzT"></h2><p class="wz-p"></p><div class="wz-body"></div><div class="wz-btns"></div></div><div class="wz-fx" aria-hidden="true"></div>';
    document.body.appendChild(root);
    S.root = root;
    root.addEventListener('keydown', function (e) {
      if (e.key !== 'Tab') return;   // фокус не уходит за окно
      var f = [].slice.call(root.querySelectorAll('button:not([hidden]):not([disabled])'));
      if (!f.length) return;
      var i = f.indexOf(document.activeElement);
      if (e.shiftKey && i <= 0) { e.preventDefault(); f[f.length - 1].focus(); }
      else if (!e.shiftKey && (i < 0 || i === f.length - 1)) { e.preventDefault(); f[0].focus(); }
    });
    if (api.onConnections) {   // состояние входа в Twitch приходит само
      Promise.resolve(api.onConnections(function (v) { if (S && S.step === 1 && v && v.twitchAuth) twView(v.twitchAuth); }))
        .then(function (u) { if (S) S.unlisten = u; else if (typeof u === 'function') u(); }, function () { /* нет событий */ });
    }
    go(0);
    enter($('.wz-card', root));
  }

  // Появление из заставки: карточка «вылетает» снизу с размытием по вертикали (motion blur), а не просто проявляется
  function enter(card) {
    if (reduce) return;
    var svg = document.getElementById('wz-mbsvg');
    if (!svg) {
      document.body.insertAdjacentHTML('beforeend', '<svg id="wz-mbsvg" width="0" height="0" style="position:absolute" aria-hidden="true"><filter id="wz-mb" x="-20%" y="-60%" width="140%" height="220%"><feGaussianBlur id="wz-mbv" stdDeviation="0 0"/></filter></svg>');
    }
    var f = document.getElementById('wz-mbv'), t0 = performance.now(), D = 680;
    card.classList.remove('wz-in');   // обычное появление не нужно: иначе оно проиграется второй раз, когда motion blur закончится
    card.style.animation = 'none'; card.style.filter = 'url(#wz-mb)';
    (function tick(now) {
      var k = Math.min(1, (now - t0) / D), e = 1 - Math.pow(1 - k, 3), r = 1 - e;
      f.setAttribute('stdDeviation', '0 ' + (26 * r).toFixed(1));
      card.style.transform = 'translateY(' + (90 * r).toFixed(1) + 'px) scaleY(' + (1 + 0.2 * r).toFixed(3) + ')';
      card.style.opacity = Math.min(1, k * 3).toFixed(2);
      if (k < 1) requestAnimationFrame(tick);
      else { card.style.animation = card.style.filter = card.style.transform = card.style.opacity = ''; }
    })(t0);
  }

  var STEPS = [stWelcome, stTwitch, stLook, stTabs, stTour];
  function go(i) { S.step = i; STEPS[i](); }
  function next() { go(S.step + 1); }
  function back() { cancelLogin(); go(S.step - 1); }

  // show: общий вывод шага. btns: [{t, pri, fn, left}]
  function show(o) {
    var r = S.root;
    var img = $('.wz-fox', r);
    img.src = 'assets/mascot/fox-' + (o.face || 'happy') + '.png';
    $('#wzT', r).textContent = o.title;
    $('.wz-p', r).textContent = o.text || '';
    var dots = $('.wz-dots', r); dots.textContent = '';
    STEPS.forEach(function (_, i) { dots.appendChild(el('i', i === S.step ? 'on' : (i < S.step ? 'done' : ''))); });
    var body = $('.wz-body', r); body.textContent = '';
    if (o.body) body.appendChild(o.body);
    var bt = $('.wz-btns', r); bt.textContent = '';
    var first = null;
    (o.btns || []).forEach(function (b) {
      var e = el('button', (b.pri ? 'pri ' : '') + (b.left ? 'wz-back' : ''), b.t);
      e.type = 'button'; e.onclick = b.fn; bt.appendChild(e);
      if (b.pri || !first) first = e;
    });
    var card = $('.wz-card', r); card.classList.remove('wz-in'); void card.offsetWidth; card.classList.add('wz-in');
    if (first) first.focus({ preventScroll: true });
  }

  // 1. приветствие
  function stWelcome() {
    show({
      face: 'happy', title: 'Добро пожаловать в LiveAssist!',
      text: 'Я Лис, помощник FoxFire. За минуту настроим программу под вас: войдём в Twitch, выберем нужные вкладки, а если захотите, я проведу экскурсию. Всё можно поменять позже в «Настройках».',
      btns: [{ t: 'Начать', pri: true, fn: next }, { t: 'Пропустить настройку', fn: function () { finish(false, true); } }]
    });
  }

  // 2. Twitch
  function stTwitch() {
    Promise.resolve(api.connectionsGet()).then(function (v) { if (S && S.step === 1) twView(v && v.twitchAuth); }, function () { if (S && S.step === 1) twView(null); });
  }
  function cancelLogin() {
    if (S.waiting) Promise.resolve(api.twitchLoginCancel()).catch(function () { /* уже отменён */ });
    S.waiting = false;
  }
  function login() {
    twView({ state: 'requesting' });
    Promise.resolve().then(function () { return api.twitchLoginStart(); })
      .then(function (v) { if (S && S.step === 1 && v && v.twitchAuth) twView(v.twitchAuth); },
        function (e) { if (S && S.step === 1) twView({ state: 'error', message: e && e.message ? e.message : '' }); });
  }
  function twView(a) {
    if (!S || S.step !== 1) return;
    var st = a && a.state, skip = function () { cancelLogin(); next(); };
    var nobtn = { t: 'Продолжить без входа', fn: skip }, bk = { t: 'Назад', left: true, fn: back };
    if (st === 'in') {
      if (S.waiting) { S.waiting = false; burst(); }
      show({ face: 'surprised', title: 'Вы в Twitch!', text: 'Вход выполнен' + (a.login ? ' как ' + a.login : '') + '. Награды за баллы и выкупы теперь будут работать.', btns: [bk, { t: 'Дальше', pri: true, fn: next }] });
    } else if (st === 'requesting' || st === 'checking') {
      S.waiting = true;
      show({ face: 'idle', title: 'Связываемся с Twitch…', text: 'Секунду, запрашиваем код для входа.', btns: [nobtn] });
    } else if (st === 'waiting') {
      S.waiting = true;
      var code = el('button', 'wz-code', a.userCode || '…'); code.type = 'button'; code.title = 'Скопировать код';
      code.onclick = function () { if (api.copyText && a.userCode) api.copyText(a.userCode).then(function () { say('Код скопирован'); }, function () { /* не вышло */ }); };
      show({
        face: 'idle', title: 'Подтвердите вход на Twitch', text: 'Нажмите «Открыть Twitch» и введите этот код. Пароль программе не нужен, а окно можно не закрывать.', body: code,
        btns: [{ t: 'Открыть Twitch', pri: true, fn: function () { Promise.resolve(api.twitchLoginOpen()).catch(function (e) { say(e && e.message ? e.message : 'Не удалось открыть Twitch.'); }); } }, nobtn]
      });
    } else if (st === 'error') {
      S.waiting = false;
      show({ face: 'sad', title: 'Не получилось войти', text: (a.message || 'Что-то пошло не так.') + ' Можно повторить или войти позже в «Подключениях».', btns: [bk, { t: 'Повторить', pri: true, fn: login }, nobtn] });
    } else {
      S.waiting = false;
      show({
        face: 'happy', title: 'Подключим Twitch?',
        text: 'После входа заработают награды за баллы канала, выкупы и сценарии. Вход безопасный: пароль мы не видим, вы подтверждаете его на сайте Twitch. Без входа всё остальное тоже работает.',
        btns: [bk, { t: 'Войти через Twitch', pri: true, fn: login }, nobtn]
      });
    }
  }

  // 3. внешний вид: те же плитки и те же функции, что в «Настройки → Внешний вид»; всё применяется сразу
  var PV = { '--bg': '#09070f', '--bg2': '#0d0a16', '--panel': '#131020', '--tx-main': '#f5f3f9', '--mu': '#948fa3', '--ac': '#ff7a1a' };
  function stLook() {
    var A = window.SA || {}, wrap = el('div', 'wz-look');
    var themes = A.themes && A.themes.list ? A.themes.list().filter(function (x) { return x.id !== 'custom'; }) : [];
    var cur = A.getTheme ? A.getTheme() : 'dark';
    function group(title) { var h = el('div', 'wz-h', title); wrap.appendChild(h); }
    if (themes.length && A.setTheme) {
      group('Тема');
      var grid = el('div', 'theme-grid'); grid.setAttribute('role', 'radiogroup'); grid.setAttribute('aria-label', 'Тема интерфейса');
      themes.forEach(function (th) {
        var b = el('button', 'theme-tile'); b.type = 'button'; b.setAttribute('role', 'radio'); b.setAttribute('aria-label', th.name);
        [['--p-bg', '--bg'], ['--p-bg2', '--bg2'], ['--p-panel', '--panel'], ['--p-tx', '--tx-main'], ['--p-mu', '--mu'], ['--p-ac', '--ac']].forEach(function (m) { b.style.setProperty(m[0], (th.vars && th.vars[m[1]]) || PV[m[1]]); });
        b.innerHTML = '<span class="th-pv"><i class="r"></i><i class="m"><b></b><em></em></i></span><span class="th-nm"><span></span><svg class="ck" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.500"/></svg></span>';
        b.querySelector('.th-nm span').textContent = th.name;
        var sync = function () { var on = th.id === cur; b.classList.toggle('on', on); b.setAttribute('aria-checked', on ? 'true' : 'false'); };
        b.onclick = function () { A.setTheme(th.id); cur = th.id; [].forEach.call(grid.children, function (c) { c.classList.remove('on'); c.setAttribute('aria-checked', 'false'); }); sync(); };
        sync(); grid.appendChild(b);
      });
      wrap.appendChild(grid);
    }
    if (A.setStyle) {
      group('Углы');
      var og = el('div', 'opt-grid'); og.setAttribute('role', 'radiogroup'); og.setAttribute('aria-label', 'Углы интерфейса');
      [['strict', 'Строгий', 'Прямые углы'], ['soft', 'Мягкий', 'Скруглённые углы']].forEach(function (o) {
        var b = el('button', 'opt'); b.type = 'button'; b.setAttribute('role', 'radio');
        b.innerHTML = '<span class="opt-pv ' + o[0] + '"><i></i><i></i></span><span class="opt-t"><b></b><em></em></span>';
        b.querySelector('b').textContent = o[1]; b.querySelector('em').textContent = o[2];
        var sync = function () { var on = A.getStyle() === o[0]; b.classList.toggle('on', on); b.setAttribute('aria-checked', on ? 'true' : 'false'); };
        b.onclick = function () { A.setStyle(o[0]); [].forEach.call(og.children, function (c) { c.sync(); }); };
        b.sync = sync; sync(); og.appendChild(b);
      });
      wrap.appendChild(og);
    }
    if (A.setMotion) {
      var lb = el('label', 'wz-sw'), tt = el('span', 'set-t'), cb = document.createElement('input');
      tt.appendChild(el('b', null, 'Анимации')); tt.appendChild(el('span', 'mu', 'Плавные переходы и подсветка. Отключите, если компьютер слабый'));
      cb.type = 'checkbox'; cb.className = 'sw'; cb.checked = A.getMotion() !== 'off';
      cb.onchange = function () { A.setMotion(cb.checked ? 'on' : 'off'); };
      lb.appendChild(tt); lb.appendChild(cb); wrap.appendChild(lb);
    }
    wrap.appendChild(el('p', 'wz-note', 'Свою тему с любыми цветами можно собрать позже в «Настройки → Внешний вид».'));
    show({
      face: 'happy', title: 'Сделаем красиво', text: 'Выберите тему, форму углов и анимации. Всё меняется сразу, а потом это можно поправить в «Настройках».', body: wrap,
      btns: [{ t: 'Назад', left: true, fn: back }, { t: 'Дальше', pri: true, fn: next }]
    });
  }

  // 4. вкладки
  function stTabs() {
    var wrap = el('div'), grid = el('div', 'wz-grid');
    TABS.forEach(function (t) {
      var a = $('#nav a[data-p="' + t.id + '"]'); if (!a) return;
      var b = el('button', 'wz-tab'); b.type = 'button'; b.setAttribute('role', 'switch');
      var ic = a.querySelector('svg'); if (ic) b.appendChild(ic.cloneNode(true));
      var tx = el('span'); tx.appendChild(el('b', null, t.n)); tx.appendChild(el('small', null, t.d)); b.appendChild(tx);
      var sync = function () { var on = S.off.indexOf(t.id) < 0; b.setAttribute('aria-checked', on ? 'true' : 'false'); b.classList.toggle('on', on); };
      b.onclick = function () {
        var i = S.off.indexOf(t.id); if (i < 0) S.off.push(t.id); else S.off.splice(i, 1);
        sync(); applyTabs(S.off); store(OFF, JSON.stringify(S.off));   // меню слева меняется сразу, на глазах
      };
      sync(); grid.appendChild(b);
    });
    wrap.appendChild(grid);
    wrap.appendChild(el('p', 'wz-note', 'Обзор, «Подключения» и «Настройки» остаются всегда. Вернуть убранное можно в «Настройки → Вкладки меню».'));
    show({
      face: 'happy', title: 'Что вам нужно?', text: 'Нажмите на то, что не пригодится, и вкладка пропадёт из меню слева. Это можно изменить в любой момент.', body: wrap,
      btns: [{ t: 'Назад', left: true, fn: back }, { t: 'Дальше', pri: true, fn: next }]
    });
  }

  // 4. экскурсия
  function stTour() {
    show({
      face: 'happy', title: 'Экскурсия по программе?',
      text: 'Я загляну в каждый раздел и коротко расскажу, что там и зачем. Это пара минут, и прервать можно в любой момент. Экскурсия всегда ждёт в меню «Спросить», если нажать на меня.',
      btns: [{ t: 'Назад', left: true, fn: back }, { t: 'Позже', fn: function () { finish(false); } }, { t: 'Показать программу', pri: true, fn: function () { finish(true); } }]
    });
  }

  // ---- конец ----
  function finish(tour, skipped) {
    if (!S) return;
    var s = S; S = null;
    if (s.waiting) Promise.resolve(api.twitchLoginCancel()).catch(function () { /* уже отменён */ });
    if (typeof s.unlisten === 'function') s.unlisten();
    store(DONE, '1'); window.__SETUP_PENDING = false;
    s.root.classList.add('is-leaving');
    window.setTimeout(function () {
      if (s.root.parentNode) s.root.parentNode.removeChild(s.root);
      var f = SA.fox;
      if (!f) return;
      if (tour) f.tour(); else if (skipped) f.mark(); else f.hello();
    }, reduce ? 30 : 380);
  }

  // Конфетти из пикселей: на приветствии и когда вход в Twitch удался
  function burst() {
    if (reduce || !S) return;
    var fx = $('.wz-fx', S.root), cols = ['var(--ac)', 'var(--am)', 'var(--ok)', 'var(--warn)'];
    fx.textContent = '';
    for (var i = 0; i < 28; i++) {
      var p = document.createElement('i');
      p.style.cssText = 'left:' + (Math.random() * 100) + '%;background:' + cols[i % 4] + ';animation-delay:' + (Math.random() * 0.4) + 's;animation-duration:' + (1.8 + Math.random() * 1.2) + 's;--dx:' + Math.round((Math.random() - 0.5) * 180) + 'px';
      fx.appendChild(p);
    }
    window.setTimeout(function () { fx.textContent = ''; }, 3400);
  }

  // ---- «Настройки → Вкладки меню» ----
  function paintSettings() {
    var box = document.getElementById('tabsCfg'); if (!box) return;
    box.textContent = '';
    var off = readOff();
    TABS.forEach(function (t) {
      var lb = el('label', 'set-row'), tt = el('span', 'set-t'), cb = document.createElement('input');
      tt.appendChild(el('b', null, t.n)); tt.appendChild(el('span', 'mu', t.d));
      cb.type = 'checkbox'; cb.className = 'sw'; cb.checked = off.indexOf(t.id) < 0;
      cb.setAttribute('aria-label', 'Показывать вкладку «' + t.n + '» в меню');
      cb.onchange = function () {
        var cur = readOff(), i = cur.indexOf(t.id);
        if (cb.checked && i >= 0) cur.splice(i, 1); else if (!cb.checked && i < 0) cur.push(t.id);
        store(OFF, JSON.stringify(cur)); applyTabs(cur);
      };
      lb.appendChild(tt); lb.appendChild(cb); box.appendChild(lb);
    });
  }
  paintSettings();

  // Кнопка проверки в режиме разработчика
  var test = document.getElementById('welcomeReplay');
  if (test) test.addEventListener('click', function () {   // полный прогон: как после чистой установки
    ['ffla-setup', 'ffla-tabs-off', 'ffla-fox-intro'].forEach(function (k) { try { localStorage.removeItem(k); } catch (e) { /* нет доступа */ } });
    location.reload();
  });

  SA.welcome = { open: open };

  // Первый запуск: как только заставка начала уходить (запас 20 с), карточка вылетает ей навстречу
  if (pending) {
    var t0 = Date.now();
    var start = function () {
      (function poll() {
        var f = document.getElementById('liveassist-splash-frame');
        var gone = !f || !document.body.contains(f) || f.classList.contains('is-leaving') || f.classList.contains('is-done') || getComputedStyle(f).opacity === '0' || getComputedStyle(f).display === 'none';
        if (gone || Date.now() - t0 > 20000) open();
        else window.setTimeout(poll, 50);
      })();
    };
    if (document.readyState === 'complete') start(); else window.addEventListener('load', start, { once: true });
  }
})();
