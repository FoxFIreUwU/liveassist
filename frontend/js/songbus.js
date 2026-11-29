/* songbus.js — единое состояние музыкального плеера (заказы) для всех блоков и окон.
   Источник правды — Rust (`songreq`): очередь, настоящие название/заказчик/длительность и то, что сообщает плеер
   (пауза, позиция). Окно только подписывается и рисует. Блоки «Музыка», «Обзор» и «Окно стримера» (в том числе
   вынесенное в отдельное окно) берут данные отсюда и управляют через те же команды, поэтому всегда показывают одно и то же.
   SA.mq: get(), pos(), isPaused(), onChange(cb) → отписка, toggle(), skip(), removeNow(), clear(), volume(n).
   Позиция между сообщениями плеера считается по часам окна, пока трек играет: таймеров «для вида» тут нет. */
(function () {
  'use strict';
  var SA = window.SA; if (!SA || !SA.api) return;
  var api = SA.api, st = { now: null, queue: [], rules: {}, playback: null, meta: {}, volume: 70 }, recvAt = Date.now(), subs = [], timer = 0, controlHandler = null, volT = 0;

  function say(m) { if (typeof window.flash === 'function') window.flash(m); }
  function fail(e) { say(e && e.message ? e.message : String(e || 'Не получилось')); }
  function playing() { var p = st.now && st.playback; return !!p && (p.status === 'playing' || p.status === 'buffering'); }
  function fire() {
    subs.slice().forEach(function (f) { try { f(st); } catch (_) { /* один блок не должен ломать остальные */ } });
    var need = playing() && subs.length > 0;
    if (need && !timer) { timer = setInterval(function () { if (!playing()) { clearInterval(timer); timer = 0; } else fire(); }, 500); if (timer && timer.unref) timer.unref(); }
    if (!need && timer) { clearInterval(timer); timer = 0; }
  }
  function apply(next) {
    if (!next || typeof next !== 'object') return;
    st = { now: next.now || null, queue: Array.isArray(next.queue) ? next.queue : [], rules: next.rules || {}, playback: next.playback || null, meta: st.meta || {}, volume: typeof next.volume === 'number' ? next.volume : st.volume };
    recvAt = Date.now(); fire();
  }
  function onPlayback(p) {
    if (!p || !st.now || p.trackId !== st.now.id) return;
    st.playback = p; recvAt = Date.now(); fire();
  }
  function act(promise) { return promise.then(function (s) { apply(s); return s; }).catch(fail); }

  SA.mq = {
    get: function () { return st; },
    // позиция трека, мс: данные плеера плюс время, прошедшее с его последнего сообщения (только пока играет)
    pos: function () {
      var p = st.playback; if (!st.now || !p) return 0;
      var v = p.posMs + (playing() ? Date.now() - recvAt : 0);
      return p.durMs > 0 ? Math.min(v, p.durMs) : v;
    },
    dur: function () { return st.now && st.playback ? st.playback.durMs : 0; },
    isPaused: function () { return !!st.now && !playing(); },
    onChange: function (cb) { subs.push(cb); try { cb(st); } catch (_) {} return function () { subs = subs.filter(function (f) { return f !== cb; }); }; },
     toggle: function () {
       if (!st.now) { say('Очередь пуста: играть нечего.'); return; }
       var action = playing() ? 'pause' : 'play';
       if (controlHandler) { try { controlHandler({ action: action }); } catch (e) { fail(e); } return; }
       api.songreqControl('toggle').catch(fail);
     },
     setMeta: function (videoId, meta) {
       if (!videoId || !meta) return;
       st.meta[videoId] = meta;
       if (st.now && st.now.videoId === videoId) {
         if (meta.title && (!st.now.title || st.now.title.indexOf('Видео YouTube ') === 0)) st.now.title = meta.title;
         if (meta.channel && !st.now.author) st.now.author = meta.channel;
       }
       fire();
     },
     controlOwner: function (fn) { controlHandler = fn; },
    skip: function () { if (!st.now) { say('Очередь пуста: пропускать нечего.'); return; } act(api.songreqSkip()); },
    removeNow: function () { if (!st.now) { say('Сейчас ничего не играет.'); return; } act(api.songreqRemove(st.now.id)); },
    clear: function () { if (!st.queue.length) { say('Очередь уже пуста.'); return; } act(api.songreqClear()); },
    getVolume: function () { return st.volume; },
    // save=true — значение ещё и запоминается на диске (отпустили ползунок); пока тянут — шлём не чаще раза в 80 мс
    volume: function (n, save) {
      n = Math.max(0, Math.min(100, Math.round(+n || 0))); st.volume = n;
      var send = function () { volT = 0; api.songreqControl(save ? 'volume_save' : 'volume', n).catch(function () {}); };
      if (save) { if (volT) { clearTimeout(volT); volT = 0; } send(); } else if (!volT) volT = setTimeout(send, 80);
    },
    apply: apply
  };

  if (!api.inApp) return;
  api.onSongreq(apply).catch(function () {});
  api.onSongreqPlayback(onPlayback).catch(function () {});
  // громкость, изменённая в любом окне, обновляет ползунки во всех остальных
  api.onSongreqControl(function (c) { if (c && c.action === 'volume' && typeof c.value === 'number' && c.value !== st.volume) { st.volume = c.value; fire(); } }).catch(function () {});
  api.songreqGet().then(apply).catch(function () {});
})();
