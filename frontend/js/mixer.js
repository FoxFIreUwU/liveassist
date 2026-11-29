/* mixer.js — Микшер: громкость каждой программы в Windows и «Защита от оглушения».
   Rust (src-tauri/src/mixer/) читает звуковую службу Windows и присылает сюда готовое состояние:
     • событие `mixer-changed` — программы, громкости, устройства, настройки ограничителя (полное состояние, поле `rev`);
     • событие `mixer-levels`  — уровни звука для индикаторов и «приглушено на N%» (только пока микшер виден).
   Здесь четыре дела и ничего больше:
     1) рисует список программ в `#mx` (страница «Микшер») и `#mx2` (блок на «Обзоре») по состоянию из Rust;
     2) отправляет в Rust то, что сделал пользователь: ползунки, «выключить звук», устройство, ограничитель;
     3) сообщает Rust, виден ли микшер (`mixerWatch`), чтобы тот не измерял звук зря;
     4) не придумывает данных: нет программ — честное «сейчас никто не играет», нет Windows — пояснение.
   Имена программ приходят из Windows — в HTML их не вставляем, только textContent.
   Верхняя часть файла (`core`) — чистые функции без документа; их проверяет tests/mixer.test.js. */
(function (root) {
  'use strict';

  // ——— чистое ядро —————————————————————————————————————————————————————

  function clampInt(v, lo, hi, def) {
    var n = typeof v === 'number' ? v : parseFloat(v);
    if (!isFinite(n)) return def;
    n = Math.round(n);
    return n < lo ? lo : n > hi ? hi : n;
  }
  function str(v, max) { return typeof v === 'string' ? v.slice(0, max || 200) : ''; }

  var MODES = ['global', 'custom', 'off', 'ignore'];
  var HAS = Object.prototype.hasOwnProperty;

  // Личные настройки программ от Rust → { ключ: { mode, threshold, maxCut } }.
  function normRules(r) {
    var out = {};
    if (!r || typeof r !== 'object') return out;
    Object.keys(r).slice(0, 64).forEach(function (k) {
      var x = r[k];
      if (!k || k === '__proto__' || !x || typeof x !== 'object') return;
      out[str(k, 80)] = {
        mode: MODES.indexOf(x.mode) >= 0 ? x.mode : 'global',
        threshold: clampInt(x.threshold, 50, 100, 95),
        maxCut: clampInt(x.maxCut, 10, 90, 50)
      };
    });
    return out;
  }

  // Правило программы (если своих настроек нет — «как у всех»).
  function ruleOf(rules, key) {
    return rules && HAS.call(rules, key) ? rules[key] : { mode: 'global', threshold: 95, maxCut: 50 };
  }

  // Готовые скорости ограничителя: снижение и возврат, мс.
  var PRESETS = { soft: { attack: 250, release: 4000 }, std: { attack: 50, release: 2000 }, hard: { attack: 20, release: 800 } };
  function presetFor(attack, release) {
    var names = Object.keys(PRESETS);
    for (var i = 0; i < names.length; i++) {
      if (PRESETS[names[i]].attack === attack && PRESETS[names[i]].release === release) return names[i];
    }
    return 'custom';
  }
  // 50 → «50 мс», 2000 → «2 с», 2500 → «2,5 с».
  function fmtMs(ms) {
    if (ms < 1000) return ms + ' мс';
    return (Math.round(ms / 100) / 10).toString().replace('.', ',') + ' с';
  }

  // Состояние от Rust → безопасный объект. Всё лишнее и странное отбрасывается.
  function normalize(v) {
    if (!v || typeof v !== 'object' || typeof v.rev !== 'number') return null;
    var dev = v.device && typeof v.device === 'object' ? v.device : {};
    var list = (Array.isArray(dev.list) ? dev.list : []).filter(function (d) {
      return d && typeof d.id === 'string' && d.id && typeof d.name === 'string';
    }).slice(0, 30).map(function (d) { return { id: str(d.id), name: str(d.name), isDefault: !!d.isDefault }; });
    var apps = (Array.isArray(v.apps) ? v.apps : []).filter(function (a) {
      return a && typeof a.key === 'string' && a.key && typeof a.name === 'string';
    }).slice(0, 60).map(function (a) {
      return {
        key: str(a.key, 80), name: str(a.name, 80) || str(a.key, 80),
        pid: clampInt(a.pid, 0, 4294967295, 0), count: clampInt(a.count, 1, 999, 1),
        volume: clampInt(a.volume, 0, 100, 0), muted: !!a.muted
      };
    });
    var m = v.master && typeof v.master === 'object' ? { volume: clampInt(v.master.volume, 0, 100, 0), muted: !!v.master.muted } : null;
    var l = v.limiter && typeof v.limiter === 'object' ? v.limiter : {};
    return {
      rev: v.rev, supported: !!v.supported, note: str(v.note, 300) || null,
      device: { selected: str(dev.selected), activeName: str(dev.activeName) || null, list: list },
      master: m, apps: apps,
      limiter: {
        enabled: !!l.enabled, threshold: clampInt(l.threshold, 50, 100, 95), maxCut: clampInt(l.maxCut, 10, 90, 50),
        attack: clampInt(l.attack, 20, 1000, 50), release: clampInt(l.release, 300, 8000, 2000)
      },
      rules: normRules(v.rules)
    };
  }

  // Цвет значка программы по названию (как в макете).
  function appHue(name) {
    var s = 0, n = String(name);
    for (var i = 0; i < n.length; i++) s += n.charCodeAt(i);
    return ['t', 'y', 'd', 'm', 's'][s % 5];
  }

  // Первая буква названия (с учётом символов вне основной плоскости).
  function initial(name) {
    var ch = Array.from(String(name))[0] || '?';
    return ch.toUpperCase();
  }

  // «приглушено на N%» — меньше 3% не показываем, это шум округления.
  function cutLabel(c) { return c >= 3 ? 'приглушено на ' + c + '%' : ''; }

  // Заливка дорожки ползунка (--v) в процентах для любого диапазона.
  function fillPct(value, min, max) { return Math.round((value - min) / (max - min) * 1000) / 10 + '%'; }

  // Подписи в выпадающем списке устройств: «по умолчанию» + остальные.
  function deviceItems(dev) {
    var def = dev.list.filter(function (d) { return d.isDefault; })[0];
    var items = [{ v: '', t: (def ? def.name : dev.activeName || 'Устройство') + ' (по умолчанию)' }];
    dev.list.forEach(function (d) { if (!d.isDefault) items.push({ v: d.id, t: d.name }); });
    if (dev.selected && !items.some(function (i) { return i.v === dev.selected; })) {
      items.push({ v: dev.selected, t: 'Выбранное устройство (сейчас недоступно)' });
    }
    return items;
  }

  // Нужно ли Rust измерять звук: окно видно, и открыта страница «Микшер» либо «Обзор» с блоком «Микшер».
  function shouldWatch(env) {
    if (env.hidden) return false;
    if (env.mixerOn) return true;
    return !!(env.homeOn && env.modPresent && !env.modHidden);
  }

  // Ограничитель частоты отправки: не чаще раза в `wait` мс на ключ, но последнее значение уходит обязательно.
  // clock = { now(), set(fn, ms) → id, clear(id) } — в тестах подменяется.
  function makeThrottle(send, wait, clock) {
    var last = {}, pending = {}, timers = {};
    function fire(k) {
      if (timers[k]) { clock.clear(timers[k]); timers[k] = 0; }
      last[k] = clock.now();
      var v = pending[k]; delete pending[k];
      send(k, v);
    }
    return {
      push: function (k, v) {
        pending[k] = v;
        var dt = k in last ? clock.now() - last[k] : wait;
        if (dt >= wait) fire(k);
        else if (!timers[k]) timers[k] = clock.set(function () { timers[k] = 0; if (k in pending) fire(k); }, wait - dt);
      },
      flush: function (k) { if (k in pending) fire(k); }
    };
  }

  var core = {
    clampInt: clampInt, normalize: normalize, appHue: appHue, initial: initial, cutLabel: cutLabel,
    fillPct: fillPct, deviceItems: deviceItems, shouldWatch: shouldWatch, makeThrottle: makeThrottle,
    ruleOf: ruleOf, presetFor: presetFor, fmtMs: fmtMs, PRESETS: PRESETS
  };
  if (typeof module !== 'undefined' && module.exports) module.exports = core;
  if (typeof document === 'undefined' || !root.SA) return;

  // ——— окно программы ———————————————————————————————————————————————————

  var SA = root.SA, api = SA.api, doc = root.document;
  var HOLD_MS = 700;          // столько после движения ползунка игнорируем «эхо» от Rust, чтобы ползунок не дёргался
  var view = null;            // последнее состояние от Rust
  var watching = false;
  var held = {};              // ключ → до какого времени пользователь держит ползунок
  var openKeys = {};          // ключ программы → открыта ли её панель настроек
  var devSig = '';
  // две витрины одного списка: страница (с PID) и блок на «Обзоре» (без PID)
  var lists = [
    { box: doc.getElementById('mx'), pid: true, rows: new Map(), empty: null },
    { box: doc.getElementById('mx2'), pid: false, rows: new Map(), empty: null }
  ].filter(function (l) { return !!l.box; });

  var clock = {
    now: function () { return Date.now(); },
    set: function (fn, ms) { return root.setTimeout(fn, ms); },
    clear: function (id) { root.clearTimeout(id); }
  };
  function noop() { /* ошибка уже показана или не важна */ }
  function say(m) { if (typeof root.flash === 'function') root.flash(m); }
  function $id(id) { return doc.getElementById(id); }
  function el(tag, cls, text) {
    var e = doc.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  function isHeld(key) { return (held[key] || 0) > Date.now(); }
  function hold(key) { held[key] = Date.now() + HOLD_MS; }

  var ICON_ON = 'M4 9v6h4l5 4V5L8 9zM16 9a4 4 0 010 6';
  var ICON_OFF = 'M4 9v6h4l5 4V5L8 9zM17 9l4 6M21 9l-4 6';
  function icon(muted) {
    var NS = 'http://www.w3.org/2000/svg';
    var svg = doc.createElementNS(NS, 'svg'), p = doc.createElementNS(NS, 'path');
    svg.setAttribute('viewBox', '0 0 24 24'); svg.setAttribute('aria-hidden', 'true');
    p.setAttribute('d', muted ? ICON_OFF : ICON_ON);
    svg.appendChild(p);
    return svg;
  }

  // Строка программы: та же разметка и классы, что были в макете, поэтому дизайн не меняется.
  function mkRow(withPid, key) {
    var root_ = el('div', 'mr');
    var mono = el('div', 'mono'); mono.setAttribute('aria-hidden', 'true');
    var mb = el('div', 'mb'), mt = el('div', 'mt');
    var nameBox = el('span'), nameT = doc.createTextNode('');
    nameBox.appendChild(nameT);
    var pid = null;
    if (withPid) { nameBox.appendChild(doc.createTextNode(' ')); pid = el('span', 'mu pid'); nameBox.appendChild(pid); }
    var lim = el('span', 'mu pid lm'); lim.hidden = true; nameBox.appendChild(lim);
    var vl = el('b', 'vl');
    mt.appendChild(nameBox); mt.appendChild(vl);
    var lv = el('div', 'lv'), lvi = el('i'); lv.appendChild(lvi);
    var sl = el('input', 'sl'); sl.type = 'range'; sl.min = '0'; sl.max = '100'; sl.dataset.k = key;
    mb.appendChild(mt); mb.appendChild(lv); mb.appendChild(sl);
    var btn = el('button', 'rb'); btn.dataset.m = key;
    root_.appendChild(mono); root_.appendChild(mb);
    var row = { root: root_, mono: mono, nameT: nameT, pid: pid, lim: lim, vl: vl, lv: lvi, sl: sl, btn: btn, muted: null, panel: null };
    if (withPid) {
      // на странице «Микшер» рядом с кнопкой звука — кнопка личных настроек программы
      var rbs = el('div', 'rbs'), gear = el('button', 'rb gb'); gear.dataset.g = key; gear.title = 'Настройки ограничителя для этой программы';
      gear.setAttribute('aria-label', 'Настройки ограничителя: ' + key);
      gear.appendChild(gearIcon());
      rbs.appendChild(gear); rbs.appendChild(btn); root_.appendChild(rbs);
      mkPanel(row, key); row.gear = gear;
      root_.appendChild(row.panel);
    } else {
      root_.appendChild(btn);
    }
    return row;
  }

  function gearIcon() {
    var NS = 'http://www.w3.org/2000/svg';
    var svg = doc.createElementNS(NS, 'svg'), p = doc.createElementNS(NS, 'path');
    svg.setAttribute('viewBox', '0 0 24 24'); svg.setAttribute('aria-hidden', 'true');
    p.setAttribute('d', 'M4 7h9M17 7h3M4 17h3M11 17h9M15 4v6M9 14v6');
    svg.appendChild(p);
    return svg;
  }

  var MODE_TEXT = [['global', 'Как у всех'], ['custom', 'Свои настройки'], ['off', 'Не ограничивать'], ['ignore', 'Не считать источником звука']];
  var MODE_HINT = {
    global: 'Работают общие настройки защиты от оглушения.',
    custom: 'Для этой программы свой порог и свой предел снижения. Работает, пока защита включена.',
    off: 'Полоска звука видна, но громкость этой программы микшер не трогает.',
    ignore: 'Для программ, которые только записывают звук (OBS, захват экрана). У них нет своей полоски, защита их не касается.'
  };

  // Панель личных настроек программы: режим и, для «Свои настройки», свой порог и предел снижения.
  function mkPanel(r, key) {
    var p = el('div', 'rp'); p.hidden = true;
    var lab = el('label', 'mu', 'Для этой программы');
    var sel = el('select'); sel.dataset.rm = key;
    MODE_TEXT.forEach(function (m) { var o = doc.createElement('option'); o.value = m[0]; o.textContent = m[1]; sel.appendChild(o); });
    lab.appendChild(sel);
    var hint = el('p', 'mu rph');
    var cust = el('div', 'mxh rpc');
    function slider(kind, title, min, max) {
      var box = el('div', 'mxm'), mt = el('div', 'rpt'), v = el('span', 'bigv');
      mt.appendChild(el('span', 'mu', title)); mt.appendChild(v);
      var sl = el('input', 'sl'); sl.type = 'range'; sl.min = String(min); sl.max = String(max);
      sl.dataset.rk = key; sl.dataset.rt = kind; sl.setAttribute('aria-label', title + ': ' + key);
      box.appendChild(mt); box.appendChild(sl);
      return { box: box, sl: sl, v: v };
    }
    var th = slider('th', 'Порог громкости', 50, 100), cut = slider('cut', 'Максимальное снижение', 10, 90);
    cust.appendChild(th.box); cust.appendChild(cut.box);
    p.appendChild(lab); p.appendChild(hint); p.appendChild(cust);
    r.panel = p; r.sel = sel; r.hint = hint; r.cust = cust; r.th = th; r.cut = cut;
  }

  function fillRule(r, key) {
    if (!r.panel) return;
    var rule = ruleOf(view.rules, key), open = !!openKeys[key], busy = isHeld('r:' + key);
    r.panel.hidden = !open;
    r.gear.classList.toggle('open', open);
    r.gear.classList.toggle('hasrule', rule.mode !== 'global');
    r.root.classList.toggle('ig', rule.mode === 'ignore');
    if (!busy) r.sel.value = rule.mode;
    r.hint.textContent = MODE_HINT[rule.mode] || '';
    r.cust.hidden = rule.mode !== 'custom';
    if (!busy) {
      setSlider(r.th.sl, r.th.v, rule.threshold, 50, 100, '%');
      setSlider(r.cut.sl, r.cut.v, rule.maxCut, 10, 90, '%');
    }
  }

  function fillRow(r, a) {
    r.root.classList.toggle('m', a.muted);
    r.mono.textContent = initial(a.name);
    r.mono.className = 'mono ' + appHue(a.name);
    if (r.nameT.nodeValue !== a.name) r.nameT.nodeValue = a.name;
    if (r.pid) r.pid.textContent = 'PID ' + a.pid + (a.count > 1 ? ' ×' + a.count : '');
    r.vl.textContent = a.volume + '%';
    r.sl.setAttribute('aria-label', 'Громкость: ' + a.name);
    if (!isHeld(a.key)) { r.sl.value = a.volume; r.sl.style.setProperty('--v', a.volume + '%'); }
    r.btn.className = 'rb' + (a.muted ? ' on' : '');
    r.btn.setAttribute('aria-label', (a.muted ? 'Включить звук: ' : 'Выключить звук: ') + a.name);
    r.btn.title = a.muted ? 'Включить звук' : 'Выключить звук';
    if (r.muted !== a.muted) { r.muted = a.muted; r.btn.replaceChildren(icon(a.muted)); }
    fillRule(r, a.key);
  }

  // Приводит список на экране к списку от Rust, не пересоздавая живые строки (иначе ползунок «вылетает» из руки).
  function renderList(l, v) {
    if (!l.empty) {
      l.empty = el('p', 'mu mxe'); l.empty.style.padding = '10px 0';
      l.box.appendChild(l.empty);
    }
    var seen = {}, prev = null;
    v.apps.forEach(function (a) {
      seen[a.key] = true;
      var r = l.rows.get(a.key);
      if (!r) { r = mkRow(l.pid, a.key); l.rows.set(a.key, r); }
      fillRow(r, a);
      var want = prev ? prev.nextSibling : l.box.firstChild;
      if (r.root !== want) l.box.insertBefore(r.root, want);
      prev = r.root;
    });
    l.rows.forEach(function (r, k) { if (!seen[k]) { r.root.remove(); l.rows.delete(k); } });
    var text = '';
    if (!v.supported) text = v.note || 'Микшер здесь недоступен.';
    else if (!v.apps.length) text = v.note || 'Сейчас ни одна программа не воспроизводит звук. Включите музыку, игру или видео — программа появится здесь.';
    l.empty.textContent = text;
    l.empty.hidden = !text;
    l.box.appendChild(l.empty);   // подпись всегда после строк
  }

  function renderNote(v) {
    var n = $id('mxNote');
    if (!n) return;
    // заметка про устройство видна, даже если программы есть
    var text = v.supported && v.apps.length ? (v.note || '') : '';
    n.textContent = text; n.hidden = !text;
  }

  function renderDevice(v) {
    var sel = $id('dev');
    if (!sel) return;
    var items = deviceItems(v.device);
    var sig = items.map(function (i) { return i.v + '|' + i.t; }).join('\n');
    if (sig !== devSig) {
      devSig = sig;
      sel.replaceChildren.apply(sel, items.map(function (i) {
        var o = doc.createElement('option'); o.value = i.v; o.textContent = i.t; return o;
      }));
    }
    if (!isHeld('#dev')) sel.value = v.device.selected;
    sel.disabled = !v.supported;
  }

  function setSlider(sl, label, value, min, max, suffix) {
    sl.value = value; sl.style.setProperty('--v', fillPct(value, min, max));
    if (label) label.textContent = value + suffix;
  }

  function renderMaster(v) {
    var sl = $id('mv'), lb = $id('mvl');
    if (!sl) return;
    sl.disabled = !v.master;
    if (v.master && (!isHeld('#master') || (lb && lb.textContent === '—'))) setSlider(sl, lb, v.master.volume, 0, 100, '%');
    if (!v.master && lb) lb.textContent = '—';
  }

  function renderLimiter(v) {
    var on = $id('limOn'), th = $id('limTh'), cut = $id('limCut');
    if (!on || !th || !cut) return;
    on.disabled = th.disabled = cut.disabled = !v.supported;
    if (!isHeld('#limOn')) on.checked = v.limiter.enabled;
    if (!isHeld('#limTh')) setSlider(th, $id('limThv'), v.limiter.threshold, 50, 100, '%');
    if (!isHeld('#limCut')) setSlider(cut, $id('limCv'), v.limiter.maxCut, 10, 90, '%');
    var at = $id('limAt'), rel = $id('limRel'), pre = $id('limPre');
    if (!at || !rel || !pre) return;
    at.disabled = rel.disabled = pre.disabled = !v.supported;
    if (!isHeld('#limAt')) { setSlider(at, null, v.limiter.attack, 20, 1000, ''); setMs($id('limAv'), v.limiter.attack); }
    if (!isHeld('#limRel')) { setSlider(rel, null, v.limiter.release, 300, 8000, ''); setMs($id('limRv'), v.limiter.release); }
    if (!isHeld('#limPre')) pre.value = presetFor(v.limiter.attack, v.limiter.release);
  }

  function setMs(label, ms) { if (label) label.textContent = fmtMs(ms); }

  function render() {
    if (!view) return;
    lists.forEach(function (l) { renderList(l, view); });
    renderNote(view); renderDevice(view); renderMaster(view); renderLimiter(view);
  }

  function apply(raw) {
    var n = normalize(raw);
    if (!n) return;
    if (view && n.rev < view.rev) return;      // устаревшее состояние
    view = n;
    render();
  }

  // Уровни звука: меняем только полоски и подпись «приглушено», ничего не перестраиваем.
  function applyLevels(items) {
    if (!view || !Array.isArray(items)) return;
    items.forEach(function (it) {
      if (!it || typeof it.k !== 'string') return;
      var l = clampInt(it.l, 0, 100, 0), t = cutLabel(clampInt(it.c, 0, 100, 0));
      lists.forEach(function (ls) {
        var r = ls.rows.get(it.k);
        if (!r) return;
        r.lv.style.setProperty('--lv', l);
        if (r.lim.textContent !== t) { r.lim.textContent = t; r.lim.hidden = !t; }
      });
    });
  }

  function zeroLevels() {
    lists.forEach(function (ls) {
      ls.rows.forEach(function (r) { r.lv.style.setProperty('--lv', 0); r.lim.textContent = ''; r.lim.hidden = true; });
    });
  }

  // ——— действия пользователя ———————————————————————————————————————————

  var sendVol = makeThrottle(function (key, v) {
    api.mixerSetVolume(key, v).then(null, function (e) { say(e.message); });
  }, 50, clock);
  var sendMaster = makeThrottle(function (k, v) {
    api.mixerSetMaster(v).then(null, function (e) { say(e.message); });
  }, 50, clock);
  var sendLim = makeThrottle(function () { pushLimiter(); }, 150, clock);

  function pushLimiter() {
    var on = $id('limOn'), th = $id('limTh'), cut = $id('limCut'), at = $id('limAt'), rel = $id('limRel');
    var a = at ? +at.value : 50, r = rel ? +rel.value : 2000;
    api.mixerSetLimiter(on.checked, +th.value, +cut.value, a, r).then(null, function (e) { say(e.message); });
  }

  // Личные настройки программы уходят в Rust не чаще раза в 150 мс на программу.
  var sendRule = makeThrottle(function (key) { pushRule(key); }, 150, clock);
  function pushRule(key) {
    if (!view) return;
    var rule = ruleOf(view.rules, key);
    api.mixerSetRule(key, rule.mode, rule.threshold, rule.maxCut).then(null, function (e) {
      say(e.message);
      api.mixerGet().then(apply, noop);
    });
  }
  function setRuleLocal(key, patch) {
    if (!view) return;
    var cur = ruleOf(view.rules, key);
    view.rules[key] = {
      mode: patch.mode || cur.mode,
      threshold: patch.threshold != null ? patch.threshold : cur.threshold,
      maxCut: patch.maxCut != null ? patch.maxCut : cur.maxCut
    };
  }

  function findApp(key) {
    return view ? view.apps.filter(function (a) { return a.key === key; })[0] : null;
  }

  // Ползунок программы: показываем сразу (в обеих витринах), в Rust отправляем не чаще 20 раз в секунду.
  function onInput(e) {
    var t = e.target;
    if (!t || t.tagName !== 'INPUT' || !t.dataset || !t.dataset.k) return;
    var key = t.dataset.k, v = clampInt(t.value, 0, 100, 0), a = findApp(key);
    hold(key);
    if (a) a.volume = v;
    lists.forEach(function (l) {
      var r = l.rows.get(key);
      if (!r) return;
      r.vl.textContent = v + '%';
      if (r.sl !== t) r.sl.value = v;
      r.sl.style.setProperty('--v', v + '%');
    });
    sendVol.push(key, v);
  }

  function onChange(e) {
    var t = e.target;
    if (!t || t.tagName !== 'INPUT' || !t.dataset || !t.dataset.k) return;
    sendVol.flush(t.dataset.k);
    hold(t.dataset.k);
  }

  function onClick(e) {
    var gb = e.target && e.target.closest ? e.target.closest('button[data-g]') : null;
    if (gb) {
      openKeys[gb.dataset.g] = !openKeys[gb.dataset.g];
      render();
      return;
    }
    var bt = e.target && e.target.closest ? e.target.closest('button[data-m]') : null;
    if (!bt) return;
    var key = bt.dataset.m, a = findApp(key);
    if (!a) return;
    a.muted = !a.muted;
    render();
    api.mixerSetMute(key, a.muted).then(null, function (err) {
      say(err.message);
      api.mixerGet().then(apply, noop);
    });
  }

  // Панель программы: выбор режима и свои ползунки.
  function onRuleChange(e) {
    var t = e.target;
    if (!t || t.tagName !== 'SELECT' || !t.dataset || !t.dataset.rm) return;
    var key = t.dataset.rm;
    hold('r:' + key);
    setRuleLocal(key, { mode: t.value });
    render();
    sendRule.push(key, 1);
    sendRule.flush(key);
  }
  function onRuleInput(e) {
    var t = e.target;
    if (!t || t.tagName !== 'INPUT' || !t.dataset || !t.dataset.rk) return;
    var key = t.dataset.rk, v = clampInt(t.value, 0, 100, 0);
    hold('r:' + key);
    if (t.dataset.rt === 'th') setRuleLocal(key, { threshold: clampInt(v, 50, 100, 95) });
    else setRuleLocal(key, { maxCut: clampInt(v, 10, 90, 50) });
    var rule = ruleOf(view.rules, key), r = lists[0] && lists[0].rows.get(key);
    if (r && r.th) {
      setSlider(r.th.sl, r.th.v, rule.threshold, 50, 100, '%');
      setSlider(r.cut.sl, r.cut.v, rule.maxCut, 10, 90, '%');
    }
    sendRule.push(key, 1);
  }
  function onRuleDone(e) {
    var t = e.target;
    if (!t || t.tagName !== 'INPUT' || !t.dataset || !t.dataset.rk) return;
    sendRule.flush(t.dataset.rk);
    hold('r:' + t.dataset.rk);
  }

  lists.forEach(function (l) {
    l.box.addEventListener('input', onRuleInput);
    l.box.addEventListener('change', onRuleChange);
    l.box.addEventListener('change', onRuleDone);
    l.box.addEventListener('input', onInput);
    l.box.addEventListener('change', onChange);
    l.box.addEventListener('click', onClick);
  });

  var mv = $id('mv');
  if (mv) {
    mv.addEventListener('input', function () {
      var v = clampInt(mv.value, 0, 100, 0);
      hold('#master');
      setSlider(mv, $id('mvl'), v, 0, 100, '%');
      if (view && view.master) view.master.volume = v;
      sendMaster.push('m', v);
    });
    mv.addEventListener('change', function () { sendMaster.flush('m'); hold('#master'); });
  }

  var dev = $id('dev');
  if (dev) {
    dev.addEventListener('change', function () {
      hold('#dev');
      api.mixerSetDevice(dev.value || null).then(null, function (e) {
        say(e.message);
        api.mixerGet().then(apply, noop);
      });
    });
  }

  var limOn = $id('limOn'), limTh = $id('limTh'), limCut = $id('limCut');
  if (limOn) limOn.addEventListener('change', function () { hold('#limOn'); pushLimiter(); });
  if (limTh) {
    limTh.addEventListener('input', function () {
      hold('#limTh'); setSlider(limTh, $id('limThv'), +limTh.value, 50, 100, '%'); sendLim.push('l', 1);
    });
    limTh.addEventListener('change', function () { sendLim.flush('l'); hold('#limTh'); });
  }
  var limAt = $id('limAt'), limRel = $id('limRel'), limPre = $id('limPre');
  if (limAt) {
    limAt.addEventListener('input', function () {
      hold('#limAt'); hold('#limPre'); setSlider(limAt, null, +limAt.value, 20, 1000, ''); setMs($id('limAv'), +limAt.value);
      if (limPre && limRel) limPre.value = presetFor(+limAt.value, +limRel.value);
      sendLim.push('l', 1);
    });
    limAt.addEventListener('change', function () { sendLim.flush('l'); hold('#limAt'); });
  }
  if (limRel) {
    limRel.addEventListener('input', function () {
      hold('#limRel'); hold('#limPre'); setSlider(limRel, null, +limRel.value, 300, 8000, ''); setMs($id('limRv'), +limRel.value);
      if (limPre && limAt) limPre.value = presetFor(+limAt.value, +limRel.value);
      sendLim.push('l', 1);
    });
    limRel.addEventListener('change', function () { sendLim.flush('l'); hold('#limRel'); });
  }
  if (limPre) {
    limPre.addEventListener('change', function () {
      var p = PRESETS[limPre.value];
      hold('#limPre');
      if (!p || !limAt || !limRel) return;          // «Свои» — ничего не меняем, ползунки двигает сам человек
      hold('#limAt'); hold('#limRel');
      setSlider(limAt, null, p.attack, 20, 1000, ''); setMs($id('limAv'), p.attack);
      setSlider(limRel, null, p.release, 300, 8000, ''); setMs($id('limRv'), p.release);
      pushLimiter();
    });
  }
  if (limCut) {
    limCut.addEventListener('input', function () {
      hold('#limCut'); setSlider(limCut, $id('limCv'), +limCut.value, 10, 90, '%'); sendLim.push('l', 1);
    });
    limCut.addEventListener('change', function () { sendLim.flush('l'); hold('#limCut'); });
  }

  // ——— виден ли микшер ————————————————————————————————————————————————————
  // Без таймеров: следим за переключением страниц, скрытием блока на «Обзоре» и сворачиванием окна.
  function sync() {
    var mod = doc.querySelector('.mod[data-id="mixer"]'), page = $id('mixer'), home = $id('home');
    var want = shouldWatch({
      hidden: doc.hidden,
      mixerOn: !!(page && page.classList.contains('on')),
      homeOn: !!(home && home.classList.contains('on')),
      modPresent: !!mod,
      modHidden: !!(mod && mod.hidden)
    });
    if (want === watching) return;
    watching = want;
    api.mixerWatch(want).then(null, noop);
    if (want) api.mixerGet().then(apply, noop);
    else zeroLevels();
  }

  if (typeof MutationObserver === 'function') {
    var mo = new MutationObserver(sync);
    ['mixer', 'home'].forEach(function (id) {
      var n = $id(id);
      if (n) mo.observe(n, { attributes: true, attributeFilter: ['class'] });
    });
    var modEl = doc.querySelector('.mod[data-id="mixer"]');
    if (modEl) mo.observe(modEl, { attributes: true, attributeFilter: ['hidden'] });
  }
  doc.addEventListener('visibilitychange', sync);

  api.onMixer(apply);
  api.onMixerLevels(applyLevels);
  api.mixerGet().then(apply, noop);
  sync();

  SA.mixer = function () { return view; };
})(typeof window !== 'undefined' ? window : globalThis);
