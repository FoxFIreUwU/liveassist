/* walert.js — виджет «Алерты Twitch» на общем формате стиля (wstyle.js): показывает по одной карточке из очереди.
   Файл общий для окна программы (предпросмотр) и оверлея OBS: никаких вызовов Tauri и сети.
   От программы приходят готовые данные { label, title, text, note, sec? }, виджет ничего не решает сам.
   Весь текст кладётся через textContent (чужой ник и комментарий зрителя не могут стать разметкой), длина ограничена.
   Состав (как у wviewers.js): SCHEMA (настройки), PRESETS (готовые стили), compile (значения → CSS-переменные и классы),
   create (живой виджет: push / showSample / update / destroy). Общий стиль (wtheme.js) действует через themeMap.
   Если в сцене нет такого виджета, overlay.js показывает алерты в запасном окне сверху по центру.
   Нагрузка: ни опросов, ни циклов — только одноразовые анимации и один таймер на карточку. */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW) throw new Error('walert.js: сначала подключите wstyle.js');
  if (!SAW.fx) throw new Error('walert.js: сначала подключите wfx.js');
  var F = SAW.F, N = F.num, C = F.color, S = F.select, B = F.bool, T = F.text, SEC = F.section;
  var MAX_QUEUE = 20;      // не копим больше: старые алерты теряют смысл

  // ——— Схема ——————————————————————————————————————————————————————————————
  // По умолчанию карточка выглядит как раньше: фиолетовый градиент, светлая рамка, тень.
  var box = SAW.blocks.box('bx', { fillType: 'gradient', fill: '#6d28d9', fill2: '#9146ff', angle: 135, fillOp: 100,
    bw: 2, bc: '#ffffff', bop: 33, r: 10, shOn: true, pt: 10, pr: 24, pb: 10, pl: 24 });
  (function (list, defs) {
    list.forEach(function (s) { s.fields.forEach(function (f) { if (defs[f.key] !== undefined) f.def = defs[f.key]; }); });
  })(box, { bxShY: 6, bxShBlur: 24, bxShOp: 53 });
  var BOX_TITLES = { bxFill: 'Фон карточки: заливка и градиент', bxBorder: 'Фон карточки: рамка', bxCorners: 'Фон карточки: углы',
    bxShadow: 'Фон карточки: тень', bxInner: 'Фон карточки: подсветка внутри', bxPad: 'Фон карточки: отступы внутри', bxBlur: 'Фон карточки: размытие' };
  var BOX_ADV = { bxPad: 1, bxBlur: 1 };
  box.forEach(function (s) {
    s.lvl = BOX_ADV[s.id] ? 'a' : 'g'; s.title = BOX_TITLES[s.id] || s.title;
    if (s.id !== 'bxFill') s.closed = true;
  });
  var boxG = box.filter(function (s) { return s.lvl === 'g'; }), boxA = box.filter(function (s) { return s.lvl === 'a'; });

  var WEIGHTS = [['300', 'Тонкий'], ['400', 'Обычный'], ['500', 'Средний'], ['600', 'Полужирный'], ['700', 'Жирный'], ['800', 'Очень жирный'], ['900', 'Чёрный']];
  var CASES = [['normal', 'Как написано'], ['upper', 'ЗАГЛАВНЫЕ'], ['lower', 'строчные']];
  var FONTS = [['sys', 'Системный'], ['inter', 'Inter'], ['segoe', 'Segoe UI'], ['arial', 'Arial'], ['verdana', 'Verdana'], ['georgia', 'Georgia'], ['mono', 'Consolas'], ['impact', 'Impact'], ['custom', 'Свой (впишите название ниже)']];
  var STACKS = {
    sys: 'system-ui,-apple-system,"Segoe UI",Roboto,Arial,sans-serif',
    inter: 'Inter,"Segoe UI",system-ui,sans-serif',
    segoe: '"Segoe UI",system-ui,sans-serif',
    arial: 'Arial,Helvetica,sans-serif',
    verdana: 'Verdana,Geneva,sans-serif',
    georgia: 'Georgia,"Times New Roman",serif',
    mono: 'Consolas,"Courier New",monospace',
    impact: 'Impact,"Arial Black",sans-serif'
  };
  var tsOn = function (v) { return v.tShOn; };

  var SCHEMA = { sections: [
    SEC('g', 'look', 'Внешний вид', [
      N('scale', 'Масштаб всей карточки', 100, 50, 200, { unit: '%' }),
      C('ac', 'Цвет акцента (полоска времени)', '#9146ff'),
      S('wMode', 'Ширина карточки', 'fit', [['fit', 'По содержимому (не шире слоя)'], ['full', 'Во всю ширину слоя']])
    ]),
    SEC('g', 'time', 'Показ', [
      N('dur', 'Время показа', 6, 2, 15, { unit: 'с', hint: 'Нода сценария «Алерт в оверлее» может задать своё время показа.' }),
      B('bar', 'Полоска оставшегося времени', false),
      B('showLabel', 'Верхняя строка', true),
      B('showText', 'Строка с текстом', true),
      B('showNote', 'Нижняя строка (комментарий)', true)
    ], { grp: 'main' }),
    SEC('g', 'txt', 'Шрифт', [
      S('ff', 'Шрифт', 'sys', FONTS),
      T('ffCustom', 'Название своего шрифта', '', { max: 60, when: function (v) { return v.ff === 'custom'; }, hint: 'Шрифт должен быть установлен на этом компьютере: OBS берёт его из Windows.' }),
      S('tAlign', 'Выравнивание текста', 'center', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']])
    ]),
    SEC('g', 'title', 'Главная строка (ник)', [
      N('tFs', 'Размер', 34, 8, 300, { unit: 'px' }),
      S('tFw', 'Толщина', '700', WEIGHTS),
      C('tColor', 'Цвет', '#ffffff')
    ], { closed: true }),
    SEC('g', 'nm', 'Верхняя строка (название награды)', [
      N('lFs', 'Размер', 20, 6, 200, { unit: 'px', when: function (v) { return v.showLabel; } }),
      S('lFw', 'Толщина', '400', WEIGHTS, { when: function (v) { return v.showLabel; } }),
      C('lColor', 'Цвет', '#ffffff', { when: function (v) { return v.showLabel; } }),
      N('lOp', 'Непрозрачность', 85, 0, 100, { unit: '%', when: function (v) { return v.showLabel; } }),
      S('lCase', 'Регистр', 'normal', CASES, { when: function (v) { return v.showLabel; } })
    ], { closed: true, grp: 'text' }),
    SEC('g', 'am', 'Строка с текстом', [
      N('xFs', 'Размер', 25, 6, 200, { unit: 'px', when: function (v) { return v.showText; } }),
      S('xFw', 'Толщина', '400', WEIGHTS, { when: function (v) { return v.showText; } }),
      C('xColor', 'Цвет', '#ffffff', { when: function (v) { return v.showText; } })
    ], { closed: true, grp: 'text' }),
    SEC('g', 'pc', 'Нижняя строка (комментарий)', [
      N('nFs', 'Размер', 20, 6, 200, { unit: 'px', when: function (v) { return v.showNote; } }),
      S('nFw', 'Толщина', '400', WEIGHTS, { when: function (v) { return v.showNote; } }),
      C('nColor', 'Цвет', '#ffffff', { when: function (v) { return v.showNote; } }),
      N('nOp', 'Непрозрачность', 90, 0, 100, { unit: '%', when: function (v) { return v.showNote; } }),
      B('nItalic', 'Курсив', true, { when: function (v) { return v.showNote; } })
    ], { closed: true, grp: 'text' })
  ].concat(boxG).concat(SAW.blocks.fx({})).concat([
    SEC('g', 'anim', 'Появление и уход', [
      S('an', 'Как появляется', 'down', [['up', 'Снизу'], ['down', 'Сверху'], ['left', 'Слева'], ['right', 'Справа'], ['scale', 'Увеличение'], ['fade', 'Плавно'], ['none', 'Без анимации']]),
      N('adur', 'Длительность появления', 560, 0, 2000, { unit: 'мс', step: 10 }),
      B('stagger', 'Строки появляются по очереди', true),
      B('shine', 'Блик при появлении', true)
    ], { closed: true }),
    SEC('a', 'pos', 'Положение и размеры', [
      S('align', 'Где стоит карточка по горизонтали', 'center', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']]),
      S('valign', 'Где стоит карточка по вертикали', 'center', [['top', 'Вверху слоя'], ['center', 'По центру'], ['bottom', 'Внизу слоя']]),
      N('rowGap', 'Расстояние между строками', 2, 0, 120, { unit: 'px' }),
      N('maxW', 'Максимальная ширина карточки (0 — вся ширина слоя)', 0, 0, 2400, { unit: 'px' }),
      N('minW', 'Минимальная ширина карточки', 0, 0, 2400, { unit: 'px' })
    ])
  ]).concat(boxA).concat([
    SEC('a', 'text', 'Текст: интервалы, тень, обводка', [
      N('lh', 'Высота строки', 1.25, 0.8, 2.5, { step: 0.05 }),
      N('ls', 'Расстояние между буквами', 0, -3, 12, { unit: 'px', step: 0.1 }),
      B('tShOn', 'Тень текста', false),
      N('tShX', 'Тень: сдвиг по горизонтали', 0, -20, 20, { unit: 'px', when: tsOn }),
      N('tShY', 'Тень: сдвиг по вертикали', 1, -20, 20, { unit: 'px', when: tsOn }),
      N('tShBlur', 'Тень: размытие', 3, 0, 40, { unit: 'px', when: tsOn }),
      C('tShColor', 'Тень: цвет', '#000000', { when: tsOn }),
      N('tShOp', 'Тень: непрозрачность', 70, 0, 100, { unit: '%', when: tsOn }),
      N('otW', 'Обводка текста: толщина', 0, 0, 10, { unit: 'px', step: 0.5 }),
      C('otColor', 'Обводка текста: цвет', '#000000', { when: function (v) { return v.otW > 0; } })
    ]),
    SEC('a', 'anim2', 'Анимация подробно', [
      S('aease', 'Характер движения при появлении', 'spring', [['out', 'Плавное замедление'], ['linear', 'Равномерно'], ['inout', 'Разгон и торможение'], ['spring', 'С отскоком']]),
      N('adist', 'Расстояние сдвига', 26, 0, 300, { unit: 'px' }),
      N('aout', 'Исчезновение', 350, 0, 3000, { unit: 'мс', step: 10 })
    ])
  ]) };

  // Эти настройки НЕ сбрасываются при выборе готового стиля (поведение, а не оформление).
  var KEEP = ['scale', 'dur', 'bar', 'showLabel', 'showText', 'showNote'];
  // Библиотека образов: основной текст — ник и текст, второй — верхняя строка и комментарий.
  var LOOK_KEYS = { tcol: ['tColor', 'xColor'], tcol2: ['lColor', 'nColor'] };
  function lookBase() { return {}; }

  // ——— Готовые стили ——————————————————————————————————————————————————————
  var CLASSIC = { bxFillType: 'gradient', bxFill: '#6d28d9', bxFill2: '#9146ff', bxAngle: 135, bxFillOp: 100, bxBw: 2, bxBc: '#ffffff', bxBop: 33, bxR: 10,
    bxShOn: true, bxShY: 6, bxShBlur: 24, bxShOp: 53, tColor: '#ffffff', xColor: '#ffffff', lColor: '#ffffff', nColor: '#ffffff', ac: '#9146ff' };
  function over(extra) { return Object.assign({}, CLASSIC, extra); }
  var PRESETS = [
    { id: 'classic', name: 'Классика: фиолетовый градиент', values: over({}) },
    { id: 'flat', name: 'Плоский цвет', values: over({ bxFillType: 'solid', bxFill: '#9146ff', bxBw: 0, bxShOn: false }) },
    { id: 'dark', name: 'Тёмный с рамкой', values: over({ bxFillType: 'solid', bxFill: '#17141f', bxBw: 2, bxBc: '#9146ff', bxBop: 100, lColor: '#c4a8ff' }) },
    { id: 'light', name: 'Светлый', values: over({ bxFillType: 'solid', bxFill: '#f5f3f9', bxBc: '#9146ff', bxBop: 100, tColor: '#1a1a22', xColor: '#1a1a22', lColor: '#6d28d9', nColor: '#4b4660', bxShOp: 35 }) },
    { id: 'neon', name: 'Неон', values: over({ bxFillType: 'solid', bxFill: '#0a0a1f', bxFillOp: 92, bxBc: '#22d3ee', bxBop: 90, bxShY: 0, bxShBlur: 28, bxShColor: '#22d3ee', bxShOp: 55,
      lColor: '#a5f3fc', lCase: 'upper', ls: 1, ac: '#22d3ee' }) },
    { id: 'plain', name: 'Без фона: только текст', values: over({ bxFillType: 'none', bxBw: 0, bxShOn: false, bxPt: 0, bxPr: 0, bxPb: 0, bxPl: 0, tShOn: true, tShY: 1, tShBlur: 5, tShOp: 90 }) }
  ].concat(SAW.fx.lookPresets('alert', LOOK_KEYS, lookBase));

  // ——— Данные (чистые функции) ————————————————————————————————————————————
  function num(v, d, lo, hi) { v = Number(v); if (!isFinite(v)) v = d; return Math.max(lo, Math.min(hi, v)); }
  function str(v, max) {
    return typeof v === 'string' ? v.replace(/[\u0000-\u001f\u007f]/g, '').slice(0, max) : '';
  }
  // Приводит присланное к допустимому виду или возвращает null
  function clean(a) {
    if (!a || typeof a !== 'object') return null;
    var o = { label: str(a.label, 60), title: str(a.title, 120), text: str(a.text, 160), note: str(a.note, 200) };
    if (a.sec != null) o.sec = num(a.sec, 6, 2, 15);   // нода сценария «Алерт в оверлее» задаёт своё время показа
    return o.title || o.text ? o : null;
  }
  function demo() { return { label: 'Награда выкуплена', title: 'mint_fox', text: 'Фраза дня', note: '«Привет, стрим!»' }; }

  // ——— Расчёт стиля (чистая функция) ——————————————————————————————————————
  var CASE = { normal: 'none', upper: 'uppercase', lower: 'lowercase' };
  var HALIGN = { left: 'flex-start', center: 'center', right: 'flex-end' };
  var VALIGN = { top: 'flex-start', center: 'center', bottom: 'flex-end' };
  var EASE = { out: 'cubic-bezier(.16,1,.3,1)', linear: 'linear', inout: 'ease-in-out', spring: 'cubic-bezier(.34,1.4,.64,1)' };

  function compile(raw, opts) {
    var v = SAW.clean(SCHEMA, raw);
    var app = !!(opts && opts.mode === 'app');
    var k = v.scale / 100;
    function px(n) { return (Math.round(n * k * 100) / 100) + 'px'; }
    var rgba = SAW.rgba, vars = {};

    var fam = v.ff === 'custom' && SAW.fontName(v.ffCustom) ? '"' + SAW.fontName(v.ffCustom) + '",' + STACKS.sys : (STACKS[v.ff] || STACKS.sys);
    vars['--ff'] = fam; vars['--lh'] = String(v.lh); vars['--ls'] = px(v.ls);
    vars['--fst'] = 'normal'; vars['--ta'] = v.tAlign; vars['--tal'] = HALIGN[v.tAlign];
    vars['--tsh'] = v.tShOn ? px(v.tShX) + ' ' + px(v.tShY) + ' ' + px(v.tShBlur) + ' ' + rgba(v.tShColor, v.tShOp) : 'none';
    vars['--tsw'] = px(v.otW); vars['--tsc'] = v.otColor;
    vars['--tfs'] = px(v.tFs); vars['--tfw'] = v.tFw; vars['--tc'] = v.tColor;
    vars['--lfs'] = px(v.lFs); vars['--lfw'] = v.lFw; vars['--lc'] = v.lColor; vars['--lo'] = String(v.lOp / 100); vars['--lt'] = CASE[v.lCase];
    vars['--xfs'] = px(v.xFs); vars['--xfw'] = v.xFw; vars['--xc'] = v.xColor;
    vars['--nfs'] = px(v.nFs); vars['--nfw'] = v.nFw; vars['--nc'] = v.nColor; vars['--no'] = String(v.nOp / 100); vars['--nst'] = v.nItalic ? 'italic' : 'normal';
    vars['--acc'] = v.ac;

    vars['--ha'] = HALIGN[v.align]; vars['--va'] = VALIGN[v.valign];
    vars['--rowgap'] = px(v.rowGap);
    vars['--maxw'] = v.maxW > 0 ? px(v.maxW) : '100%'; vars['--minw'] = px(v.minW);
    vars['--cardw'] = v.wMode === 'full' ? '100%' : 'max-content';
    vars['--ox'] = v.align === 'left' ? '0%' : v.align === 'right' ? '100%' : '50%';
    vars['--oy'] = v.valign === 'top' ? '0%' : v.valign === 'bottom' ? '100%' : '50%';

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
    var fxCls = SAW.fx.merge(v, px, vars);        // общие эффекты (wfx.js): свечение, жидкая форма, слои

    vars['--aease'] = EASE[v.aease];
    var classes = ['al-' + v.tAlign].concat(fxCls);
    return { values: v, vars: vars, classes: classes };
  }

  // Откуда въезжает карточка (и куда уходит)
  function fromOf(v) {
    var d = v.adist * v.scale / 100;
    return { up: 'translateY(' + d + 'px)', down: 'translateY(' + (-d) + 'px)', left: 'translateX(' + (-d) + 'px)',
      right: 'translateX(' + d + 'px)', scale: 'scale(.85)', fade: 'none', none: 'none' }[v.an] || 'none';
  }

  // ——— Стили страницы ———————————————————————————————————————————————————————
  var CSS = [
    '.saal{position:relative;width:100%;height:100%;box-sizing:border-box;display:flex;justify-content:var(--ha);align-items:var(--va);font-family:var(--ff);font-style:var(--fst);line-height:var(--lh);letter-spacing:var(--ls);text-align:var(--ta);text-shadow:var(--tsh);-webkit-text-stroke:var(--tsw) var(--tsc);paint-order:stroke fill;pointer-events:none;overflow:visible}',
    '.saal *{box-sizing:border-box}',
    '.saal-card{position:relative;display:flex;flex-direction:column;align-items:var(--tal);gap:var(--rowgap);width:var(--cardw);max-width:var(--maxw);min-width:var(--minw);flex:0 0 auto;scale:var(--fit,1);transform-origin:var(--ox) var(--oy);background:var(--bg);border:var(--bd);border-radius:var(--rad);box-shadow:var(--shadow);padding:var(--pad);overflow-wrap:anywhere;-webkit-backdrop-filter:var(--blur);backdrop-filter:var(--blur)}',
    '.saal-l{display:block;font-size:var(--lfs);font-weight:var(--lfw);color:var(--lc);opacity:var(--lo);text-transform:var(--lt)}',
    '.saal-t{display:block;font-size:var(--tfs);font-weight:var(--tfw);color:var(--tc)}',
    '.saal-x{display:block;font-size:var(--xfs);font-weight:var(--xfw);color:var(--xc)}',
    '.saal-n{display:block;font-size:var(--nfs);font-weight:var(--nfw);color:var(--nc);opacity:var(--no);font-style:var(--nst)}',
    '.saal-clip{position:absolute;left:0;top:0;right:0;bottom:0;border-radius:inherit;overflow:hidden;pointer-events:none}',
    '.saal-sh{position:absolute;top:0;bottom:0;left:0;width:40%;background:linear-gradient(100deg,transparent,rgba(255,255,255,.35),transparent);transform:translateX(-140%) skewX(-18deg)}',
    '.saal-bar{position:absolute;left:0;bottom:0;width:100%;height:.3em;min-height:3px;background:var(--acc);transform-origin:0 50%;font-size:var(--tfs)}'
  ].join('\n');

  function ensureCss(doc) {
    SAW.fx.ensureCss(doc);
    if (doc.getElementById('saal-css')) return;
    var st = doc.createElement('style');
    st.id = 'saal-css'; st.textContent = CSS;
    (doc.head || doc.documentElement).appendChild(st);
  }

  function el(tag, cls) { var e = document.createElement(tag); if (cls) e.className = cls; return e; }
  function motionOk(e) {
    try {
      if (typeof e.animate !== 'function') return false;
      return !(typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches);
    } catch (x) { return false; }
  }

  // opts: { mode:'obs'|'app', w, h, k } — w/h/k нужны только предпросмотру.
  function create(host, values, opts) {
    opts = opts || {};
    ensureCss(host.ownerDocument || document);
    var rootEl = el('div', 'saal');
    host.appendChild(rootEl);
    var st = { vals: values, c: null, queue: [], busy: false, dead: false, timer: 0, card: null, sample: false, anims: [] };

    function applyLook() {
      st.c = compile(st.vals, opts);
      var vs = st.c.vars;
      Object.keys(vs).forEach(function (key) { rootEl.style.setProperty(key, vs[key]); });
      rootEl.className = 'saal ' + st.c.classes.join(' ');
    }
    function size(o) {
      if (o && o.w && o.h) {
        rootEl.style.width = o.w + 'px'; rootEl.style.height = o.h + 'px';
        rootEl.style.transform = 'scale(' + (o.k || 1) + ')'; rootEl.style.transformOrigin = '0 0';
      }
    }
    // Блок не помещается в слой — уменьшаем его целиком (а не давим содержимое).
    function fit(card) {
      if (st.dead || !card || typeof getComputedStyle !== 'function') return;
      var aw = rootEl.clientWidth, ah = rootEl.clientHeight;
      var cw = Math.max(card.scrollWidth, card.offsetWidth), ch = Math.max(card.scrollHeight, card.offsetHeight);
      var k = 1;
      if (aw > 0 && cw > aw) k = Math.min(k, aw / cw);
      if (ah > 0 && ch > ah) k = Math.min(k, ah / ch);
      k = Math.max(0.05, Math.floor(k * 1000) / 1000);
      card.style.setProperty('--fit', String(k));
    }

    function build(a) {
      var v = st.c.values;
      var card = el('div', 'saal-card');
      SAW.fx.decorate(card, v);                   // слои эффектов (аврора, блик, зерно, рамка) — под содержимым карточки
      var rows = [];
      function row(cls, text) { var r = el('div', cls); r.textContent = text; card.appendChild(r); rows.push(r); }
      if (v.showLabel && a.label) row('saal-l', a.label);
      if (a.title) row('saal-t', a.title);
      if (v.showText && a.text) row('saal-x', a.text);
      if (v.showNote && a.note) row('saal-n', a.note);
      card.saalRows = rows;
      return card;
    }
    function stop() { st.anims.forEach(function (x) { try { x.cancel(); } catch (e) { /* уже закончилась */ } }); st.anims = []; }
    function anim(target, frames, o) { var x = target.animate(frames, o); st.anims.push(x); return x; }

    function enter(card, hold) {
      var v = st.c.values, from = fromOf(v), ease = EASE[v.aease];
      if (!motionOk(card) || v.an === 'none' || v.adur <= 0) return;
      anim(card, [{ opacity: 0, transform: from, filter: 'blur(5px)' }, { opacity: 1, transform: 'none', filter: 'blur(0)' }],
        { duration: v.adur, easing: ease, fill: 'backwards' });
      if (v.stagger) card.saalRows.forEach(function (r, i) {
        anim(r, [{ opacity: 0, transform: 'translateY(8px)' }], { duration: Math.max(120, v.adur * 0.75), delay: v.adur * 0.25 + i * 70, easing: EASE.out, fill: 'backwards' });
      });
      if (v.shine || v.bar) {
        var clip = el('div', 'saal-clip');
        card.appendChild(clip);
        if (v.shine) {
          var sh = el('i', 'saal-sh'); clip.appendChild(sh);
          anim(sh, [{ transform: 'translateX(-140%) skewX(-18deg)' }, { transform: 'translateX(380%) skewX(-18deg)' }],
            { duration: 900, delay: v.adur * 0.7, easing: 'ease-in-out' }).onfinish = function () { sh.remove(); };
        }
      }
    }
    function timerBar(card, hold) {
      var v = st.c.values;
      if (!v.bar) return;
      var clip = card.querySelector('.saal-clip') || card.appendChild(el('div', 'saal-clip'));
      var bar = el('i', 'saal-bar'); clip.appendChild(bar);
      if (motionOk(bar)) anim(bar, [{ transform: 'scaleX(1)' }, { transform: 'scaleX(0)' }], { duration: hold, easing: 'linear', fill: 'forwards' });
    }
    function leave(card, done) {
      var v = st.c.values;
      if (!motionOk(card) || v.an === 'none' || v.aout <= 0) { done(); return; }
      anim(card, [{ opacity: 1, transform: 'none' }, { opacity: 0, transform: fromOf(v) }], { duration: v.aout, easing: 'ease-in', fill: 'forwards' }).onfinish = done;
    }

    function next() {
      if (st.dead) return;
      var a = st.queue.shift();
      if (!a) { st.busy = false; return; }
      st.busy = true;
      var hold = (a.sec ? a.sec : st.c.values.dur) * 1000;
      var card = build(a);
      stop();
      rootEl.replaceChildren(card);
      st.card = card;
      fit(card);
      enter(card, hold);
      timerBar(card, hold);
      st.timer = setTimeout(function () {
        leave(card, function () { if (st.dead) return; if (st.card === card) { rootEl.replaceChildren(); st.card = null; } next(); });
      }, hold);
    }

    // Образец для редактора: карточка стоит, пока не закроют предпросмотр. play — показать ещё и въезд.
    function showSample(play) {
      if (st.dead) return;
      clearTimeout(st.timer); stop(); st.queue = []; st.busy = false; st.sample = true;
      var card = build(demo());
      rootEl.replaceChildren(card);
      st.card = card;
      fit(card);
      if (play) { enter(card, 0); var v = st.c.values; if (v.bar) timerBar(card, v.dur * 1000); }
      else if (st.c.values.bar) timerBar(card, 1e9);
    }

    var api = {
      push: function (raw) {
        var a = clean(raw);
        if (!a || st.dead) return;
        st.sample = false;
        if (st.queue.length >= MAX_QUEUE) st.queue.shift();
        st.queue.push(a);
        if (!st.busy) next();
      },
      showSample: showSample,
      update: function (vals, o) {
        st.vals = vals; if (o) { opts = o; size(o); }
        applyLook();
        if (st.sample) showSample(false);
        else if (st.card) fit(st.card);
      },
      clear: function () { clearTimeout(st.timer); stop(); st.queue = []; st.busy = false; st.card = null; rootEl.replaceChildren(); },
      destroy: function () { st.dead = true; clearTimeout(st.timer); stop(); st.queue = []; rootEl.remove(); },
      fit: function () { fit(st.card); },
      root: rootEl
    };
    applyLook(); size(opts);
    return api;
  }

  var def = SAW.register({ id: 'alert', kind: 'Алерты Twitch', name: 'Алерты Twitch', v: 1, schema: SCHEMA, presets: PRESETS, keep: KEEP, themeMap: LOOK_KEYS });
  // Старые настройки (до общего формата): dur, an, ac (название цвета), sz (размер текста в %), st (вид карточки), snd (звук — не использовался).
  def.migrate = function (c) {
    var out = Object.assign({}, c || {});
    var names = { 'Оранжевый': '#ff7a1a', 'Фиолетовый': '#8b5cf6', 'Белый': '#f5f3f9' };
    if (names[out.ac]) out.ac = names[out.ac];
    if (typeof out.sz === 'number') { if (out.scale === undefined) out.scale = out.sz; delete out.sz; }
    var an = { 'Плавно': 'down', 'Снизу': 'up', 'Слева': 'left', 'Без анимации': 'none' };
    if (an[out.an]) out.an = an[out.an];
    var ac = typeof out.ac === 'string' && /^#[0-9a-f]{6}$/i.test(out.ac) ? out.ac.toLowerCase() : '';
    var set = function (o) { Object.keys(o).forEach(function (k) { if (out[k] === undefined) out[k] = o[k]; }); };
    if (out.st === 'Плоский') set({ bxFillType: 'solid', bxFill: ac || '#9146ff', bxFillOp: 100, bxBw: 0, bxShOn: false, tColor: SAW.fx.onColor(ac || '#9146ff'), xColor: SAW.fx.onColor(ac || '#9146ff'), lColor: SAW.fx.onColor(ac || '#9146ff'), nColor: SAW.fx.onColor(ac || '#9146ff') });
    else if (out.st === 'Тёмный') set({ bxFillType: 'solid', bxFill: '#17141f', bxFillOp: 100, bxBc: ac || '#9146ff', bxBop: 100 });
    else if (out.st === 'Светлый') set({ bxFillType: 'solid', bxFill: '#f5f3f9', bxFillOp: 100, bxBc: ac || '#9146ff', bxBop: 100, tColor: '#1a1a22', xColor: '#1a1a22', lColor: '#6d28d9', nColor: '#4b4660' });
    delete out.st; delete out.snd;
    return out;
  };

  SAW.alert = { schema: SCHEMA, presets: PRESETS, keep: KEEP, compile: compile, create: create, clean: clean, demo: demo, css: CSS };
  if (typeof module !== 'undefined' && module.exports) module.exports = SAW.alert;
})(typeof window !== 'undefined' ? window : globalThis);
