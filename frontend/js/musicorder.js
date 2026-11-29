/* Заказ музыки: настоящая очередь Rust + поиск YouTube без Data API key + YouTube IFrame Player. */
(function () {
  'use strict';
  var $ = function (id) { return document.getElementById(id); };
  if (!$('moList') || !window.SA || !SA.api) return;

  var api = SA.api, state = { now: null, queue: [], rules: {} };
  var player = null, playerId = null, ytReady = false, ytLoading = false;
  // Воспроизводит только основное окно: вынесенное «Окно стримера» (pop-stream) та же страница, и второй плеер дал бы двойной звук.
  var owner = !window.__POP_STREAM, beatTimer = 0, pauseBtn = null, pendingControl = null;
  var searchMeta = Object.create(null), resolving = Object.create(null), infoLoading = Object.create(null), clearArmed = false;
  var VIEWS = {
    proj: 'Большое окно на сцене: встроенное видео YouTube и название трека.',
    mini: 'Небольшая плашка с названием трека. Само воспроизведение остаётся в плеере.',
    snd: 'Видео можно свернуть в OBS, звук продолжит идти из встроенного плеера.'
  };

  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  function hint(text, error) {
    var h = $('moHint'); h.textContent = text;
    if (error) h.setAttribute('data-s', 'err'); else h.removeAttribute('data-s');
  }
  function status(title, text, error) {
    $('moStatusTitle').textContent = title;
    $('moStatusText').textContent = text || '';
    $('moStatus').setAttribute('data-s', error ? 'err' : 'ok');
  }
  function fmt(n) {
    n = Math.max(0, Number(n) || 0);
    return Math.floor(n / 60) + ':' + ('0' + (Math.floor(n) % 60)).slice(-2);
  }
  function plural(n) {
    var m = n % 100, k = n % 10;
    return (m > 10 && m < 15) ? 'треков' : k === 1 ? 'трек' : (k > 1 && k < 5) ? 'трека' : 'треков';
  }
  function addMeta(result) { if (result && result.videoId) searchMeta[result.videoId] = result; }
  function trackText(t) {
    if (!t) return '—';
    var m = t.videoId && searchMeta[t.videoId];
    return (t.title && t.title.indexOf('Видео YouTube ') !== 0) ? t.title : (m ? m.title : (t.title || 'Видео YouTube'));
  }
  function trackBy(t) {
    if (!t) return '';
    var m = t.videoId && searchMeta[t.videoId];
    var ch = t.author || (m && m.channel) || '';
    return ch + (t.who && t.who !== 'Стример' ? (ch ? ' · ' : '') + 'заказал ' + t.who : '');
  }
  function ensurePlayerApi() {
    if (window.YT && window.YT.Player) { ytReady = true; createPlayer(); return; }
    if (ytLoading) return;
    ytLoading = true;
    var old = window.onYouTubeIframeAPIReady;
    window.onYouTubeIframeAPIReady = function () {
      if (typeof old === 'function') { try { old(); } catch (_) {} }
      ytReady = true; createPlayer();
    };
    var script = document.createElement('script');
    script.src = 'https://www.youtube.com/iframe_api'; script.async = true;
    script.onerror = function () { status('Не удалось загрузить плеер YouTube', 'Проверьте интернет и перезапустите воспроизведение.', true); };
    document.head.appendChild(script);
  }
  // Настоящее состояние плеера → Rust → все окна и OBS. YouTube: -1 не начат, 0 конец, 1 играет, 2 пауза, 3 буферизация, 5 в очереди.
  function statusOf(code) { return code === 1 ? 'playing' : code === 2 ? 'paused' : code === 3 ? 'buffering' : 'idle'; }
  function beat() {
    var n = state.now;
    if (!owner || !player || !n || playerId !== n.videoId || typeof player.getPlayerState !== 'function') return;
    var code, cur = 0, dur = 0, vd = null;
    try { code = player.getPlayerState(); cur = player.getCurrentTime() || 0; dur = player.getDuration() || 0; vd = player.getVideoData ? player.getVideoData() : null; } catch (_) { return; }
    if (code === 0) return;   // конец ролика обрабатывает onStateChange
    api.songreqReport(n.id, statusOf(code), Math.round(cur * 1000), Math.round(dur * 1000), vd && vd.title, vd && vd.author, null).catch(function () {});
  }
  // Видео не воспроизводится (запрет встраивания, удалено, регион): через несколько секунд переходим к следующему, очередь не зависает.
  function autoSkip(tid, ms) {
    setTimeout(function () { if (state.now && state.now.id === tid) api.songreqSkip().then(applyState).catch(showError); }, ms);
  }
  function trackEnded(tid) {
    if (state.now && state.now.id === tid) api.songreqSkip().then(applyState).catch(showError);
  }
  function syncPauseBtn() {
    if (!pauseBtn || !document.body.contains(pauseBtn)) return;
    var has = !!state.now, paused = window.SA.mq ? SA.mq.isPaused() : false;
    pauseBtn.disabled = !has; pauseBtn.textContent = paused ? 'Продолжить' : 'Пауза';
  }
  function syncVol() {
    var r = $('moVol'), l = $('moVolN'); if (!r || !window.SA.mq || !SA.mq.getVolume) return;
    var v = SA.mq.getVolume(); if (document.activeElement !== r) r.value = v; if (l) l.textContent = v + '%';
  }
  function destroyPlayer() {
    if (beatTimer) { clearInterval(beatTimer); beatTimer = 0; }
    if (player && typeof player.destroy === 'function') { try { player.destroy(); } catch (_) {} }
    player = null; playerId = null;
  }
  function renderNow(force) {
    var n = state.now, id = n && n.videoId;
    if (!n) {
      destroyPlayer();
      $('moNow').textContent = '';
      var frame = el('div', 'mo-pl');
      var empty = el('div', 'mo-player-empty'); empty.appendChild(el('b', null, 'Сейчас ничего не играет'));
      empty.appendChild(el('span', null, 'Добавьте ссылку или закажите трек через Twitch.'));
      frame.appendChild(empty); $('moNow').appendChild(frame);
      return;
    }
    if (!force && id && playerId === id && $('moNow').querySelector('.mo-player')) {
      var title = $('moNow').querySelector('.mo-ni b');
      if (title) title.textContent = trackText(n);
      var by = $('moNow').querySelector('.mo-ni span'); if (by) by.textContent = trackBy(n);
      return;
    }
    destroyPlayer();
    var card = $('moNow'); card.textContent = '';
    var frame = el('div', 'mo-pl');
    var holder = el('div', 'mo-player'); holder.id = 'moPlayer'; frame.appendChild(holder);
    card.appendChild(frame);
    var info = el('div', 'mo-ni');
    var t = el('div', 'mo-t'); t.appendChild(el('b', null, trackText(n))); t.appendChild(el('span', null, trackBy(n)));
    info.appendChild(t); card.appendChild(info);
    var actions = el('div', 'mo-now-actions');
    actions.appendChild(el('span', null, id ? 'Воспроизведение через YouTube' : 'Ищем видео по названию заказа…'));
    pauseBtn = el('button', null, 'Пауза'); pauseBtn.type = 'button';
    pauseBtn.addEventListener('click', function () { if (window.SA.mq) SA.mq.toggle(); }); actions.appendChild(pauseBtn);
    var skip = el('button', null, 'Пропустить'); skip.type = 'button';
    skip.addEventListener('click', skipTrack); actions.appendChild(skip);
    var del = el('button', null, 'Удалить'); del.type = 'button';
    del.addEventListener('click', function () { api.songreqRemove(n.id).then(applyState).catch(showError); }); actions.appendChild(del);
    card.appendChild(actions);
    var vrow = el('label', 'mo-vol'); vrow.appendChild(el('span', null, 'Громкость'));
    var vr = document.createElement('input'); vr.type = 'range'; vr.min = 0; vr.max = 100; vr.id = 'moVol'; vr.setAttribute('aria-label', 'Громкость плеера');
    var vl = el('b', null, ''); vl.id = 'moVolN';
    vr.addEventListener('input', function () { vl.textContent = vr.value + '%'; if (window.SA.mq) SA.mq.volume(+vr.value); });
    vr.addEventListener('change', function () { if (window.SA.mq) SA.mq.volume(+vr.value, true); });
    vrow.appendChild(vr); vrow.appendChild(vl); card.appendChild(vrow);
    syncVol(); syncPauseBtn();
    if (!id) {
      var blank = el('div', 'mo-player-empty'); blank.appendChild(el('b', null, 'Ищем заказанный трек на YouTube'));
      blank.appendChild(el('span', null, 'Поиск выполняется автоматически, без API-ключа.')); holder.appendChild(blank);
      if (owner) resolveCurrent(n);
      return;
    }
    playerId = id;
    if (!searchMeta[id] && !infoLoading[id]) {
      infoLoading[id] = true;
      api.songreqVideoInfo(id).then(function (meta) {
        addMeta(meta); if (window.SA.mq && SA.mq.setMeta) SA.mq.setMeta(id, meta); delete infoLoading[id];
        if (state.now && state.now.videoId === id) {
          var p = state.playback && state.playback.trackId === state.now.id ? state.playback : null;
          api.songreqReport(state.now.id, p && p.status ? p.status : 'playing', p ? p.posMs : 0, p ? p.durMs : 0, meta.title, meta.channel, null).catch(function () {});
          renderNow(false);
        }
        renderQueue();
      }).catch(function () { delete infoLoading[id]; });
    }
    if (!owner) { holder.appendChild(el('div', 'mo-player-empty', 'Трек играет в основном окне программы.')); return; }
    ensurePlayerApi();
    if (ytReady) createPlayer();
  }
  function createPlayer() {
    var n = state.now, id = n && n.videoId, holder = $('moPlayer');
    if (!ytReady || !id || !holder || player || playerId !== id) return;
    var tid = n.id;
    try {
      player = new window.YT.Player('moPlayer', {
        videoId: id,
        playerVars: { autoplay: 1, controls: 1, playsinline: 1, rel: 0, modestbranding: 1 },
        events: {
          onReady: function (e) {
             try { e.target.playVideo(); } catch (_) {}
             try { var vv = window.SA.mq && SA.mq.getVolume ? SA.mq.getVolume() : 70; e.target.setVolume(Math.max(0, Math.min(100, +vv || 0))); } catch (_) {}
             if (pendingControl) { var c = pendingControl; pendingControl = null; try { if (c.action === 'pause') e.target.pauseVideo(); else if (c.action === 'play') e.target.playVideo(); else if (c.action === 'volume') e.target.setVolume(c.value); } catch (_) { pendingControl = c; } }
             if (!beatTimer) beatTimer = setInterval(beat, 1000);
             beat();
             status('Музыкальная очередь работает', 'Текущий трек воспроизводится во встроенном плеере YouTube.');
           },
          onStateChange: function (e) { if (e.data === window.YT.PlayerState.ENDED) trackEnded(tid); else beat(); },
          onError: function (e) {
            var msg = e.data === 101 || e.data === 150 ? 'Автор видео запретил воспроизведение на сторонних сайтах. Удалите трек или пропустите его.' : 'YouTube не смог воспроизвести это видео. Попробуйте другой ролик.';
            status('Видео недоступно для воспроизведения', msg, true);
            api.songreqReport(tid, 'error', 0, 0, null, null, msg).catch(function () {});
            autoSkip(tid, 4000);
          }
        }
      });
    } catch (_) { status('Не удалось запустить плеер YouTube', 'Нажмите «Пропустить» или перезапустите приложение.', true); }
  }
  function resolveCurrent(n) {
    if (!n || !n.id || resolving[n.id]) return;
    resolving[n.id] = true;
    api.songreqSearch(n.title).then(function (items) {
      items.forEach(addMeta);
      if (!items.length) { status('Видео не найдено', 'YouTube ничего не нашёл по «' + n.title + '», переходим к следующему.', true); delete resolving[n.id]; autoSkip(n.id, 3000); return null; }
      return api.songreqResolveCurrent(n.id, items[0].videoId);
    }).then(function (fresh) {
      if (!fresh) return;
      delete resolving[n.id]; applyState(fresh);
    }).catch(function (e) {
      delete resolving[n.id]; status('Не удалось найти заказанный трек', e.message || String(e), true);
    });
  }
  function renderQueue() {
    var list = $('moList'); list.textContent = '';
    var q = state.queue || [];
    if (!q.length) {
      var empty = el('div', 'mo-empty'); empty.appendChild(el('b', null, 'Очередь пуста'));
      empty.appendChild(el('span', null, 'Здесь появятся заказы зрителей и треки, добавленные вами.')); list.appendChild(empty);
    }
    q.forEach(function (item, i) {
      var row = el('div', 'mo-row');
      var wait = el('div', 'mo-w'); wait.appendChild(el('b', null, String(i + 1))); wait.appendChild(document.createTextNode('в очереди')); row.appendChild(wait);
      var thumb = el('div', 'mo-th');
      var meta = item.videoId && searchMeta[item.videoId];
      if (meta && meta.thumbnail) { thumb.style.backgroundImage = 'url("' + meta.thumbnail.replace(/"/g, '') + '")'; thumb.style.backgroundSize = 'cover'; }
      row.appendChild(thumb);
      var text = el('div', 'mo-t'); text.appendChild(el('b', null, trackText(item))); text.appendChild(el('span', null, item.who ? 'заказал ' + item.who : ''));
      row.appendChild(text);
      var remove = el('button', null, 'Убрать'); remove.type = 'button'; remove.addEventListener('click', function () { api.songreqRemove(item.id).then(applyState).catch(showError); }); row.appendChild(remove);
      list.appendChild(row);
    });
    $('moFoot').textContent = q.length + ' ' + plural(q.length) + ' в очереди';
    $('moClr').disabled = !q.length;
  }
  function applyState(next) {
    if (!next) return;
    var prevTid = state.now && state.now.id;
    state = next;
    var nowTid = state.now && state.now.id;
    renderQueue();
    renderNow(prevTid !== nowTid || !state.now);
    syncPauseBtn();
    var r = state.rules || {};
    $('moOpen').checked = r.open !== false;
    $('moOpenT').textContent = $('moOpen').checked ? 'Заказы открыты' : 'Заказы закрыты';
    $('moLim').value = r.perViewer || 2;
    $('moLen').value = r.maxLenMin || 7;
    $('moMax').value = r.maxQueue || 30;
    $('moWho').value = r.who || 'all';
  }
  function showError(e) { hint(e && e.message ? e.message : String(e), true); }
  function showResults(items, addOnSelect) {
    var box = $('moSearchResults'); box.textContent = ''; box.hidden = false;
    items.forEach(function (item) {
      addMeta(item);
      var row = el('div', 'mo-result');
      var img = document.createElement('img'); img.alt = ''; img.loading = 'lazy'; img.src = item.thumbnail || '';
      row.appendChild(img);
      var text = el('div', 'mo-t'); text.appendChild(el('b', null, item.title));
      text.appendChild(el('span', null, (item.channel || 'YouTube') + (item.duration ? ' · ' + item.duration : ''))); row.appendChild(text);
      var btn = el('button', 'pri', addOnSelect ? 'Добавить' : 'Выбрать'); btn.type = 'button';
      btn.addEventListener('click', function () {
        if (addOnSelect) {
          api.songreqAdd('https://youtu.be/' + item.videoId).then(function (s) { box.hidden = true; $('moIn').value = ''; hint('Добавлено в очередь: ' + item.title); applyState(s); }).catch(showError);
        } else {
          $('moIn').value = 'https://youtu.be/' + item.videoId; hint('Выбрано видео: ' + item.title + '. Нажмите «Добавить».'); box.hidden = true;
        }
      }); row.appendChild(btn); box.appendChild(row);
    });
  }
  function searchInput(addOnSelect) {
    var input = $('moIn').value.trim();
    if (!input) { hint('Введите название трека или ссылку на YouTube.', true); return; }
    hint('Проверяем запрос…');
    api.songreqCheck(input).then(function (checked) {
      if (checked.kind === 'link') {
        if (addOnSelect) {
          api.songreqAdd(input).then(function (s) {
            $('moIn').value = ''; $('moSearchResults').hidden = true;
            applyState(s); hint('Ссылка добавлена в очередь.');
          }).catch(showError);
        } else {
          hint('Ссылка на одно видео YouTube корректна. Нажмите «Добавить», чтобы поставить её в очередь.');
        }
        return;
      }
      hint('Ищем на YouTube без API-ключа…');
      $('moSearchResults').hidden = true;
      return api.songreqSearch(input).then(function (items) {
        showResults(items, addOnSelect);
        hint('Найдено видео: выберите нужное.');
      });
    }).catch(showError);
  }
  function skipTrack() { api.songreqSkip().then(applyState).catch(showError); }
  function saveRules() {
    api.songreqSetRules($('moOpen').checked, +$('moLim').value || 2, +$('moLen').value || 7, +$('moMax').value || 30, $('moWho').value)
      .then(applyState).catch(showError);
  }

  $('moIn').addEventListener('keydown', function (e) { if (e.key === 'Enter') searchInput(true); });
  $('moAdd').addEventListener('click', function () { searchInput(true); });
  $('moChk').addEventListener('click', function () { searchInput(false); });
  $('moClr').addEventListener('click', function () {
    if (!clearArmed) { clearArmed = true; this.textContent = 'Точно очистить?'; return; }
    clearArmed = false; this.textContent = 'Очистить очередь';
    api.songreqClear().then(applyState).catch(showError);
  });
  $('moOpen').addEventListener('change', saveRules);
  ['moLim', 'moLen', 'moMax', 'moWho'].forEach(function (id) { $(id).addEventListener('change', saveRules); });
  $('moView').addEventListener('click', function (e) {
    var b = e.target.closest('button[data-v]'); if (!b) return;
    Array.prototype.forEach.call(this.children, function (x) { var on = x === b; x.classList.toggle('on', on); x.setAttribute('aria-pressed', on); });
    $('moVd').textContent = VIEWS[b.getAttribute('data-v')];
  });
  $('moVd').textContent = VIEWS.proj;

  if (!api.inApp) {
    status('Откройте Live Assist', 'Заказы, Twitch-награды и воспроизведение доступны в приложении, а не в обычном браузере.', true);
    ['moAdd', 'moChk', 'moClr', 'moOpen', 'moLim', 'moLen', 'moMax', 'moWho'].forEach(function (id) { $(id).disabled = true; });
    $('moList').appendChild(el('div', 'mo-empty', 'Нет подключения к Rust. Запустите приложение.'));
    renderNow(true);
    return;
  }
  if (owner) {
    if (window.SA.mq && SA.mq.controlOwner) SA.mq.controlOwner(function (c) {
      if (!c) return;
      if (!player || typeof player.getPlayerState !== 'function') { pendingControl = c; return; }
      try {
        if (c.action === 'pause') player.pauseVideo();
        else if (c.action === 'play') player.playVideo();
      } catch (_) { pendingControl = c; }
    });
    api.onSongreqControl(function (c) {
       if (!c) return;
       if (!player || typeof player.getPlayerState !== 'function') { pendingControl = c; return; }
       try {
         if (c.action === 'pause') player.pauseVideo();
         else if (c.action === 'play') player.playVideo();
         else if (c.action === 'volume' && typeof c.value === 'number') player.setVolume(c.value);
       } catch (_) { pendingControl = c; }
     }).catch(function (e) { status('Управление плеером не подключено', e && e.message ? e.message : String(e), true); });
  }
  if (window.SA.mq) SA.mq.onChange(function () { syncPauseBtn(); syncVol(); });
  api.onSongreq(applyState).catch(function () {});
  api.songreqGet().then(function (s) { applyState(s); status('Музыкальная очередь подключена', 'Заказы Twitch и команда !song попадают в эту очередь.'); }).catch(function (e) {
    status('Не удалось загрузить очередь', e.message || String(e), true);
  });
})();
