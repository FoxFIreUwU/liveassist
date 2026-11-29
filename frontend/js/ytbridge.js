/* ytbridge.js — встроенный плеер YouTube в изолированной рамке и разговор с ним через postMessage.
   Единственное место, где интерфейс говорит с YouTube. Ничего не загружает с чужих адресов как скрипт: только рамка (iframe) на youtube-nocookie.com.
   Защита: рамка с sandbox (без перехода по ссылкам и без всплывающих окон), адрес строится ТОЛЬКО из проверенного номера видео (11 знаков),
   сообщения принимаются только от этой рамки и этого адреса, а всё принятое проверяется по типам. Рамка не видит ни Tauri, ни страницу программы.
   Протокол сообщений тот же, что у официального iframe_api (команды `playVideo`, `seekTo` и т.д.); на живом YouTube из этой среды не проверялся.
   Событий YouTube достаточно: таймеров нет. */
(function () {
  'use strict';
  var ORIGIN = 'https://www.youtube-nocookie.com';
  var ID_RE = /^[\w-]{11}$/;
  var ERR = {
    2: 'некорректная ссылка', 5: 'ошибка плеера', 100: 'видео удалено или закрыто',
    101: 'владелец запретил встраивание', 150: 'владелец запретил встраивание', 153: 'YouTube не принял источник запроса (ошибка 153)'
  };

  function str(v, max) {
    if (typeof v !== 'string') return null;
    var t = v.replace(/[\u0000-\u001f\u007f]/g, '').trim();
    return t ? t.slice(0, max) : null;
  }

  // host — элемент, куда ставится рамка; h — обработчики: onReady, onState(n), onTime(cur, dur), onMeta(title, author), onEnded, onError(code, text)
  function create(host, h) {
    var frame = document.createElement('iframe');
    frame.className = 'mo-yt-frame';
    frame.setAttribute('sandbox', 'allow-scripts allow-same-origin allow-presentation');
    frame.setAttribute('allow', 'autoplay; encrypted-media');
    frame.setAttribute('referrerpolicy', 'strict-origin-when-cross-origin');
    frame.setAttribute('title', 'Видео YouTube');
    frame.setAttribute('tabindex', '-1');
    host.appendChild(frame);
    var cur = null, last = null, errored = false, sent = [];

    function post(obj) {
      obj.id = 'ytb'; obj.channel = 'widget';
      sent.push(obj); if (sent.length > 30) sent.shift();
      try { frame.contentWindow.postMessage(JSON.stringify(obj), ORIGIN); } catch (e) { /* рамка ещё не готова */ }
    }
    function cmd(func, args) { if (cur) post({ event: 'command', func: func, args: args || [] }); }
    function state(n) {
      if (!isFinite(n) || n === last) return;
      last = n; if (h.onState) h.onState(n);
      if (n === 0 && h.onEnded) h.onEnded();
    }

    frame.addEventListener('load', function () { if (cur) post({ event: 'listening' }); });

    window.addEventListener('message', function (e) {
      if (!cur || e.origin !== ORIGIN || e.source !== frame.contentWindow) return;
      var d = e.data;
      if (typeof d === 'string') { try { d = JSON.parse(d); } catch (x) { return; } }
      if (!d || typeof d !== 'object') return;
      var info = d.info;
      if (d.event === 'onReady') { if (h.onReady) h.onReady(); return; }
      if (d.event === 'onStateChange') { state(Number(info)); return; }
      if (d.event === 'onError') {
        if (errored) return; errored = true;
        var code = Number(info); if (h.onError) h.onError(code, ERR[code] || 'ошибка плеера ' + code);
        return;
      }
      if ((d.event === 'infoDelivery' || d.event === 'initialDelivery') && info && typeof info === 'object') {
        if (typeof info.playerState === 'number') state(info.playerState);
        // название и канал отдаём РАНЬШЕ времени: по первой длительности плеер сообщает Rust, и название к этому моменту уже нужно
        var vd = info.videoData;
        if (vd && typeof vd === 'object' && h.onMeta) { var ti = str(vd.title, 150), au = str(vd.author, 80); if (ti || au) h.onMeta(ti, au); }
        var t = typeof info.currentTime === 'number' && isFinite(info.currentTime) && info.currentTime >= 0 ? info.currentTime : null;
        var du = typeof info.duration === 'number' && isFinite(info.duration) && info.duration > 0 ? info.duration : null;
        if ((t !== null || du !== null) && h.onTime) h.onTime(t, du);
      }
    });

    return {
      // Загружает видео по номеру. autoplay=false — трек встанет на паузу и ждёт нажатия.
      load: function (videoId, autoplay) {
        if (typeof videoId !== 'string' || !ID_RE.test(videoId)) return false;
        cur = videoId; last = null; errored = false;
        frame.src = ORIGIN + '/embed/' + videoId + '?enablejsapi=1&autoplay=' + (autoplay ? 1 : 0) +
          '&controls=0&disablekb=1&fs=0&iv_load_policy=3&modestbranding=1&playsinline=1&rel=0&origin=' + encodeURIComponent(location.origin);
        return true;
      },
      unload: function () { cur = null; last = null; frame.src = 'about:blank'; },
      play: function () { cmd('playVideo'); },
      pause: function () { cmd('pauseVideo'); },
      seek: function (sec) { if (isFinite(sec) && sec >= 0) cmd('seekTo', [sec, true]); },
      volume: function (n) { if (isFinite(n)) cmd('setVolume', [Math.max(0, Math.min(100, Math.round(n)))]); },
      mute: function (on) { cmd(on ? 'mute' : 'unMute'); },
      current: function () { return cur; },
      frame: frame,
      sent: sent   // последние отправленные сообщения (для проверки)
    };
  }

  window.YTB = { create: create };
})();
