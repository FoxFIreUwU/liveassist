/* wgoal.js — виджет «Цель донатов» (активная цель сбора DonateX) на общем формате стиля (wstyle.js).
   Файл общий для окна программы (предпросмотр) и оверлея OBS: никаких вызовов Tauri и сети.
   Данные приходят из Rust готовым объектом — это «цель» из DonateX (`GET /v1/goals/current` и событие `GoalUpdated`):
     { name, currentAmount, goalAmount, isCompleted }   (суммы в рублях; progressPercent не нужен — считается здесь)
   Нет активной цели — null. Текст ставится только через textContent: чужая разметка в страницу попасть не может.

   Состав (как в wchat.js и wplayer.js):
     SCHEMA   — все настройки (Общие / Расширенные), см. docs/WIDGET_FORMAT.md
     PRESETS  — готовые стили
     compile  — значения → набор CSS-переменных и классов (чистая функция, есть тесты)
     sanitizeGoal / calc / fmtNum / money / amountText / pctText / mix / visibility — чистые функции (есть тесты)
     create   — живой виджет: setGoal / update / destroy

   Нагрузка: ни опросов, ни requestAnimationFrame-циклов. Рост полосы — CSS-переход, полоски и подсветка — CSS-анимации
   (полоски бегут только если включены; подсветка при росте и при достижении цели — короткая и одноразовая). Таймер
   есть только у «Скрыть через N секунд после достижения цели». Виды: полоса, сегменты, кольцо. */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW) throw new Error('wgoal.js: сначала подключите wstyle.js');
  if (!SAW.fx) throw new Error('wgoal.js: сначала подключите wfx.js');
  var F = SAW.F, N = F.num, C = F.color, S = F.select, B = F.bool, T = F.text, SEC = F.section;

  // ——— Схема ——————————————————————————————————————————————————————————————
  var box = SAW.blocks.box('bx', { fill: '#0b0b10', fillOp: 85, r: 18, pt: 14, pr: 18, pb: 14, pl: 18 });
  var BOX_TITLES = { bxFill: 'Фон блока: заливка и градиент', bxBorder: 'Фон блока: рамка', bxCorners: 'Фон блока: углы',
    bxShadow: 'Фон блока: тень', bxInner: 'Фон блока: подсветка внутри', bxPad: 'Фон блока: отступы внутри', bxBlur: 'Фон блока: размытие' };
  var BOX_ADV = { bxPad: 1, bxBlur: 1 };
  box.forEach(function (s) {
    s.lvl = BOX_ADV[s.id] ? 'a' : 'g'; s.title = BOX_TITLES[s.id] || s.title;
    if (s.id !== 'bxFill') s.closed = true;
  });
  var boxG = box.filter(function (s) { return s.lvl === 'g'; }), boxA = box.filter(function (s) { return s.lvl === 'a'; });

  var isBar = function (v) { return v.kind === 'bar'; };
  var isSeg = function (v) { return v.kind === 'segments'; };
  var isRing = function (v) { return v.kind === 'ring'; };
  var notRing = function (v) { return v.kind !== 'ring'; };
  var notSeg = function (v) { return v.kind !== 'segments'; };
  var nameOn = function (v) { return !!v.showName; };
  var amtOn = function (v) { return !!v.showAmt; };
  var pctOn = function (v) { return !!v.showPct; };
  var barOn = function (v) { return !!v.showBar; };
  var gradOn = function (v) { return v.fm === 'gradient'; };
  var doneOn = function (v) { return v.onDone === 'celebrate'; };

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
      S('kind', 'Вид цели', 'bar', [['bar', 'Полоса'], ['segments', 'Сегменты'], ['ring', 'Кольцо']]),
      C('ac', 'Цвет акцента', '#ff7a1a', { hint: 'Акцентом красится заполнение, если выбран цвет «акцент».' }),
      S('wMode', 'Ширина блока', 'full', [['fit', 'По содержимому (не шире слоя)'], ['full', 'Во всю ширину слоя']])
    ]),
    SEC('g', 'show', 'Что показывать', [
      B('showName', 'Название цели', true),
      B('showAmt', 'Суммы', true),
      B('showPct', 'Процент', true),
      B('showBar', 'Полосу / сегменты / кольцо', true),
      S('lay', 'Расположение', 'head', [['head', 'Шапка: название слева, суммы справа, ниже полоса'], ['stack', 'Столбиком: название, полоса, суммы'], ['inline', 'В одну строку']],
        { when: notRing, hint: 'У кольца название и суммы всегда стоят справа от него.' }),
      S('pPos', 'Где процент', 'bar', [['bar', 'Внутри полосы (в центре кольца, рядом с сегментами)'], ['head', 'Рядом с названием'], ['amt', 'Рядом с суммами']], { when: pctOn }),
      S('amtMode', 'Какие суммы', 'both', [['both', 'Собрано / цель'], ['cur', 'Только собрано'], ['goal', 'Только цель'], ['left', 'Осталось собрать'], ['custom', 'По своему шаблону']], { when: amtOn }),
      T('tpl', 'Шаблон суммы', '{cur} из {goal}', { max: 80, when: function (v) { return v.showAmt && v.amtMode === 'custom'; },
        hint: 'Подставляются: {cur} — собрано, {goal} — цель, {left} — осталось, {pct} — процент, {name} — название.' })
    ]),
    SEC('g', 'num', 'Числа и валюта', [
      S('curSym', 'Валюта', 'rub', [['rub', '₽'], ['rub2', 'руб.'], ['code', 'RUB'], ['none', 'Без значка']]),
      S('sep', 'Разделитель тысяч', 'space', [['space', '12 450 (пробел)'], ['comma', '12,450 (запятая)'], ['dot', '12.450 (точка)'], ['none', '12450 (без разделителя)']]),
      N('dec', 'Знаков после запятой у сумм', 0, 0, 2),
      B('compact', 'Сокращать большие суммы (12,5к, 1,2 млн)', false),
      N('pDec', 'Знаков после запятой у процента', 0, 0, 2),
      B('overflow', 'Показывать процент выше 100%', true, { hint: 'Выключено — процент останавливается на 100%, даже если собрано больше. Полоса в любом случае не выходит за край.' })
    ], { closed: true }),
    SEC('g', 'txt', 'Шрифт', [
      S('ff', 'Шрифт', 'sys', FONTS),
      T('ffCustom', 'Название своего шрифта', '', { max: 60, when: function (v) { return v.ff === 'custom'; }, hint: 'Шрифт должен быть установлен на этом компьютере: OBS берёт его из Windows.' }),
      S('tAlign', 'Выравнивание текста', 'left', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']], { hint: 'Работает при расположении «Столбиком» и у кольца.' }),
      B('nWrap', 'Переносить длинное название на новую строку', false, { hint: 'Выключено — длинное название обрезается многоточием.' })
    ]),
    SEC('g', 'nm', 'Название цели', [
      N('nFs', 'Размер', 22, 8, 120, { unit: 'px' }),
      S('nFw', 'Толщина', '800', WEIGHTS),
      C('nColor', 'Цвет', '#ffffff'),
      S('nCase', 'Регистр', 'normal', CASES)
    ], { closed: true }),
    SEC('g', 'am', 'Суммы', [
      N('mFs', 'Размер', 20, 8, 120, { unit: 'px', when: amtOn }),
      S('mFw', 'Толщина', '700', WEIGHTS, { when: amtOn }),
      C('mColor', 'Цвет', '#e8ebf5', { when: amtOn }),
      S('mCase', 'Регистр', 'normal', CASES, { when: amtOn })
    ], { closed: true }),
    SEC('g', 'pc', 'Процент', [
      N('cFs', 'Размер', 16, 8, 120, { unit: 'px', when: pctOn }),
      S('cFw', 'Толщина', '800', WEIGHTS, { when: pctOn }),
      C('cColor', 'Цвет', '#ffffff', { when: pctOn })
    ], { closed: true })
  ].concat(boxG).concat(SAW.blocks.fx({ follow: true })).concat([
    SEC('g', 'fill', 'Цвет заполнения', [
      S('fm', 'Чем закрашено', 'accent', [['accent', 'Цвет акцента'], ['fixed', 'Один цвет'], ['gradient', 'Градиент']]),
      C('fc', 'Цвет (первый)', '#ff7a1a', { when: function (v) { return v.fm !== 'accent'; } }),
      C('fc2', 'Цвет (второй)', '#ffd23f', { when: gradOn }),
      N('fOp', 'Непрозрачность', 100, 0, 100, { unit: '%' }),
      C('trC', 'Цвет подложки (пустая часть)', '#ffffff'),
      N('trOp', 'Непрозрачность подложки', 14, 0, 100, { unit: '%' })
    ]),
    SEC('g', 'bar', 'Полоса', [
      N('bH', 'Толщина', 30, 3, 160, { unit: 'px', when: isBar }),
      N('bR', 'Скругление', 99, 0, 99, { unit: 'px', when: isBar }),
      N('bBw', 'Рамка подложки: толщина', 0, 0, 8, { unit: 'px', step: 0.5, when: isBar }),
      C('bBc', 'Рамка подложки: цвет', '#ffffff', { when: isBar }),
      N('bBop', 'Рамка подложки: непрозрачность', 30, 0, 100, { unit: '%', when: isBar })
    ], { closed: true }),
    SEC('g', 'seg', 'Сегменты', [
      N('sgN', 'Сколько сегментов', 10, 2, 50, { when: isSeg }),
      N('sgH', 'Высота', 22, 3, 160, { unit: 'px', when: isSeg }),
      N('sgGap', 'Расстояние между ними', 4, 0, 30, { unit: 'px', when: isSeg }),
      N('sgR', 'Скругление', 5, 0, 80, { unit: 'px', when: isSeg })
    ], { closed: true }),
    SEC('g', 'ring', 'Кольцо', [
      N('rSize', 'Размер', 130, 40, 500, { unit: 'px', when: isRing }),
      N('rTh', 'Толщина дуги', 14, 2, 80, { unit: 'px', when: isRing }),
      S('rCap', 'Концы дуги', 'round', [['round', 'Скруглённые'], ['flat', 'Прямые']], { when: isRing }),
      S('rStart', 'Откуда начинается', 'top', [['top', 'Сверху'], ['right', 'Справа'], ['bottom', 'Снизу'], ['left', 'Слева']], { when: isRing }),
      S('rDir', 'Направление', 'cw', [['cw', 'По часовой стрелке'], ['ccw', 'Против часовой стрелки']], { when: isRing })
    ], { closed: true }),
    SEC('g', 'fx', 'Эффекты заполнения', [
      B('stripes', 'Бегущие полоски', false, { when: isBar }),
      N('stSpeed', 'Скорость полосок (время одного цикла)', 1.2, 0.3, 6, { unit: 'сек', step: 0.1, when: function (v) { return v.kind === 'bar' && v.stripes; } }),
      B('glow', 'Свечение заполнения', false, { when: notSeg }),
      N('glowSize', 'Свечение: размер', 14, 1, 60, { unit: 'px', when: function (v) { return v.kind !== 'segments' && v.glow; } }),
      N('glowOp', 'Свечение: непрозрачность', 60, 0, 100, { unit: '%', when: function (v) { return v.kind !== 'segments' && v.glow; } }),
      B('bump', 'Вспышка при каждом новом донате', true, { hint: 'Заполнение коротко вспыхивает, когда сумма выросла. Одна короткая анимация, постоянной нагрузки нет.' })
    ], { closed: true }),
    SEC('g', 'done', 'Когда цель достигнута', [
      S('onDone', 'Что делать', 'celebrate', [['celebrate', 'Подсветить и показать надпись'], ['keep', 'Оставить как есть'], ['hide', 'Скрыть через время']]),
      T('doneText', 'Надпись', 'Цель достигнута!', { max: 80, when: doneOn }),
      N('dFs', 'Размер надписи', 18, 8, 120, { unit: 'px', when: doneOn }),
      S('dFw', 'Толщина надписи', '800', WEIGHTS, { when: doneOn }),
      C('doneColor', 'Цвет надписи и заполнения', '#22c55e', { when: function (v) { return v.onDone === 'celebrate'; } }),
      B('doneRecolor', 'Перекрасить заполнение в этот цвет', true, { when: doneOn }),
      N('doneSec', 'Скрыть через', 30, 1, 3600, { unit: 'сек', when: function (v) { return v.onDone === 'hide'; },
        hint: 'Отсчёт идёт с момента, когда программа узнала, что цель достигнута.' })
    ], { closed: true }),
    SEC('g', 'none', 'Когда цели нет', [
      S('noGoal', 'Что показывать', 'hide', [['hide', 'Скрыть виджет'], ['show', 'Показать надпись']],
        { hint: 'Цели нет, если в кабинете DonateX не выбрана активная цель, а также пока не подключён DonateX.' }),
      T('noText', 'Надпись', 'Цель не задана', { max: 80, when: function (v) { return v.noGoal === 'show'; } })
    ], { closed: true }),
    SEC('g', 'anim', 'Появление и движение', [
      S('an', 'Как появляется', 'fade', [['up', 'Снизу'], ['down', 'Сверху'], ['left', 'Слева'], ['right', 'Справа'], ['scale', 'Увеличение'], ['fade', 'Плавно'], ['none', 'Без анимации']]),
      N('adur', 'Длительность появления', 400, 0, 2000, { unit: 'мс', step: 10 }),
      N('gdur', 'Скорость роста заполнения', 800, 0, 4000, { unit: 'мс', step: 50 })
    ], { closed: true })
  ]).concat([
    // ——— РАСШИРЕННЫЕ ———
    SEC('a', 'pos', 'Положение и размеры', [
      S('align', 'Где стоит блок по горизонтали', 'left', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']]),
      S('valign', 'Где стоит блок по вертикали', 'center', [['top', 'Вверху слоя'], ['center', 'По центру'], ['bottom', 'Внизу слоя']]),
      N('rowGap', 'Расстояние между строками', 8, 0, 120, { unit: 'px' }),
      N('hGap', 'Расстояние между частями строки', 14, 0, 120, { unit: 'px' }),
      N('maxW', 'Максимальная ширина блока (0 — вся ширина слоя)', 0, 0, 2400, { unit: 'px' }),
      N('minW', 'Минимальная ширина блока', 0, 0, 2400, { unit: 'px' }),
      N('outT', 'Отступ от края слоя: сверху', 0, 0, 400, { unit: 'px' }),
      N('outR', 'Отступ от края слоя: справа', 0, 0, 400, { unit: 'px' }),
      N('outB', 'Отступ от края слоя: снизу', 0, 0, 400, { unit: 'px' }),
      N('outL', 'Отступ от края слоя: слева', 0, 0, 400, { unit: 'px' })
    ])
  ]).concat(boxA).concat([
    SEC('a', 'text', 'Текст: интервалы, тень, обводка', [
      N('lh', 'Высота строки', 1.2, 0.8, 2.5, { step: 0.05 }),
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
    SEC('a', 'fill2', 'Заполнение подробно', [
      N('stW', 'Ширина полоски', 14, 4, 60, { unit: 'px', when: function (v) { return v.kind === 'bar' && v.stripes; } }),
      N('stOp', 'Яркость полосок', 22, 0, 80, { unit: '%', when: function (v) { return v.kind === 'bar' && v.stripes; } }),
      S('gEase', 'Характер роста', 'out', [['out', 'Плавное замедление'], ['linear', 'Равномерно'], ['inout', 'Разгон и торможение'], ['spring', 'С отскоком']]),
      N('tk', 'Метки на полосе (сколько штук)', 0, 0, 9, { when: isBar, hint: 'Тонкие вертикальные чёрточки через равные промежутки, например 3 метки делят полосу на четверти.' }),
      N('tkW', 'Метка: толщина', 2, 1, 12, { unit: 'px', when: function (v) { return v.kind === 'bar' && v.tk > 0; } }),
      C('tkColor', 'Метка: цвет', '#ffffff', { when: function (v) { return v.kind === 'bar' && v.tk > 0; } }),
      N('tkOp', 'Метка: непрозрачность', 45, 0, 100, { unit: '%', when: function (v) { return v.kind === 'bar' && v.tk > 0; } })
    ]),
    SEC('a', 'anim2', 'Анимация подробно', [
      S('aease', 'Характер движения при появлении', 'out', [['out', 'Плавное замедление'], ['linear', 'Равномерно'], ['inout', 'Разгон и торможение'], ['spring', 'С отскоком']]),
      N('adist', 'Расстояние сдвига', 18, 0, 300, { unit: 'px' }),
      N('aout', 'Исчезновение', 350, 0, 3000, { unit: 'мс', step: 10 })
    ])
  ]) };

  // Эти настройки НЕ сбрасываются при выборе готового стиля (это поведение и числа, а не оформление).
  var KEEP = ['scale', 'wMode', 'amtMode', 'tpl', 'curSym', 'sep', 'dec', 'compact', 'pDec', 'overflow', 'onDone', 'doneText', 'doneSec', 'noGoal', 'noText'];

  // Библиотека образов: цвет текста образа — название цели и процент, второй — сумма. Вид цели (полоса, кольцо, сегменты) образ может задать сам.
  // Жидкость в образе у цели поднимается вместе со сбором.
  var LOOK_KEYS = { tcol: 'nColor', tcol2: 'mColor' };
  function lookBase(l) { return l.values.fxLiqOn ? { kind: 'bar', fxLiqFollow: true } : { kind: 'bar' }; }

  // ——— Готовые стили ———————————————————————————————————————————————————————
  var PRESETS = [
    { id: 'classic', name: 'Классика: полоса с процентом', values: {
      kind: 'bar', lay: 'head', pPos: 'bar', nFs: 22, nFw: '800', mFs: 20, mFw: '700', cFs: 16, cFw: '800',
      bxFill: '#0b0b10', bxFillOp: 85, bxR: 18, bxPt: 14, bxPr: 18, bxPb: 14, bxPl: 18, bxInOn: true, bxInOp: 10, bxShOn: true, bxShY: 6, bxShBlur: 20, bxShOp: 35,
      fm: 'accent', trOp: 14, bH: 30, bR: 99, glow: false, stripes: false, rowGap: 10, tk: 0 } },
    { id: 'neon', name: 'Неон', values: {
      kind: 'bar', lay: 'head', pPos: 'amt', nFs: 20, nFw: '800', nCase: 'upper', ls: 1, mFs: 18, mFw: '800', mColor: '#a5f3fc', cFs: 18, cFw: '900', cColor: '#ffffff',
      bxFill: '#0a0a1f', bxFillOp: 92, bxR: 14, bxBw: 2, bxBc: '#8b5cf6', bxBop: 90, bxShOn: true, bxShY: 0, bxShBlur: 28, bxShColor: '#8b5cf6', bxShOp: 55,
      fm: 'gradient', fc: '#8b5cf6', fc2: '#22d3ee', trC: '#8b5cf6', trOp: 18, bH: 16, bR: 99, glow: true, glowSize: 16, glowOp: 70, stripes: false, rowGap: 12, tk: 0 } },
    { id: 'glass', name: 'Стеклянная капсула', values: {
      kind: 'bar', lay: 'stack', pPos: 'head', nFs: 20, nFw: '700', mFs: 18, mFw: '600', mColor: '#d6dcf2', cFs: 20, cFw: '800',
      bxFill: '#12121c', bxFillOp: 55, bxR: 40, bxBw: 1, bxBc: '#ffffff', bxBop: 28, bxPt: 14, bxPr: 28, bxPb: 14, bxPl: 28, bxInOn: true, bxInOp: 16, bxInY: 1, bxShOn: true, bxShY: 8, bxShBlur: 26, bxShOp: 40,
      fm: 'gradient', fc: '#ff7a1a', fc2: '#ff3d81', trOp: 12, bH: 12, bR: 99, glow: false, stripes: false, rowGap: 8, tk: 0 } },
    { id: 'flat', name: 'Плоская без фона', values: {
      kind: 'bar', lay: 'head', pPos: 'amt', nFs: 24, nFw: '800', mFs: 22, mFw: '800', mColor: '#ffffff', cFs: 22, cFw: '800',
      bxFillType: 'none', bxR: 0, bxPt: 0, bxPr: 0, bxPb: 0, bxPl: 0, bxShOn: false, bxInOn: false, tShOn: true, tShY: 1, tShBlur: 4, tShOp: 90,
      fm: 'accent', trC: '#000000', trOp: 45, bH: 14, bR: 4, glow: false, stripes: false, rowGap: 6, tk: 0 } },
    { id: 'candy', name: 'Полоски (анимация)', values: {
      kind: 'bar', lay: 'head', pPos: 'bar', nFs: 22, nFw: '800', mFs: 20, mFw: '700', cFs: 17, cFw: '900', cColor: '#ffffff',
      bxFill: '#2a0a1f', bxFillOp: 88, bxR: 20, bxBw: 2, bxBc: '#ff5fa2', bxBop: 55, bxPt: 14, bxPr: 18, bxPb: 14, bxPl: 18,
      fm: 'gradient', fc: '#ff5fa2', fc2: '#ff9a3c', trC: '#ffffff', trOp: 12, bH: 34, bR: 99, stripes: true, stSpeed: 1.2, stW: 14, stOp: 24, glow: false, rowGap: 10, tk: 0 } },
    { id: 'segments', name: 'Сегменты', values: {
      kind: 'segments', lay: 'stack', pPos: 'bar', nFs: 20, nFw: '800', nCase: 'upper', ls: 0.6, mFs: 18, mFw: '700', cFs: 18, cFw: '900',
      bxFill: '#0b140f', bxFillOp: 88, bxR: 12, bxPt: 14, bxPr: 18, bxPb: 14, bxPl: 18,
      fm: 'gradient', fc: '#22c55e', fc2: '#a3e635', trC: '#ffffff', trOp: 10, sgN: 12, sgH: 22, sgGap: 4, sgR: 4, glow: false, rowGap: 10, tk: 0 } },
    { id: 'ring', name: 'Кольцо', values: {
      kind: 'ring', pPos: 'bar', nFs: 22, nFw: '800', mFs: 20, mFw: '700', cFs: 28, cFw: '900', tAlign: 'left',
      bxFill: '#0b0b10', bxFillOp: 85, bxR: 22, bxPt: 16, bxPr: 22, bxPb: 16, bxPl: 16, bxInOn: true, bxInOp: 10, bxShOn: true, bxShY: 6, bxShBlur: 20, bxShOp: 35,
      fm: 'gradient', fc: '#ff7a1a', fc2: '#ffd23f', trC: '#ffffff', trOp: 12, rSize: 120, rTh: 14, rCap: 'round', rStart: 'top', rDir: 'cw', glow: false, rowGap: 6, hGap: 18 } },
    { id: 'line', name: 'Тонкая линия в одну строку', values: {
      kind: 'bar', lay: 'inline', pPos: 'amt', nFs: 18, nFw: '700', mFs: 16, mFw: '600', mColor: '#d6dcf2', cFs: 16, cFw: '800',
      bxFill: '#000000', bxFillOp: 70, bxR: 10, bxPt: 8, bxPr: 14, bxPb: 8, bxPl: 14,
      fm: 'accent', trOp: 16, bH: 6, bR: 99, glow: false, stripes: false, hGap: 14, tk: 0 } },
    // ——— Новые стили с эффектами (общие образы из wfx.js: их же можно включить сразу на все виджеты через «Общий стиль») ———
  ].concat(SAW.fx.lookPresets('goal', LOOK_KEYS, lookBase).map(function (p) {
    // процент внутри полосы лежит на цвете акцента — его цвет считается по контрасту; у кольца и сегментов процент на фоне блока — цвет текста
    var v = p.values;
    v.cColor = v.kind === 'bar' ? SAW.fx.onColor(v.ac) : (v.nColor || '#ffffff');
    return p;
  }));

  // ——— Данные цели (чистые функции) ————————————————————————————————————————
  var MAX_SUM = 1e12;
  function str(x, max) { return typeof x === 'string' ? SAW.cleanText(x, max) : ''; }
  function nn(x) { x = typeof x === 'number' ? x : parseFloat(x); return isFinite(x) ? x : NaN; }
  // Цель из чужих рук (DonateX → Rust → страница) приводится к безопасному виду. Нет целевой суммы — «цели нет» (null).
  function sanitizeGoal(g) {
    if (!g || typeof g !== 'object') return null;
    var goal = nn(g.goalAmount !== undefined ? g.goalAmount : g.goal);
    if (!(goal > 0)) return null;
    goal = Math.min(MAX_SUM, goal);
    var cur = nn(g.currentAmount !== undefined ? g.currentAmount : g.current);
    cur = isFinite(cur) && cur > 0 ? Math.min(MAX_SUM, cur) : 0;
    return { name: str(g.name, 120).trim(), current: cur, goal: goal, done: g.isCompleted === true || g.done === true || cur >= goal };
  }
  // Доли и проценты. frac — для заполнения (0…1, не выходит за край), pct — настоящий процент (может быть больше 100).
  function calc(g) {
    var frac = Math.max(0, Math.min(1, g.current / g.goal));
    return { frac: frac, pct: g.current / g.goal * 100, left: Math.max(0, g.goal - g.current) };
  }
  var GROUP = { space: '\u00a0', comma: ',', dot: '.', none: '' };
  var DECSEP = { space: ',', none: ',', comma: '.', dot: ',' };
  function fmtNum(n, o) {
    o = o || {};
    var dec = Math.max(0, Math.min(2, o.dec | 0)), sep = o.sep || 'space', suffix = '';
    n = Math.max(0, +n || 0);
    if (o.compact && n >= 1000) {
      if (n >= 1e6) { n = n / 1e6; suffix = '\u00a0млн'; } else { n = n / 1000; suffix = 'к'; }
      dec = Math.max(dec, 1);
      var rr = Math.round(n * Math.pow(10, dec)) / Math.pow(10, dec);
      var ts = String(rr.toFixed(dec)).replace(/\.?0+$/, '');
      var p = ts.split('.');
      return (p[1] ? p[0] + (DECSEP[sep] || ',') + p[1] : p[0]) + suffix;
    }
    var fixed = n.toFixed(dec), parts = fixed.split('.');
    var intPart = parts[0].replace(/\B(?=(\d{3})+(?!\d))/g, GROUP[sep] === undefined ? '\u00a0' : GROUP[sep]);
    return parts[1] ? intPart + (DECSEP[sep] || ',') + parts[1] : intPart;
  }
  var SYMS = { rub: '\u00a0₽', rub2: '\u00a0руб.', code: '\u00a0RUB', none: '' };
  function money(n, o) { return fmtNum(n, o) + (SYMS[(o && o.curSym) || 'rub'] || ''); }
  function pctText(pct, v) {
    var p = v.overflow ? pct : Math.min(100, pct), d = Math.max(0, Math.min(2, v.pDec | 0)), k = Math.pow(10, d);
    var r = Math.floor(p * k + 1e-9) / k;              // 99,99 → 99, а не 100: «100%» только когда цель правда достигнута
    var s = r.toFixed(d);
    return (DECSEP[v.sep] === '.' ? s : s.replace('.', ',')) + '%';
  }
  // Текст сумм по выбранному режиму или по шаблону.
  function amountText(g, v) {
    var c = calc(g), o = { dec: v.dec, sep: v.sep, compact: v.compact, curSym: v.curSym };
    switch (v.amtMode) {
      case 'cur': return money(g.current, o);
      case 'goal': return money(g.goal, o);
      case 'left': return 'Осталось ' + money(c.left, o);
      case 'custom': {
        var ctx = { cur: money(g.current, o), goal: money(g.goal, o), left: money(c.left, o), pct: pctText(c.pct, v), name: g.name };
        return String(v.tpl).replace(/\{(cur|goal|left|pct|name)\}/g, function (m, k) { return ctx[k]; }).slice(0, 200);
      }
      default: return fmtNum(g.current, o) + ' / ' + money(g.goal, o);
    }
  }
  // Цвет между двумя #RRGGBB (для сегментов с градиентом): t от 0 до 1.
  function mix(a, b, t) {
    var re = /^#[0-9a-fA-F]{6}$/;
    if (!re.test(a)) a = '#000000';
    if (!re.test(b)) b = a;
    t = Math.max(0, Math.min(1, +t || 0));
    var out = '#';
    for (var i = 1; i < 7; i += 2) {
      var x = parseInt(a.slice(i, i + 2), 16), y = parseInt(b.slice(i, i + 2), 16), z = Math.round(x + (y - x) * t);
      out += (z < 16 ? '0' : '') + z.toString(16);
    }
    return out;
  }
  // Заполнение i-го из n сегментов, 0…1.
  function segFill(frac, i, n) { return Math.max(0, Math.min(1, frac * n - i)); }
  // Виден ли виджет и когда проверить это снова. ctx: { doneFor } — миллисекунды с момента, когда узнали о достижении цели.
  function visibility(g, v, ctx) {
    ctx = ctx || {};
    var out = { show: true, done: false, next: null };
    if (!g) { out.show = v.noGoal === 'show'; return out; }
    out.done = !!g.done;
    if (out.done && v.onDone === 'hide') {
      var left = v.doneSec * 1000 - (ctx.doneFor || 0);
      if (left <= 0) out.show = false; else out.next = left;
    }
    return out;
  }
  // Образец для предпросмотра, когда настоящей цели нет.
  function demo() { return { name: 'Новый микрофон', currentAmount: 12450, goalAmount: 20000, isCompleted: false, demo: true }; }
  // «Проиграть» в редакторе: цель растёт от нуля и достигается — видно и рост, и вид «достигнута».
  function demoSteps() {
    var base = { name: 'Новый микрофон', goalAmount: 20000, isCompleted: false, demo: true };
    return [[0, 0], [700, 5200], [1700, 12450], [2800, 18900], [3900, 20000]].map(function (s) {
      return { at: s[0], goal: Object.assign({}, base, { currentAmount: s[1], isCompleted: s[1] >= 20000 }) };
    });
  }

  // ——— Расчёт стиля (чистая функция) ———————————————————————————————————————
  var CASE = { normal: 'none', upper: 'uppercase', lower: 'lowercase' };
  var HALIGN = { left: 'flex-start', center: 'center', right: 'flex-end' };
  var VALIGN = { top: 'flex-start', center: 'center', bottom: 'flex-end' };
  var EASE = { out: 'cubic-bezier(.16,1,.3,1)', linear: 'linear', inout: 'ease-in-out', spring: 'cubic-bezier(.34,1.56,.64,1)' };
  var START = { top: -90, right: 0, bottom: 90, left: 180 };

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
    vars['--nfs'] = px(v.nFs); vars['--nfw'] = v.nFw; vars['--nc'] = v.nColor; vars['--nt'] = CASE[v.nCase];
    vars['--mfs'] = px(v.mFs); vars['--mfw'] = v.mFw; vars['--mc'] = v.mColor; vars['--mt'] = CASE[v.mCase];
    vars['--cfs'] = px(v.cFs); vars['--cfw'] = v.cFw; vars['--cc'] = v.cColor;
    vars['--dfs'] = px(v.dFs); vars['--dfw'] = v.dFw; vars['--dc'] = v.doneColor;

    vars['--ha'] = HALIGN[v.align]; vars['--va'] = VALIGN[v.valign];
    vars['--rowgap'] = px(v.rowGap); vars['--hgap'] = px(v.hGap);
    vars['--maxw'] = v.maxW > 0 ? px(v.maxW) : '100%'; vars['--minw'] = px(v.minW);
    vars['--cardw'] = v.wMode === 'full' ? '100%' : 'auto';
    vars['--out'] = px(v.outT) + ' ' + px(v.outR) + ' ' + px(v.outB) + ' ' + px(v.outL);
    vars['--nws'] = v.nWrap ? 'normal' : 'nowrap';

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

    // заполнение: цвет (или два), подложка, свечение
    var c1 = v.fm === 'accent' ? v.ac : v.fc, c2 = v.fm === 'gradient' ? v.fc2 : c1;
    var fill1 = rgba(c1, v.fOp), fill2 = rgba(c2, v.fOp);
    vars['--fill'] = v.fm === 'gradient' ? 'linear-gradient(90deg,' + fill1 + ',' + fill2 + ')' : fill1;
    vars['--fsolid'] = c1;
    vars['--trk'] = rgba(v.trC, v.trOp);
    vars['--glow'] = v.glow && v.kind !== 'segments' ? '0 0 ' + px(v.glowSize) + ' ' + rgba(v.fm === 'accent' ? v.ac : c1, v.glowOp) : 'none';
    vars['--gdur'] = v.gdur + 'ms'; vars['--gease'] = EASE[v.gEase];

    // полоса, сегменты, кольцо
    vars['--bh'] = px(v.bH); vars['--br'] = px(v.bR);
    vars['--tbd'] = v.bBw > 0 ? px(v.bBw) + ' solid ' + rgba(v.bBc, v.bBop) : 'none';
    vars['--sgg'] = px(v.sgGap); vars['--sgh'] = px(v.sgH); vars['--sgr'] = px(v.sgR);
    vars['--rs'] = px(v.rSize);
    vars['--stw'] = px(v.stW); vars['--sto'] = String(v.stOp / 100); vars['--std'] = v.stSpeed + 's';
    vars['--tkw'] = px(v.tkW); vars['--tkc'] = rgba(v.tkColor, v.tkOp);

    // появление
    var dist = px(v.adist);
    var AIN = { up: 'translateY(' + dist + ')', down: 'translateY(calc(' + dist + ' * -1))', left: 'translateX(calc(' + dist + ' * -1))',
      right: 'translateX(' + dist + ')', scale: 'scale(.85)', fade: 'none', none: 'none' };
    vars['--ain'] = AIN[v.an];
    vars['--adur'] = (v.an === 'none' ? 0 : v.adur) + 'ms'; vars['--aout'] = (v.an === 'none' ? 0 : v.aout) + 'ms'; vars['--aease'] = EASE[v.aease];

    var classes = ['k-' + v.kind, 'lay-' + v.lay, 'al-' + v.tAlign];
    if (v.stripes && v.kind === 'bar') classes.push('stripes');
    if (v.doneRecolor && v.onDone === 'celebrate') classes.push('recolor');
    if (v.onDone === 'celebrate') classes.push('cel-on');
    classes = classes.concat(fxCls);
    return { values: v, vars: vars, classes: classes };
  }

  // ——— Стили страницы ———————————————————————————————————————————————————————
  var CSS = [
    '.sagoal{position:relative;width:100%;height:100%;box-sizing:border-box;display:flex;justify-content:var(--ha);align-items:var(--va);padding:var(--out);font-family:var(--ff);font-style:var(--fst);line-height:var(--lh);letter-spacing:var(--ls);word-spacing:var(--ws);text-align:var(--ta);text-shadow:var(--tsh);-webkit-text-stroke:var(--tsw) var(--tsc);paint-order:stroke fill;overflow:visible}',
    '.sagoal *{box-sizing:border-box}',
    '.sagoal span{width:auto;height:auto;display:inline;place-items:normal}',   // защита от чужих правил вида «.wc span{…}» в окне программы
    '.sag-card{position:relative;display:flex;flex-direction:column;gap:var(--rowgap);width:var(--cardw);max-width:var(--maxw);min-width:var(--minw);background:var(--bg);border:var(--bd);border-radius:var(--rad);box-shadow:var(--shadow);padding:var(--pad);-webkit-backdrop-filter:var(--blur);backdrop-filter:var(--blur);opacity:1;transform:none;transition:opacity var(--adur) var(--aease),transform var(--adur) var(--aease)}',
    '.sagoal.off .sag-card{opacity:0;transform:var(--ain);transition:opacity var(--aout) linear,transform var(--aout) var(--aease);pointer-events:none}',
    // текст
    '.sag-name{min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:var(--nws);font-size:var(--nfs);font-weight:var(--nfw);color:var(--nc);text-transform:var(--nt)}',
    '.sag-amt{white-space:nowrap;font-size:var(--mfs);font-weight:var(--mfw);color:var(--mc);text-transform:var(--mt);font-variant-numeric:tabular-nums}',
    '.sag-pct{white-space:nowrap;font-size:var(--cfs);font-weight:var(--cfw);color:var(--cc);font-variant-numeric:tabular-nums}',
    '.sag-grp{display:flex;align-items:baseline;gap:var(--hgap);min-width:0}',
    '.sag-grp.nm{flex:0 1 auto;min-width:min(100%,48px)}',   // название сжимается до «Но…», но не исчезает совсем: тогда сумме приходится уменьшиться (fitAmt)
    '.sag-grp.am{flex:0 0 auto}',   // сумма никогда не сжимается: сжимается только название (с «…»), иначе цифры вылезают за край карточки
    '.sag-head{display:flex;align-items:baseline;justify-content:space-between;gap:var(--hgap);min-width:0}',
    '.sagoal.lay-stack .sag-card{align-items:var(--tal)}',
    '.sagoal.lay-stack .sag-grp{max-width:100%}',
    '.sagoal.lay-stack .sag-bar,.sagoal.lay-stack .sag-mrow{align-self:stretch}',
    '.sag-row{display:flex;align-items:center;gap:var(--hgap);min-width:0}',
    '.sagoal.lay-inline .sag-row .sag-bar,.sagoal.lay-inline .sag-row .sag-mrow{flex:1 1 0;min-width:40px}',
    // полоса
    '.sag-bar{position:relative;height:var(--bh);border-radius:var(--br);background:var(--trk);border:var(--tbd);flex:1 1 auto}',
    '.sag-fill{position:absolute;left:0;top:0;bottom:0;width:0;border-radius:var(--br);background:var(--fill);box-shadow:var(--glow);overflow:hidden;transition:width var(--gdur) var(--gease)}',
    '.sagoal.recolor.done .sag-fill{background:var(--dc)}',
    '.sagoal.stripes .sag-fill::after{content:"";position:absolute;left:0;top:0;right:0;bottom:0;background-image:linear-gradient(45deg,rgba(255,255,255,var(--sto)) 25%,transparent 25%,transparent 50%,rgba(255,255,255,var(--sto)) 50%,rgba(255,255,255,var(--sto)) 75%,transparent 75%,transparent);background-size:var(--stw) var(--stw);animation:sag-st var(--std) linear infinite}',
    '.sag-tk{position:absolute;top:0;bottom:0;width:var(--tkw);margin-left:calc(var(--tkw) / -2);background:var(--tkc)}',
    '.sag-in{position:absolute;left:0;top:0;right:0;bottom:0;display:flex;align-items:center;justify-content:center;pointer-events:none}',
    // сегменты
    '.sag-mrow{display:flex;align-items:center;gap:var(--hgap);flex:1 1 auto;min-width:0}',
    '.sag-segs{display:flex;gap:var(--sgg);height:var(--sgh);flex:1 1 auto;min-width:0}',
    '.sag-seg{position:relative;flex:1 1 0;min-width:0;border-radius:var(--sgr);background:var(--trk);overflow:hidden}',
    '.sag-seg i{position:absolute;left:0;top:0;bottom:0;width:0;background:var(--sc,var(--fill));transition:width calc(var(--gdur) / 3) var(--gease)}',
    '.sagoal.recolor.done .sag-seg i{background:var(--dc)}',
    // кольцо
    '.sag-ringrow{display:flex;align-items:center;gap:var(--hgap);min-width:0}',
    '.sag-ring{position:relative;flex:0 0 auto;width:var(--rs);height:var(--rs)}',
    '.sag-ring svg{display:block;width:100%;height:100%;overflow:visible}',
    '.sag-ring circle{fill:none}',
    '.sag-trk{stroke:var(--trk)}',
    '.sag-arc{stroke:var(--fstroke,var(--fsolid));transition:stroke-dasharray var(--gdur) var(--gease)}',
    '.sagoal.recolor.done .sag-arc{stroke:var(--dc)}',
    '.sag-glowc .sag-arc{filter:drop-shadow(var(--glow))}',
    '.sag-col{display:flex;flex-direction:column;gap:var(--rowgap);min-width:0;flex:1 1 auto;align-items:var(--tal)}',
    // «цель достигнута»
    '.sag-done{display:none;font-size:var(--dfs);font-weight:var(--dfw);color:var(--dc)}',
    '.sagoal.done .sag-done{display:block}',
    '.sagoal.bump .sag-fill,.sagoal.bump .sag-arc,.sagoal.bump .sag-seg i{animation:sag-bump .7s ease-out}',
    '.sagoal.cele .sag-card{animation:sag-cele .9s ease-in-out 3}',
    '@keyframes sag-st{from{background-position:0 0}to{background-position:var(--stw) 0}}',
    '@keyframes sag-bump{0%{filter:brightness(1.8)}100%{filter:brightness(1)}}',
    '@keyframes sag-cele{0%,100%{transform:scale(1)}50%{transform:scale(1.035)}}'
  ].join('\n');
  function ensureCss(doc) {
    SAW.fx.ensureCss(doc);
    if (doc.getElementById('sagoal-css')) return;
    var st = doc.createElement('style');
    st.id = 'sagoal-css'; st.textContent = CSS;
    (doc.head || doc.documentElement).appendChild(st);
  }

  // ——— Отрисовка ———————————————————————————————————————————————————————————
  var NS = 'http://www.w3.org/2000/svg';
  var uid = 0;
  function el(tag, cls) { var e = document.createElement(tag); if (cls) e.className = cls; return e; }
  function svgEl(tag, attrs) {
    var e = document.createElementNS(NS, tag);
    Object.keys(attrs || {}).forEach(function (a) { e.setAttribute(a, attrs[a]); });
    return e;
  }

  // opts: { mode:'obs'|'app', w, h, k }  — w/h/k нужны только предпросмотру (как у чата и плеера).
  function create(host, values, opts) {
    opts = opts || {};
    ensureCss(host.ownerDocument || document);
    var rootEl = el('div', 'sagoal off');
    host.appendChild(rootEl);
    var st = { vals: values, c: null, goal: null, doneAt: 0, timer: 0, bumpT: 0, celeT: 0, dead: false, first: true, built: false };
    var nodes = {};

    function applyLook() {
      st.c = compile(st.vals, opts);
      var vs = st.c.vars;
      Object.keys(vs).forEach(function (key) { rootEl.style.setProperty(key, vs[key]); });
      var keep = ['off', 'done', 'bump', 'cele'].filter(function (c) { return rootEl.classList.contains(c); });
      rootEl.className = 'sagoal ' + st.c.classes.concat(keep).join(' ');
    }
    function size(o) {
      if (o && o.w && o.h) {
        rootEl.style.width = o.w + 'px'; rootEl.style.height = o.h + 'px';
        rootEl.style.transform = 'scale(' + (o.k || 1) + ')'; rootEl.style.transformOrigin = '0 0';
      }
    }

    function build() {
      var v = st.c.values, g = st.goal, k = v.scale / 100;
      nodes = { pcts: [] };
      var card = el('div', 'sag-card'); nodes.card = card;
      SAW.fx.decorate(card, v);                     // слои эффектов (аврора, блик, зерно, рамка) — под содержимым карточки

      if (!g) {                                   // цели нет: только надпись (виден ли виджет, решает refresh)
        var t = el('div', 'sag-name'); t.textContent = v.noText; nodes.none = t; card.appendChild(t);
        rootEl.replaceChildren(card);
        return;
      }
      function pctNode() { var p = el('span', 'sag-pct'); nodes.pcts.push(p); return p; }
      var name = v.showName ? el('div', 'sag-name') : null;
      var amt = v.showAmt ? el('div', 'sag-amt') : null;
      nodes.name = name; nodes.amt = amt;
      var done = el('div', 'sag-done'); done.textContent = v.doneText; nodes.done = done;
      var inPct = null, sidePct = null, headPct = null, amtPct = null;
      if (v.showPct) {
        if (v.pPos === 'head') headPct = pctNode();
        else if (v.pPos === 'amt') amtPct = pctNode();
        else if (v.kind === 'bar' || v.kind === 'ring') inPct = pctNode();
        else sidePct = pctNode();
      }
      function grp(cls, parts) {
        var items = parts.filter(Boolean);
        if (!items.length) return null;
        var d = el('div', 'sag-grp ' + cls);
        items.forEach(function (p) { d.appendChild(p); });
        return d;
      }
      var nameGrp = grp('nm', [name, headPct]), amtGrp = grp('am', [amt, amtPct]);

      if (v.kind === 'ring') {
        var sz = v.rSize * k, Tk = Math.min(v.rTh * k, sz / 2), r = Math.max(1, (sz - Tk) / 2), circ = 2 * Math.PI * r;
        var gid = 'sagg' + (++uid);
        var svg = svgEl('svg', { viewBox: '0 0 ' + sz + ' ' + sz, 'aria-hidden': 'true' });
        var flip = v.rDir === 'ccw' ? ' scale(1,-1)' : '';
        svg.style.transform = 'rotate(' + START[v.rStart] + 'deg)' + flip;
        svg.style.transformOrigin = '50% 50%';
        if (v.fm === 'gradient') {
          var defs = svgEl('defs'), lg = svgEl('linearGradient', { id: gid, x1: '0', y1: '0', x2: '1', y2: '1' });
          lg.appendChild(svgEl('stop', { offset: '0', 'stop-color': v.fc })); lg.appendChild(svgEl('stop', { offset: '1', 'stop-color': v.fc2 }));
          defs.appendChild(lg); svg.appendChild(defs);
        }
        var trk = svgEl('circle', { cx: sz / 2, cy: sz / 2, r: r, 'stroke-width': Tk, class: 'sag-trk' });
        var arc = svgEl('circle', { cx: sz / 2, cy: sz / 2, r: r, 'stroke-width': Tk, class: 'sag-arc', 'stroke-linecap': v.rCap === 'round' ? 'round' : 'butt', 'stroke-dasharray': '0 ' + circ });
        if (v.fm === 'gradient') arc.style.setProperty('--fstroke', 'url(#' + gid + ')');
        svg.appendChild(trk); svg.appendChild(arc);
        var ring = el('div', 'sag-ring' + (v.glow ? ' sag-glowc' : '')); ring.appendChild(svg);
        if (inPct) { var cen = el('div', 'sag-in'); cen.appendChild(inPct); ring.appendChild(cen); }
        nodes.arc = arc; nodes.circ = circ; nodes.ring = ring;
        var col = el('div', 'sag-col');
        [nameGrp, amtGrp].forEach(function (x) { if (x) col.appendChild(x); });
        col.appendChild(done);
        var rr = el('div', 'sag-ringrow');
        if (v.showBar) rr.appendChild(ring);
        rr.appendChild(col);
        card.appendChild(rr);
        rootEl.replaceChildren(card);
        return;
      }

      // полоса или сегменты
      var meter = null;
      if (v.showBar) {
        if (v.kind === 'bar') {
          meter = el('div', 'sag-bar');
          var fill = el('div', 'sag-fill'); meter.appendChild(fill); nodes.fill = fill;
          for (var i = 1; i <= v.tk; i++) { var tk = el('div', 'sag-tk'); tk.style.left = (i / (v.tk + 1) * 100) + '%'; meter.appendChild(tk); }
          if (inPct) { var inn = el('div', 'sag-in'); inn.appendChild(inPct); meter.appendChild(inn); }
        } else {
          meter = el('div', 'sag-mrow');
          var segs = el('div', 'sag-segs'); nodes.segs = [];
          for (var j = 0; j < v.sgN; j++) {
            var sg = el('div', 'sag-seg'), ii = el('i');
            if (v.fm === 'gradient') ii.style.setProperty('--sc', SAW.rgba(mix(v.fc, v.fc2, v.sgN > 1 ? j / (v.sgN - 1) : 0), v.fOp));
            sg.appendChild(ii); segs.appendChild(sg); nodes.segs.push(ii);
          }
          meter.appendChild(segs);
          if (sidePct) meter.appendChild(sidePct);
        }
      }
      if (v.lay === 'inline') {
        var row = el('div', 'sag-row');
        [nameGrp, meter, amtGrp].forEach(function (x) { if (x) row.appendChild(x); });
        card.appendChild(row);
      } else if (v.lay === 'stack') {
        [nameGrp, meter, amtGrp].forEach(function (x) { if (x) card.appendChild(x); });
      } else {
        if (nameGrp || amtGrp) {
          var head = el('div', 'sag-head');
          [nameGrp, amtGrp].forEach(function (x) { if (x) head.appendChild(x); });
          card.appendChild(head);
        }
        if (meter) card.appendChild(meter);
      }
      card.appendChild(done);
      rootEl.replaceChildren(card);
    }

    // Страховка для цифр: если сумма всё равно вылезает за правый край карточки (узкий виджет, крупный шрифт, рядом кольцо),
    // уменьшаем ей шрифт — не ниже 40%. Ориентир — край карточки, он не зависит от шрифта суммы, поэтому подгонка не гоняется по кругу;
    // запускается только при смене текста и размера виджета (событиями), не по таймеру.
    function fitAmt() {
      var a = nodes.amt, card = nodes.card;
      if (!a || !card || !card.isConnected || !card.offsetWidth) return;
      a.style.fontSize = '';
      for (var pass = 0; pass < 2; pass++) {
        var cr = card.getBoundingClientRect(), ar = a.getBoundingClientRect(), cs = getComputedStyle(card);
        var sc = cr.width / card.offsetWidth || 1;                     // предпросмотр в окне масштабирует виджет
        var edge = cr.right - (parseFloat(cs.paddingRight) + parseFloat(cs.borderRightWidth)) * sc;
        var over = ar.right - edge;
        if (!(over > 0.5) || !(ar.width > 0)) return;
        var fs = parseFloat(getComputedStyle(a).fontSize);
        a.style.fontSize = Math.max(fs * 0.4, fs * Math.max(0.1, (ar.width - over) / ar.width)) + 'px';
      }
    }

    // Выставляет тексты и заполнение по текущей цели. animate=false — без перехода (после пересборки).
    function paint(animate) {
      var v = st.c.values, g = st.goal;
      if (!g) return;
      var c = calc(g);
      if (nodes.name) { nodes.name.textContent = g.name; nodes.name.style.display = g.name ? '' : 'none'; }
      if (nodes.amt) nodes.amt.textContent = amountText(g, v);
      var pt = pctText(c.pct, v);
      nodes.pcts.forEach(function (p) { p.textContent = pt; });
      var fills = [];
      if (nodes.fill) fills.push(nodes.fill);
      if (nodes.arc) fills.push(nodes.arc);
      if (nodes.segs) fills = fills.concat(nodes.segs);
      if (!animate) fills.forEach(function (f) { f.style.transition = 'none'; });
      if (nodes.card && v.fxLiqOn && v.fxLiqFollow) nodes.card.style.setProperty('--fx-ll', (Math.round(c.frac * 10000) / 100) + '%');   // жидкость поднимается вместе со сбором
      if (nodes.fill) nodes.fill.style.width = (c.frac * 100) + '%';
      if (nodes.arc) {
        var len = c.frac * nodes.circ;
        nodes.arc.style.strokeDasharray = len + ' ' + nodes.circ;
        nodes.arc.style.opacity = c.frac > 0 ? '1' : '0';
      }
      if (nodes.segs) nodes.segs.forEach(function (s, i) { s.style.width = (segFill(c.frac, i, nodes.segs.length) * 100) + '%'; });
      if (!animate) { void rootEl.offsetWidth; fills.forEach(function (f) { f.style.transition = ''; }); }
      fitAmt();
    }

    // Показать / спрятать по правилам «Когда цели нет» и «Когда цель достигнута»; запланировать следующую проверку.
    function refresh() {
      if (st.dead) return;
      clearTimeout(st.timer); st.timer = 0;
      var v = st.c.values, now = performance.now();
      var vis = visibility(st.goal, v, { doneFor: st.doneAt ? now - st.doneAt : 0 });
      rootEl.classList.toggle('done', !!(st.goal && vis.done));
      if (st.first && vis.show) {                 // первое появление: стартуем из «спрятанного» состояния
        st.first = false;
        rootEl.classList.add('off');
        if (typeof requestAnimationFrame === 'function') requestAnimationFrame(function () { void rootEl.offsetWidth; rootEl.classList.remove('off'); });
        else rootEl.classList.remove('off');
      } else rootEl.classList.toggle('off', !vis.show);
      if (vis.next !== null) st.timer = setTimeout(refresh, Math.max(50, vis.next + 20));
    }
    function flash(cls, ms, key) {               // короткая одноразовая анимация-класс
      rootEl.classList.remove(cls); void rootEl.offsetWidth; rootEl.classList.add(cls);
      clearTimeout(st[key]);
      st[key] = setTimeout(function () { rootEl.classList.remove(cls); }, ms);
    }

    var api = {
      // Новая цель от Rust (или образец); null — активной цели нет.
      setGoal: function (raw) {
        if (st.dead) return;
        var next = sanitizeGoal(raw), prev = st.goal, v = st.c.values, now = performance.now();
        if (next && raw && raw.demo === true) next.demo = true;
        if (next && next.done && !(prev && prev.done)) st.doneAt = now;
        if (!next || !next.done) st.doneAt = 0;
        st.goal = next;
        var shape = !!next !== !!prev || !nodes.card;
        if (shape) { build(); st.built = true; paint(false); }
        else paint(true);
        if (next && prev && !shape) {
          if (v.bump && next.current > prev.current) flash('bump', 800, 'bumpT');
          if (v.onDone === 'celebrate' && next.done && !prev.done) flash('cele', 3000, 'celeT');
        }
        refresh();
      },
      update: function (vals, o) {
        st.vals = vals; if (o) { opts = o; size(o); }
        applyLook(); build(); st.built = true; paint(false); refresh();
      },
      clear: function () { api.setGoal(null); },
      destroy: function () { st.dead = true; if (st.ro) st.ro.disconnect(); clearTimeout(st.timer); clearTimeout(st.bumpT); clearTimeout(st.celeT); rootEl.remove(); },
      fit: function () { /* размеры заданы в px, пересчитывать нечего; метод нужен для совместимости с чатом */ },
      root: rootEl
    };
    applyLook(); size(opts);
    build(); st.built = true; refresh();
    // размер виджета изменился (окно предпросмотра, масштаб в OBS) — цифры подгоняются заново; событие, а не таймер
    if (typeof ResizeObserver === 'function') { st.ro = new ResizeObserver(function () { if (!st.dead && st.goal) fitAmt(); }); st.ro.observe(rootEl); }
    if (typeof document !== 'undefined' && document.fonts && document.fonts.ready) document.fonts.ready.then(function () { if (!st.dead && st.goal) fitAmt(); });
    return api;
  }

  var def = SAW.register({ id: 'goal', kind: 'Цель донатов', name: 'Цель донатов', v: 1, schema: SCHEMA, presets: PRESETS, keep: KEEP, themeMap: LOOK_KEYS, themeOnAccent: 'cColor' });
  // В редакторе виджет всегда должен быть виден: иначе настроить вид нельзя.
  def.previewValues = function (v) {
    var o = Object.assign({}, v);
    o.noGoal = 'show'; if (o.onDone === 'hide') o.onDone = 'celebrate';
    return o;
  };
  // Старые настройки (до общего формата): goal — сумма цели (теперь берётся из DonateX), bar — показывать полосу,
  // ac — название цвета, an — название анимации.
  var OLD_AN = { 'Плавно': 'fade', 'Снизу': 'up', 'Слева': 'left', 'Без анимации': 'none' };
  def.migrate = function (c) {
    var out = Object.assign({}, c || {});
    delete out.goal;
    if (out.bar !== undefined) { if (out.showBar === undefined) out.showBar = !!out.bar; delete out.bar; }
    var names = { 'Оранжевый': '#ff7a1a', 'Фиолетовый': '#8b5cf6', 'Белый': '#f5f3f9' };
    if (names[out.ac]) out.ac = names[out.ac];
    if (OLD_AN[out.an]) out.an = OLD_AN[out.an];
    return out;
  };
  SAW.goal = { schema: SCHEMA, presets: PRESETS, keep: KEEP, compile: compile, create: create, demo: demo, demoSteps: demoSteps, css: CSS,
    sanitizeGoal: sanitizeGoal, calc: calc, fmtNum: fmtNum, money: money, pctText: pctText, amountText: amountText, mix: mix, segFill: segFill, visibility: visibility };
  if (typeof module !== 'undefined' && module.exports) module.exports = SAW.goal;
})(typeof window !== 'undefined' ? window : globalThis);
