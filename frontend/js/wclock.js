/* wclock.js — виджет «Часы» на общем формате стиля (wstyle.js).
   Файл общий для окна программы (предпросмотр) и оверлея OBS: никаких вызовов Tauri и сети.
   Время берётся из системных часов компьютера — того же, на котором работает OBS.
   Текст ставится только через textContent, поэтому чужой разметке в виджете взяться неоткуда.

   Состав (как в wviewers.js и wgoal.js):
     SCHEMA   — все настройки (Общие / Расширенные), см. docs/WIDGET_FORMAT.md
     PRESETS  — готовые стили
     clockText — дата → строка времени (чистая функция, есть тесты)
     compile  — значения → набор CSS-переменных и классов (чистая функция, есть тесты)
     create   — живой виджет: update / destroy

   Нагрузка: один таймер на виджет, обновляет только текст и только когда он изменился. */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW) throw new Error('wclock.js: сначала подключите wstyle.js');
  if (!SAW.fx) throw new Error('wclock.js: сначала подключите wfx.js');
  var F = SAW.F, N = F.num, C = F.color, S = F.select, B = F.bool, T = F.text, SEC = F.section;

  // ——— Схема ——————————————————————————————————————————————————————————————
  var box = SAW.blocks.box('bx', { fill: '#131020', fillOp: 94, r: 14, pt: 10, pr: 18, pb: 10, pl: 18 });
  var BOX_TITLES = { bxFill: 'Фон блока: заливка и градиент', bxBorder: 'Фон блока: рамка', bxCorners: 'Фон блока: углы',
    bxShadow: 'Фон блока: тень', bxInner: 'Фон блока: подсветка внутри', bxPad: 'Фон блока: отступы внутри', bxBlur: 'Фон блока: размытие' };
  var BOX_ADV = { bxPad: 1, bxBlur: 1 };
  box.forEach(function (s) {
    s.lvl = BOX_ADV[s.id] ? 'a' : 'g'; s.title = BOX_TITLES[s.id] || s.title;
    if (s.id !== 'bxFill') s.closed = true;
  });
  var boxG = box.filter(function (s) { return s.lvl === 'g'; }), boxA = box.filter(function (s) { return s.lvl === 'a'; });

  var WEIGHTS = [['300', 'Тонкий'], ['400', 'Обычный'], ['500', 'Средний'], ['600', 'Полужирный'], ['700', 'Жирный'], ['800', 'Очень жирный'], ['900', 'Чёрный']];
  var FONTS = [['sys', 'Системный'], ['inter', 'Inter'], ['segoe', 'Segoe UI'], ['arial', 'Arial'], ['verdana', 'Verdana'], ['georgia', 'Georgia'], ['mono', 'Consolas'], ['impact', 'Impact'], ['custom', 'Свой (впишите название ниже)']];
  var STACKS = {
    sys: 'system-ui,"Segoe UI",Roboto,Arial,sans-serif',
    inter: 'Inter,"Segoe UI",system-ui,sans-serif',
    segoe: '"Segoe UI",system-ui,sans-serif',
    arial: 'Arial,Helvetica,sans-serif',
    verdana: 'Verdana,Geneva,sans-serif',
    georgia: 'Georgia,"Times New Roman",serif',
    mono: 'Consolas,"Courier New",monospace',
    impact: 'Impact,"Arial Black",sans-serif'
  };

  var SCHEMA = { sections: [
    SEC('g', 'look', 'Внешний вид', [
      N('scale', 'Масштаб всего виджета', 100, 50, 300, { unit: '%' }),
      B('sec', 'Показывать секунды', false),
      B('h24', '24-часовой формат', true),
      C('ac', 'Цвет акцента', '#ff7a1a')
    ]),
    SEC('g', 'txt', 'Шрифт', [
      S('ff', 'Шрифт', 'sys', FONTS),
      T('ffCustom', 'Название своего шрифта', '', { max: 60, when: function (v) { return v.ff === 'custom'; }, hint: 'Шрифт должен быть установлен на этом компьютере: OBS берёт его из Windows.' })
    ]),
    SEC('g', 'num', 'Время', [
      N('tFs', 'Размер', 64, 8, 300, { unit: 'px' }),
      S('tFw', 'Толщина', '800', WEIGHTS),
      C('tColor', 'Цвет', '#ffffff')
    ], { closed: true }),
    SEC('g', 'anim', 'Появление', [
      S('an', 'Как появляется', 'fade', [['up', 'Снизу'], ['down', 'Сверху'], ['left', 'Слева'], ['right', 'Справа'], ['scale', 'Увеличение'], ['fade', 'Плавно'], ['none', 'Без анимации']]),
      N('adur', 'Длительность появления', 400, 0, 2000, { unit: 'мс', step: 10 })
    ], { closed: true })
  ].concat(boxG).concat(SAW.blocks.fx({})).concat([
    SEC('a', 'pos', 'Положение и размеры', [
      S('align', 'Где стоит блок по горизонтали', 'left', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']]),
      S('valign', 'Где стоит блок по вертикали', 'center', [['top', 'Вверху слоя'], ['center', 'По центру'], ['bottom', 'Внизу слоя']]),
      N('outT', 'Отступ от края слоя: сверху', 0, 0, 400, { unit: 'px' }),
      N('outR', 'Отступ от края слоя: справа', 0, 0, 400, { unit: 'px' }),
      N('outB', 'Отступ от края слоя: снизу', 0, 0, 400, { unit: 'px' }),
      N('outL', 'Отступ от края слоя: слева', 0, 0, 400, { unit: 'px' })
    ]),
    SEC('a', 'text', 'Текст: интервалы, тень, обводка', [
      N('ls', 'Расстояние между буквами', 0, -3, 12, { unit: 'px', step: 0.1 }),
      B('italic', 'Курсив', false),
      B('tShOn', 'Тень текста', false),
      N('tShX', 'Тень: сдвиг по горизонтали', 0, -20, 20, { unit: 'px', when: function (v) { return v.tShOn; } }),
      N('tShY', 'Тень: сдвиг по вертикали', 1, -20, 20, { unit: 'px', when: function (v) { return v.tShOn; } }),
      N('tShBlur', 'Тень: размытие', 3, 0, 40, { unit: 'px', when: function (v) { return v.tShOn; } }),
      C('tShColor', 'Тень: цвет', '#000000', { when: function (v) { return v.tShOn; } }),
      N('tShOp', 'Тень: непрозрачность', 70, 0, 100, { unit: '%', when: function (v) { return v.tShOn; } }),
      N('otW', 'Обводка текста: толщина', 0, 0, 10, { unit: 'px', step: 0.5 }),
      C('otColor', 'Обводка текста: цвет', '#000000', { when: function (v) { return v.otW > 0; } })
    ])
  ]).concat(boxA) };

  // Эти настройки НЕ сбрасываются при выборе готового стиля (это поведение, а не оформление).
  var KEEP = ['scale', 'sec', 'h24'];

  var LOOK_KEYS = { tcol: 'tColor' };
  function lookBase() { return { an: 'fade' }; }

  // ——— Готовые стили ———————————————————————————————————————————————————————
  var PRESETS = [
    { id: 'classic', name: 'Классика: карточка', values: {
      tFs: 64, tFw: '800', tColor: '#ffffff',
      bxFill: '#131020', bxFillOp: 94, bxBw: 1, bxBc: '#ff7a1a', bxBop: 100, bxR: 14, bxPt: 10, bxPr: 18, bxPb: 10, bxPl: 18,
      bxShOn: true, bxShY: 6, bxShBlur: 22, bxShOp: 38 } },
    { id: 'flat', name: 'Плоский без фона', values: {
      tFs: 64, tFw: '800', tColor: '#ffffff', bxFillType: 'none', bxBw: 0, bxR: 0, bxPt: 0, bxPr: 0, bxPb: 0, bxPl: 0,
      bxShOn: false, bxInOn: false, tShOn: true, tShY: 1, tShBlur: 5, tShOp: 90 } }
  ].concat(SAW.fx.lookPresets('clock', LOOK_KEYS, lookBase));

  // ——— Время ———————————————————————————————————————————————————————————————
  function pad(n) { return (n < 10 ? '0' : '') + n; }
  // Дата → строка. 24 часа: 14:36; 12 часов: 02:36 PM. Секунды — по настройке.
  function clockText(d, v) {
    v = v || {};
    if (!(d instanceof Date) || isNaN(d.getTime())) d = new Date();
    var h = d.getHours(), suffix = '';
    if (v.h24 === false) { suffix = h >= 12 ? ' PM' : ' AM'; h = h % 12 || 12; }
    return pad(h) + ':' + pad(d.getMinutes()) + (v.sec ? ':' + pad(d.getSeconds()) : '') + suffix;
  }

  // ——— Расчёт стиля (чистая функция) ———————————————————————————————————————
  var HALIGN = { left: 'flex-start', center: 'center', right: 'flex-end' };
  var VALIGN = { top: 'flex-start', center: 'center', bottom: 'flex-end' };
  var EASE = 'cubic-bezier(.16,1,.3,1)';

  function compile(raw, opts) {
    var v = SAW.clean(SCHEMA, raw);
    var app = !!(opts && opts.mode === 'app');
    var k = v.scale / 100;
    function px(n) { return (Math.round(n * k * 100) / 100) + 'px'; }
    var rgba = SAW.rgba, vars = {};

    var fam = v.ff === 'custom' && SAW.fontName(v.ffCustom) ? '"' + SAW.fontName(v.ffCustom) + '",' + STACKS.sys : (STACKS[v.ff] || STACKS.sys);
    vars['--ff'] = fam; vars['--fst'] = v.italic ? 'italic' : 'normal';
    vars['--tfs'] = px(v.tFs); vars['--tfw'] = v.tFw; vars['--tcol'] = v.tColor; vars['--ls'] = px(v.ls);
    vars['--tsh'] = v.tShOn ? px(v.tShX) + ' ' + px(v.tShY) + ' ' + px(v.tShBlur) + ' ' + rgba(v.tShColor, v.tShOp) : 'none';
    vars['--tsw'] = px(v.otW); vars['--tsc'] = v.otColor;

    vars['--ha'] = HALIGN[v.align]; vars['--va'] = VALIGN[v.valign];
    vars['--out'] = px(v.outT) + ' ' + px(v.outR) + ' ' + px(v.outB) + ' ' + px(v.outL);

    // подложка (одна и та же во всех виджетах: SAW.blocks.box)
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
    var classes = SAW.fx.merge(v, px, vars);      // общие эффекты (wfx.js): свечение, жидкая форма, слои

    var dist = px(16);
    var AIN = { up: 'translateY(' + dist + ')', down: 'translateY(calc(' + dist + ' * -1))', left: 'translateX(calc(' + dist + ' * -1))',
      right: 'translateX(' + dist + ')', scale: 'scale(.85)', fade: 'none', none: 'none' };
    vars['--ain'] = AIN[v.an];
    vars['--adur'] = (v.an === 'none' ? 0 : v.adur) + 'ms'; vars['--aease'] = EASE;
    return { values: v, vars: vars, classes: classes };
  }

  // ——— Стили страницы ———————————————————————————————————————————————————————
  var CSS = [
    '.sawc{position:relative;width:100%;height:100%;box-sizing:border-box;display:flex;justify-content:var(--ha);align-items:var(--va);padding:var(--out);font-family:var(--ff);font-style:var(--fst);overflow:visible}',
    '.sawc *{box-sizing:border-box}',
    '.sawc-card{position:relative;display:flex;align-items:center;justify-content:center;width:max-content;max-width:100%;min-width:0;flex:0 0 auto;background:var(--bg);border:var(--bd);border-radius:var(--rad);box-shadow:var(--shadow);padding:var(--pad);-webkit-backdrop-filter:var(--blur);backdrop-filter:var(--blur)}',
    '.sawc-time{white-space:nowrap;font-size:var(--tfs);font-weight:var(--tfw);color:var(--tcol);letter-spacing:var(--ls);font-variant-numeric:tabular-nums;text-shadow:var(--tsh);-webkit-text-stroke:var(--tsw) var(--tsc);paint-order:stroke fill}',
    '.sawc.in .sawc-card{animation:sawc-in var(--adur) var(--aease) both}',
    '@keyframes sawc-in{from{opacity:0;transform:var(--ain)}to{opacity:1;transform:none}}'
  ].join('\n');

  function ensureCss(doc) {
    SAW.fx.ensureCss(doc);
    if (doc.getElementById('sawc-css')) return;
    var st = doc.createElement('style');
    st.id = 'sawc-css'; st.textContent = CSS;
    (doc.head || doc.documentElement).appendChild(st);
  }

  // ——— Отрисовка ———————————————————————————————————————————————————————————
  function el(tag, cls) { var e = document.createElement(tag); if (cls) e.className = cls; return e; }

  // opts: { mode:'obs'|'app', w, h, k }  — w/h/k нужны только предпросмотру (как у чата, плеера и цели).
  function create(host, values, opts) {
    opts = opts || {};
    ensureCss(host.ownerDocument || document);
    var rootEl = el('div', 'sawc');
    host.appendChild(rootEl);
    var st = { vals: values, c: null, dead: false, timer: 0, first: true };
    var time = null;

    function applyLook() {
      st.c = compile(st.vals, opts);
      var vs = st.c.vars;
      Object.keys(vs).forEach(function (key) { rootEl.style.setProperty(key, vs[key]); });
      rootEl.className = 'sawc ' + st.c.classes.join(' ');
    }
    function size(o) {
      if (o && o.w && o.h) {
        rootEl.style.width = o.w + 'px'; rootEl.style.height = o.h + 'px';
        rootEl.style.transform = 'scale(' + (o.k || 1) + ')'; rootEl.style.transformOrigin = '0 0';
      }
    }
    function paint() {
      if (st.dead || !time) return;
      var text = clockText(new Date(), st.c.values);
      if (time.textContent !== text) time.textContent = text;
    }
    function build() {
      var card = el('div', 'sawc-card');
      SAW.fx.decorate(card, st.c.values);           // слои эффектов (аврора, блик, зерно, рамка) — под содержимым карточки
      time = el('span', 'sawc-time');
      card.appendChild(time);
      rootEl.replaceChildren(card);
    }
    function appear() {
      if (st.dead || st.c.values.an === 'none' || !st.first) return;
      st.first = false;
      rootEl.classList.remove('in');
      if (typeof requestAnimationFrame === 'function') requestAnimationFrame(function () { if (!st.dead) { void rootEl.offsetWidth; rootEl.classList.add('in'); } });
      else rootEl.classList.add('in');
    }
    function schedule() {
      if (st.dead || typeof setTimeout !== 'function') return;
      clearTimeout(st.timer);
      st.timer = setTimeout(function () { paint(); schedule(); }, 1000 - (Date.now() % 1000) + 10);
    }
    function render() {
      if (st.dead) return;
      build();
      paint();
      appear();
      schedule();
    }

    var api = {
      update: function (vals, o) {
        st.vals = vals; if (o) { opts = o; size(o); }
        applyLook(); render();
      },
      destroy: function () { st.dead = true; clearTimeout(st.timer); rootEl.remove(); },
      fit: function () { },   // размеры задаёт слой, содержимое — шрифт; подгонять нечего (как у цели и рамки медиа)
      root: rootEl
    };
    applyLook(); size(opts); render();
    return api;
  }

  var def = SAW.register({ id: 'clock', kind: 'Часы', name: 'Часы', v: 1, schema: SCHEMA, presets: PRESETS, keep: KEEP, themeMap: LOOK_KEYS });
  // Старые настройки (до общего формата) уже называются sec/h24 — их переносить не нужно.
  def.migrate = function (c) { return c && typeof c === 'object' ? c : {}; };
  SAW.clock = { schema: SCHEMA, presets: PRESETS, keep: KEEP, compile: compile, create: create, clockText: clockText, css: CSS, def: def };
  if (typeof module !== 'undefined' && module.exports) module.exports = SAW.clock;
})(typeof window !== 'undefined' ? window : globalThis);
