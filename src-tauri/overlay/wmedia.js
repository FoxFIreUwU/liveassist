/* wmedia.js — показ картинок, GIF, видео и звуков из сценариев раздела «Баллы» (ноды «Медиа в оверлее» и «Звук»).
   Получает от программы готовое описание { k:'media'|'sound', src, … } и ничего не решает сама: когда показывать,
   решает сценарий в Rust. Адрес файла — только https:// или /flow-media/<код> (файлы с диска отдаёт сама программа);
   всё остальное отбрасывается. Картинка и видео рисуются поверх сцены в рамке «размер % от кадра», прижатой к
   нужному углу; без тяжёлых эффектов (только прозрачность). Одновременно живёт не больше MAX_VIS показов и MAX_SND звуков.
   ОБЩАЯ ОЧЕРЕДЬ: показы и звуки одного запуска сценария (поле run) идут вместе, а запуски разных сценариев и выкупов —
   строго по одному: следующий начинается, когда закончился предыдущий. Очередь ограничена (MAX_QUEUE), «Скрыть оверлей» её очищает. */
(function () {
  'use strict';
  var SAW = window.SAW = window.SAW || {};
  var MAX_VIS = 6, MAX_SND = 6, MAX_QUEUE = 30, FADE = 300;
  var KINDS = { image: 1, gif: 1, video: 1 };
  var POS = { c: 1, tl: 1, tr: 1, bl: 1, br: 1, w: 1 };   // w — в рамке виджета «Медиа из сценариев»

  function num(v, d, lo, hi) { v = Number(v); if (!isFinite(v)) v = d; return Math.max(lo, Math.min(hi, v)); }
  function srcOk(s) {
    return typeof s === 'string' && s.length <= 400 && /^(https:\/\/[^\s"'<>]+|\/flow-media\/[a-z0-9]{1,12})$/i.test(s);
  }
  // Приводит присланное к допустимому виду или возвращает null
  function clean(a) {
    if (!a || typeof a !== 'object' || !srcOk(a.src)) return null;
    var run = typeof a.run === 'number' && isFinite(a.run) ? a.run : null;   // номер запуска сценария (без него показ — сам по себе)
    if (a.k === 'sound') return { k: 'sound', src: a.src, vol: num(a.vol, 80, 0, 100), sec: num(a.sec, 0, 0, 120), run: run };
    if (a.k !== 'media' || !KINDS[a.kind]) return null;
    return { k: 'media', kind: a.kind, src: a.src, sec: num(a.sec, 0, 0, 120), size: num(a.size, 50, 10, 100),
      vol: num(a.vol, 80, 0, 100), pos: POS[a.pos] ? a.pos : 'c', run: run };
  }

  function create(root) {
    var box = document.createElement('div');
    box.style.cssText = 'position:fixed;left:0;top:0;width:100%;height:100%;pointer-events:none;overflow:hidden;z-index:5';
    root.appendChild(box);
    var vis = [], snd = [], dead = false;
    var queue = [];     // ждут своей очереди: показы и звуки других запусков
    var slot = null;    // кто сейчас «на экране»: { run, n } — n = сколько показов и звуков этого запуска ещё живы

    // Один показ или звук закончился (ровно один раз): когда закончились все — слово следующему в очереди
    function release(s) {
      if (!s) return;
      s.n--;
      if (slot === s && s.n <= 0) { slot = null; pump(); }
    }
    function start(a, s) { if (a.k === 'sound') playSound(a, s); else showMedia(a, s, a.frame); }
    function submit(a) {
      if (!slot) { slot = { run: a.run, n: 1 }; start(a, slot); return; }
      if (a.run !== null && a.run === slot.run) { slot.n++; start(a, slot); return; }   // тот же запуск: картинка и звук вместе
      if (queue.length >= MAX_QUEUE) queue.shift();                                       // старые не нужны: они уже опоздали
      queue.push(a);
    }
    function pump() {
      if (dead || slot || !queue.length) return;
      var batch = [queue.shift()];
      if (batch[0].run !== null) {
        for (var i = 0; i < queue.length;) { if (queue[i].run === batch[0].run) batch.push(queue.splice(i, 1)[0]); else i++; }
      }
      var s = slot = { run: batch[0].run, n: batch.length };
      batch.forEach(function (a) { start(a, s); });
    }

    function drop(item) {
      var i = vis.indexOf(item);
      if (i < 0) return;
      vis.splice(i, 1);
      clearTimeout(item.t);
      if (item.frame && item.frame.busy) item.frame.busy(-1);   // рамка уходит вместе с показом
      item.el.style.opacity = '0';
      setTimeout(function () {
        var m = item.el.querySelector('video'); if (m) { try { m.pause(); m.removeAttribute('src'); m.load(); } catch (e) { /* уже убран */ } }
        item.el.remove();
        release(item.slot);
      }, FADE + 50);
    }

    // frame — { el, fit } виджета «Медиа из сценариев»: показ заполняет рамку целиком (место и размер задаёт стример на сцене)
    function showMedia(a, sl, frame) {
      var el = document.createElement('div'), m, s = a.size, edge = '2%';
      if (frame) { s = 100; a = Object.assign({}, a, { pos: 'c' }); }   // размер и место задаёт рамка
      el.style.cssText = 'position:absolute;opacity:0;transition:opacity ' + FADE + 'ms ease;width:' + s + '%;height:' + s + '%';
      var fitCss = frame && frame.fit === 'cover' ? 'cover' : 'contain';
      var h = a.pos.charAt(0) === 'c' ? 'c' : a.pos.charAt(1), v = a.pos === 'c' ? 'c' : a.pos.charAt(0);
      el.style[h === 'l' ? 'left' : h === 'r' ? 'right' : 'left'] = h === 'c' ? (100 - s) / 2 + '%' : edge;
      el.style[v === 't' ? 'top' : v === 'b' ? 'bottom' : 'top'] = v === 'c' ? (100 - s) / 2 + '%' : edge;
      var item = { el: el, t: 0, slot: sl, frame: frame || null };
      if (frame && frame.busy) frame.busy(1);   // рамка проявляется, пока в ней что-то показывается
      if (a.kind === 'video') {
        m = document.createElement('video');
        m.playsInline = true; m.loop = false; m.preload = 'auto';
        m.volume = a.vol / 100; m.muted = a.vol === 0;
        m.addEventListener('ended', function () { drop(item); });
        m.addEventListener('error', function () { drop(item); });
        // файл не открылся за 15 секунд — не держим пустой показ
        var lt = setTimeout(function () { drop(item); }, 15000);
        m.addEventListener('loadedmetadata', function () { clearTimeout(lt); });
        m.src = a.src;
        var go = m.play();
        // браузер без разрешения на звук: показываем хотя бы без звука (в OBS разрешение есть)
        if (go && go.catch) go.catch(function () { m.muted = true; var r = m.play(); if (r && r.catch) r.catch(function () { drop(item); }); });
      } else {
        m = document.createElement('img');
        m.alt = '';
        m.addEventListener('error', function () { drop(item); });
        m.src = a.src;
      }
      // картинка внутри рамки прижимается к тому же краю, что и рамка
      var oh = frame ? (frame.h || 'center') : (h === 'l' ? 'left' : h === 'r' ? 'right' : 'center');
      var ov = frame ? (frame.v || 'center') : (v === 't' ? 'top' : v === 'b' ? 'bottom' : 'center');
      m.style.cssText = 'width:100%;height:100%;object-fit:' + fitCss + ';object-position:' + oh + ' ' + ov;
      el.appendChild(m);
      (frame ? frame.el : box).appendChild(el);
      vis.push(item);
      if (vis.length > MAX_VIS) drop(vis[0]);
      requestAnimationFrame(function () { el.style.opacity = '1'; });
      // Сколько держать: задано вручную — столько; иначе видео идёт до конца (событие ended, запасной предел 10 минут), картинка и GIF — 6 с
      var lim = a.sec > 0 ? a.sec : (a.kind === 'video' ? 600 : 6);
      item.t = setTimeout(function () { drop(item); }, lim * 1000);
    }

    function playSound(a, s) {
      var au;
      try { au = new Audio(a.src); } catch (e) { release(s); return; }
      au.volume = a.vol / 100;
      var item = { au: au, t: 0, end: null };
      function end() {
        if (item.end === true) return;   // закончился уже: слот освобождаем один раз
        item.end = true;
        clearTimeout(item.t);
        var i = snd.indexOf(item); if (i >= 0) snd.splice(i, 1);
        try { au.pause(); } catch (e) { /* уже остановлен */ }
        release(s);
      }
      item.stop = end;
      au.addEventListener('ended', end);
      au.addEventListener('error', end);
      snd.push(item);
      if (snd.length > MAX_SND) snd[0].stop();
      item.t = setTimeout(end, (a.sec > 0 ? a.sec : 120) * 1000);   // сам заканчивается по длине файла; вручную можно оборвать раньше, дольше двух минут не держим
      var p = au.play();
      if (p && p.catch) p.catch(end);
    }

    return {
      // frame — рамка виджета (или null): берётся только для показов с pos = 'w'
      show: function (raw, frame) {
        var a = clean(raw);
        if (!a || dead) return;
        // «В рамке виджета» (и «По центру», если рамка в сцене есть): показ идёт в рамку; рамки нет — по центру
        if (a.k === 'media' && a.pos === 'w') { if (frame && frame.el) a.frame = frame; else a.pos = 'c'; }
        submit(a);
      },
      // «Скрыть оверлей»: показы прячутся, звуки глохнут
      hide: function (on) {
        box.style.visibility = on ? 'hidden' : 'visible';
        if (on) { queue.length = 0; snd.slice().forEach(function (s) { s.stop(); }); }   // всё, что ждало очереди, пропадает; звуки глохнут
      },
      destroy: function () { dead = true; queue.length = 0; vis.slice().forEach(drop); snd.slice().forEach(function (s) { s.stop(); }); box.remove(); }
    };
  }

  SAW.media = { create: create, clean: clean };
})();
