/* layout.js — раскладка «Окна стримера» как в DaVinci Resolve (этап 2): блоки делят окно на панели,
   границы между панелями тянутся мышью, блок можно бросить слева / справа / сверху / снизу от другого блока
   или в его середину (тогда он встанет ВКЛАДКОЙ).
   Раскладка — дерево из узлов двух видов:
     • «разделитель»  { t:'s', d:'row'|'col', c:[узлы], z:[доли] }
         d:'row' — дети стоят рядом (слева направо), d:'col' — один под другим; доли z в сумме дают 1;
     • «лист»         { t:'l', tabs:['chat','events'], a:'chat' } — один или несколько блоков-вкладок, a — открытая вкладка.
   Верхняя часть файла (`Core`) — чистые функции без документа и без Tauri; их проверяет tests/layout.test.js.
   Нижняя часть рисует дерево в #dash. Таймеров и опросов нет: всё делают события мыши и CSS (flex).
   Размер блока от количества данных не зависит: высоту и ширину панелям дают только доли и нижние пределы
   (MIN в app.js), а внутри панели блок сам прокручивается. Сохранение дерева на диск — этап 3. */
(function (root) {
  'use strict';

  // ——— чистое ядро —————————————————————————————————————————————————————

  var GUT = 14;    // ширина границы между панелями, px (как прежний промежуток между блоками)
  var TABH = 34;   // высота полосы вкладок, px

  function leaf(tabs, a) { return { t: 'l', tabs: tabs.slice(), a: a || tabs[0] }; }
  function split(d, c, z) {
    var s = { t: 's', d: d === 'row' ? 'row' : 'col', c: c, z: z || c.map(function () { return 1 / c.length; }) };
    return s;
  }
  function sum(a) { var s = 0; a.forEach(function (v) { s += v; }); return s; }
  function clone(n) { return n ? JSON.parse(JSON.stringify(n)) : null; }

  // Наводит порядок: пустые листы и разделители исчезают, разделитель с одним ребёнком заменяется ребёнком,
  // вложенный разделитель того же направления вливается в родителя, доли приводятся к сумме 1.
  function tidy(n) {
    if (!n) return null;
    if (n.t === 'l') {
      var seen = {};
      n.tabs = (n.tabs || []).filter(function (id) {
        if (typeof id !== 'string' || seen[id]) return false;
        seen[id] = 1; return true;
      });
      if (!n.tabs.length) return null;
      if (n.tabs.indexOf(n.a) < 0) n.a = n.tabs[0];
      return n;
    }
    var c = [], z = [], lost = 0;
    var raw = (n.c || []);
    var okZ = n.z && n.z.length === raw.length;
    raw.forEach(function (k, i) {
      var t = tidy(k);
      var w = okZ && n.z[i] > 0 ? n.z[i] : 1 / raw.length;
      // исчезнувшая панель отдаёт своё место соседу: предыдущему, а если её было первой — следующему
      if (!t) { if (z.length) z[z.length - 1] += w; else lost += w; return; }
      w += lost; lost = 0;
      if (t.t === 's' && t.d === n.d) {
        t.c.forEach(function (cc, j) { c.push(cc); z.push(w * t.z[j]); });
      } else { c.push(t); z.push(w); }
    });
    if (!c.length) return null;
    if (c.length === 1) return c[0];
    var s = sum(z);
    n.c = c; n.z = z.map(function (v) { return v / s; });
    return n;
  }

  function ids(n, out) {
    out = out || [];
    if (!n) return out;
    if (n.t === 'l') n.tabs.forEach(function (id) { out.push(id); });
    else n.c.forEach(function (k) { ids(k, out); });
    return out;
  }
  function leaves(n, out) {
    out = out || [];
    if (!n) return out;
    if (n.t === 'l') out.push(n); else n.c.forEach(function (k) { leaves(k, out); });
    return out;
  }
  function findLeaf(n, id) {
    var all = leaves(n);
    for (var i = 0; i < all.length; i++) if (all[i].tabs.indexOf(id) >= 0) return all[i];
    return null;
  }
  function parentOf(rootN, node) {
    if (!rootN || rootN === node || rootN.t === 'l') return null;
    for (var i = 0; i < rootN.c.length; i++) {
      if (rootN.c[i] === node) return { p: rootN, i: i };
      var r = parentOf(rootN.c[i], node);
      if (r) return r;
    }
    return null;
  }

  // Достаёт блок из дерева (вкладка уходит, пустая панель исчезает). Возвращает новый корень (или null).
  function detach(rootN, id) {
    var src = findLeaf(rootN, id);
    if (src) {
      src.tabs = src.tabs.filter(function (x) { return x !== id; });
      if (src.a === id) src.a = src.tabs[0];
    }
    return tidy(rootN);
  }

  // Кладёт блок, которого в дереве нет, рядом с панелью target или вкладкой в неё.
  // zone: 'left' | 'right' | 'top' | 'bottom' | 'center'
  function insert(rootN, id, target, zone) {
    if (!rootN || !target) return leaf([id]);
    if (zone === 'center') {
      target.tabs.push(id); target.a = id;
      return tidy(rootN);
    }
    var N = leaf([id]), d = (zone === 'left' || zone === 'right') ? 'row' : 'col';
    var before = (zone === 'left' || zone === 'top');
    var pr = parentOf(rootN, target);
    if (pr && pr.p.d === d) {
      var p = pr.p, i = pr.i, zt = p.z[i], at = before ? i : i + 1;
      p.z[i] = zt / 2;
      p.c.splice(at, 0, N);
      p.z.splice(at, 0, zt / 2);
    } else {
      var s = split(d, before ? [N, target] : [target, N], [0.5, 0.5]);
      if (pr) pr.p.c[pr.i] = s; else rootN = s;
    }
    return tidy(rootN);
  }

  // Кладёт блок вдоль края всего окна (панель на всю высоту или ширину).
  function insertRoot(rootN, id, zone) {
    if (!rootN) return leaf([id]);
    var N = leaf([id]), d = (zone === 'left' || zone === 'right') ? 'row' : 'col';
    var before = (zone === 'left' || zone === 'top');
    if (rootN.t === 's' && rootN.d === d) {
      rootN.z = rootN.z.map(function (v) { return v * 0.75; });
      if (before) { rootN.c.unshift(N); rootN.z.unshift(0.25); } else { rootN.c.push(N); rootN.z.push(0.25); }
      return tidy(rootN);
    }
    return tidy(split(d, before ? [N, rootN] : [rootN, N], before ? [0.28, 0.72] : [0.72, 0.28]));
  }

  // Перенос блока, который уже в дереве. Бросить блок сам на себя нельзя (кроме вкладки с соседями).
  function dock(rootN, id, target, zone) {
    var src = findLeaf(rootN, id);
    if (!src || !target) return rootN;
    if (src === target && (zone === 'center' || src.tabs.length === 1)) {
      if (zone === 'center') src.a = id;
      return rootN;
    }
    var r = detach(rootN, id);
    return insert(r, id, target, zone);
  }
  function dockRoot(rootN, id, zone) {
    if (!findLeaf(rootN, id)) return rootN;
    if (leaves(rootN).length === 1 && rootN.tabs && rootN.tabs.length === 1) return rootN;
    return insertRoot(detach(rootN, id), id, zone);
  }

  // Какую зону панели выбирает указатель: u и v — положение внутри панели, от 0 до 1.
  // Края (по 28 %) — «слева / справа / сверху / снизу», середина — «вкладкой».
  function zoneAt(u, v) {
    var du = Math.min(u, 1 - u), dv = Math.min(v, 1 - v);
    if (du >= 0.28 && dv >= 0.28) return 'center';
    if (du < dv) return u < 0.5 ? 'left' : 'right';
    return v < 0.5 ? 'top' : 'bottom';
  }

  // Нижний предел размера узла: { w, h }. min — { id: { w, h } }, для листа берётся самая «требовательная» вкладка.
  function minSize(n, min) {
    var DEF = { w: 200, h: 100 };
    if (n.t === 'l') {
      var w = 0, h = 0;
      n.tabs.forEach(function (id) { var m = (min && min[id]) || DEF; w = Math.max(w, m.w); h = Math.max(h, m.h); });
      return { w: w, h: h + (n.tabs.length > 1 ? TABH : 0) };
    }
    var ms = n.c.map(function (k) { return minSize(k, min); }), g = GUT * (n.c.length - 1);
    if (n.d === 'row') return { w: sum(ms.map(function (m) { return m.w; })) + g, h: Math.max.apply(null, ms.map(function (m) { return m.h; })) };
    return { w: Math.max.apply(null, ms.map(function (m) { return m.w; })), h: sum(ms.map(function (m) { return m.h; })) + g };
  }

  // Желаемая высота узла (для начальных долей): { id: { h } }.
  function prefH(n, pref) {
    if (n.t === 'l') {
      var h = 0;
      n.tabs.forEach(function (id) { h = Math.max(h, (pref[id] && pref[id].h) || 150); });
      return h;
    }
    var hs = n.c.map(function (k) { return prefH(k, pref); });
    return n.d === 'col' ? sum(hs) + GUT * (hs.length - 1) : Math.max.apply(null, hs);
  }
  // Доли по вертикали делаются пропорционально желаемой высоте блоков: у счётчиков доля мала, у чата и событий велика.
  function weigh(n, pref) {
    if (!n || n.t === 'l') return n;
    n.c.forEach(function (k) { weigh(k, pref); });
    if (n.d === 'col') {
      var hs = n.c.map(function (k) { return prefH(k, pref); }), s = sum(hs);
      n.z = hs.map(function (v) { return v / s; });
    }
    return n;
  }

  // ——— старая раскладка (order / span / hidden) → дерево ———————————————————
  // Блоки раскладываются так же, как это делала 6-колоночная CSS-сетка: по порядку, слева направо, строка за строкой;
  // rowSpan — блоки, занимающие две строки (плеер). Потом прямоугольники режутся на панели сквозными разрезами.

  function place(order, span, rowSpan) {
    var COLS = 6, occ = [], rects = [], cr = 0, cc = 0;
    function free(r, c, w, h) {
      for (var y = r; y < r + h; y++) for (var x = c; x < c + w; x++) if (occ[y] && occ[y][x]) return false;
      return true;
    }
    order.forEach(function (id) {
      var w = Math.max(1, Math.min(COLS, span[id] || 3)), h = (rowSpan && rowSpan[id]) || 1, r = cr, c = cc, done = false;
      while (!done) {
        for (; c + w <= COLS; c++) { if (free(r, c, w, h)) { done = true; break; } }
        if (!done) { r++; c = 0; }
      }
      for (var y = r; y < r + h; y++) { occ[y] = occ[y] || []; for (var x = c; x < c + w; x++) occ[y][x] = 1; }
      rects.push({ id: id, c0: c, c1: c + w, r0: r, r1: r + h });
      cr = r; cc = c + w;
    });
    return rects;
  }

  function cut(rs, axis) {   // axis 'r' — горизонтальные разрезы (панели друг под другом), 'c' — вертикальные
    var lo = axis === 'r' ? 'r0' : 'c0', hi = axis === 'r' ? 'r1' : 'c1';
    var min = Math.min.apply(null, rs.map(function (q) { return q[lo]; })), max = Math.max.apply(null, rs.map(function (q) { return q[hi]; }));
    var pts = [];
    for (var p = min + 1; p < max; p++) {
      var ok = rs.every(function (q) { return q[hi] <= p || q[lo] >= p; });
      if (ok) pts.push(p);
    }
    if (!pts.length) return null;
    var bounds = [min].concat(pts, [max]), groups = [];
    for (var i = 0; i < bounds.length - 1; i++) {
      var a = bounds[i], b = bounds[i + 1];
      var g = rs.filter(function (q) { return q[lo] >= a && q[hi] <= b; });
      if (g.length) groups.push({ rs: g, size: b - a });
    }
    return groups;
  }
  function part(rs) {
    if (rs.length === 1) return leaf([rs[0].id]);
    var g = cut(rs, 'r'), d = 'col';
    if (!g || g.length < 2) { g = cut(rs, 'c'); d = 'row'; }
    if (!g || g.length < 2) {   // нельзя разрезать насквозь — ставим блоки друг под другом
      return tidy(split('col', rs.map(function (q) { return leaf([q.id]); })));
    }
    var s = sum(g.map(function (x) { return x.size; }));
    return split(d, g.map(function (x) { return part(x.rs); }), g.map(function (x) { return x.size / s; }));
  }

  // order — порядок блоков, span — ширина в колонках (2, 3, 4, 6), hidden — убранные, pref — желаемые высоты, rowSpan — двойные по высоте
  function fromLegacy(order, span, hidden, pref, rowSpan) {
    var list = (order || []).filter(function (id, i, a) { return a.indexOf(id) === i && (hidden || []).indexOf(id) < 0; });
    if (!list.length) return null;
    var t = tidy(part(place(list, span || {}, rowSpan || {})));
    return pref ? weigh(t, pref) : t;
  }

  // Проверка дерева из внешнего источника (отмена, будущее чтение с диска): неизвестные блоки и повторы уходят,
  // неправильные узлы отбрасываются. known — список допустимых id. Возвращает дерево или null.
  function sanitize(n, known) {
    var seen = {};
    function rec(x, depth) {
      if (!x || typeof x !== 'object' || depth > 12) return null;
      if (x.t === 'l') {
        var tabs = (Array.isArray(x.tabs) ? x.tabs : []).filter(function (id) {
          if (typeof id !== 'string' || known.indexOf(id) < 0 || seen[id]) return false;
          seen[id] = 1; return true;
        });
        return tabs.length ? { t: 'l', tabs: tabs, a: tabs.indexOf(x.a) >= 0 ? x.a : tabs[0] } : null;
      }
      if (x.t === 's' && Array.isArray(x.c)) {
        var c = [], z = [];
        x.c.slice(0, 12).forEach(function (k, i) {
          var r = rec(k, depth + 1);
          if (r) { c.push(r); var w = Array.isArray(x.z) ? +x.z[i] : NaN; z.push(w > 0 && isFinite(w) ? w : 1); }
        });
        return c.length ? { t: 's', d: x.d === 'row' ? 'row' : 'col', c: c, z: z } : null;
      }
      return null;
    }
    return tidy(rec(n, 0));
  }

  var Core = {
    GUT: GUT, TABH: TABH, leaf: leaf, split: split, tidy: tidy, clone: clone, ids: ids, leaves: leaves, findLeaf: findLeaf,
    parentOf: parentOf, detach: detach, insert: insert, insertRoot: insertRoot, dock: dock, dockRoot: dockRoot, zoneAt: zoneAt,
    minSize: minSize, prefH: prefH, weigh: weigh, place: place, fromLegacy: fromLegacy, sanitize: sanitize
  };
  if (typeof module === 'object' && module.exports) module.exports = Core;
  if (typeof document === 'undefined') return;

  // ——— окно: рисование дерева, границы, перетаскивание ——————————————————————

  var SA = root.SA = root.SA || {};
  SA.layoutCore = Core;

  var ZONE_TEXT = { left: 'Слева', right: 'Справа', top: 'Сверху', bottom: 'Снизу', center: 'Вкладкой' };
  var st = {
    el: null, park: null, mods: {}, titles: {}, min: {}, pref: {}, tree: null, edit: false, ph: {},
    onChange: null, drag: null, rs: null, dropEl: null, ghost: null, lastDrag: 0
  };

  function mk(tag, cls) { var e = document.createElement(tag); if (cls) e.className = cls; return e; }
  function changed(kind) { if (st.onChange) st.onChange(kind); }

  // Положение прокрутки внутри блоков: при перестройке блок переезжает в другое место страницы, а браузер при этом сбрасывает прокрутку.
  var SCROLLERS = ['#ch', '#ev', '#mx2', '#scl'];
  function saveScroll() {
    var o = {};
    Object.keys(st.mods).forEach(function (id) {
      var m = st.mods[id], r = { top: m.scrollTop, inner: {} };
      SCROLLERS.forEach(function (s) { var e = m.querySelector(s); if (e) r.inner[s] = e.scrollTop; });
      o[id] = r;
    });
    return o;
  }
  function restoreScroll(o) {
    Object.keys(o).forEach(function (id) {
      var m = st.mods[id], r = o[id];
      if (!m) return;
      m.scrollTop = r.top;
      SCROLLERS.forEach(function (s) { var e = m.querySelector(s); if (e && r.inner[s] != null) e.scrollTop = r.inner[s]; });
    });
  }

  function titleOf(id) { return st.titles[id] || id; }

  function buildTabs(n) {
    var bar = mk('div', 'ltabs');
    n.tabs.forEach(function (id) {
      var b = mk('button', 'ltab' + (id === n.a ? ' on' : ''));
      b.type = 'button'; b.dataset.id = id;
      var tt = mk('span', 'ltt'); tt.textContent = titleOf(id); b.appendChild(tt);
      bar.appendChild(b);
    });
    var r = mk('span', 'mhr ltr');
    r.innerHTML = '<button class="po" data-po type="button" aria-label="Вынести в отдельное окно" title="Вынести в отдельное окно"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2"><path d="M14 4h6v6M20 4l-8 8M18 14v5a1 1 0 01-1 1H5a1 1 0 01-1-1V7a1 1 0 011-1h5"/></svg></button>' +
      '<span class="ctl"><button data-rm type="button" aria-label="Убрать блок">×</button></span>';
    r.dataset.id = n.a;
    bar.appendChild(r);
    return bar;
  }

  function build(n, isRoot) {
    var el, ms = Core.minSize(n, st.min);
    if (n.t === 'l') {
      el = mk('div', 'lnode lleaf' + (n.tabs.length > 1 ? ' multi' : ''));
      if (n.tabs.length > 1) el.appendChild(buildTabs(n));
      var body = mk('div', 'lbody');
      n.tabs.forEach(function (id) {
        var m = st.mods[id];
        if (!m) return;
        body.appendChild(m);
        var shown = id === n.a;
        m.hidden = !shown || !!st.ph[id];
        if (shown && st.ph[id]) body.appendChild(st.ph[id]);
      });
      el.appendChild(body);
    } else {
      el = mk('div', 'lnode lsplit ' + (n.d === 'row' ? 'lr' : 'lc'));
      n.c.forEach(function (k, i) {
        if (i) {
          var g = mk('div', 'lgut');
          g.dataset.i = i; g.setAttribute('role', 'separator');
          g.setAttribute('aria-orientation', n.d === 'row' ? 'vertical' : 'horizontal');
          g.setAttribute('aria-label', 'Граница между блоками');
          el.appendChild(g);
        }
        var ch = build(k, false);
        ch.style.setProperty('--z', n.z[i]);
        el.appendChild(ch);
      });
    }
    el._n = n;
    el.style.setProperty('--mw', ms.w + 'px');
    el.style.setProperty('--mh', ms.h + 'px');
    return el;
  }

  function render() {
    if (!st.el) return;
    var sc = saveScroll();
    Object.keys(st.mods).forEach(function (id) { st.mods[id].hidden = true; st.park.appendChild(st.mods[id]); });
    Object.keys(st.ph).forEach(function (id) { if (st.ph[id].parentNode) st.ph[id].parentNode.removeChild(st.ph[id]); });
    [].slice.call(st.el.children).forEach(function (c) { if (c !== st.park) st.el.removeChild(c); });
    if (st.tree) {
      var r = build(st.tree, true), ms = Core.minSize(st.tree, st.min);
      st.el.appendChild(r);
      st.el.style.setProperty('--rmh', ms.h + 'px');
      st.el.style.setProperty('--rmw', ms.w + 'px');
    } else {
      var e = mk('p', 'mu lempty');
      e.textContent = 'Все блоки убраны. Верните их кнопкой «Блоки»';
      st.el.appendChild(e);
      st.el.style.setProperty('--rmh', '0px');
      st.el.style.setProperty('--rmw', '0px');
    }
    restoreScroll(sc);
    syncEdit();
  }

  function syncEdit() {
    if (!st.el) return;
    st.el.classList.toggle('edit', st.edit);
    [].forEach.call(st.el.querySelectorAll('.lgut'), function (g) { g.tabIndex = st.edit ? 0 : -1; });
  }

  function commit(kind) { st.tree = Core.tidy(st.tree); render(); changed(kind); }

  // ——— вкладки ——————————————————————————————————————————————————————————
  function activate(id) {
    var lf = Core.findLeaf(st.tree, id);
    if (!lf || lf.a === id) return;
    lf.a = id; render(); changed('tab');
  }

  // ——— границы ——————————————————————————————————————————————————————————
  function kids(splitEl) { return [].filter.call(splitEl.children, function (c) { return c.classList.contains('lnode'); }); }

  function startResize(e, gut) {
    var sp = gut.parentElement, node = sp._n, i = +gut.dataset.i, row = node.d === 'row', ch = kids(sp);
    var px = ch.map(function (c) { var r = c.getBoundingClientRect(); return row ? r.width : r.height; });
    var mins = node.c.map(function (k) { var m = Core.minSize(k, st.min); return row ? m.w : m.h; });
    st.rs = { sp: sp, node: node, i: i, row: row, ch: ch, px: px, mins: mins, p0: row ? e.clientX : e.clientY, gut: gut, cur: px.slice(), g0: gutPos(gut, row), targets: snapTargets(gut, node, ch, i, row) };
    gut.classList.add('on'); document.body.classList.add(row ? 'lresz-x' : 'lresz-y');
    document.addEventListener('pointermove', onResizeMove);
    document.addEventListener('pointerup', endResize);
    document.addEventListener('pointercancel', endResize);
    e.preventDefault();
  }
  // ——— прилипание к линиям других границ (как направляющие в Photoshop) ———
  // Линия границы — середина её полоски. Целями служат остальные границы той же ориентации (вертикальные для «рядом»,
  // горизонтальные для «друг под другом»), кроме тех, что лежат внутри двух двигающихся панелей (они сдвинутся вместе с границей).
  // Alt при перетаскивании выключает прилипание. С клавиатуры (стрелки) прилипания нет.
  var SNAP = 8;
  function gutPos(g, row) { var r = g.getBoundingClientRect(); return row ? r.left + r.width / 2 : r.top + r.height / 2; }
  function snapTargets(gut, node, ch, i, row) {
    var out = [];
    [].forEach.call(st.el.querySelectorAll('.lgut'), function (g) {
      var n = g.parentElement && g.parentElement._n;
      if (g === gut || !n || n.d !== node.d || !g.offsetParent) return;
      if (ch[i - 1].contains(g) || ch[i].contains(g)) return;
      out.push({ el: g, pos: gutPos(g, row) });
    });
    return out;
  }
  function guideEl() {
    if (!st.guide) { st.guide = mk('div', 'lguide'); st.guide.hidden = true; document.body.appendChild(st.guide); }
    return st.guide;
  }
  function hideGuide() { if (st.guide) st.guide.hidden = true; }
  // Линия видна, когда граница стоит ровно на линии другой(их): тянется от самого верхнего (левого) до самого нижнего (правого) края этих границ.
  function showGuide(s) {
    var at = gutPos(s.gut, s.row), hit = s.targets.filter(function (t) { return Math.abs(t.pos - at) <= 0.75; });
    if (!hit.length) { hideGuide(); return; }
    var lo = Infinity, hi = -Infinity;
    hit.map(function (t) { return t.el; }).concat([s.gut]).forEach(function (g) {
      var r = g.getBoundingClientRect();
      lo = Math.min(lo, s.row ? r.top : r.left); hi = Math.max(hi, s.row ? r.bottom : r.right);
    });
    var e = guideEl(), sty = e.style;
    e.hidden = false;
    if (s.row) { sty.left = (at - 0.5) + 'px'; sty.top = lo + 'px'; sty.width = '1px'; sty.height = (hi - lo) + 'px'; }
    else { sty.top = (at - 0.5) + 'px'; sty.left = lo + 'px'; sty.height = '1px'; sty.width = (hi - lo) + 'px'; }
  }
  function snapDelta(s, delta, alt) {
    if (alt || !s.targets.length) return delta;
    var want = s.g0 + delta, best = null;
    s.targets.forEach(function (t) { var d = Math.abs(t.pos - want); if (d <= SNAP && (!best || d < best.d)) best = { d: d, pos: t.pos }; });
    return best ? best.pos - s.g0 : delta;
  }
  function applyResize(delta) {
    var s = st.rs, i = s.i, lo = s.mins[i - 1] - s.px[i - 1], hi = s.px[i] - s.mins[i];
    if (hi < lo) hi = lo = 0;   // места нет даже на пределы — ничего не двигаем
    var d = Math.max(lo, Math.min(hi, delta));
    s.cur = s.px.slice(); s.cur[i - 1] = s.px[i - 1] + d; s.cur[i] = s.px[i] - d;
    s.ch.forEach(function (c, k) { c.style.setProperty('--z', s.cur[k]); });
  }
  function onResizeMove(e) {
    var s = st.rs; if (!s) return;
    applyResize(snapDelta(s, (s.row ? e.clientX : e.clientY) - s.p0, e.altKey));
    showGuide(s);
  }
  function endResize() {
    var s = st.rs; if (!s) return;
    document.removeEventListener('pointermove', onResizeMove);
    document.removeEventListener('pointerup', endResize);
    document.removeEventListener('pointercancel', endResize);
    document.body.classList.remove('lresz-x', 'lresz-y');
    s.gut.classList.remove('on'); hideGuide();
    var t = sum(s.cur);
    s.node.z = s.cur.map(function (v) { return v / t; });
    st.rs = null;
    changed('resize');
  }
  // с клавиатуры: стрелки двигают границу на 20 px (с Shift — на 60)
  function onGutKey(e) {
    var g = e.target.closest && e.target.closest('.lgut');
    if (!g || !st.edit) return;
    var row = g.parentElement._n.d === 'row', k = e.key, d = 0;
    if (row && (k === 'ArrowLeft' || k === 'ArrowRight')) d = k === 'ArrowLeft' ? -1 : 1;
    else if (!row && (k === 'ArrowUp' || k === 'ArrowDown')) d = k === 'ArrowUp' ? -1 : 1;
    if (!d) return;
    e.preventDefault();
    startResize({ clientX: 0, clientY: 0, preventDefault: function () {} }, g);
    applyResize(d * (e.shiftKey ? 60 : 20));
    endResize();   // перерисовки нет, поэтому фокус остаётся на границе
  }

  // ——— перетаскивание блока ———————————————————————————————————————————————
  function startDrag(e, id) {
    st.drag = { id: id, x0: e.clientX, y0: e.clientY, on: false, hit: null };
    document.addEventListener('pointermove', onDragMove);
    document.addEventListener('pointerup', onDragUp);
    document.addEventListener('pointercancel', cancelDrag);
    document.addEventListener('keydown', onDragKey);
  }
  function pick(x, y) {
    var d = st.drag, r = st.el.getBoundingClientRect(), E = 12;
    if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) {
      var zone = null;
      if (x - r.left < E) zone = 'left'; else if (r.right - x < E) zone = 'right';
      else if (y - r.top < E) zone = 'top'; else if (r.bottom - y < E) zone = 'bottom';
      if (zone && st.tree && !(st.tree.t === 'l' && st.tree.tabs.length === 1)) return { root: true, zone: zone, rect: r };
    }
    var t = document.elementFromPoint(x, y), lf = t && t.closest && t.closest('.lleaf');
    if (!lf || !st.el.contains(lf)) return null;
    var n = lf._n, lr = lf.getBoundingClientRect(), zn;
    if (n.tabs.length === 1 && n.tabs[0] === d.id) return null;
    var bar = lf.querySelector('.ltabs');
    if (bar && y <= bar.getBoundingClientRect().bottom) zn = 'center';
    else zn = Core.zoneAt((x - lr.left) / lr.width, (y - lr.top) / lr.height);
    return { root: false, zone: zn, node: n, rect: lr };
  }
  function dropRect(h) {
    var r = h.rect, l = r.left, t = r.top, w = r.width, hh = r.height;
    if (h.root) {
      if (h.zone === 'left') return { l: l, t: t, w: w * 0.28, h: hh };
      if (h.zone === 'right') return { l: l + w * 0.72, t: t, w: w * 0.28, h: hh };
      if (h.zone === 'top') return { l: l, t: t, w: w, h: hh * 0.28 };
      return { l: l, t: t + hh * 0.72, w: w, h: hh * 0.28 };
    }
    if (h.zone === 'left') return { l: l, t: t, w: w / 2, h: hh };
    if (h.zone === 'right') return { l: l + w / 2, t: t, w: w / 2, h: hh };
    if (h.zone === 'top') return { l: l, t: t, w: w, h: hh / 2 };
    if (h.zone === 'bottom') return { l: l, t: t + hh / 2, w: w, h: hh / 2 };
    return { l: l, t: t, w: w, h: hh };
  }
  function showDrop(h) {
    if (!h) { if (st.dropEl) st.dropEl.hidden = true; return; }
    if (!st.dropEl) {
      st.dropEl = mk('div', 'ldrop'); st.dropEl.appendChild(mk('span'));
      document.body.appendChild(st.dropEl);
    }
    var q = dropRect(h), e = st.dropEl;
    e.hidden = false; e.dataset.zone = h.zone;
    e.style.left = q.l + 'px'; e.style.top = q.t + 'px'; e.style.width = q.w + 'px'; e.style.height = q.h + 'px';
    e.firstChild.textContent = (h.root ? 'По краю окна: ' : '') + ZONE_TEXT[h.zone].toLowerCase();
    if (!h.root) e.firstChild.textContent = ZONE_TEXT[h.zone];
  }
  function onDragMove(e) {
    var d = st.drag; if (!d) return;
    if (!d.on) {
      if (Math.abs(e.clientX - d.x0) + Math.abs(e.clientY - d.y0) < 8) return;
      d.on = true;
      st.ghost = mk('div', 'lghost'); st.ghost.textContent = titleOf(d.id); document.body.appendChild(st.ghost);
      st.el.classList.add('ldragging'); document.body.classList.add('lgrab');
      if (st.mods[d.id]) st.mods[d.id].classList.add('drag');
    }
    st.ghost.style.left = (e.clientX + 14) + 'px'; st.ghost.style.top = (e.clientY + 14) + 'px';
    d.hit = pick(e.clientX, e.clientY);
    showDrop(d.hit);
  }
  function endDrag() {
    document.removeEventListener('pointermove', onDragMove);
    document.removeEventListener('pointerup', onDragUp);
    document.removeEventListener('pointercancel', cancelDrag);
    document.removeEventListener('keydown', onDragKey);
    var d = st.drag; st.drag = null;
    if (st.ghost) { st.ghost.remove(); st.ghost = null; }
    if (st.dropEl) st.dropEl.hidden = true;
    document.body.classList.remove('lgrab');
    if (st.el) st.el.classList.remove('ldragging');
    if (d && st.mods[d.id]) st.mods[d.id].classList.remove('drag');
    return d;
  }
  function onDragUp() {
    var d = endDrag();
    if (!d || !d.on) return;
    st.lastDrag = performance.now();
    var h = d.hit; if (!h) return;
    var before = JSON.stringify(st.tree);
    st.tree = h.root ? Core.dockRoot(st.tree, d.id, h.zone) : Core.dock(st.tree, d.id, h.node, h.zone);
    if (JSON.stringify(st.tree) !== before) commit('dock');
  }
  function cancelDrag() { var d = endDrag(); if (d && d.on) st.lastDrag = performance.now(); }
  function onDragKey(e) { if (e.key === 'Escape') cancelDrag(); }

  // ——— события окна ———————————————————————————————————————————————————————
  function onDown(e) {
    if (!st.edit || e.button !== 0) return;
    var gut = e.target.closest('.lgut');
    if (gut) { startResize(e, gut); return; }
    var tab = e.target.closest('.ltab');
    if (tab) { startDrag(e, tab.dataset.id); return; }
    if (e.target.closest('button,input,select,textarea,a,label')) return;
    var m = e.target.closest('.mod,.modph');
    if (m && m.dataset.id && st.el.contains(m)) startDrag(e, m.dataset.id);
  }
  function onClick(e) {
    var tab = e.target.closest('.ltab');
    if (tab) {
      if (performance.now() - st.lastDrag < 120) return;
      activate(tab.dataset.id);
    }
  }

  var L = {
    // opts: { el, mods:{id:элемент}, titles:{id:название}, min:{id:{w,h}}, pref:{id:{h}}, onChange:function(kind) }
    init: function (o) {
      st.el = o.el; st.mods = o.mods; st.titles = o.titles || {}; st.min = o.min || {}; st.pref = o.pref || {}; st.onChange = o.onChange || null;
      st.park = mk('div', 'lpark'); st.park.hidden = true;
      st.el.insertBefore(st.park, st.el.firstChild);
      st.el.addEventListener('pointerdown', onDown);
      st.el.addEventListener('click', onClick, true);
      st.el.addEventListener('keydown', onGutKey);
    },
    setTree: function (t) { st.tree = Core.tidy(t); render(); },
    getTree: function () { return Core.clone(st.tree); },
    render: render,
    setEdit: function (on) { st.edit = !!on; if (!on && st.drag) cancelDrag(); syncEdit(); },
    // убрать блок с экрана / вернуть: возвращённый блок делит пополам самую большую панель
    removeBlock: function (id) { st.tree = Core.detach(st.tree, id); render(); changed('remove'); },
    addBlock: function (id) {
      if (Core.ids(st.tree).indexOf(id) >= 0) return;
      var best = null, ba = -1;
      if (st.tree) {
        [].forEach.call(st.el.querySelectorAll('.lleaf'), function (e) {
          var r = e.getBoundingClientRect(), a = r.width * r.height;
          if (a > ba) { ba = a; best = e; }
        });
      }
      if (!best || !best._n) { st.tree = Core.insert(st.tree, id, null, 'center'); }
      else {
        var r = best.getBoundingClientRect();
        st.tree = Core.insert(st.tree, id, best._n, r.width >= r.height ? 'right' : 'bottom');
      }
      render(); changed('add');
    },
    // заглушка «Открыт в отдельном окне» вместо блока (или null — убрать её)
    setPlaceholder: function (id, el) {
      if (el) { el.dataset.id = id; st.ph[id] = el; } else delete st.ph[id];
      render();
    },
    isShown: function (id) { return Core.ids(st.tree).indexOf(id) >= 0; },
    ids: function () { return Core.ids(st.tree); },
    sanitize: function (t) { return Core.sanitize(t, Object.keys(st.mods)); },
    fromLegacy: function (order, span, hidden, rowSpan) { return Core.fromLegacy(order, span, hidden, st.pref, rowSpan); }
  };
  SA.layout = L;
})(typeof window !== 'undefined' ? window : globalThis);
