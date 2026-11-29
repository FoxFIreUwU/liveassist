/* overlay.js — страница оверлея для «Браузерного источника» в OBS.
   Ничего не решает сама: получает от программы по WebSocket сцену (где стоят виджеты и какие у них
   настройки), последние сообщения чата, каждое новое и состояние плеера («что играет»). Рисует их теми же
   wstyle.js, wchat.js, wplayer.js и wgoal.js, что и предпросмотр в окне программы, поэтому картинка в OBS совпадает с ним.
   Адрес: /overlay/<сцена>. Сервер закрылся — страница сама переподключается (паузы 1, 2, 4, 8, 15 с).
   Сейчас в оверлее показываются «Чат», «Плеер», «Цель донатов», «Счётчик зрителей», «Часы», «Свой текст»
   и «Алерты Twitch» (выкупы наград за баллы канала), а также картинки, видео и звуки из сценариев раздела «Баллы» (wmedia.js);
   остальные виджеты появятся в следующих пунктах плана. */
(function () {
  'use strict';
  var SAW = window.SAW, CHAT = SAW && SAW.chat, PLAYER = SAW && SAW.player, GOAL = SAW && SAW.goal, VIEWERS = SAW && SAW.viewers,
    CLOCK = SAW && SAW.clock, TEXT = SAW && SAW.text, ALERT = SAW && SAW.alert, MEDIA = SAW && SAW.media;
  var stage = document.getElementById('stage');
  var match = /^\/overlay\/([a-z0-9-]{1,64})\/?$/.exec(location.pathname);
  if (!CHAT || !PLAYER || !GOAL || !stage || !match) return;
  var slug = match[1];
  // что умеет рисовать оверлей: вид виджета (как в сцене) → его описание и модуль
  var KINDS = { 'Чат': { def: SAW.forKind('Чат'), mod: CHAT }, 'Плеер': { def: SAW.forKind('Плеер'), mod: PLAYER },
    'Цель донатов': { def: SAW.forKind('Цель донатов'), mod: GOAL } };
  if (VIEWERS) KINDS['Счётчик зрителей'] = { def: SAW.forKind('Счётчик зрителей'), mod: VIEWERS };   // зрители Twitch и YouTube (wviewers.js)
  if (CLOCK) KINDS['Часы'] = { def: SAW.forKind('Часы'), mod: CLOCK };   // время компьютера, на котором работает OBS (wclock.js)
  if (TEXT) KINDS['Свой текст'] = { def: SAW.forKind('Свой текст'), mod: TEXT };   // любая надпись стримера (wtext.js)
  if (ALERT) KINDS['Алерты Twitch'] = { def: SAW.forKind('Алерты Twitch'), mod: ALERT };   // алерты за баллы канала (walert.js)
  if (SAW.auction && SAW.wheel) { KINDS['Аукцион'] = { def: SAW.forKind('Аукцион'), mod: SAW.auction }; KINDS['Колесо'] = { def: SAW.forKind('Колесо'), mod: SAW.wheel }; }   // аукцион и колесо фортуны (winter.js)
  var MFRAME = SAW.mframe;
  if (MFRAME && MEDIA) KINDS['Медиа из сценариев'] = { def: SAW.forKind('Медиа из сценариев'), mod: MFRAME };   // рамка для картинок и видео из сценариев (wmframe.js)
  var fx = MEDIA ? MEDIA.create(document.body) : null;   // картинки, видео и звуки из сценариев раздела «Баллы» (wmedia.js)
  var frames = [];            // рамки виджета «Медиа из сценариев»: { el, fit }
  var HISTORY_MAX = 120;      // столько последних сообщений держим для перерисовки

  var scene = null;           // текущая сцена { w, h, layers:[{x,y,w,h,o,c}] } или null
  var sceneKey = '';          // её JSON — чтобы не перестраивать то, что не менялось
  var widgets = [];           // по одному на слой: { el, api, life, kind }
  var music = null;           // последнее состояние плеера или null, пока Windows ничего не сообщила
  var levels = null;          // последние уровни живого визуализатора (16 чисел) или null
  var viewers = null;         // зрители и время эфира обеих площадок или null, пока программа ничего не сообщила
  var inter = null;           // состояние аукциона и колеса от программы или null, пока она ничего не присылала
  var goal = null;            // активная цель сбора (объект из DonateX) или null, если цели нет / ещё не пришла
  var history = [];           // последние сообщения (по порядку прихода)

  function num(v, d) { v = Number(v); return isFinite(v) ? v : d; }
  function okMsg(m) { return !!m && typeof m === 'object' && Array.isArray(m.parts) && typeof m.seq === 'number'; }
  function okScene(s) { return !!s && typeof s === 'object' && num(s.w, 0) > 0 && num(s.h, 0) > 0 && Array.isArray(s.layers); }

  // Сообщения за последние `life` секунд (0 — все): иначе после перезагрузки страницы
  // на экране снова появились бы давно «исчезнувшие» сообщения.
  function recent(life) {
    if (!(life > 0)) return history.slice();
    var from = Date.now() - life * 1000;
    return history.filter(function (m) { return num(m.ts, 0) >= from; });
  }
  function replay() {
    widgets.forEach(function (w) { if (w.kind === 'Чат') w.api.setMessages(recent(w.life)); });
  }

  // Сцена рисуется в натуральном размере (как в настройках), а на экран вписывается масштабом:
  // если источник в OBS другого размера, пропорции и «пиксели» сохраняются.
  function fit() {
    if (!scene) return;
    var k = Math.min(window.innerWidth / scene.w, window.innerHeight / scene.h);
    if (!(k > 0)) k = 1;
    stage.style.transform = Math.abs(k - 1) < 0.001 ? '' : 'scale(' + k + ')';
  }
  window.addEventListener('resize', fit);

  function clearWidgets() {
    widgets.forEach(function (w) { w.api.destroy(); w.el.remove(); });
    widgets = [];
    frames = [];
  }
  function build(next) {
    clearWidgets();
    scene = next;
    if (!scene) { stage.style.display = 'none'; return; }
    stage.style.display = 'block';
    stage.style.width = num(scene.w, 1920) + 'px';
    stage.style.height = num(scene.h, 1080) + 'px';
    scene.layers.forEach(function (l) {
      var el = document.createElement('div');
      el.className = 'layer';
      el.style.left = num(l.x, 0) + '%';
      el.style.top = num(l.y, 0) + '%';
      el.style.width = num(l.w, 0) + '%';
      el.style.height = num(l.h, 0) + '%';
      el.style.opacity = String(num(l.o, 100) / 100);
      stage.appendChild(el);
      var k = KINDS[l.k];
      if (!k) { el.remove(); return; }          // вид, которого оверлей ещё не умеет рисовать
      var values = k.def && k.def.migrate ? k.def.migrate(l.c) : l.c;
      if (k.def && SAW.theme) values = SAW.theme.resolve(k.def, scene.theme, values, l.th);   // общий стиль, поверх — настройки самого виджета
      var api = k.mod.create(el, values, { mode: 'obs' });
      var w = { el: el, api: api, kind: l.k, life: l.k === 'Чат' ? CHAT.compile(values, { mode: 'obs' }).values.life : 0 };
      widgets.push(w);
      if (l.k === 'Медиа из сценариев') {   // wmedia.js рисует показы внутри рамки: место и вид рамки задаёт стример
        var fv = MFRAME.compile(values).values;
        frames.push({ el: api.mount, busy: api.busy, fit: fv.fit, h: fv.hAlign, v: fv.vAlign });
      }
      if (l.k === 'Плеер') { if (music) api.setState(music); if (levels) api.setLevels(levels); }
      if (l.k === 'Цель донатов' && goal) api.setGoal(goal);
      if (l.k === 'Счётчик зрителей' && viewers) api.setViewers(viewers);
      if ((l.k === 'Аукцион' || l.k === 'Колесо') && inter) api.setInter(inter);
    });
    fit();
    replay();
  }
  function applyScene(next, force) {
    var good = okScene(next) ? next : null;
    var key = good ? JSON.stringify(good) : '';
    if (key === sceneKey) { if (force) replay(); return; }
    sceneKey = key;
    build(good);
  }

  // Алерт приходит от программы готовым. Есть виджет «Алерты Twitch» в сцене — показывает он; нет — запасное окно
  // сверху по центру, чтобы выкуп не пропал молча (виджет лучше: его место и вид настраиваются).
  var fallback = null;
  function showAlert(a) {
    if (!ALERT || !a || typeof a !== 'object') return;
    var targets = widgets.filter(function (w) { return w.kind === 'Алерты Twitch'; });
    if (targets.length) { targets.forEach(function (w) { w.api.push(a); }); return; }
    if (!scene) return;
    if (!fallback) {
      var el = document.createElement('div');
      el.className = 'layer';
      el.style.left = '25%'; el.style.top = '3%'; el.style.width = '50%'; el.style.height = '16%';
      stage.appendChild(el);
      var adef = SAW.forKind('Алерты Twitch'), av = adef && SAW.theme ? SAW.theme.resolve(adef, scene.theme, {}, true) : {};   // общий стиль и здесь
      fallback = { el: el, api: ALERT.create(el, av, { mode: 'obs' }) };
    }
    fallback.api.push(a);
  }

  // «Скрыть оверлей» в окне стримера: всё на экране прячется сразу, ссылка и сцена остаются прежними.
  function setHidden(on) { stage.style.visibility = on ? 'hidden' : 'visible'; if (fx) fx.hide(on); }

  function onData(d) {
    if (!d || typeof d !== 'object') return;
    if (d.t === 'hello') {
      tries = 0;
      setHidden(false);   // если оверлей скрыт, программа пришлёт «hidden» сразу следом
      history = Array.isArray(d.messages) ? d.messages.filter(okMsg).slice(-HISTORY_MAX) : [];
      applyScene(d.scene, true);
    } else if (d.t === 'hidden') {
      setHidden(d.v === true);
    } else if (d.t === 'scene') {
      applyScene(d.scene, false);
    } else if (d.t === 'msg') {
      if (!okMsg(d.m)) return;
      history.push(d.m);
      if (history.length > HISTORY_MAX) history.shift();
      widgets.forEach(function (w) { if (w.kind === 'Чат') w.api.push(d.m); });
    } else if (d.t === 'music') {
      // состояние плеера; wplayer.js сам проверяет и очищает всё, что пришло (текст, обложку)
      if (!d.s || typeof d.s !== 'object') return;
      music = d.s;
      widgets.forEach(function (w) { if (w.kind === 'Плеер') w.api.setState(music); });
    } else if (d.t === 'lv') {
      // уровни звука; null — звука нет, столбики возвращаются к простой анимации (wplayer.js всё проверяет сам)
      levels = Array.isArray(d.b) ? d.b : null;
      widgets.forEach(function (w) { if (w.kind === 'Плеер') w.api.setLevels(levels); });
    } else if (d.t === 'alert') {
      showAlert(d.a);
    } else if (d.t === 'fx') {
      if (fx) fx.show(d.a, frames[0] || null);   // wmedia.js сам проверяет адрес и настройки
    } else if (d.t === 'inter') {
      // аукцион и колесо; winter.js сам проверяет и очищает всё, что пришло
      inter = d.s && typeof d.s === 'object' ? d.s : null;
      widgets.forEach(function (w) { if (w.kind === 'Аукцион' || w.kind === 'Колесо') w.api.setInter(inter); });
    } else if (d.t === 'viewers') {
      // зрители и время эфира; wviewers.js сам проверяет и очищает всё, что пришло
      viewers = d.v && typeof d.v === 'object' ? d.v : null;
      widgets.forEach(function (w) { if (w.kind === 'Счётчик зрителей') w.api.setViewers(viewers); });
    } else if (d.t === 'goal') {
      // активная цель: объект или null («цели нет»); wgoal.js сам проверяет и очищает всё, что пришло (название, суммы)
      goal = d.g && typeof d.g === 'object' ? d.g : null;
      widgets.forEach(function (w) { if (w.kind === 'Цель донатов') w.api.setGoal(goal); });
    }
  }

  // ——— Связь с программой ———
  var ws = null, tries = 0, timer = 0, leaving = false;
  function retry() {
    if (leaving) return;
    tries++;
    timer = setTimeout(connect, Math.min(15000, 1000 * Math.pow(2, Math.min(tries - 1, 4))));
  }
  function connect() {
    clearTimeout(timer);
    var url = (location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + '/ws/' + slug + (window.obsstudio ? '?obs=1' : '');   // источник OBS называет себя: звук из сценариев играет он, а не вкладка
    try { ws = new WebSocket(url); } catch (e) { retry(); return; }
    ws.onmessage = function (e) {
      var d;
      try { d = JSON.parse(e.data); } catch (x) { return; }
      onData(d);
    };
    ws.onclose = function () { ws = null; retry(); };
    ws.onerror = function () { /* за ошибкой всегда следует onclose */ };
  }
  window.addEventListener('pagehide', function () {
    leaving = true;
    clearTimeout(timer);
    if (ws) { try { ws.close(); } catch (e) { /* уже закрыт */ } }
  });
  connect();
})();
