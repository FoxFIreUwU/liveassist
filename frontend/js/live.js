/* live.js — живые числа эфира в главном окне: «Зрители» в блоке «Счётчики» и время эфира в шапке.
   Данные приходят от Rust (команда live_stats_get при открытии, событие live-stats при изменении):
   { twitch:{live,viewers,since}, youtube:{live,viewers,since} }. Опросов здесь нет.
   Секундомер времени эфира тикает раз в секунду только пока идёт эфир и окно видно.
   Площадки выбираются кнопкой рядом с подписью: Вместе / Twitch / YouTube / Раздельно (выбор запоминается). */
(function () {
  'use strict';
  var SA = window.SA || (window.SA = {}), api = SA.api || window.api;
  var MODES = [['both', 'Вместе'], ['twitch', 'Twitch'], ['youtube', 'YouTube'], ['split', 'Раздельно']];
  var KEY = 'sa.live.src';
  var snap = null, timer = 0, seen = { twitch: 0, youtube: 0 };
  var prefs = { v: 'both', t: 'both' };
  try { var p = JSON.parse(localStorage.getItem(KEY) || '{}'); if (p.v && MODES.some(function (m) { return m[0] === p.v; })) prefs.v = p.v; if (p.t && MODES.some(function (m) { return m[0] === p.t; })) prefs.t = p.t; } catch (e) { /* нет хранилища — остаются значения по умолчанию */ }
  function save() { try { localStorage.setItem(KEY, JSON.stringify(prefs)); } catch (e) { /* не страшно */ } }
  function $(id) { return document.getElementById(id); }
  function pad(n) { return (n < 10 ? '0' : '') + n; }
  function hms(ms) {
    var s = Math.max(0, Math.floor(ms / 1000));
    return pad(Math.floor(s / 3600)) + ':' + pad(Math.floor(s / 60) % 60) + ':' + pad(s % 60);
  }
  function name(id) { return id === 'twitch' ? 'Twitch' : 'YouTube'; }
  function sides(mode) { return mode === 'twitch' ? ['twitch'] : mode === 'youtube' ? ['youtube'] : ['twitch', 'youtube']; }
  function liveSides(mode) { return snap ? sides(mode).filter(function (id) { return snap[id] && snap[id].live; }) : []; }
  function startOf(id) { var s = snap[id]; return s.since || seen[id] || Date.now(); }

  function modeBtn(host, id, which, title) {
    var b = $(id);
    if (!b) {
      b = document.createElement('button');
      b.id = id; b.type = 'button'; b.className = 'srcb'; b.title = title;
      b.onclick = function () {
        var i = 0; MODES.forEach(function (m, k) { if (m[0] === prefs[which]) i = k; });
        prefs[which] = MODES[(i + 1) % MODES.length][0]; save(); render();
      };
      host.appendChild(b);
    }
    b.textContent = MODES.filter(function (m) { return m[0] === prefs[which]; })[0][1];
  }

  function renderViewers() {
    var out = $('lvw'), lbl = $('vwl');
    if (!out || !lbl) return;
    modeBtn(lbl.parentNode, 'vws', 'v', 'Какие площадки считать: вместе, Twitch, YouTube или раздельно');
    var W = SAW.viewers, text = '—', tip = 'Эфира нет';
    if (W) {
      var m = W.model(snap && W.sanitizeViewers(snap), { src: prefs.v, unk: '—', sep: 'space', compact: false, splitOff: true, showTotal: false, showBreak: false });
      if (m.live) text = m.cells.map(function (c) { return c.text; }).join(' / ');
      else if (prefs.v === 'split') text = '— / —';
      tip = m.live ? (prefs.v === 'split' ? m.cells.map(function (c) { return c.plat + ' ' + c.text; }).join(', ') : 'Зрителей сейчас') : tip;
    }
    out.textContent = text; out.title = tip;
    // Подпись под числом: по площадкам. Точка у подписи горит, пока идёт эфир на выбранных площадках.
    var sub = $('lvs'), dot = $('vdot'), on = liveSides(prefs.v);
    if (sub) {
      sub.textContent = on.length
        ? on.map(function (id) { var v = snap[id].viewers; return name(id) + ' ' + (typeof v === 'number' ? v : '—'); }).join(' · ')
        : 'Эфира нет';
    }
    if (dot) dot.classList.toggle('on', on.length > 0);
  }

  function renderTime() {
    var chip = $('livechip'), lab = $('ltl'), t = $('lt');
    if (!chip || !lab || !t) return;
    modeBtn(chip, 'lts', 't', 'Время эфира: вместе (с самого раннего), Twitch, YouTube или раздельно');
    var ids = liveSides(prefs.t), now = Date.now();
    ids.forEach(function (id) { if (!seen[id]) seen[id] = now; });
    sides('both').forEach(function (id) { if (ids.indexOf(id) < 0 && !(snap && snap[id] && snap[id].live)) seen[id] = 0; });
    chip.classList.toggle('idle', !ids.length);
    if (!ids.length) { lab.textContent = 'Эфира нет'; t.hidden = true; t.textContent = ''; return; }
    lab.textContent = 'В эфире'; t.hidden = false;
    if (prefs.t === 'split') {
      t.textContent = sides('both').map(function (id) { return snap[id].live ? hms(now - startOf(id)) : '—'; }).join(' / ');
      t.title = 'Twitch / YouTube';
    } else {
      t.textContent = hms(now - Math.min.apply(null, ids.map(startOf)));
      t.title = prefs.t === 'both' ? 'С начала самого раннего из эфиров' : name(prefs.t);
    }
  }

  function tick() {
    var need = !document.hidden && (liveSides(prefs.t).length > 0);
    if (need && !timer) timer = setInterval(renderTime, 1000);
    if (!need && timer) { clearInterval(timer); timer = 0; }
  }
  function render() { renderViewers(); renderTime(); tick(); }
  function set(s) { snap = s && typeof s === 'object' ? s : null; render(); }

  SA.live = { get: function () { return snap; }, set: set };
  document.addEventListener('visibilitychange', render);
  render();
  if (api && api.liveStats) {
    api.liveStats().then(set, function () { /* нет приложения или данных — остаётся «эфира нет» */ });
    if (api.onLiveStats) api.onLiveStats(function (e) { set(e && e.payload !== undefined ? e.payload : e); });
  }
})();
