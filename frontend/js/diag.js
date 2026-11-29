/* diag.js — «Проверка звука и музыки»: кнопка в карточке «Музыка из Windows».
   Просит включить музыку, запускает Rust-диагностику (music_diag_run), показывает отчёт,
   даёт скопировать его и показывает, куда он сохранён. Ничего не меняет в настройках. */
(function () {
  'use strict';
  var SA = window.SA, api = SA && SA.api;
  var card = document.getElementById('cMu');
  if (!card) return;
  function say(m) { if (typeof flash === 'function') flash(m); }
  function el(t, css, txt) { var e = document.createElement(t); if (css) e.style.cssText = css; if (txt) e.textContent = txt; return e; }

  // Короткая подпись: длинная переносилась на 2 строки и сбивала кнопку с линии соседней карточки. Полное название — в подсказке.
  var btn = el('button', null, 'Диагностика');
  btn.type = 'button'; btn.className = 'btn'; btn.title = 'Диагностика программы: звук, музыка, сеть';
  card.appendChild(btn);

  function open() {
    var bg = el('div', 'position:fixed;inset:0;background:rgba(0,0,0,.6);z-index:9999;display:flex;align-items:center;justify-content:center;padding:16px');
    var box = el('div', 'background:var(--card,#1b1b22);color:inherit;border-radius:12px;max-width:760px;width:100%;max-height:90vh;display:flex;flex-direction:column;gap:10px;padding:18px;box-sizing:border-box');
    box.appendChild(el('h2', 'margin:0', 'Диагностика программы'));
    var info = el('p', 'margin:0;line-height:1.5', 'Перед началом:\n');
    info.style.whiteSpace = 'pre-line';
    info.textContent = '1. Откройте браузер (или плеер) и ВКЛЮЧИТЕ музыку — она должна играть всё время проверки.\n2. Громкость не на нуле, программа не на паузе.\n3. Нажмите «Начать». Проверка займёт около 30 секунд: не закрывайте окно и не останавливайте музыку.';
    var ta = el('textarea', 'flex:1;min-height:300px;font:12px/1.4 Consolas,monospace;display:none;width:100%;box-sizing:border-box');
    ta.readOnly = true;
    var path = el('p', 'margin:0;font-size:12px;opacity:.8');
    var row = el('div', 'display:flex;gap:8px;justify-content:flex-end');
    var go = el('button', '', 'Начать'), cp = el('button', 'display:none', 'Скопировать отчёт'), cl = el('button', '', 'Закрыть');
    [go, cp, cl].forEach(function (b) { b.type = 'button'; b.className = 'btn'; row.appendChild(b); });
    box.appendChild(info); box.appendChild(ta); box.appendChild(path); box.appendChild(row);
    bg.appendChild(box); document.body.appendChild(bg);
    // Закрыть: кнопкой, клавишей Esc и щелчком по затемнению; фокус — внутрь окна, после закрытия — обратно на кнопку
    box.setAttribute('role', 'dialog'); box.setAttribute('aria-modal', 'true'); box.setAttribute('aria-label', 'Диагностика программы');
    function close() { if (!bg.parentNode) return; document.removeEventListener('keydown', onKey, true); bg.parentNode.removeChild(bg); btn.focus(); }
    function running() { return go.disabled && go.style.display !== 'none'; }   // пока идёт проверка, Esc и фон окно не закрывают
    function onKey(e) { if (e.key === 'Escape' && !running()) { e.preventDefault(); e.stopPropagation(); close(); } }
    document.addEventListener('keydown', onKey, true);
    bg.addEventListener('mousedown', function (e) { if (e.target === bg && !running()) close(); });
    cl.onclick = close;
    go.focus();
    cp.onclick = function () { ta.select(); try { (navigator.clipboard ? navigator.clipboard.writeText(ta.value) : Promise.reject()).then(function () { say('Отчёт скопирован'); }, function () { document.execCommand('copy'); say('Отчёт скопирован'); }); } catch (e) { document.execCommand('copy'); } };
    go.onclick = function () {
      go.disabled = true; go.textContent = 'Идёт проверка…'; info.textContent = 'Идёт проверка (до 30 секунд)… не останавливайте музыку.';
      var view = {};
      try { var v = SA.music && SA.music(); if (v) view = { supported: v.supported, note: v.note, levelsNote: v.levelsNote, levelsScope: v.levelsScope, levelsScopeText: v.levelsScopeText, source: v.source, sources: v.sources, state: v.state ? { status: v.state.status, title: v.state.title, artist: v.state.artist, app: v.state.app } : null }; } catch (e) {}
      api.musicDiag(view).then(function (r) {
        ta.style.display = ''; ta.value = r.text; cp.style.display = ''; go.style.display = 'none';
        info.textContent = 'Готово. Скопируйте отчёт и отправьте разработчику.';
        path.textContent = r.path ? 'Файл отчёта: ' + r.path : '';
      }, function (e) { go.disabled = false; go.textContent = 'Повторить'; info.textContent = 'Ошибка проверки: ' + (e && e.message ? e.message : e); });
    };
  }
  btn.addEventListener('click', open);
})();
