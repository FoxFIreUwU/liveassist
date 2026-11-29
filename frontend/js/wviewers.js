/* wviewers.js — виджет «Счётчик зрителей» на общем формате стиля (wstyle.js).
   Файл общий для окна программы (предпросмотр) и оверлея OBS: никаких вызовов Tauri и сети.
   Данные приходят из Rust готовым объектом — по одной «стороне» на площадку:
     { twitch: { live, viewers, since }, youtube: { live, viewers, since } }
   live — эфир идёт; viewers — число или null (YouTube не отдаёт число, если автор его скрыл); since — когда начался эфир (мс Unix).
   Нет данных — null. Текст ставится только через textContent: чужая разметка в страницу попасть не может.

   Логика площадок (настройка `src`):
     both    — Twitch и YouTube вместе: одно число, сумма тех площадок, где идёт эфир;
     twitch  — только Twitch;
     youtube — только YouTube;
     split   — обе по отдельности: у каждой своё число (можно добавить общую сумму).

   Состав (как в wgoal.js и wplayer.js):
     SCHEMA   — все настройки (Общие / Расширенные), см. docs/WIDGET_FORMAT.md
     PRESETS  — готовые стили
     compile  — значения → набор CSS-переменных и классов (чистая функция, есть тесты)
     sanitizeViewers / model / fmtNum / visibility — чистые функции (есть тесты)
     create   — живой виджет: setViewers / update / destroy

   Нагрузка: ни опросов, ни таймеров, ни requestAnimationFrame-циклов. Всё, что движется, — одноразовые CSS-анимации
   (появление и короткая вспышка числа, когда оно изменилось). Перерисовка — только когда пришли новые числа. */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW) throw new Error('wviewers.js: сначала подключите wstyle.js');
  if (!SAW.fx) throw new Error('wviewers.js: сначала подключите wfx.js');
  var F = SAW.F, N = F.num, C = F.color, S = F.select, B = F.bool, T = F.text, SEC = F.section;

  // ——— Схема ——————————————————————————————————————————————————————————————
  var box = SAW.blocks.box('bx', { fill: '#0b0b10', fillOp: 85, r: 18, pt: 12, pr: 20, pb: 12, pl: 20 });
  var BOX_TITLES = { bxFill: 'Фон блока: заливка и градиент', bxBorder: 'Фон блока: рамка', bxCorners: 'Фон блока: углы',
    bxShadow: 'Фон блока: тень', bxInner: 'Фон блока: подсветка внутри', bxPad: 'Фон блока: отступы внутри', bxBlur: 'Фон блока: размытие' };
  var BOX_ADV = { bxPad: 1, bxBlur: 1 };
  box.forEach(function (s) {
    s.lvl = BOX_ADV[s.id] ? 'a' : 'g'; s.title = BOX_TITLES[s.id] || s.title;
    if (s.id !== 'bxFill') s.closed = true;
  });
  var boxG = box.filter(function (s) { return s.lvl === 'g'; }), boxA = box.filter(function (s) { return s.lvl === 'a'; });

  var isSplit = function (v) { return v.src === 'split'; };
  var isBoth = function (v) { return v.src === 'both'; };
  var labelOn = function (v) { return !!v.showLabel; };
  var iconOn = function (v) { return !!v.showIcon; };
  var offTxt = function (v) { return v.offMode === 'text'; };
  var platOn = function (v) { return v.src === 'split' || (v.src === 'both' && v.showBreak); };

  var WEIGHTS = [['300', 'Тонкий'], ['400', 'Обычный'], ['500', 'Средний'], ['600', 'Полужирный'], ['700', 'Жирный'], ['800', 'Очень жирный'], ['900', 'Чёрный']];
  var CASES = [['normal', 'Как написано'], ['upper', 'ЗАГЛАВНЫЕ'], ['lower', 'строчные']];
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
    // ——— ОБЩИЕ ———
    SEC('g', 'look', 'Внешний вид', [
      N('scale', 'Масштаб всего виджета', 100, 50, 200, { unit: '%' }),
      S('lay', 'Расположение', 'stack', [['stack', 'Число, под ним подпись'], ['row', 'В одну строку: значок, число, подпись']]),
      C('ac', 'Цвет значка «глаз» и вспышки', '#ff7a1a'),
      S('wMode', 'Ширина блока', 'fit', [['fit', 'По содержимому (не шире слоя)'], ['full', 'Во всю ширину слоя']])
    ]),
    SEC('g', 'src', 'Откуда считать зрителей', [
      S('src', 'Площадки', 'both', [['both', 'Twitch и YouTube вместе (сумма)'], ['twitch', 'Только Twitch'], ['youtube', 'Только YouTube'], ['split', 'Обе по отдельности']],
        { hint: 'Вместе — одно число: сумма тех площадок, где сейчас идёт эфир. По отдельности — у каждой площадки своё число.' }),
      B('showBreak', 'Под общим числом показать разбивку по площадкам', false, { when: isBoth }),
      B('showTotal', 'Добавить общую сумму', false, { when: isSplit }),
      S('splitLay', 'Как расположить площадки', 'row', [['row', 'Рядом'], ['col', 'Друг под другом']], { when: isSplit }),
      B('splitOff', 'Показывать площадку, где эфира нет (с прочерком)', false, { when: isSplit,
        hint: 'Выключено — площадка без эфира в виджете не появляется.' })
    ], { grp: 'main' }),
    SEC('g', 'show', 'Что показывать', [
      B('showIcon', 'Значок «глаз»', true, { when: function (v) { return v.src !== 'split'; } }),
      B('showLabel', 'Подпись', true),
      T('label', 'Текст подписи', 'Зрителей сейчас', { max: 40, when: function (v) { return v.src !== 'split'; } }),
      S('plat', 'Как подписать площадку', 'both', [['badge', 'Только значок'], ['text', 'Только название'], ['both', 'Значок и название']], { when: platOn })
    ]),
    SEC('g', 'num', 'Числа', [
      S('sep', 'Разделитель тысяч', 'space', [['space', '12 450 (пробел)'], ['comma', '12,450 (запятая)'], ['dot', '12.450 (точка)'], ['none', '12450 (без разделителя)']]),
      B('compact', 'Сокращать большие числа (12,5к, 1,2 млн)', false),
      T('unk', 'Если площадка не отдаёт число', '—', { max: 8, hint: 'YouTube прячет число зрителей, если автор выключил его показ.' })
    ], { closed: true }),
    SEC('g', 'txt', 'Шрифт', [
      S('ff', 'Шрифт', 'sys', FONTS),
      T('ffCustom', 'Название своего шрифта', '', { max: 60, when: function (v) { return v.ff === 'custom'; }, hint: 'Шрифт должен быть установлен на этом компьютере: OBS берёт его из Windows.' }),
      S('tAlign', 'Выравнивание текста', 'center', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']], { hint: 'Работает при расположении «Число, под ним подпись».' })
    ]),
    SEC('g', 'nm', 'Число', [
      N('nFs', 'Размер', 54, 8, 300, { unit: 'px' }),
      S('nFw', 'Толщина', '800', WEIGHTS),
      C('nColor', 'Цвет', '#ffffff')
    ], { closed: true }),
    SEC('g', 'am', 'Подпись', [
      N('lFs', 'Размер', 18, 6, 120, { unit: 'px', when: labelOn }),
      S('lFw', 'Толщина', '600', WEIGHTS, { when: labelOn }),
      C('lColor', 'Цвет', '#c9cde0', { when: labelOn }),
      S('lCase', 'Регистр', 'normal', CASES, { when: labelOn })
    ], { closed: true }),
    SEC('g', 'badges', 'Значок «глаз»', [
      N('icS', 'Размер', 40, 8, 200, { unit: 'px', when: iconOn }),
      N('icOp', 'Непрозрачность', 100, 0, 100, { unit: '%', when: iconOn })
    ], { closed: true }),
    SEC('g', 'plat', 'Площадки', [
      N('pFs', 'Размер названия и значка', 18, 6, 120, { unit: 'px', when: platOn }),
      S('pFw', 'Толщина названия', '700', WEIGHTS, { when: platOn }),
      C('twC', 'Цвет Twitch', '#9146ff', { when: platOn }),
      C('ytC', 'Цвет YouTube', '#ff3b3b', { when: platOn }),
      C('pColor', 'Цвет названия', '#c9cde0', { when: platOn }),
      B('colorNum', 'Красить число цветом площадки', false, { when: isSplit })
    ], { closed: true, grp: 'elem' })
  ].concat(boxG).concat(SAW.blocks.fx({})).concat([
    SEC('g', 'none', 'Когда эфира нет', [
      S('offMode', 'Что показывать', 'hide', [['hide', 'Скрыть виджет'], ['dash', 'Прочерк'], ['zero', '0'], ['text', 'Надпись']],
        { hint: 'Эфира нет, пока ни на одной из выбранных площадок не идёт трансляция или площадка не подключена.' }),
      T('offText', 'Надпись', 'Эфир не идёт', { max: 40, when: offTxt })
    ], { closed: true }),
    SEC('g', 'anim', 'Появление и смена числа', [
      S('an', 'Как появляется', 'fade', [['up', 'Снизу'], ['down', 'Сверху'], ['left', 'Слева'], ['right', 'Справа'], ['scale', 'Увеличение'], ['fade', 'Плавно'], ['none', 'Без анимации']]),
      N('adur', 'Длительность появления', 400, 0, 2000, { unit: 'мс', step: 10 }),
      B('bump', 'Вспышка при изменении числа', true, { hint: 'Число коротко вспыхивает, когда изменилось. Одна короткая анимация, постоянной нагрузки нет.' })
    ], { closed: true })
  ]).concat([
    // ——— РАСШИРЕННЫЕ ———
    SEC('a', 'pos', 'Положение и размеры', [
      S('align', 'Где стоит блок по горизонтали', 'left', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']]),
      S('valign', 'Где стоит блок по вертикали', 'center', [['top', 'Вверху слоя'], ['center', 'По центру'], ['bottom', 'Внизу слоя']]),
      N('rowGap', 'Расстояние между числом и подписью', 4, 0, 120, { unit: 'px' }),
      N('hGap', 'Расстояние между частями строки', 14, 0, 120, { unit: 'px' }),
      N('cGap', 'Расстояние между площадками', 26, 0, 200, { unit: 'px' }),
      N('maxW', 'Максимальная ширина блока (0 — вся ширина слоя)', 0, 0, 2400, { unit: 'px' }),
      N('minW', 'Минимальная ширина блока', 0, 0, 2400, { unit: 'px' }),
      N('outT', 'Отступ от края слоя: сверху', 0, 0, 400, { unit: 'px' }),
      N('outR', 'Отступ от края слоя: справа', 0, 0, 400, { unit: 'px' }),
      N('outB', 'Отступ от края слоя: снизу', 0, 0, 400, { unit: 'px' }),
      N('outL', 'Отступ от края слоя: слева', 0, 0, 400, { unit: 'px' })
    ])
  ]).concat(boxA).concat([
    SEC('a', 'text', 'Текст: интервалы, тень, обводка', [
      N('lh', 'Высота строки', 1.1, 0.8, 2.5, { step: 0.05 }),
      N('ls', 'Расстояние между буквами', 0, -3, 12, { unit: 'px', step: 0.1 }),
      N('ws', 'Расстояние между словами', 0, -5, 30, { unit: 'px', step: 0.5 }),
      B('italic', 'Курсив', false),
      B('tShOn', 'Тень текста', false),
      N('tShX', 'Тень: сдвиг по горизонтали', 0, -20, 20, { unit: 'px', when: function (v) { return v.tShOn; } }),
      N('tShY', 'Тень: сдвиг по вертикали', 1, -20, 20, { unit: 'px', when: function (v) { return v.tShOn; } }),
      N('tShBlur', 'Тень: размытие', 3, 0, 40, { unit: 'px', when: function (v) { return v.tShOn; } }),
      C('tShColor', 'Тень: цвет', '#000000', { when: function (v) { return v.tShOn; } }),
      N('tShOp', 'Тень: непрозрачность', 70, 0, 100, { unit: '%', when: function (v) { return v.tShOn; } }),
      N('otW', 'Обводка текста: толщина', 0, 0, 10, { unit: 'px', step: 0.5 }),
      C('otColor', 'Обводка текста: цвет', '#000000', { when: function (v) { return v.otW > 0; } })
    ]),
    SEC('a', 'anim2', 'Анимация подробно', [
      S('aease', 'Характер движения при появлении', 'out', [['out', 'Плавное замедление'], ['linear', 'Равномерно'], ['inout', 'Разгон и торможение'], ['spring', 'С отскоком']]),
      N('adist', 'Расстояние сдвига', 18, 0, 300, { unit: 'px' }),
      N('aout', 'Исчезновение', 350, 0, 3000, { unit: 'мс', step: 10 }),
      N('bumpK', 'Сила вспышки числа', 12, 0, 60, { unit: '%', hint: 'На сколько число на миг увеличивается.' })
    ])
  ]) };

  // Эти настройки НЕ сбрасываются при выборе готового стиля (это поведение и числа, а не оформление).
  var KEEP = ['scale', 'src', 'showBreak', 'showTotal', 'splitLay', 'splitOff', 'showLabel', 'label', 'plat', 'sep', 'compact', 'unk', 'offMode', 'offText'];

  // Библиотека образов: цвет текста образа — число, второй — подпись.
  var LOOK_KEYS = { tcol: 'nColor', tcol2: 'lColor' };
  function lookBase() { return { lay: 'stack' }; }

  // ——— Готовые стили ———————————————————————————————————————————————————————
  var PRESETS = [
    { id: 'classic', name: 'Классика: карточка с глазом', values: {
      lay: 'stack', nFs: 54, nFw: '800', lFs: 18, lFw: '600', icS: 40,
      bxFill: '#0b0b10', bxFillOp: 85, bxR: 18, bxPt: 12, bxPr: 20, bxPb: 12, bxPl: 20, bxInOn: true, bxInOp: 10, bxShOn: true, bxShY: 6, bxShBlur: 20, bxShOp: 35 } },
    { id: 'pill', name: 'Капсула в одну строку', values: {
      lay: 'row', nFs: 34, nFw: '800', lFs: 17, lFw: '600', icS: 28, hGap: 12,
      bxFill: '#12121c', bxFillOp: 70, bxR: 99, bxBw: 1, bxBc: '#ffffff', bxBop: 22, bxPt: 8, bxPr: 22, bxPb: 8, bxPl: 18, bxShOn: true, bxShY: 6, bxShBlur: 20, bxShOp: 35 } },
    { id: 'neon', name: 'Неон', values: {
      lay: 'stack', nFs: 52, nFw: '900', lFs: 16, lFw: '800', lCase: 'upper', ls: 1, lColor: '#a5f3fc', ac: '#22d3ee', icS: 38,
      bxFill: '#0a0a1f', bxFillOp: 92, bxR: 14, bxBw: 2, bxBc: '#8b5cf6', bxBop: 90, bxShOn: true, bxShY: 0, bxShBlur: 28, bxShColor: '#8b5cf6', bxShOp: 55 } },
    { id: 'flat', name: 'Плоский без фона', values: {
      lay: 'row', nFs: 46, nFw: '800', lFs: 22, lFw: '700', lColor: '#ffffff', icS: 36, hGap: 12,
      bxFillType: 'none', bxR: 0, bxPt: 0, bxPr: 0, bxPb: 0, bxPl: 0, bxShOn: false, bxInOn: false, tShOn: true, tShY: 1, tShBlur: 4, tShOp: 90 } },
    { id: 'live', name: 'LIVE: красная метка', values: {
      lay: 'row', nFs: 36, nFw: '900', lFs: 16, lFw: '800', lCase: 'upper', ls: 1.2, lColor: '#ffd7d7', ac: '#ff3b3b', icS: 30, hGap: 12,
      bxFill: '#2a0a0a', bxFillOp: 92, bxR: 10, bxBw: 2, bxBc: '#ff3b3b', bxBop: 80, bxPt: 8, bxPr: 18, bxPb: 8, bxPl: 16,
      bxShOn: true, bxShY: 0, bxShBlur: 22, bxShColor: '#ff3b3b', bxShOp: 45 } }
  ].concat(SAW.fx.lookPresets('viewers', LOOK_KEYS, lookBase));

  // ——— Данные (чистые функции) —————————————————————————————————————————————
  var MAX_VIEWERS = 1e9;
  var PLATS = [['twitch', 'Twitch'], ['youtube', 'YouTube']];
  function side(x) {
    if (!x || typeof x !== 'object') return { live: false, viewers: null, since: null };
    var n = typeof x.viewers === 'number' ? x.viewers : NaN;
    var s = typeof x.since === 'number' ? x.since : NaN;
    var live = x.live === true;
    return {
      live: live,
      viewers: live && isFinite(n) && n >= 0 ? Math.min(MAX_VIEWERS, Math.floor(n)) : null,
      since: live && isFinite(s) && s > 0 ? s : null
    };
  }
  // Приводит что угодно, пришедшее от Rust, к безопасному виду. Нет объекта — null.
  function sanitizeViewers(raw) {
    if (!raw || typeof raw !== 'object') return null;
    var out = { twitch: side(raw.twitch), youtube: side(raw.youtube) };
    if (raw.demo === true) out.demo = true;
    return out;
  }

  var GROUP = { space: '\u00a0', comma: ',', dot: '.', none: '' };
  var DECSEP = { space: ',', none: ',', comma: '.', dot: ',' };
  // 12450 → «12 450»; compact: 12450 → «12,5к», 1 200 000 → «1,2 млн».
  function fmtNum(n, o) {
    o = o || {};
    n = Math.round(n);
    var sep = Object.prototype.hasOwnProperty.call(GROUP, o.sep) ? o.sep : 'space';
    if (o.compact && n >= 10000) {
      var big = n >= 1e6, base = big ? n / 1e6 : n / 1e3;
      var t = (Math.round(base * 10) / 10).toFixed(1).replace(/\.0$/, '').replace('.', DECSEP[sep]);
      return t + (big ? '\u00a0млн' : 'к');
    }
    var s = String(Math.abs(n)), out = '';
    for (var i = 0; i < s.length; i++) {
      if (i > 0 && (s.length - i) % 3 === 0) out += GROUP[sep];
      out += s.charAt(i);
    }
    return (n < 0 ? '-' : '') + out;
  }

  // Что показывать при выбранной логике площадок. Результат:
  //   live  — есть ли эфир на выбранных площадках;
  //   cells — ячейки виджета: { id: 'all'|'twitch'|'youtube', text, num, plat, live };
  //   parts — разбивка под общим числом (src = both и showBreak).
  function numText(n, unk, v) { return n === null ? unk : fmtNum(n, v); }
  function model(data, v) {
    var d = data || { twitch: side(null), youtube: side(null) };
    var unk = v.unk || '—';
    function total(list) {
      var live = list.filter(function (p) { return d[p].live; });
      if (!live.length) return { live: false, n: null };
      var known = live.filter(function (p) { return d[p].viewers !== null; });
      return { live: true, n: known.length ? known.reduce(function (a, p) { return a + d[p].viewers; }, 0) : null };
    }
    var m = { live: false, cells: [], parts: [] };
    if (v.src === 'split') {
      m.live = PLATS.some(function (p) { return d[p[0]].live; });
      if (!m.live) {                              // эфира нет нигде: одна ячейка для «прочерка» или надписи
        m.cells.push({ id: 'all', plat: '', live: false, num: null, text: unk });
        return m;
      }
      PLATS.forEach(function (p) {
        var s = d[p[0]];
        if (s.live || v.splitOff) m.cells.push({ id: p[0], plat: p[1], live: s.live, num: s.live ? s.viewers : null, text: s.live ? numText(s.viewers, unk, v) : unk });
      });
      if (v.showTotal) {
        var t = total(['twitch', 'youtube']);
        m.cells.push({ id: 'all', plat: 'Всего', live: true, num: t.n, text: numText(t.n, unk, v) });
      }
      return m;
    }
    var list = v.src === 'twitch' ? ['twitch'] : v.src === 'youtube' ? ['youtube'] : ['twitch', 'youtube'];
    var tt = total(list);
    m.live = tt.live;
    m.cells.push({ id: 'all', plat: '', live: tt.live, num: tt.n, text: tt.live ? numText(tt.n, unk, v) : unk });
    if (v.src === 'both' && v.showBreak && tt.live) {
      PLATS.forEach(function (p) {
        var s = d[p[0]];
        if (s.live) m.parts.push({ id: p[0], plat: p[1], num: s.viewers, text: numText(s.viewers, unk, v) });
      });
    }
    return m;
  }

  // Виден ли виджет и что в нём вместо числа, когда эфира нет.
  function visibility(m, v) {
    if (m.live) return { show: true, off: false };
    return { show: v.offMode !== 'hide', off: true };
  }
  function offCellText(v) {
    if (v.offMode === 'zero') return '0';
    if (v.offMode === 'text') return v.offText;
    return v.unk || '—';
  }

  // Образец для редактора и «Общего стиля».
  function demo() {
    var now = Date.now();
    return { twitch: { live: true, viewers: 87, since: now - 5400000 }, youtube: { live: true, viewers: 41, since: now - 5000000 }, demo: true };
  }
  function demoSteps() {
    function d(a, b) { var x = demo(); x.twitch.viewers = a; x.youtube.viewers = b; return x; }
    return [{ at: 0, data: d(87, 41) }, { at: 1500, data: d(93, 41) }, { at: 3000, data: d(93, 52) }, { at: 4500, data: d(120, 52) }];
  }

  // ——— Расчёт стиля (чистая функция) ———————————————————————————————————————
  var CASE = { normal: 'none', upper: 'uppercase', lower: 'lowercase' };
  var HALIGN = { left: 'flex-start', center: 'center', right: 'flex-end' };
  var VALIGN = { top: 'flex-start', center: 'center', bottom: 'flex-end' };
  var EASE = { out: 'cubic-bezier(.16,1,.3,1)', linear: 'linear', inout: 'ease-in-out', spring: 'cubic-bezier(.34,1.56,.64,1)' };

  function compile(raw, opts) {
    var v = SAW.clean(SCHEMA, raw);
    var app = !!(opts && opts.mode === 'app');
    var k = v.scale / 100;
    function px(n) { return (Math.round(n * k * 100) / 100) + 'px'; }
    var rgba = SAW.rgba, vars = {};

    var fam = v.ff === 'custom' && SAW.fontName(v.ffCustom) ? '"' + SAW.fontName(v.ffCustom) + '",' + STACKS.sys : (STACKS[v.ff] || STACKS.sys);
    vars['--ff'] = fam; vars['--lh'] = String(v.lh); vars['--ls'] = px(v.ls); vars['--ws'] = px(v.ws);
    vars['--fst'] = v.italic ? 'italic' : 'normal'; vars['--ta'] = v.tAlign; vars['--tal'] = HALIGN[v.tAlign];
    vars['--tsh'] = v.tShOn ? px(v.tShX) + ' ' + px(v.tShY) + ' ' + px(v.tShBlur) + ' ' + rgba(v.tShColor, v.tShOp) : 'none';
    vars['--tsw'] = px(v.otW); vars['--tsc'] = v.otColor;
    vars['--nfs'] = px(v.nFs); vars['--nfw'] = v.nFw; vars['--nc'] = v.nColor;
    vars['--lfs'] = px(v.lFs); vars['--lfw'] = v.lFw; vars['--lc'] = v.lColor; vars['--lt'] = CASE[v.lCase];
    vars['--pfs'] = px(v.pFs); vars['--pfw'] = v.pFw; vars['--pc'] = v.pColor; vars['--twc'] = v.twC; vars['--ytc'] = v.ytC;
    vars['--ics'] = px(v.icS); vars['--icc'] = v.ac; vars['--ico'] = String(v.icOp / 100);
    vars['--bump'] = String(1 + v.bumpK / 100); vars['--bcol'] = v.ac;

    vars['--ha'] = HALIGN[v.align]; vars['--va'] = VALIGN[v.valign];
    vars['--rowgap'] = px(v.rowGap); vars['--hgap'] = px(v.hGap); vars['--cgap'] = px(v.cGap);
    vars['--maxw'] = v.maxW > 0 ? px(v.maxW) : 'none'; vars['--minw'] = px(v.minW);
    vars['--cardw'] = v.wMode === 'full' ? '100%' : 'max-content';
    vars['--ox'] = v.align === 'left' ? '0%' : v.align === 'right' ? '100%' : '50%';
    vars['--oy'] = v.valign === 'top' ? '0%' : v.valign === 'bottom' ? '100%' : '50%';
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
    var fxCls = SAW.fx.merge(v, px, vars);        // общие эффекты (wfx.js): свечение, жидкая форма, слои

    // появление
    var dist = px(v.adist);
    var AIN = { up: 'translateY(' + dist + ')', down: 'translateY(calc(' + dist + ' * -1))', left: 'translateX(calc(' + dist + ' * -1))',
      right: 'translateX(' + dist + ')', scale: 'scale(.85)', fade: 'none', none: 'none' };
    vars['--ain'] = AIN[v.an];
    vars['--adur'] = (v.an === 'none' ? 0 : v.adur) + 'ms'; vars['--aout'] = (v.an === 'none' ? 0 : v.aout) + 'ms'; vars['--aease'] = EASE[v.aease];

    var classes = ['lay-' + v.lay, 'al-' + v.tAlign, 'sp-' + v.splitLay];
    if (v.colorNum && v.src === 'split') classes.push('numcol');
    classes = classes.concat(fxCls);
    return { values: v, vars: vars, classes: classes };
  }

  // ——— Стили страницы ———————————————————————————————————————————————————————
  var CSS = [
    '.savw{position:relative;width:100%;height:100%;box-sizing:border-box;display:flex;justify-content:var(--ha);align-items:var(--va);padding:var(--out);font-family:var(--ff);font-style:var(--fst);line-height:var(--lh);letter-spacing:var(--ls);word-spacing:var(--ws);text-align:var(--ta);text-shadow:var(--tsh);-webkit-text-stroke:var(--tsw) var(--tsc);paint-order:stroke fill;overflow:visible}',
    '.savw *{box-sizing:border-box}',
    '.savw-card{position:relative;display:flex;flex-direction:column;align-items:var(--tal);justify-content:center;gap:var(--rowgap);width:var(--cardw);max-width:var(--maxw);min-width:var(--minw);flex:0 0 auto;scale:var(--fit,1);transform-origin:var(--ox) var(--oy);background:var(--bg);border:var(--bd);border-radius:var(--rad);box-shadow:var(--shadow);padding:var(--pad);-webkit-backdrop-filter:var(--blur);backdrop-filter:var(--blur);opacity:1;transform:none;transition:opacity var(--adur) var(--aease),transform var(--adur) var(--aease)}',
    '.savw.off .savw-card{opacity:0;transform:var(--ain);transition:opacity var(--aout) linear,transform var(--aout) var(--aease);pointer-events:none}',
    '.savw-cells{display:flex;flex:0 0 auto;flex-direction:row;align-items:center;justify-content:var(--tal);gap:var(--cgap)}',
    '.savw.sp-col .savw-cells{flex-direction:column;align-items:var(--tal);gap:var(--rowgap)}',
    // одна ячейка: значок, число, подпись
    '.savw-cell{display:flex;flex:0 0 auto;flex-direction:column;align-items:var(--tal);gap:var(--rowgap)}',
    '.savw.lay-row .savw-cell{flex-direction:row;align-items:center;gap:var(--hgap)}',
    '.savw-main{display:flex;flex:0 0 auto;flex-direction:row;align-items:center;gap:var(--hgap)}',
    '.savw.lay-stack .savw-main{flex-direction:column;gap:calc(var(--rowgap) / 2)}',
    '.savw-eye{flex:0 0 auto;width:var(--ics);height:var(--ics);opacity:var(--ico);overflow:visible}',
    '.savw-eye path,.savw-eye circle{fill:none;stroke:var(--icc);stroke-width:1.9;stroke-linecap:round;stroke-linejoin:round}',
    '.savw-eye circle.d{fill:var(--icc);stroke:none}',
    '.savw-num{flex:0 0 auto;white-space:nowrap;font-size:var(--nfs);font-weight:var(--nfw);color:var(--nc);font-variant-numeric:tabular-nums;transform-origin:50% 60%}',
    '.savw.numcol .savw-cell.twitch .savw-num{color:var(--twc)}',
    '.savw.numcol .savw-cell.youtube .savw-num{color:var(--ytc)}',
    '.savw-lbl{flex:0 0 auto;white-space:nowrap;font-size:var(--lfs);font-weight:var(--lfw);color:var(--lc);text-transform:var(--lt)}',
    // площадки
    '.savw-plat{display:flex;align-items:center;gap:calc(var(--hgap) / 2);white-space:nowrap;font-size:var(--pfs);font-weight:var(--pfw);color:var(--pc)}',
    '.savw-plat i{display:block;flex:0 0 auto;width:calc(var(--pfs) * 1.15);height:calc(var(--pfs) * 1.15);border-radius:calc(var(--pfs) * .28);background:var(--pcol,var(--pc))}',
    '.savw-plat svg{display:block;width:100%;height:100%}',
    '.savw-plat i svg{fill:#fff}',
    '.savw-cell.twitch{--pcol:var(--twc)}',
    '.savw-cell.youtube{--pcol:var(--ytc)}',
    '.savw-cell.all{--pcol:var(--icc)}',
    '.savw-break{display:flex;flex-direction:row;align-items:center;justify-content:var(--tal);gap:var(--cgap);min-width:0}',
    '.savw-break .savw-part{display:flex;align-items:center;gap:calc(var(--hgap) / 2);white-space:nowrap;font-size:var(--pfs);font-weight:var(--pfw);color:var(--pc);font-variant-numeric:tabular-nums}',
    '.savw-break .savw-part b{font-weight:var(--pfw);color:var(--nc)}',
    '.savw-break .savw-part.twitch{--pcol:var(--twc)}',
    '.savw-break .savw-part.youtube{--pcol:var(--ytc)}',
    '.savw.bump .savw-num{animation:sav-bump .6s ease-out}',
    '@keyframes sav-bump{0%{transform:scale(var(--bump));filter:brightness(1.5)}100%{transform:scale(1);filter:brightness(1)}}'
  ].join('\n');

  function ensureCss(doc) {
    SAW.fx.ensureCss(doc);
    if (doc.getElementById('savw-css')) return;
    var st = doc.createElement('style');
    st.id = 'savw-css'; st.textContent = CSS;
    (doc.head || doc.documentElement).appendChild(st);
  }

  // ——— Отрисовка ———————————————————————————————————————————————————————————
  var NS = 'http://www.w3.org/2000/svg';
  function el(tag, cls) { var e = document.createElement(tag); if (cls) e.className = cls; return e; }
  function svg(cls, children) {
    var s = document.createElementNS(NS, 'svg');
    s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('aria-hidden', 'true');
    if (cls) s.setAttribute('class', cls);
    children.forEach(function (c) {
      var e = document.createElementNS(NS, c[0]);
      Object.keys(c[1]).forEach(function (a) { e.setAttribute(a, c[1][a]); });
      s.appendChild(e);
    });
    return s;
  }
  function eye() {
    return svg('savw-eye', [['path', { d: 'M1.5 12S5.5 5 12 5s10.5 7 10.5 7-4 7-10.5 7S1.5 12 1.5 12z' }], ['circle', { cx: '12', cy: '12', r: '3.2', 'class': 'd' }]]);
  }
  // Значок площадки: цветной квадратик со знаком (упрощённые рисунки, чтобы не тащить картинки).
  function platIcon(id) {
    var i = el('i');
    if (id === 'twitch') i.appendChild(svg('', [['path', { d: 'M5 3h15v10l-4 4h-4l-3 3v-3H5zM11 7v5h1.8V7zm4.2 0v5H17V7z', 'fill-rule': 'evenodd' }]]));
    else if (id === 'youtube') i.appendChild(svg('', [['path', { d: 'M9.5 7.5v9l7.5-4.5z' }]]));
    else i.appendChild(svg('', [['circle', { cx: '12', cy: '12', r: '4' }]]));
    return i;
  }

  // opts: { mode:'obs'|'app', w, h, k }  — w/h/k нужны только предпросмотру (как у чата, плеера и цели).
  function create(host, values, opts) {
    opts = opts || {};
    ensureCss(host.ownerDocument || document);
    var rootEl = el('div', 'savw off');
    host.appendChild(rootEl);
    var st = { vals: values, c: null, data: null, shape: '', dead: false, first: true, bumpT: 0, fit: '' };
    var nodes = {};

    function applyLook() {
      st.c = compile(st.vals, opts);
      var vs = st.c.vars;
      Object.keys(vs).forEach(function (key) { rootEl.style.setProperty(key, vs[key]); });
      var keep = ['off', 'bump'].filter(function (c) { return rootEl.classList.contains(c); });
      rootEl.className = 'savw ' + st.c.classes.concat(keep).join(' ');
    }
    function size(o) {
      if (o && o.w && o.h) {
        rootEl.style.width = o.w + 'px'; rootEl.style.height = o.h + 'px';
        rootEl.style.transform = 'scale(' + (o.k || 1) + ')'; rootEl.style.transformOrigin = '0 0';
      }
    }
    function cur() { return model(st.data, st.c.values); }

    // Из чего состоит виджет: меняется только когда меняется набор ячеек, а не число.
    function shapeOf(m, v) { return [v.src, v.lay, v.showIcon, v.showLabel, v.plat, v.showBreak, v.showTotal, m.cells.map(function (c) { return c.id; }).join(','), m.parts.map(function (p) { return p.id; }).join(',')].join('|'); }

    function platLabel(c, v) {
      var p = el('div', 'savw-plat');
      if (!c.plat) return p;                      // ячейка без площадки (эфира нет нигде): только число
      if (v.plat !== 'text') p.appendChild(platIcon(c.id));
      if (v.plat !== 'badge') { var t = el('span'); t.textContent = c.plat; p.appendChild(t); }
      return p;
    }
    function build(m) {
      var v = st.c.values;
      nodes = { nums: [], parts: [] };
      var card = el('div', 'savw-card'); nodes.card = card;
      SAW.fx.decorate(card, v);                     // слои эффектов (аврора, блик, зерно, рамка) — под содержимым карточки
      var cells = el('div', 'savw-cells');
      m.cells.forEach(function (c) {
        var cell = el('div', 'savw-cell ' + c.id);
        var n = el('span', 'savw-num'); nodes.nums.push({ n: n, id: c.id });
        if (v.src === 'split') {
          cell.appendChild(platLabel(c, v));
          cell.appendChild(n);
        } else {
          var main = el('div', 'savw-main');
          if (v.showIcon) main.appendChild(eye());
          main.appendChild(n);
          cell.appendChild(main);
          if (v.showLabel) { var l = el('div', 'savw-lbl'); l.textContent = v.label; nodes.lbl = l; cell.appendChild(l); }
        }
        cells.appendChild(cell);
      });
      card.appendChild(cells);
      if (m.parts.length) {
        var br = el('div', 'savw-break');
        m.parts.forEach(function (p) {
          var d = el('div', 'savw-part ' + p.id);
          d.appendChild(platLabel({ id: p.id, plat: p.plat }, v));
          var b = el('b'); nodes.parts.push({ n: b, id: p.id }); d.appendChild(b);
          br.appendChild(d);
        });
        card.appendChild(br);
      }
      rootEl.replaceChildren(card);
      st.shape = shapeOf(m, v);
    }
    // Только тексты: число в каждой ячейке. Возвращает true, если хоть одно число изменилось.
    function paint(m) {
      var v = st.c.values, changed = false;
      nodes.nums.forEach(function (x) {
        var c = m.cells.filter(function (q) { return q.id === x.id; })[0];
        var t = !c ? '' : (m.live ? c.text : offCellText(v));
        if (x.n.textContent !== t) { if (x.n.textContent !== '' && m.live) changed = true; x.n.textContent = t; }
      });
      nodes.parts.forEach(function (x) {
        var p = m.parts.filter(function (q) { return q.id === x.id; })[0];
        var t = p ? p.text : '';
        if (x.n.textContent !== t) x.n.textContent = t;
      });
      return changed;
    }
    function refresh(m) {
      if (st.dead) return;
      var vis = visibility(m, st.c.values);
      if (st.first && vis.show) {                 // первое появление: стартуем из «спрятанного» состояния
        st.first = false;
        rootEl.classList.add('off');
        if (typeof requestAnimationFrame === 'function') requestAnimationFrame(function () { void rootEl.offsetWidth; rootEl.classList.remove('off'); });
        else rootEl.classList.remove('off');
      } else rootEl.classList.toggle('off', !vis.show);
    }
    // Блок не помещается в слой — уменьшаем его целиком (а не давим содержимое: иначе число налезает на подпись).
    function fit() {
      var card = nodes.card;
      if (st.dead || !card || typeof getComputedStyle !== 'function') return;
      var cs = getComputedStyle(rootEl);
      var aw = rootEl.clientWidth - (parseFloat(cs.paddingLeft) || 0) - (parseFloat(cs.paddingRight) || 0);
      var ah = rootEl.clientHeight - (parseFloat(cs.paddingTop) || 0) - (parseFloat(cs.paddingBottom) || 0);
      var cw = Math.max(card.scrollWidth, card.offsetWidth), ch = Math.max(card.scrollHeight, card.offsetHeight);
      var k = 1;
      if (aw > 0 && cw > aw) k = Math.min(k, aw / cw);
      if (ah > 0 && ch > ah) k = Math.min(k, ah / ch);
      k = Math.max(0.05, Math.floor(k * 1000) / 1000);
      if (String(k) !== st.fit) { st.fit = String(k); rootEl.style.setProperty('--fit', st.fit); }
    }
    function render(animate) {
      var m = cur(), v = st.c.values;
      if (!nodes.card || shapeOf(m, v) !== st.shape) { build(m); animate = false; }
      var changed = paint(m);
      if (animate && changed && v.bump) {
        rootEl.classList.remove('bump'); void rootEl.offsetWidth; rootEl.classList.add('bump');
        clearTimeout(st.bumpT);
        st.bumpT = setTimeout(function () { rootEl.classList.remove('bump'); }, 700);
      }
      fit();
      refresh(m);
    }

    var api = {
      // Новые числа от Rust (или образец); null — данных нет.
      setViewers: function (raw) {
        if (st.dead) return;
        st.data = sanitizeViewers(raw);
        render(true);
      },
      update: function (vals, o) {
        st.vals = vals; if (o) { opts = o; size(o); }
        applyLook(); nodes = {}; render(false);
      },
      clear: function () { api.setViewers(null); },
      destroy: function () { st.dead = true; clearTimeout(st.bumpT); rootEl.remove(); },
      fit: fit,
      root: rootEl
    };
    applyLook(); size(opts);
    render(false);
    if (typeof document !== 'undefined' && document.fonts && document.fonts.ready) document.fonts.ready.then(function () { if (!st.dead) fit(); });   // шрифт подгрузился — размеры изменились
    return api;
  }

  var def = SAW.register({ id: 'viewers', kind: 'Счётчик зрителей', name: 'Счётчик зрителей', v: 1, schema: SCHEMA, presets: PRESETS, keep: KEEP, themeMap: LOOK_KEYS });
  // В редакторе виджет всегда должен быть виден: иначе настроить вид нельзя.
  def.previewValues = function (v) {
    var o = Object.assign({}, v);
    if (o.offMode === 'hide') o.offMode = 'dash';
    return o;
  };
  // Старые настройки (до общего формата): ic — показывать значок, ac — название цвета, sz — размер текста в процентах.
  def.migrate = function (c) {
    var out = Object.assign({}, c || {});
    if (out.ic !== undefined) { if (out.showIcon === undefined) out.showIcon = !!out.ic; delete out.ic; }
    var names = { 'Оранжевый': '#ff7a1a', 'Фиолетовый': '#8b5cf6', 'Белый': '#f5f3f9' };
    if (names[out.ac]) out.ac = names[out.ac];
    if (typeof out.sz === 'number') { if (out.scale === undefined) out.scale = out.sz; delete out.sz; }
    var an = { 'Плавно': 'fade', 'Снизу': 'up', 'Слева': 'left', 'Без анимации': 'none' };
    if (an[out.an]) out.an = an[out.an];
    return out;
  };
  SAW.viewers = { schema: SCHEMA, presets: PRESETS, keep: KEEP, compile: compile, create: create, demo: demo, demoSteps: demoSteps, css: CSS,
    sanitizeViewers: sanitizeViewers, model: model, fmtNum: fmtNum, visibility: visibility, offCellText: offCellText };
  if (typeof module !== 'undefined' && module.exports) module.exports = SAW.viewers;
})(typeof window !== 'undefined' ? window : globalThis);
