/* theme.js — цветовая тема программы (тёмная, светлая, высококонтрастная, с другим акцентом).
   Тема — это ДАННЫЕ: {id, name, scheme:'dark'|'light', vars:{'--имя':'#RRGGBB'}, lines:[a,b]?}. Ни CSS, ни JS внутри темы нет.
   Скрипт кладёт цвета в переменные на <html> (style.setProperty) и ставит data-theme="id". Тёмная тема по умолчанию
   НИЧЕГО не переопределяет: значения берутся из css/app.css, поэтому вид остаётся прежним.
   Подключён в <head> сразу после style.js (index.html и popout.html), чтобы окно не мигало при запуске.
   Без Tauri и без сети. Выбор помнит localStorage, ключ 'ffla-theme' (как 'ffla-style' у style.js).
   Для оверлея OBS и виджетов (wtheme.js, wstyle.js) не используется — это другая «тема». */
(function () {
  'use strict';
  var KEY = 'ffla-theme';
  var DEFAULT = 'dark';
  var root = document.documentElement;

  // Какие переменные тема вообще вправе менять. Всё остальное в vars игнорируется.
  // --tx-main (а не --tx): в css/app.css --tx = var(--tx-main), а «Мягкий» стиль переопределяет именно --tx-main.
  // --ov и --sh — цвета лёгких подсветок и теней; из них считаются --ov-rgb и --sh-rgb.
  var ALLOWED = ['--bg0', '--bg', '--bg2', '--panel', '--tx-main', '--mu', '--ac', '--ac-fill', '--ac2', '--ac-hi', '--on-ac',
    '--am', '--ok', '--err', '--warn', '--bad', '--knob', '--ov', '--sh'];
  // Переменная с запятыми «r,g,b», которую JS считает сам из цвета (--ac-rgb из --ac и т. д.)
  var RGB_OF = { '--ac': '--ac-rgb', '--ok': '--ok-rgb', '--bad': '--bad-rgb', '--am': '--am-rgb', '--ov': '--ov-rgb', '--sh': '--sh-rgb' };
  var HEX = /^#[0-9a-fA-F]{6}$/;
  // Доля, на которую «мягкий» текст сдвигается к цвету фона. Для тёмной темы это примерно #f5f3f9 → #e8e5f0,
  // но саму тёмную тему скрипт не трогает: там работают значения из css/app.css.
  var SOFT_MIX = 0.055;

  var BUILTIN = [
    { id: 'dark', name: 'По умолчанию', scheme: 'dark', vars: {} },
    { id: 'black', name: 'Тёмная', scheme: 'dark', vars: {
      '--bg0': '#030303', '--bg': '#050505', '--bg2': '#060606', '--panel': '#080808', '--tx-main': '#ffffff', '--mu': '#8e8e8e',
      '--ac': '#d86513', '--ac2': '#ad510f', '--ac-hi': '#e08442', '--on-ac': '#ffffff', '--am': '#d86513',
      '--ov': '#ffffff', '--sh': '#000000' } },
    { id: 'light', name: 'Светлая', scheme: 'light', lines: [0.12, 0.2], vars: {
      '--bg0': '#e9e3da', '--bg': '#f6f1ea', '--bg2': '#eee8df', '--panel': '#fffdf9',
      '--tx-main': '#231c17', '--mu': '#6a6158',
      // акцент темнее, чтобы текст проходил WCAG AA (≥ 4.5:1): оранжевый текст на фоне и белый текст на оранжевых кнопках
      '--ac': '#9c3f08', '--ac-fill': '#a8430a', '--ac2': '#84350a', '--ac-hi': '#b84a0b', '--on-ac': '#ffffff',
      '--am': '#6d3fd6', '--ok': '#15803d', '--err': '#b91c1c', '--warn': '#854d0e', '--bad': '#c53a33',
      '--knob': '#ffffff', '--ov': '#000000', '--sh': '#3a2a1c' } },
    { id: 'contrast', name: 'Высокий контраст', scheme: 'dark', lines: [0.4, 0.7], vars: {
      '--bg0': '#000000', '--bg': '#000000', '--bg2': '#000000', '--panel': '#0b0b0b',
      '--tx-main': '#ffffff', '--mu': '#d4d4d4',
      '--ac': '#ffd400', '--ac2': '#e6bd00', '--ac-hi': '#ffe14d', '--on-ac': '#000000',
      '--am': '#b794ff', '--ok': '#3ddc84', '--err': '#ff5c5c', '--warn': '#ffd400', '--bad': '#ff6b6b',
      '--knob': '#ffffff', '--ov': '#ffffff', '--sh': '#000000' } },
    { id: 'violet', name: 'Фиалка', scheme: 'dark', vars: {
      '--ac': '#a78bfa', '--ac2': '#7c5ce0', '--ac-hi': '#c4b5fd', '--on-ac': '#0d0620', '--am': '#f472b6' } },
    { id: 'emerald', name: 'Изумруд', scheme: 'dark', vars: {
      '--bg0': '#050b09', '--bg': '#07100d', '--bg2': '#0a1511', '--panel': '#0f1c17',
      '--ac': '#34d399', '--ac2': '#10a37a', '--ac-hi': '#6ee7b7', '--on-ac': '#02140d', '--am': '#2dd4bf' } },
    { id: 'ocean', name: 'Океан', scheme: 'dark', vars: {
      '--bg0': '#050a12', '--bg': '#070d17', '--bg2': '#0a121e', '--panel': '#101a2a',
      '--ac': '#38bdf8', '--ac2': '#0e8fc4', '--ac-hi': '#7dd3fc', '--on-ac': '#021320', '--am': '#818cf8' } }
  ];

  var themes = {};   // id → тема после проверки
  var order = [];    // порядок в списке
  var applied = [];  // какие переменные мы сейчас поставили на <html> (чтобы убрать при смене)
  var current = DEFAULT;

  // ---- цвет ----
  function rgbOf(hex) { return [parseInt(hex.substr(1, 2), 16), parseInt(hex.substr(3, 2), 16), parseInt(hex.substr(5, 2), 16)]; }
  function toHex(c) {
    return '#' + c.map(function (n) { n = Math.max(0, Math.min(255, Math.round(n))); return (n < 16 ? '0' : '') + n.toString(16); }).join('');
  }
  function mix(a, b, t) { // от a к b на долю t
    var x = rgbOf(a), y = rgbOf(b);
    return toHex([x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t]);
  }

  // ---- проверка темы: неверное значение просто выкидывается (берётся из тёмной темы) ----
  function clean(t) {
    if (!t || typeof t !== 'object' || typeof t.id !== 'string' || !/^[a-z0-9_-]{1,40}$/.test(t.id)) return null;
    var out = { id: t.id, name: typeof t.name === 'string' && t.name.trim() ? t.name.trim().slice(0, 40) : t.id,
      scheme: t.scheme === 'light' ? 'light' : 'dark', vars: {} };
    if (typeof t.src === 'string') out.src = t.src.slice(0, 40); // из какой программы взята тема
    if (t.friends === true) out.friends = true; // метка «для друзей» (этап 5)
    var v = t.vars && typeof t.vars === 'object' ? t.vars : {};
    ALLOWED.forEach(function (k) { if (typeof v[k] === 'string' && HEX.test(v[k])) out.vars[k] = v[k]; });
    if (t.lines && t.lines.length === 2 && typeof t.lines[0] === 'number' && typeof t.lines[1] === 'number'
        && t.lines[0] >= 0 && t.lines[0] <= 1 && t.lines[1] >= 0 && t.lines[1] <= 1) out.lines = [t.lines[0], t.lines[1]];
    return out;
  }

  function register(t) {
    var c = clean(t);
    if (!c || (c.id === DEFAULT && themes[DEFAULT])) return false; // тёмную по умолчанию подменить нельзя
    if (!themes[c.id]) order.push(c.id);
    themes[c.id] = c;
    return true;
  }

  function unregister(id) {
    if (id === DEFAULT || !themes[id]) return;
    delete themes[id];
    order.splice(order.indexOf(id), 1);
    if (current === id) setTheme(DEFAULT);
    else buildList();
  }

  // ---- применение ----
  function clear() {
    applied.forEach(function (n) { root.style.removeProperty(n); });
    applied = [];
  }

  function put(name, value) { root.style.setProperty(name, value); applied.push(name); }

  function apply(id) {
    var t = themes[id] || themes[DEFAULT];
    clear();
    root.setAttribute('data-theme', t.id);
    current = t.id;
    var soft = root.getAttribute('data-style') === 'soft';
    var n = 0, k;
    for (k in t.vars) { if (t.vars.hasOwnProperty(k)) n++; }
    if (!n && t.scheme === 'dark') return t.id; // тёмная по умолчанию: ничего не переопределяем

    if (t.scheme === 'light') put('--cs', 'light'); // иначе списки и числовые поля останутся тёмными
    for (k in t.vars) {
      if (!t.vars.hasOwnProperty(k)) continue;
      var val = t.vars[k];
      if (k === '--ov' || k === '--sh') { put(RGB_OF[k], rgbOf(val).join(',')); continue; } // сами --ov / --sh в CSS не нужны
      if (k === '--tx-main' && soft) {
        // «Мягкий» стиль в CSS задаёт свой --tx-main; здесь тот же приём от цвета темы: чуть ближе к фону
        val = mix(val, t.vars['--bg'] || '#09070f', SOFT_MIX);
      }
      put(k, val);
      if (RGB_OF[k]) put(RGB_OF[k], rgbOf(t.vars[k]).join(','));
    }
    if (t.vars['--ov']) { // тонкие линии считаются от цвета подсветки: белые на тёмном, чёрные на светлом
      var ln = t.lines || [0.08, 0.14];
      put('--line', 'rgba(var(--ov-rgb),' + ln[0] + ')');
      put('--line2', 'rgba(var(--ov-rgb),' + ln[1] + ')');
    }
    return t.id;
  }

  function read() {
    var v = null;
    try { v = localStorage.getItem(KEY); } catch (e) { /* хранилище недоступно */ }
    return v && themes[v] ? v : DEFAULT;
  }

  function setTheme(id) {
    if (!themes[id]) id = DEFAULT;
    apply(id);
    try { localStorage.setItem(KEY, id); } catch (e) { /* не сохранилось */ }
    paint();
    exportTheme();
    return id;
  }

  // ---- обмен темой с другими программами FoxFire ----
  // Текущая тема целиком (все цвета, у тёмной по умолчанию — значения из css/app.css) пишется Rust-ом в
  // %APPDATA%\FoxFire\themes\liveassist.json; BypassHub и другие читают оттуда. Только цвета #RRGGBB, ни кода, ни путей.
  var DARK_FULL = { '--bg0': '#06050b', '--bg': '#09070f', '--bg2': '#0d0a16', '--panel': '#131020', '--tx-main': '#f5f3f9', '--mu': '#948fa3',
    '--ac': '#ff7a1a', '--ac2': '#db5f0e', '--ac-hi': '#ff944a', '--on-ac': '#1a0a00', '--am': '#8b5cf6', '--ok': '#22c55e', '--err': '#ef4444',
    '--warn': '#e5b94a', '--bad': '#e5615a', '--knob': '#ffffff', '--ov': '#ffffff', '--sh': '#000000' };
  var expTimer = 0;
  function exportTheme() {
    clearTimeout(expTimer); // выбор цвета двигается непрерывно — пишем один раз, когда пользователь остановился
    expTimer = setTimeout(function () {
      if (!window.SA || !window.SA.api || !window.SA.api.themeExport) return;
      var t = themes[current] || themes[DEFAULT], vars = {}, k;
      for (k in DARK_FULL) { if (DARK_FULL.hasOwnProperty(k)) vars[k] = t.vars[k] || DARK_FULL[k]; }
      var o = { app: 'LiveAssist', v: 1, id: t.id, name: t.name, scheme: t.scheme, vars: vars };
      if (t.lines) o.lines = t.lines;
      window.SA.api.themeExport(JSON.stringify(o)).catch(function () { /* вне приложения или папка недоступна: не страшно */ });
    }, 400);
  }

  // ---- интерфейс: плитки тем на странице «Настройки» (index.html, #themeGrid) ----
  function list() { return order.map(function (id) { return themes[id]; }); }

  // Цвета для мини-превью плитки. У тёмной темы по умолчанию vars пустой — берём значения из css/app.css.
  var PREVIEW = { '--bg': '#09070f', '--bg2': '#0d0a16', '--panel': '#131020', '--tx-main': '#f5f3f9', '--mu': '#948fa3', '--ac': '#ff7a1a' };
  function pv(t, k) { return t.vars[k] || PREVIEW[k]; }

  function buildList() {
    var grid = document.getElementById('themeGrid');
    if (!grid) return;
    while (grid.firstChild) grid.removeChild(grid.firstChild);
    order.forEach(function (id) {
      var t = themes[id];
      var b = document.createElement('button');
      b.type = 'button';
      b.className = 'theme-tile';
      b.setAttribute('data-id', id);
      b.setAttribute('role', 'radio');
      b.setAttribute('aria-label', t.name);
      b.style.setProperty('--p-bg', pv(t, '--bg'));
      b.style.setProperty('--p-bg2', pv(t, '--bg2'));
      b.style.setProperty('--p-panel', pv(t, '--panel'));
      b.style.setProperty('--p-tx', pv(t, '--tx-main'));
      b.style.setProperty('--p-mu', pv(t, '--mu'));
      b.style.setProperty('--p-ac', pv(t, '--ac'));
      var prev = document.createElement('span');
      prev.className = 'th-pv';
      prev.innerHTML = '<i class="r"></i><i class="m"><b></b><em></em></i>';
      var nm = document.createElement('span');
      nm.className = 'th-nm';
      var label = document.createElement('span');
      label.textContent = t.name;
      nm.appendChild(label);
      if (t.friends) {
        var fr = document.createElement('span');
        fr.className = 'th-fr';
        fr.textContent = 'для друзей';
        nm.appendChild(fr);
      }
      nm.insertAdjacentHTML('beforeend', '<svg class="ck" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.500"/></svg>');
      b.appendChild(prev);
      b.appendChild(nm);
      grid.appendChild(b);
    });
    paint();
  }

  function paint() {
    var grid = document.getElementById('themeGrid');
    if (!grid) return;
    [].slice.call(grid.querySelectorAll('.theme-tile')).forEach(function (b) {
      var on = b.getAttribute('data-id') === current;
      b.classList.toggle('on', on);
      b.setAttribute('aria-checked', on ? 'true' : 'false');
    });
    var ed = document.getElementById('customEd');
    if (ed) ed.hidden = current !== 'custom';
  }

  var FIELDS = [['cthAc', 'ac'], ['cthBg', 'bg'], ['cthPn', 'pn'], ['cthTx', 'tx']];
  function syncEditor(skip) {
    FIELDS.forEach(function (f) {
      var inp = document.getElementById(f[0]), val = document.getElementById(f[0] + 'V');
      if (inp && inp !== skip) inp.value = cfg[f[1]];
      if (val) val.textContent = cfg[f[1]].toUpperCase();
    });
  }
  function editCustom(k, v, skip) {
    if (!HEX.test(v)) return;
    cfg[k] = v.toLowerCase();
    saveCustom();
    refreshCustom();
    syncEditor(skip);
    buildList();
  }

  // ---- старт: сразу, до показа окна ----
  // ---- «Своя тема»: пользователь выбирает 4 цвета, остальное считается ----
  var CKEY = 'ffla-theme-custom';
  var CDEF = { ac: '#ff7a1a', bg: '#09070f', pn: '#131020', tx: '#f5f3f9' };
  var ACCENTS = ['#ff7a1a', '#f43f5e', '#ec4899', '#a78bfa', '#38bdf8', '#34d399', '#a3e635', '#facc15'];
  var cfg = { ac: CDEF.ac, bg: CDEF.bg, pn: CDEF.pn, tx: CDEF.tx };

  function lum(hex) { var c = rgbOf(hex).map(function (n) { n /= 255; return n <= 0.03928 ? n / 12.92 : Math.pow((n + 0.055) / 1.055, 2.4); }); return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]; }

  function loadCustom() {
    var o = null;
    try { o = JSON.parse(localStorage.getItem(CKEY) || 'null'); } catch (e) { /* нет сохранённого */ }
    cfg = { ac: CDEF.ac, bg: CDEF.bg, pn: CDEF.pn, tx: CDEF.tx };
    if (o && typeof o === 'object') ['ac', 'bg', 'pn', 'tx'].forEach(function (k) { if (typeof o[k] === 'string' && HEX.test(o[k])) cfg[k] = o[k].toLowerCase(); });
  }

  function customTheme() {
    var light = lum(cfg.bg) > 0.4;
    var v = {
      '--bg': cfg.bg, '--panel': cfg.pn, '--tx-main': cfg.tx,
      '--bg0': mix(cfg.bg, '#000000', light ? 0.06 : 0.4),
      '--bg2': mix(cfg.bg, cfg.pn, 0.5),
      '--mu': mix(cfg.tx, cfg.bg, 0.45),
      '--ac': cfg.ac, '--ac2': mix(cfg.ac, '#000000', 0.2), '--ac-hi': mix(cfg.ac, '#ffffff', 0.2),
      '--on-ac': lum(cfg.ac) > 0.35 ? '#111111' : '#ffffff',
      '--am': cfg.ac, '--ov': light ? '#000000' : '#ffffff', '--sh': light ? '#2a2450' : '#000000'
    };
    if (light) { v['--ok'] = '#15803d'; v['--err'] = '#dc2626'; v['--warn'] = '#a16207'; v['--bad'] = '#c53a33'; v['--knob'] = '#ffffff'; }
    return { id: 'custom', name: 'Своя тема', scheme: light ? 'light' : 'dark', lines: light ? [0.12, 0.2] : [0.08, 0.14], vars: v };
  }

  function saveCustom() {
    try { localStorage.setItem(CKEY, JSON.stringify(cfg)); } catch (e) { /* не сохранилось */ }
  }

  // Пересчитать тему из cfg; если она выбрана сейчас, сразу применить
  function refreshCustom() {
    var c = clean(customTheme());
    if (!themes.custom) order.push('custom');
    themes.custom = c;
    if (current === 'custom') { apply('custom'); exportTheme(); }
  }

  // ---- темы из других программ FoxFire ----
  // Формат файла: {app, v, name, scheme, vars:{'--имя':'#RRGGBB'}, lines?, rev?}. Копия темы хранится здесь (localStorage),
  // поэтому остаётся и после удаления той программы. rev есть только у «_global.json» от Hub («Применить ко всем»).
  var IKEY = 'ffla-theme-imp', RKEY = 'ffla-theme-rev', FKEY = 'ffla-theme-follow';
  function slug(s) { return String(s).toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 24); }
  function parseExternal(text) {
    var o; try { o = JSON.parse(text); } catch (e) { return null; }
    if (!o || typeof o !== 'object' || typeof o.app !== 'string') return null;
    var app = o.app.replace(/[^\wА-Яа-яЁё .-]/g, '').trim().slice(0, 30), sid = slug(app);
    if (!app || !sid || sid === 'liveassist') return null; // свою же тему не импортируем
    var nm = typeof o.name === 'string' && o.name.trim() ? o.name.trim().slice(0, 24) : 'тема';
    var t = clean({ id: 'ext-' + sid, name: app + ': ' + nm, scheme: o.scheme, vars: o.vars, lines: o.lines, src: app });
    if (!t || !Object.keys(t.vars).length) return null;
    return { theme: t, rev: typeof o.rev === 'number' ? o.rev : 0 };
  }
  function readImported() {
    var a = []; try { a = JSON.parse(localStorage.getItem(IKEY) || '[]'); } catch (e) { /* пусто */ }
    return Array.isArray(a) ? a.slice(0, 12) : [];
  }
  function loadImported() {
    readImported().forEach(function (t) { var c = clean(t); if (c && /^ext-/.test(c.id) && Object.keys(c.vars).length) register(c); });
  }
  function importTheme(t) {
    register(t);
    var a = readImported().filter(function (x) { return x && x.id !== t.id; });
    a.push(t);
    try { localStorage.setItem(IKEY, JSON.stringify(a.slice(-12))); } catch (e) { /* не сохранилось */ }
    buildList();
  }
  function clearImported() {
    readImported().forEach(function (t) { if (t && typeof t.id === 'string') unregister(t.id); });
    try { localStorage.removeItem(IKEY); } catch (e) { /* ок */ }
    buildList();
  }
  function showFound(found) {
    var box = document.getElementById('thFound');
    if (!box) return;
    while (box.firstChild) box.removeChild(box.firstChild);
    if (!found.length) {
      var p = document.createElement('span'); p.className = 'mu'; p.textContent = 'Тем других программ пока не найдено.'; box.appendChild(p);
      return;
    }
    found.forEach(function (f) {
      var b = document.createElement('button'); b.type = 'button'; b.textContent = f.theme.name + ' — применить';
      b.addEventListener('click', function () { importTheme(f.theme); setTheme(f.theme.id); });
      box.appendChild(b);
    });
  }
  function scanThemes() {
    var api = window.SA && window.SA.api;
    if (!api || !api.themeDiscover) { showFound([]); return; }
    api.themeDiscover().then(function (list) { showFound((list || []).map(parseExternal).filter(Boolean)); }, function () { showFound([]); });
  }
  function followOn() { try { return localStorage.getItem(FKEY) !== '0'; } catch (e) { return true; } }
  // Hub нажал «Применить ко всем»: в _global.json новый rev → берём тему (один раз на каждый rev; потом можно выбрать другую)
  function pollGlobal() {
    var api = window.SA && window.SA.api;
    if (!followOn() || !api || !api.themeGlobal) return;
    api.themeGlobal().then(function (text) {
      var f = text ? parseExternal(text) : null;
      if (!f || !f.rev) return;
      var seen = 0; try { seen = Number(localStorage.getItem(RKEY)) || 0; } catch (e) { /* нет */ }
      if (f.rev === seen) return;
      try { localStorage.setItem(RKEY, String(f.rev)); } catch (e) { /* не сохранилось */ }
      importTheme(f.theme); setTheme(f.theme.id);
    }, function () { /* файла нет или вне приложения */ });
  }

  loadCustom();
  BUILTIN.forEach(register);
  refreshCustom();
  loadImported();
  apply(read());

  function init() {
    // api.js позже создаёт общий объект window.SA заново, поэтому подключаем методы к нему уже после загрузки всех скриптов
    window.SA = window.SA || {};
    window.SA.setTheme = setTheme;
    window.SA.getTheme = function () { return current; };
    window.SA.themes = { list: list, register: register, unregister: unregister };

    var grid = document.getElementById('themeGrid');
    if (grid) grid.addEventListener('click', function (e) {
      var b = e.target.closest ? e.target.closest('.theme-tile') : null;
      if (b && grid.contains(b)) setTheme(b.getAttribute('data-id'));
    });
    FIELDS.forEach(function (f) {
      var inp = document.getElementById(f[0]);
      if (inp) inp.addEventListener('input', function () { editCustom(f[1], inp.value, inp); });
    });
    var sw = document.getElementById('cthSw');
    if (sw) {
      ACCENTS.forEach(function (c) {
        var b = document.createElement('button');
        b.type = 'button'; b.setAttribute('aria-label', 'Акцент ' + c); b.style.background = c;
        b.addEventListener('click', function () { editCustom('ac', c); });
        sw.appendChild(b);
      });
    }
    var rs = document.getElementById('cthReset');
    if (rs) rs.addEventListener('click', function () {
      cfg = { ac: CDEF.ac, bg: CDEF.bg, pn: CDEF.pn, tx: CDEF.tx };
      saveCustom(); refreshCustom(); syncEditor(); buildList();
    });
    syncEditor();
    buildList();
    exportTheme();

    var bs = document.getElementById('thScan'), bc = document.getElementById('thClear'), fl = document.getElementById('thFollow');
    if (bs) bs.addEventListener('click', scanThemes);
    if (bc) bc.addEventListener('click', clearImported);
    if (fl) {
      fl.checked = followOn();
      fl.addEventListener('change', function () { try { localStorage.setItem(FKEY, fl.checked ? '1' : '0'); } catch (e) { /* ок */ } if (fl.checked) pollGlobal(); });
    }
    scanThemes();
    pollGlobal();
    setInterval(pollGlobal, 5000);
    window.addEventListener('focus', pollGlobal);

    // Выбор сделан в другом окне (главное окно ↔ вынесенное) — подхватываем сразу
    window.addEventListener('storage', function (e) {
      if (e.key === CKEY) { loadCustom(); refreshCustom(); syncEditor(); buildList(); return; }
      if (e.key === IKEY) { loadImported(); buildList(); return; }
      if (e.key !== KEY && e.key !== null) return;
      apply(e.key === null ? DEFAULT : (themes[e.newValue] ? e.newValue : DEFAULT));
      paint();
    });
    // Сменился стиль «Строгий / Мягкий»: у не-тёмных тем «мягкий» цвет текста считается от темы, пересчитываем по событию, не по таймеру
    if (window.MutationObserver) {
      new MutationObserver(function () { apply(current); }).observe(root, { attributes: true, attributeFilter: ['data-style'] });
    }
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
