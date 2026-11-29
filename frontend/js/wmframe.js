/* wmframe.js — виджет «Медиа из сценариев»: рамка, в которой показываются картинки, GIF и видео из раздела «Баллы»
   (нода «Медиа в оверлее» → «Где показать» → «В рамке виджета»). Место и размер рамки задаются на сцене, как у любого виджета.
   Файл общий для окна программы (предпросмотр) и оверлея OBS: никаких вызовов Tauri и сети.
   Рамка сама пуста и невидима: подложка (фон, рамка, тень, эффекты) появляется, только пока в ней что-то показывается.
   Сами картинки и видео рисует wmedia.js (только в оверлее): он кладёт их внутрь `api.mount`.
   Состав как у остальных виджетов: SCHEMA, PRESETS, compile, create (mount / busy / showSample / update / destroy).
   Общий стиль (wtheme.js) действует через те же ключи bx* и fx*. Нагрузка: ни таймеров, ни циклов — только переход прозрачности. */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW) throw new Error('wmframe.js: сначала подключите wstyle.js');
  if (!SAW.fx) throw new Error('wmframe.js: сначала подключите wfx.js');
  var F = SAW.F, N = F.num, S = F.select, SEC = F.section;

  // ——— Схема ——————————————————————————————————————————————————————————————
  // По умолчанию подложки нет: рамка ведёт себя как раньше (просто окно под картинку).
  var box = SAW.blocks.box('bx', { fillType: 'none', fill: '#0b0b10', fillOp: 85, r: 0, pt: 0, pr: 0, pb: 0, pl: 0 });
  var BOX_TITLES = { bxFill: 'Фон рамки: заливка и градиент', bxBorder: 'Фон рамки: край', bxCorners: 'Фон рамки: углы',
    bxShadow: 'Фон рамки: тень', bxInner: 'Фон рамки: подсветка внутри', bxPad: 'Фон рамки: отступ картинки от края', bxBlur: 'Фон рамки: размытие' };
  var BOX_ADV = { bxPad: 1, bxBlur: 1 };
  box.forEach(function (s) {
    s.lvl = BOX_ADV[s.id] ? 'a' : 'g'; s.title = BOX_TITLES[s.id] || s.title;
    if (s.id !== 'bxFill') s.closed = true;
  });
  var boxG = box.filter(function (s) { return s.lvl === 'g'; }), boxA = box.filter(function (s) { return s.lvl === 'a'; });

  var SCHEMA = { sections: [
    SEC('g', 'look', 'Внешний вид', [
      S('fit', 'Как вписывать картинку и видео', 'contain', [['contain', 'Целиком (поля по краям)'], ['cover', 'Обрезать по рамке (без полей)']]),
      S('hAlign', 'Куда прижать по горизонтали', 'center', [['left', 'Влево'], ['center', 'По центру'], ['right', 'Вправо']],
        { hint: 'Работает, когда картинка по пропорциям не совпадает с рамкой.' }),
      S('vAlign', 'Куда прижать по вертикали', 'center', [['top', 'Вверх'], ['center', 'По центру'], ['bottom', 'Вниз']])
    ])
  ].concat(boxG).concat(SAW.blocks.fx({})).concat([
    SEC('g', 'anim', 'Появление и уход', [
      S('an', 'Как появляется', 'fade', [['up', 'Снизу'], ['down', 'Сверху'], ['left', 'Слева'], ['right', 'Справа'], ['scale', 'Увеличение'], ['fade', 'Плавно'], ['none', 'Без анимации']]),
      N('adur', 'Длительность появления', 300, 0, 2000, { unit: 'мс', step: 10 })
    ], { closed: true }),
    SEC('a', 'anim2', 'Анимация подробно', [
      S('aease', 'Характер движения при появлении', 'out', [['out', 'Плавное замедление'], ['linear', 'Равномерно'], ['inout', 'Разгон и торможение'], ['spring', 'С отскоком']]),
      N('adist', 'Расстояние сдвига', 18, 0, 300, { unit: 'px' }),
      N('aout', 'Исчезновение', 300, 0, 3000, { unit: 'мс', step: 10 })
    ])
  ]).concat(boxA) };

  var KEEP = ['fit', 'hAlign', 'vAlign'];

  // ——— Готовые стили ——————————————————————————————————————————————————————
  var PRESETS = [
    { id: 'none', name: 'Без подложки (как раньше)', values: { bxFillType: 'none', bxBw: 0, bxShOn: false, bxR: 0 } },
    { id: 'card', name: 'Тёмная карточка', values: { bxFillType: 'solid', bxFill: '#0b0b10', bxFillOp: 85, bxR: 16, bxBw: 1, bxBc: '#ffffff', bxBop: 22, bxPt: 8, bxPr: 8, bxPb: 8, bxPl: 8,
      bxShOn: true, bxShY: 6, bxShBlur: 20, bxShOp: 35 } },
    { id: 'neon', name: 'Неон', values: { bxFillType: 'solid', bxFill: '#0a0a1f', bxFillOp: 92, bxR: 14, bxBw: 2, bxBc: '#8b5cf6', bxBop: 90, bxPt: 6, bxPr: 6, bxPb: 6, bxPl: 6,
      bxShOn: true, bxShY: 0, bxShBlur: 28, bxShColor: '#8b5cf6', bxShOp: 55 } },
    { id: 'round', name: 'Круглый край', values: { bxFillType: 'none', bxR: 28, bxBw: 3, bxBc: '#ffffff', bxBop: 80, bxShOn: true, bxShY: 6, bxShBlur: 24, bxShOp: 45 } }
  ].concat(SAW.fx.lookPresets('mframe', {}, function () { return {}; }));

  // ——— Расчёт стиля (чистая функция) ——————————————————————————————————————
  var EASE = { out: 'cubic-bezier(.16,1,.3,1)', linear: 'linear', inout: 'ease-in-out', spring: 'cubic-bezier(.34,1.56,.64,1)' };

  function compile(raw, opts) {
    var v = SAW.clean(SCHEMA, raw);
    var app = !!(opts && opts.mode === 'app');
    function px(n) { return (Math.round(n * 100) / 100) + 'px'; }
    var rgba = SAW.rgba, vars = {};

    var bg = 'transparent';
    if (v.bxFillType === 'solid') bg = rgba(v.bxFill, v.bxFillOp);
    else if (v.bxFillType === 'gradient') bg = 'linear-gradient(' + v.bxAngle + 'deg,' + rgba(v.bxFill, v.bxFillOp) + ',' + rgba(v.bxFill2, v.bxFillOp) + ')';
    vars['--bg'] = bg;
    vars['--bd'] = v.bxBw > 0 ? px(v.bxBw) + ' ' + v.bxBs + ' ' + rgba(v.bxBc, v.bxBop) : 'none';
    vars['--rad'] = v.bxREach ? px(v.bxRtl) + ' ' + px(v.bxRtr) + ' ' + px(v.bxRbr) + ' ' + px(v.bxRbl) : px(v.bxR);
    var sh = [];
    if (v.bxShOn) sh.push(px(v.bxShX) + ' ' + px(v.bxShY) + ' ' + px(v.bxShBlur) + ' ' + px(v.bxShSpread) + ' ' + rgba(v.bxShColor, v.bxShOp));
    if (v.bxInOn) sh.push('inset 0 ' + px(v.bxInY) + ' ' + px(v.bxInBlur) + ' ' + px(v.bxInSpread) + ' ' + rgba(v.bxInColor, v.bxInOp));
    vars['--shadow'] = sh.length ? sh.join(',') : 'none';
    vars['--pad'] = px(v.bxPt) + ' ' + px(v.bxPr) + ' ' + px(v.bxPb) + ' ' + px(v.bxPl);
    vars['--blur'] = app && v.bxBlur > 0 ? 'blur(' + px(v.bxBlur) + ')' : 'none';
    var fxCls = SAW.fx.merge(v, px, vars);

    var dist = px(v.adist);
    var AIN = { up: 'translateY(' + dist + ')', down: 'translateY(calc(' + dist + ' * -1))', left: 'translateX(calc(' + dist + ' * -1))',
      right: 'translateX(' + dist + ')', scale: 'scale(.85)', fade: 'none', none: 'none' };
    vars['--ain'] = AIN[v.an];
    vars['--adur'] = (v.an === 'none' ? 0 : v.adur) + 'ms'; vars['--aout'] = (v.an === 'none' ? 0 : v.aout) + 'ms'; vars['--aease'] = EASE[v.aease];
    return { values: v, vars: vars, classes: fxCls };
  }

  var CSS = [
    '.samf{position:relative;width:100%;height:100%;box-sizing:border-box;pointer-events:none;overflow:visible}',
    '.samf *{box-sizing:border-box}',
    '.samf-card{position:relative;width:100%;height:100%;display:flex;padding:var(--pad);background:var(--bg);border:var(--bd);border-radius:var(--rad);box-shadow:var(--shadow);-webkit-backdrop-filter:var(--blur);backdrop-filter:var(--blur);opacity:1;transform:none;transition:opacity var(--adur) var(--aease),transform var(--adur) var(--aease)}',
    '.samf.off .samf-card{opacity:0;transform:var(--ain);transition:opacity var(--aout) linear,transform var(--aout) var(--aease)}',
    '.samf-in{position:relative;flex:1 1 auto;min-width:0;min-height:0;overflow:hidden;border-radius:calc(var(--rad) / 2)}',
    '.samf-ph{position:absolute;left:0;top:0;width:100%;height:100%;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:4px;font:600 16px system-ui,sans-serif;color:#ffffffcc;text-align:center;background:repeating-linear-gradient(45deg,#ffffff10 0 12px,#ffffff06 12px 24px)}',
    '.samf-ph small{font-weight:400;opacity:.75;font-size:13px}'
  ].join('\n');

  function ensureCss(doc) {
    SAW.fx.ensureCss(doc);
    if (doc.getElementById('samf-css')) return;
    var st = doc.createElement('style');
    st.id = 'samf-css'; st.textContent = CSS;
    (doc.head || doc.documentElement).appendChild(st);
  }
  function el(tag, cls) { var e = document.createElement(tag); if (cls) e.className = cls; return e; }

  // opts: { mode:'obs'|'app', w, h, k } — w/h/k нужны только предпросмотру.
  function create(host, values, opts) {
    opts = opts || {};
    ensureCss(host.ownerDocument || document);
    var rootEl = el('div', 'samf off');
    var card = el('div', 'samf-card'), mount = el('div', 'samf-in');
    card.appendChild(mount); rootEl.appendChild(card); host.appendChild(rootEl);
    var st = { vals: values, c: null, n: 0, dead: false, ph: null };

    function applyLook() {
      st.c = compile(st.vals, opts);
      var vs = st.c.vars;
      Object.keys(vs).forEach(function (key) { rootEl.style.setProperty(key, vs[key]); });
      rootEl.className = 'samf ' + st.c.classes.join(' ') + (st.n > 0 ? '' : ' off');
      SAW.fx.decorate(card, st.c.values);
    }
    function size(o) {
      if (o && o.w && o.h) {
        rootEl.style.width = o.w + 'px'; rootEl.style.height = o.h + 'px';
        rootEl.style.transform = 'scale(' + (o.k || 1) + ')'; rootEl.style.transformOrigin = '0 0';
      }
    }
    var api = {
      mount: mount,
      // wmedia.js: n = +1, когда в рамке появился показ, и −1, когда он ушёл. Пока показов нет — рамка прозрачна.
      busy: function (n) {
        if (st.dead) return;
        st.n = Math.max(0, st.n + n);
        rootEl.classList.toggle('off', st.n <= 0);
      },
      // Образец для редактора: рамка видна, внутри пояснение.
      showSample: function () {
        if (st.dead) return;
        if (!st.ph) {
          var ph = el('div', 'samf-ph'), b = el('b'), s = el('small');
          b.textContent = 'Здесь появятся картинки и видео'; s.textContent = 'из сценариев раздела «Баллы»';
          ph.appendChild(b); ph.appendChild(s); mount.appendChild(ph); st.ph = ph;
        }
        st.n = Math.max(1, st.n); rootEl.classList.remove('off');
      },
      update: function (vals, o) { st.vals = vals; if (o) { opts = o; size(o); } applyLook(); },
      clear: function () { },
      destroy: function () { st.dead = true; rootEl.remove(); },
      fit: function () { },
      root: rootEl
    };
    applyLook(); size(opts);
    return api;
  }

  var def = SAW.register({ id: 'mframe', kind: 'Медиа из сценариев', name: 'Медиа из сценариев', v: 1, schema: SCHEMA, presets: PRESETS, keep: KEEP, themeMap: {} });
  // Старые настройки (до общего формата): fit — «Целиком» / «Обрезать по рамке».
  def.migrate = function (c) {
    var out = Object.assign({}, c || {});
    var f = { 'Целиком': 'contain', 'Обрезать по рамке': 'cover' };
    if (f[out.fit]) out.fit = f[out.fit];
    return out;
  };

  SAW.mframe = { schema: SCHEMA, presets: PRESETS, keep: KEEP, compile: compile, create: create, css: CSS };
  if (typeof module !== 'undefined' && module.exports) module.exports = SAW.mframe;
})(typeof window !== 'undefined' ? window : globalThis);
