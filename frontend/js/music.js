/* music.js — «Сейчас играет»: музыка из Windows (пункт «Плеер»).
   Rust читает системный плеер Windows (то, что показывается в окошке громкости: Spotify, браузер,
   Яндекс Музыка…) и присылает сюда готовое состояние. Здесь три дела и ничего больше:
     1) хранит последнее состояние и отдаёт его предпросмотру виджета «Плеер» (SA.musicLive / SA.onMusicLive);
     2) рисует карточку «Музыка из Windows» в разделе «Подключения» — выбор приложения;
     3) отправляет выбор в Rust (SA.api.musicSetSource).
   Ничего не придумывает: пока трека нет, виджет показывает образец, а карточка — «ничего не играет».
   Загружается ДО app.js (предпросмотр спрашивает SA.musicLive сразу при первой отрисовке). */
(function () {
  'use strict';
  var SA = window.SA, api = SA.api;
  var view = null;          // последнее состояние от Rust
  var subs = [];            // подписчики предпросмотра
  var sig = '';             // «подпись» списка в выпадающем списке — чтобы не перестраивать открытый список зря
  var busy = false;

  function hasTrack(s) { return !!s && (s.status === 'playing' || s.status === 'paused') && !!s.title; }
  function $id(id) { return document.getElementById(id); }
  function say(m) { if (typeof flash === 'function') flash(m); }

  SA.music = function () { return view; };
  // Настоящее состояние, если в Windows сейчас есть трек; иначе null (предпросмотр покажет образец).
  SA.musicLive = function () { return view && hasTrack(view.state) ? view.state : null; };
  SA.onMusicLive = function (cb) {
    subs.push(cb);
    return function () { subs = subs.filter(function (f) { return f !== cb; }); };
  };

  // Живой визуализатор: Rust присылает уровни звука только пока открыт хотя бы один предпросмотр плеера.
  var lvSubs = [], watchers = 0;
  function watch(delta) {
    var was = watchers > 0;
    watchers = Math.max(0, watchers + delta);
    var now = watchers > 0;
    if (now !== was) api.musicWatchLevels(now).then(null, function () { /* захват не включился — столбики просто останутся анимацией */ });
  }
  // Подключает виджет «Плеер» (его api) к настоящей музыке: состояние трека и уровни звука. Возвращает «отключить».
  SA.bindPlayer = function (widget) {
    var offState = SA.onMusicLive(function (st) { widget.setState(st); });
    var cb = function (b) { if (widget.setLevels) widget.setLevels(b); };
    lvSubs.push(cb);
    watch(1);
    return function () {
      offState();
      lvSubs = lvSubs.filter(function (f) { return f !== cb; });
      watch(-1);
      if (widget.setLevels) widget.setLevels(null);
    };
  };

  function render() {
    var dot = $id('muDot'), msg = $id('muMsg'), form = $id('muForm'), sel = $id('muSel');
    if (!dot || !msg || !sel) return;
    if (!view) { dot.className = 'dot'; msg.textContent = 'Проверяем…'; form.hidden = true; return; }
    if (!view.supported) {
      dot.className = 'dot off';
      msg.textContent = view.note || 'Музыка из Windows здесь недоступна.';
      form.hidden = true;
      return;
    }
    form.hidden = false;
    var s = view.state || {}, src = view.source || { mode: 'auto' };
    var text;
    if (hasTrack(s)) {
      text = (s.status === 'playing' ? 'Играет: ' : 'Пауза: ') + (s.artist ? s.artist + ' — ' : '') + s.title + (s.app ? ' · ' + s.app : '');
      dot.className = 'dot ok';
    } else {
      dot.className = 'dot';
      text = src.mode === 'app' && src.appName
        ? 'Приложение «' + src.appName + '» не запущено или в нём ничего не играет. Жду…'
        : 'Сейчас ничего не играет. Включите музыку в любом плеере — она появится здесь.';
    }
    if (view.note) text += ' ' + view.note;
    // что слушает живой визуализатор: одно приложение или весь звук (и почему)
    if (view.levelsScope === 'app' && view.levelsScopeText) {
      text += ' Визуализатор слушает только «' + view.levelsScopeText + '».';
    } else if (view.levelsScope === 'all' && src.mode === 'app') {
      text += ' Визуализатор слушает весь звук компьютера' + (view.levelsScopeText ? ' (' + view.levelsScopeText + ')' : '') + '.';
    }
    if (view.levelsNote) text += ' Живой визуализатор недоступен: ' + view.levelsNote + ' Столбики работают как обычная анимация.';
    msg.textContent = text;

    // выпадающий список: «Автоматически» + найденные приложения (+ выбранное, которое сейчас не запущено)
    var list = (view.sources || []).slice(), items = [{ v: 'auto', t: 'Автоматически — там, где играет музыка' }];
    list.forEach(function (x) {
      items.push({ v: 'app:' + x.id, t: x.name + (x.playing ? ' — играет' : '') + (x.missing ? ' — не запущено' : '') });
    });
    var want = src.mode === 'app' && src.appId ? 'app:' + src.appId : 'auto';
    if (want !== 'auto' && !items.some(function (i) { return i.v === want; })) {
      items.push({ v: want, t: (src.appName || 'Выбранное приложение') + ' — не запущено' });
    }
    var nsig = items.map(function (i) { return i.v + '|' + i.t; }).join('\n');
    if (nsig !== sig) {
      sig = nsig;
      sel.replaceChildren.apply(sel, items.map(function (i) {
        var o = document.createElement('option'); o.value = i.v; o.textContent = i.t; return o;
      }));
    }
    if (document.activeElement !== sel) sel.value = want;
    sel.disabled = busy;
  }

  function apply(v) {
    if (!v || typeof v.rev !== 'number') return;
    if (view && v.rev < view.rev) return;           // устаревшее состояние
    var before = view && view.state ? JSON.stringify([view.state.status, view.state.title, view.state.artist, view.state.pos, !!view.state.cover]) : '';
    view = v;
    render();
    var now = v.state ? JSON.stringify([v.state.status, v.state.title, v.state.artist, v.state.pos, !!v.state.cover]) : '';
    if (hasTrack(v.state) && now !== before) {
      subs.slice().forEach(function (cb) { try { cb(v.state); } catch (e) { /* один подписчик не должен ломать остальных */ } });
    }
  }

  function onPick() {
    var sel = $id('muSel');
    if (!sel || busy) return;
    var val = sel.value;
    busy = true; render();
    var p = val === 'auto' ? api.musicSetSource('auto', null) : api.musicSetSource('app', val.slice(4));
    p.then(apply, function (e) { say(e && e.message ? e.message : 'Не удалось выбрать приложение.'); })
      .then(function () { busy = false; render(); });
  }

  var sel = $id('muSel');
  if (sel) sel.addEventListener('change', onPick);
  api.onMusic(apply);
  api.onMusicLevels(function (b) { lvSubs.slice().forEach(function (cb) { try { cb(b); } catch (e) { /* один подписчик не должен ломать остальных */ } }); });
  api.musicWatchLevels(false).then(null, function () {});   // после перезагрузки окна Rust мог помнить старый предпросмотр
  api.musicGet().then(apply, function (e) {
    view = { rev: 0, supported: false, note: 'Не удалось получить данные о музыке' + (e && e.message ? ': ' + e.message : '.'), source: { mode: 'auto' }, sources: [], state: { status: 'none' } };
    render();
  });
  render();
})();
