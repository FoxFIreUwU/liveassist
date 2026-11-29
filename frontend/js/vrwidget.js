/* vrwidget.js — вкладка «VR-виджет»: чат стримера в шлеме SteamVR.
   Окно в SteamVR рисует отдельный процесс (Python, src-tauri/vr/live_vr.py); Rust (src-tauri/src/vrwidget.rs) его запускает
   и следит за ним. Здесь только интерфейс: состояние приходит событием `vr-status`, строки журнала — `vr-log`.
   Всё через api.js. Текст из процесса вставляется только через textContent. */
(function () {
  'use strict';
  var api = window.SA && window.SA.api;
  var $ = function (id) { return document.getElementById(id); };
  var page = $('vr');
  if (!page || !api) return;

  var LABELS = { stopped: 'Остановлен', starting: 'Запускается…', running: 'Работает', stopping: 'Останавливается…', crashed: 'Упал или не запустился' };
  var st = null, checked = false, tick = null, busy = false;

  function toast(m) { if (typeof window.flash === 'function') window.flash(m); }
  function fail(e) { toast((e && e.message) || String(e)); }

  function fmt(ms) {
    var s = Math.max(0, Math.floor((Date.now() - ms) / 1000)), h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60);
    return (h ? h + ' ч ' : '') + m + ' мин ' + (s % 60) + ' с';
  }

  function info() {
    if (!st) return;
    var parts = [];
    if (st.pid) parts.push('процесс ' + st.pid);
    if (st.startedMs && st.state === 'running') parts.push('работает ' + fmt(st.startedMs));
    $('vrInfo').textContent = parts.join(' · ');
  }

  // Секундный таймер нужен, только пока виджет работает и вкладка открыта
  function syncTick() {
    var need = st && st.state === 'running' && page.classList.contains('on');
    if (need && !tick) tick = setInterval(function () { if (!page.classList.contains('on')) syncTick(); else info(); }, 1000);
    if (!need && tick) { clearInterval(tick); tick = null; }
  }

  function render(s) {
    st = s;
    $('vrPill').setAttribute('data-s', s.state);
    $('vrState').textContent = s.installing ? 'Установка библиотек…' : (LABELS[s.state] || s.state);
    var msg = s.message || '';
    if (!s.scriptFound) msg = 'Файл виджета (vr/live_vr.py) не найден рядом с программой. Переустановите программу.';
    $('vrMsg').textContent = msg;
    var live = s.state === 'starting' || s.state === 'running';
    var idle = s.state === 'stopped' || s.state === 'crashed';
    $('vrStart').disabled = !idle || s.installing || !s.scriptFound;
    $('vrStop').disabled = !live;
    $('vrKill').disabled = s.state === 'stopped' || s.state === 'crashed' || !s.pid;
    $('vrReset').disabled = s.installing;
    $('vrInstall').disabled = !idle || s.installing;
    $('vrCheck').disabled = s.installing;
    var c = s.settings || {};
    // Не затираем то, что человек сейчас печатает
    if (document.activeElement !== $('vrPython')) $('vrPython').value = c.python || '';
    $('vrPlace').value = c.place || 'saved';
    $('vrGpu').checked = !!c.gpu; $('vrDemo').checked = !!c.demo; $('vrAuto').checked = !!c.autostart;
    $('vrRestart').checked = !!c.autoRestart; $('vrDebug').checked = !!c.debug;
    if (s.log && !renderLog.done) { setLog(s.log); renderLog.done = true; }
    info(); syncTick();
  }

  function setLog(lines) {
    var el = $('vrLog');
    el.textContent = lines.join('\n');
    el.scrollTop = el.scrollHeight;
  }
  function renderLog() {}
  function addLog(line) {
    var el = $('vrLog'), stick = el.scrollTop + el.clientHeight >= el.scrollHeight - 8;
    var lines = (el.textContent ? el.textContent.split('\n') : []);
    lines.push(String(line));
    if (lines.length > 120) lines = lines.slice(-120);
    el.textContent = lines.join('\n');
    if (stick) el.scrollTop = el.scrollHeight;
  }

  function collect() {
    return { python: $('vrPython').value, place: $('vrPlace').value, gpu: $('vrGpu').checked, demo: $('vrDemo').checked,
      autostart: $('vrAuto').checked, autoRestart: $('vrRestart').checked, debug: $('vrDebug').checked };
  }
  function save() { api.vrSettingsSet(collect()).then(render, fail); }

  function run(p) { return p.catch(fail); }

  function showEnv(e) {
    var el = $('vrEnv'), ok = true, t;
    if (!e.python) { t = 'Python не найден. Установите Python 3.10+ с python.org (отметьте «Add to PATH») или укажите путь ниже.'; ok = false; }
    else if (e.missing && e.missing.length) { t = 'Python ' + e.python + '. Не хватает: ' + e.missing.join(', ') + '. Нажмите «Установить библиотеки».'; ok = false; }
    else {
      t = 'Python ' + e.python + ': всё нужное установлено.';
      if (e.optionalMissing && e.optionalMissing.length) t += ' Для режима GPU не хватает: ' + e.optionalMissing.join(', ') + ' (без них виджет работает через файлы).';
    }
    el.textContent = t;
    el.style.color = ok ? '' : 'var(--warn)';
  }
  function check() { checked = true; $('vrEnv').textContent = 'Проверяю…'; return api.vrCheck().then(showEnv, function (e) { $('vrEnv').textContent = (e && e.message) || 'Проверка не удалась.'; }); }

  $('vrStart').onclick = function () { run(api.vrStart()); };
  $('vrStop').onclick = function () { run(api.vrStop()); };
  $('vrKill').onclick = function () { run(api.vrKill()); };
  $('vrReset').onclick = function () { run(api.vrReset()).then(function () { toast('Виджет сброшен'); }); };
  $('vrCheck').onclick = check;
  $('vrInstall').onclick = function () { run(api.vrInstall()); };
  $('vrPick').onclick = function () {
    api.pickFile('Выберите python.exe', [{ name: 'Python', extensions: ['exe'] }]).then(function (p) { if (p) { $('vrPython').value = p; save(); } }, fail);
  };
  $('vrPython').onchange = save;
  ['vrPlace', 'vrGpu', 'vrDemo', 'vrAuto', 'vrRestart', 'vrDebug'].forEach(function (id) { $(id).onchange = save; });
  $('vrCopy').onclick = function () { api.copyText($('vrLog').textContent).then(function () { toast('Журнал скопирован'); }, fail); };

  // Первое открытие вкладки: узнаём состояние и проверяем Python (запуск Python — не при старте программы, а тут)
  var nav = document.querySelector('#nav a[data-p="vr"]');
  if (nav) nav.addEventListener('click', function () {
    syncTick();
    if (!checked && api.inApp && !gated()) check();   // пока предупреждение не принято, Python не трогаем
  });

  // Предупреждение при первом открытии: согласие запоминается насовсем, вернуть его можно в «Настройки» → «Режим разработчика».
  var WARN_KEY = 'ffla-vr-warn', gate = $('vrGate');
  function accepted() { try { return localStorage.getItem(WARN_KEY) === '1'; } catch (e) { return false; } }
  function gated() { return page.classList.contains('gated'); }
  function setGate(on) {
    page.classList.toggle('gated', on);
    if (gate) gate.hidden = !on;
  }
  setGate(!accepted());
  if ($('vrGateOk')) $('vrGateOk').onclick = function () {
    try { localStorage.setItem(WARN_KEY, '1'); } catch (e) { /* не сохранилось — спросим снова в следующий раз */ }
    setGate(false);
    if (!checked && api.inApp) check();
  };
  if ($('vrGateNo')) $('vrGateNo').onclick = function () {
    // «Нет» — ничего не запоминаем и уходим на следующую вкладку (Оверлей); предупреждение останется
    if (typeof window.goPage === 'function') window.goPage('overlay');
    else { var nx = document.querySelector('#nav a[data-p="overlay"]'); if (nx) nx.click(); }
  };
  if ($('vrGateReset')) $('vrGateReset').onclick = function () {
    try { localStorage.removeItem(WARN_KEY); } catch (e) { /* нечего сбрасывать */ }
    setGate(true);
    toast('Предупреждение вернётся при открытии «VR-виджет»');
  };

  if (api.inApp) {
    api.vrGet().then(render, fail);
    api.onVrStatus(render);
    api.onVrLog(addLog);
  } else {
    $('vrMsg').textContent = 'Виджет работает только в приложении, а не в браузере.';
    ['vrStart', 'vrStop', 'vrKill', 'vrReset', 'vrCheck', 'vrInstall'].forEach(function (id) { $(id).disabled = true; });
  }
})();
