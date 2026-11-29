/* wpanel.js — панель настроек для ЛЮБОГО виджета на общем формате (wstyle.js).
   Сама ничего не знает о конкретных виджетах: строит вкладки-группы («Основное», «Цвета», «Текст», «Фон блока», «Эффекты»…,
   см. SAW.GROUPS / SAW.groupOf), разделы, поля, поиск, сброс и перенос стиля из его схемы. Только окно программы (в оверлее не нужен).
   Текст полей ставится через textContent, значения проходят SAW.clean — разметка не вставляется.

   Использование: SAW.panel.mount(контейнер, описание виджета, ctl), где ctl — связь с хранилищем:
     ctl.get()            → текущие значения (объект, хранит только отличия от умолчаний)
     ctl.set(patch, tag)  → записать поля (tag нужен «отмене», чтобы склеивать правки одного поля)
     ctl.del(keys, tag)   → вернуть поля к умолчанию
     ctl.preset(preset)   → применить готовый стиль
     ctl.replace(values)  → заменить значения целиком (импорт)
     ctl.base()           → (необязательно) значения, которые виджету даёт «Общий стиль»: показываются как унаследованные,
                            а ↺ у поля возвращает именно к ним */
(function (root) {
  'use strict';
  var SAW = root.SAW;

  function h(tag, cls, txt) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (txt !== undefined) e.textContent = txt;
    return e;
  }
  function fmt(n) { return String(Math.round(n * 100) / 100); }

  // ——— Миниатюра готового стиля ————————————————————————————————————————————————
  // Не настоящий виджет, а рисунок по значениям: фон, рамка, скругление, свечение, жидкость, аврора, звёзды, голограмма.
  // Все значения проходят SAW.pick, то есть это только проверенные числа и цвета #RRGGBB.
  function swatch(def, p) {
    var v = SAW.pick(def.schema, p.values), D = SAW.defaults(def.schema), rgba = SAW.rgba;
    function g(k) { return v[k] !== undefined ? v[k] : D[k]; }
    var tk = (def.themeMap && def.themeMap.tcol) || null;
    if (Array.isArray(tk)) tk = tk[0];
    var tc = (tk && v[tk]) || '#ffffff', tk2 = def.themeMap && def.themeMap.tcol2, t2 = (tk2 && v[Array.isArray(tk2) ? tk2[0] : tk2]) || g('ac') || tc;
    var box = h('div', 'wp-sw');
    var fillType = g('bxFillType'), fill;
    if (fillType === 'gradient') fill = 'linear-gradient(' + g('bxAngle') + 'deg,' + rgba(g('bxFill'), g('bxFillOp')) + ',' + rgba(g('bxFill2'), g('bxFillOp')) + ')';
    else if (fillType === 'none') fill = 'linear-gradient(transparent,transparent)';
    else { var fc = rgba(g('bxFill'), g('bxFillOp')); fill = 'linear-gradient(' + fc + ',' + fc + ')'; }
    var layers = [];
    if (g('fxLiqOn')) {
      var lvl = Math.max(8, Math.min(92, g('fxLiqLevel')));
      layers.push('linear-gradient(180deg,' + rgba(g('fxLiqC1'), g('fxLiqOp')) + ',' + rgba(g('fxLiqC2'), g('fxLiqOp')) + ') 0 100%/100% ' + lvl + '% no-repeat');
    }
    if (g('fxAurOn')) layers.push('radial-gradient(circle at 15% 20%,' + rgba(g('fxAurC1'), g('fxAurOp')) + ',transparent 55%)', 'radial-gradient(circle at 85% 80%,' + rgba(g('fxAurC2'), g('fxAurOp')) + ',transparent 55%)');
    if (g('fxHoloOn')) layers.push('linear-gradient(105deg,rgba(255,110,199,.35),rgba(255,216,110,.3),rgba(125,255,179,.3),rgba(110,199,255,.35),rgba(179,139,255,.35))');
    if (g('fxStarsOn')) layers.push('radial-gradient(circle,#fff 0 1px,transparent 1.5px) 0 0/13px 11px', 'radial-gradient(circle,#fff 0 .8px,transparent 1.3px) 5px 4px/19px 15px');
    layers.push(fill, '#1b1b24');   // тёмная подложка: полупрозрачные заливки видны как на стриме
    box.style.background = layers.join(',');
    var bw = g('bxBw') > 0 ? Math.max(1, Math.min(3, Math.round(g('bxBw')))) : 0;
    box.style.border = bw ? bw + 'px ' + (g('bxBs') === 'dashed' || g('bxBs') === 'dotted' ? g('bxBs') : 'solid') + ' ' + rgba(g('bxBc'), g('bxBop')) : '0';
    box.style.borderRadius = Math.max(3, Math.min(14, Math.round(g('bxR') * 0.45))) + 'px';
    var sh = [];
    if (g('bxShOn')) sh.push(Math.round(g('bxShX') / 3) + 'px ' + Math.round(g('bxShY') / 3) + 'px ' + Math.round(g('bxShBlur') / 3) + 'px ' + rgba(g('bxShColor'), g('bxShOp')));
    if (g('fxGlowOn')) sh.push('0 0 ' + Math.max(4, Math.round(g('fxGlowSize') / 3)) + 'px ' + rgba(g('fxGlowColor'), g('fxGlowOp')));
    if (g('fxRingOn')) sh.push('0 0 0 1.5px ' + rgba(g('fxRingC1'), 80));
    box.style.boxShadow = sh.join(',');
    var t1 = h('b', '', 'Aa'); t1.style.color = tc;
    var t2e = h('i', '', '▬▬'); t2e.style.color = t2;
    if (g('ff') === 'mono') box.style.fontFamily = 'Consolas,monospace'; else if (g('ff') === 'georgia') box.style.fontFamily = 'Georgia,serif'; else if (g('ff') === 'impact') box.style.fontFamily = 'Impact,sans-serif';
    box.appendChild(t1); box.appendChild(t2e);
    return box;
  }

  // ——— Галерея готовых стилей ———————————————————————————————————————————————————
  // Категории берутся из SAW.fx.CATS; у готовых стилей без категории («Классические» стили виджета) — своя вкладка «Основные».
  var gstate = {};   // выбранная категория и поиск помнятся между перерисовками панели (по виджету)
  var FEATURED = 2;   // сколько готовых стилей видно сразу; остальные — по кнопке «Показать все»
  function gallery(def, apply) {
    var st = gstate[def.id] || (gstate[def.id] = { cat: 'all', q: '', open: false });
    var wrap = h('div', 'wp-gal');
    var total = def.presets.length;
    var catsAll = (SAW.fx && SAW.fx.CATS) ? SAW.fx.CATS.slice() : [['all', 'Все']];
    var hasBase = def.presets.some(function (p) { return !p.cat; });
    if (hasBase) catsAll.splice(1, 0, ['base', 'Основные']);
    var cats = catsAll.filter(function (c) { return c[0] === 'all' || def.presets.some(function (p) { return (p.cat || 'base') === c[0]; }); });

    function card(p, big) {
      var b = h('button', 'wp-card' + (big ? ' wp-big' : '')); b.type = 'button';
      b.title = (p.desc ? p.desc + '. ' : '') + (def.presetHint || 'Заменит оформление. Фильтры и число сообщений останутся.');
      b.setAttribute('aria-label', 'Применить стиль «' + p.name + '»');
      b.appendChild(swatch(def, p));
      b.appendChild(h('span', 'wp-cn', p.name));
      b.onclick = function () { apply(p); };
      return b;
    }
    function toggle(open) { st.open = open; draw(); }

    function draw() {
      wrap.replaceChildren();
      wrap.classList.toggle('open', st.open);
      if (!st.open) {
        // свёрнуто: пара готовых стилей покрупнее и кнопка «показать все»
        var top = h('div', 'wp-grid wp-feat');
        def.presets.slice(0, FEATURED).forEach(function (p) { top.appendChild(card(p, true)); });
        var more = h('button', 'wp-more'); more.type = 'button';
        more.appendChild(h('span', '', 'Показать все стили'));
        more.appendChild(h('em', '', String(total)));
        more.setAttribute('aria-expanded', 'false');
        more.onclick = function () { toggle(true); };
        wrap.appendChild(top); wrap.appendChild(more);
        return;
      }
      // развёрнуто: поиск, категории, полная сетка
      var tabs = h('div', 'wp-cats');
      var grid = h('div', 'wp-grid'), foot = h('div', 'wp-gfoot'), cnt = h('span', 'mu wp-gcnt');
      function fill() {
        var q = st.q.trim().toLowerCase(), n = 0;
        grid.replaceChildren();
        def.presets.forEach(function (p) {
          var c = p.cat || 'base';
          if (st.cat !== 'all' && c !== st.cat) return;
          if (q && (p.name + ' ' + (p.desc || '')).toLowerCase().indexOf(q) < 0) return;
          n++; grid.appendChild(card(p, false));
        });
        if (!n) grid.appendChild(h('p', 'mu wp-empty', 'Ничего не найдено'));
        cnt.textContent = n ? 'Показано: ' + n + ' из ' + total : '';
        Array.prototype.forEach.call(tabs.children, function (t) { t.classList.toggle('on', t.getAttribute('data-c') === st.cat); });
      }
      cats.forEach(function (c) {
        var b = h('button', '', c[1]); b.type = 'button'; b.setAttribute('data-c', c[0]);
        b.onclick = function () { st.cat = c[0]; fill(); };
        tabs.appendChild(b);
      });
      var sr = h('input', 'wp-q'); sr.style.marginBottom = '0'; sr.type = 'search'; sr.placeholder = 'Найти стиль…'; sr.value = st.q; sr.setAttribute('aria-label', 'Найти стиль');
      sr.oninput = function () { st.q = sr.value; fill(); };
      var less = h('button', 'wp-less', 'Свернуть список'); less.type = 'button';
      less.onclick = function () { toggle(false); };
      foot.appendChild(cnt); foot.appendChild(less);
      wrap.appendChild(sr); wrap.appendChild(tabs); wrap.appendChild(grid); wrap.appendChild(foot);
      fill();
    }
    draw();
    return wrap;
  }

  function mount(box, def, ctl) {
    var schema = def.schema;
    var ui = { grp: '', q: '', open: {}, adv: {}, note: '', exportText: '' };
    var HINT_OPEN = { g: false, a: false };   // после запуска все разделы свёрнуты; открытое помнится только пока окно работает

    function raw() { return ctl.get() || {}; }
    function base() { return ctl.base ? ctl.base() || {} : {}; }
    // Значение с учётом общего стиля: своё > общее > умолчание. Явные ключи (def.explicit) считаются заданными, даже если равны умолчанию.
    function vals() {
      var r = raw(), b = base(), m = {};
      Object.keys(b).forEach(function (k) { m[k] = b[k]; });
      Object.keys(r).forEach(function (k) { m[k] = r[k]; });
      return SAW.clean(schema, m);
    }

    // Перерисовка может вызваться снова изнутри себя: когда сфокусированное поле убирается со страницы,
    // оно теряет фокус и успевает отправить своё «change». Поэтому: фокус снимаем заранее,
    // а повторный вызов во время сборки откладываем до её конца.
    var busy = false, again = false;
    function render() {
      if (busy) { again = true; return; }
      var a = document.activeElement;
      if (a && a !== document.body && box.contains(a) && String(a.className).indexOf('wp-q') < 0 && a.blur) a.blur();
      busy = true;
      try { build(); } finally { busy = false; }
      if (again) { again = false; render(); }
    }
    function build() {
      var v = vals(), rawv = raw(), bs = base();
      var root = h('div', 'wp');

      // готовые стили: короткий список — кнопками, большая библиотека — галерея с категориями, поиском и миниатюрами
      if (def.presets && def.presets.length) {
        var pr = h('div', 'wp-pre');
        pr.appendChild(h('div', 'wp-t', def.presetTitle || 'Готовые стили'));
        var apply = function (p) { ctl.preset(p); ui.note = 'Применён стиль «' + p.name + '»'; render(); };
        if (def.presets.length > 8) pr.appendChild(gallery(def, apply));
        else {
          var row = h('div', 'wp-prow');
          def.presets.forEach(function (p) {
            var b = h('button', 'wp-pb', p.name);
            b.type = 'button';
            b.title = def.presetHint || 'Заменит оформление. Фильтры и число сообщений останутся.';
            b.onclick = function () { apply(p); };
            row.appendChild(b);
          });
          pr.appendChild(row);
        }
        root.appendChild(pr);
      }

      // вкладки-группы + поиск
      // Вкладка = тема («Цвета», «Текст», «Эффекты»…): набор берётся из схемы (SAW.groupOf), пустые вкладки не показываются.
      // Внутри вкладки сначала обычные разделы, а редко нужные («Расширенные») — под одной сворачиваемой строкой.
      function changedOf(s) {
        return s.fields.filter(function (f) { return rawv[f.key] !== undefined && (def.explicit || bs[f.key] !== undefined || SAW.clean(schema, rawv)[f.key] !== f.def); }).length;
      }
      var present = SAW.GROUPS.filter(function (g) {
        return schema.sections.some(function (s) { return s.fields.length && SAW.groupOf(s) === g[0]; });
      });
      if (!present.some(function (g) { return g[0] === ui.grp; })) ui.grp = present.length ? present[0][0] : 'main';
      if (present.length > 1) {
        var tabs = h('div', 'wp-cats wp-gt');
        tabs.setAttribute('role', 'tablist');
        present.forEach(function (g) {
          var n = 0;
          schema.sections.forEach(function (s) { if (SAW.groupOf(s) === g[0]) n += changedOf(s); });
          var on = ui.grp === g[0] && !ui.q;
          var b = h('button', on ? 'on' : '', g[1]); b.type = 'button';
          b.setAttribute('role', 'tab'); b.setAttribute('aria-selected', on ? 'true' : 'false');
          if (n) b.appendChild(h('span', 'wp-gn', String(n)));
          b.onclick = function () { ui.grp = g[0]; ui.q = ''; render(); };
          tabs.appendChild(b);
        });
        root.appendChild(tabs);
      }
      var sr = h('input', 'wp-q wp-qs'); sr.type = 'search'; sr.placeholder = 'Найти настройку…'; sr.value = ui.q;
      sr.setAttribute('aria-label', 'Найти настройку');
      // после перерисовки старое поле уходит со страницы, поэтому фокус возвращаем новому (оно лежит в box; у галереи стилей своё поле поиска)
      sr.oninput = function () { ui.q = sr.value.trim().toLowerCase(); var pos = sr.selectionStart; render(); var n = box.querySelector('input.wp-qs'); if (n) { n.focus(); try { n.setSelectionRange(pos, pos); } catch (e) { /* поле не поддерживает выделение */ } } };
      root.appendChild(sr);

      // один раздел → <details>; at — куда положить
      var shown = 0;
      function addSection(s, at) {
        var fields = s.fields.filter(function (f) {
          if (ui.q) return f.label.toLowerCase().indexOf(ui.q) >= 0 || s.title.toLowerCase().indexOf(ui.q) >= 0;
          return SAW.fieldVisible(f, v);
        });
        if (!fields.length) return;
        shown++;
        var d = h('details', 'wp-sec');
        d.open = ui.q ? true : (ui.open[s.id] !== undefined ? ui.open[s.id] : (s.closed ? false : HINT_OPEN[s.lvl]));
        d.ontoggle = function () { if (!ui.q) ui.open[s.id] = d.open; };
        var changed = changedOf(s);
        var sm = h('summary', '', s.title);
        if (ui.q) {
          var gt = SAW.GROUPS.filter(function (g) { return g[0] === SAW.groupOf(s); })[0];
          sm.appendChild(h('span', 'wp-tag', (gt ? gt[1] : '') + (s.lvl === 'a' ? ' · расширенные' : '')));
        }
        if (changed) sm.appendChild(h('span', 'wp-cnt', String(changed)));
        d.appendChild(sm);
        if (s.hint) d.appendChild(h('p', 'mu wp-hint', s.hint));
        fields.forEach(function (f) { d.appendChild(field(f, v, rawv)); });
        if (changed) {
          var rb = h('button', 'wp-rs', 'Сбросить раздел'); rb.type = 'button';
          rb.onclick = function () { ctl.del(s.fields.map(function (f) { return f.key; }), 'sec' + s.id); render(); };
          d.appendChild(rb);
        }
        at.appendChild(d);
      }

      if (ui.q) {
        // поиск идёт по всем вкладкам сразу; у найденного раздела подписана его вкладка
        schema.sections.forEach(function (s) { addSection(s, root); });
      } else {
        var inGrp = schema.sections.filter(function (s) { return SAW.groupOf(s) === ui.grp; });
        var basic = inGrp.filter(function (s) { return s.lvl !== 'a'; }), adv = inGrp.filter(function (s) { return s.lvl === 'a'; });
        basic.forEach(function (s) { addSection(s, root); });
        if (adv.length && !basic.length) adv.forEach(function (s) { addSection(s, root); });   // во вкладке только «расширенное» — показываем сразу
        else if (adv.length) {
          // «Расширенные» этой вкладки: одна сворачиваемая строка; пустая (все поля скрыты условиями) не рисуется
          var advBox = h('div', 'wp-advb'), before = shown;
          adv.forEach(function (s) { addSection(s, advBox); });
          if (shown > before) {
            var ad = h('details', 'wp-sec wp-adv');
            ad.open = !!ui.adv[ui.grp];
            ad.ontoggle = function () { ui.adv[ui.grp] = ad.open; };
            var asum = h('summary', '', 'Расширенные');
            var ac = 0; adv.forEach(function (s) { ac += changedOf(s); });
            if (ac) asum.appendChild(h('span', 'wp-cnt', String(ac)));
            ad.appendChild(asum);
            ad.appendChild(h('p', 'mu wp-hint', 'Редко нужные настройки этой вкладки: каждый пиксель, тонкая подстройка.'));
            ad.appendChild(advBox);
            root.appendChild(ad);
          }
        }
      }
      if (!shown) root.appendChild(h('p', 'mu', ui.q ? 'Ничего не найдено' : 'Здесь пока нет настроек'));

      // перенос стиля
      var tr = h('details', 'wp-sec wp-tr');
      tr.appendChild(h('summary', '', 'Перенос стиля'));
      tr.appendChild(h('p', 'mu wp-hint', 'Стиль — это обычный текст. Его можно сохранить в файл, отправить другу или вставить на другой сцене.'));
      var ta = h('textarea', 'wp-ta'); ta.rows = 5; ta.spellcheck = false; ta.value = ui.exportText;
      ta.setAttribute('aria-label', 'Текст стиля'); ta.oninput = function () { ui.exportText = ta.value; };
      var b1 = h('button', '', 'Показать мой стиль'); b1.type = 'button';
      b1.onclick = function () { ui.exportText = JSON.stringify(SAW.exportDoc(def.id, schema, raw(), def.explicit), null, 1); ui.note = ''; ta.value = ui.exportText; ta.select(); };
      var b2 = h('button', '', 'Применить стиль из поля'); b2.type = 'button';
      b2.onclick = function () {
        var r = SAW.importDoc(def.id, schema, ta.value, def.explicit);
        if (!r.ok) { ui.note = r.error; render(); return; }
        ctl.replace(Object.assign(KEEPED(), r.values)); ui.note = 'Стиль применён'; ui.exportText = ''; render();
      };
      var br = h('div', 'wp-btns'); br.appendChild(b1); br.appendChild(b2);
      tr.appendChild(ta); tr.appendChild(br);
      root.appendChild(tr);
      if (ui.note) { var nt = h('p', 'wp-note', ui.note); nt.setAttribute('role', 'status'); root.appendChild(nt); }

      box.replaceChildren(root);
    }
    // при импорте поведенческие настройки (фильтры) не трогаем, как и у готовых стилей
    function KEEPED() {
      var o = {}, r = raw();
      (def.keep || []).forEach(function (k) { if (r[k] !== undefined) o[k] = r[k]; });
      return o;
    }

    function field(f, v, rawv) {
      var bs = base(), cur = v[f.key], inherited = rawv[f.key] === undefined && bs[f.key] !== undefined, w;
      // ↺ есть у поля, которое задано явно и чем-то отличается от «ничего не задано»
      var isDef = rawv[f.key] === undefined || (!def.explicit && bs[f.key] === undefined && cur === f.def);
      function label(parent) {
        var l = h('label', 'wp-l'); l.appendChild(h('span', '', f.label));
        if (inherited) l.appendChild(h('em', 'wp-inh', 'общий стиль'));
        if (f.unit) l.appendChild(h('em', '', f.unit));
        parent.appendChild(l); return l;
      }
      function reset(parent) {
        var b = h('button', 'wp-r', '↺'); b.type = 'button'; var back = bs[f.key] !== undefined ? 'к общему стилю' : def.explicit ? 'не задавать (останется как в виджете)' : 'по умолчанию';
        b.title = 'Вернуть ' + back; b.setAttribute('aria-label', 'Вернуть ' + back + ': ' + f.label);
        b.onclick = function () { ctl.del([f.key], f.key); render(); };
        parent.appendChild(b);
      }
      function put(value, again) { ctl.set((function () { var o = {}; o[f.key] = value; return o; })(), f.key); if (again) render(); }

      if (f.type === 'bool') {
        // строка «название — переключатель» отдельно от подсказки: иначе подсказка вставала в одну линию с названием
        w = h('div', 'wp-f wp-b');
        var brow = h('label', 'trow');
        brow.appendChild(h('span', '', f.label));
        var cb = h('input', 'sw'); cb.type = 'checkbox'; cb.checked = !!cur;
        cb.setAttribute('aria-label', f.label);
        cb.onchange = function () { put(cb.checked, true); };
        brow.appendChild(cb);
        w.appendChild(brow);
      } else if (f.type === 'num') {
        w = h('div', 'wp-f wp-n');
        label(w);
        var line = h('div', 'wp-nl');
        var rg = h('input'); rg.type = 'range'; rg.min = f.min; rg.max = f.max; rg.step = f.step; rg.value = cur;
        rg.setAttribute('aria-label', f.label);
        var nb = h('input', 'wp-nb'); nb.type = 'number'; nb.min = f.min; nb.max = f.max; nb.step = f.step; nb.value = fmt(cur);
        nb.setAttribute('aria-label', f.label + ' — точное значение');
        rg.oninput = function () { nb.value = fmt(+rg.value); put(+rg.value, false); };
        rg.onchange = function () { render(); };
        nb.onchange = function () {
          var n = parseFloat(nb.value);
          if (!isFinite(n)) { render(); return; }
          put(Math.min(f.max, Math.max(f.min, n)), true);
        };
        line.appendChild(rg); line.appendChild(nb); w.appendChild(line);
      } else if (f.type === 'color') {
        w = h('div', 'wp-f');
        label(w);
        var cr = h('div', 'wp-cl');
        var pk = h('input', 'wp-cp'); pk.type = 'color'; pk.value = cur; pk.setAttribute('aria-label', f.label);
        var hx = h('input', 'wp-hx'); hx.type = 'text'; hx.maxLength = 7; hx.value = cur; hx.setAttribute('aria-label', f.label + ' — код цвета');
        pk.oninput = function () { hx.value = pk.value; put(pk.value, false); };
        pk.onchange = function () { render(); };
        hx.onchange = function () {
          var t = hx.value.trim(); if (t[0] !== '#') t = '#' + t;
          if (/^#[0-9a-fA-F]{6}$/.test(t)) put(t.toLowerCase(), true); else hx.value = cur;
        };
        cr.appendChild(pk); cr.appendChild(hx); w.appendChild(cr);
      } else if (f.type === 'select') {
        w = h('div', 'wp-f');
        label(w);
        var sl = h('select'); sl.setAttribute('aria-label', f.label);
        f.options.forEach(function (o) { var op = h('option', '', o[1]); op.value = o[0]; if (o[0] === cur) op.selected = true; sl.appendChild(op); });
        sl.onchange = function () { put(sl.value, true); };
        w.appendChild(sl);
      } else {
        w = h('div', 'wp-f');
        label(w);
        var tx = f.multi ? h('textarea', 'wp-ta') : h('input'); if (f.multi) tx.rows = 3; else tx.type = 'text';
        tx.maxLength = f.max; tx.value = cur; tx.setAttribute('aria-label', f.label);
        tx.onchange = function () { put(tx.value, true); };
        w.appendChild(tx);
      }
      if (f.hint) w.appendChild(h('p', 'mu wp-hint', f.hint));
      if (!isDef) reset(w);
      return w;
    }

    render();
    return { refresh: render };
  }

  SAW.panel = { mount: mount };
})(typeof window !== 'undefined' ? window : globalThis);
