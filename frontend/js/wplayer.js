/* wplayer.js — виджет «Плеер» («Сейчас играет») на общем формате стиля (wstyle.js).
   Файл общий для окна программы (предпросмотр) и оверлея OBS: никаких вызовов Tauri и сети.
   Данные о треке приходят из Rust (музыка из Windows) уже готовым объектом «состояние плеера»:
     { status:'playing|paused|stopped|none', title, artist, album, app, cover:'data:image/…', pos, dur }
   (pos и dur — миллисекунды; pos — позиция в момент отправки). Текст ставится через textContent,
   обложка — только если это data:image/png|jpeg|webp|gif: чужая разметка в страницу попасть не может.

   Состав (как в wchat.js):
     SCHEMA   — все настройки (Общие / Расширенные), см. docs/WIDGET_FORMAT.md
     PRESETS  — готовые стили (по присланным образцам)
     compile  — значения → набор CSS-переменных и классов (чистая функция, есть тесты)
     sanitize / visibility / progressAt / fmtTime — чистые функции (есть тесты)
     create   — живой виджет: setState / update / destroy

   Нагрузка: ни опросов, ни requestAnimationFrame-циклов. Визуализатор и полоса прогресса — CSS-анимации,
   бегущая строка — одна CSS-анимация и только если название не помещается. Единственный таймер — раз
   в секунду для надписи со временем, и только если она включена и трек играет.
   Визуализатор: «Просто анимация» — столбики двигаются по заданному рисунку, пока трек играет; «Реагируют на звук» —
   высоту столбиков задают уровни, которые присылает программа (api.setLevels). Нет уровней — работает анимация. */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW) throw new Error('wplayer.js: сначала подключите wstyle.js');
  if (!SAW.fx) throw new Error('wplayer.js: сначала подключите wfx.js');
  var F = SAW.F, N = F.num, C = F.color, S = F.select, B = F.bool, T = F.text, SEC = F.section;

  // ——— Схема ——————————————————————————————————————————————————————————————
  var box = SAW.blocks.box('bx', { fill: '#0b0b10', fillOp: 85, r: 40, pt: 10, pr: 24, pb: 10, pl: 10 });
  var BOX_TITLES = { bxFill: 'Фон блока: заливка и градиент', bxBorder: 'Фон блока: рамка', bxCorners: 'Фон блока: углы',
    bxShadow: 'Фон блока: тень', bxInner: 'Фон блока: подсветка внутри', bxPad: 'Фон блока: отступы внутри', bxBlur: 'Фон блока: размытие' };
  var BOX_ADV = { bxPad: 1, bxBlur: 1 };
  box.forEach(function (s) {
    s.lvl = BOX_ADV[s.id] ? 'a' : 'g'; s.title = BOX_TITLES[s.id] || s.title;
    if (s.id !== 'bxFill') s.closed = true;
  });
  var boxG = box.filter(function (s) { return s.lvl === 'g'; }), boxA = box.filter(function (s) { return s.lvl === 'a'; });

  var coverOn = function (v) { return !!v.showCover; };
  var visOn = function (v) { return !!v.showVis; };
  var progOn = function (v) { return !!v.showProg; };
  var appOn = function (v) { return !!v.showApp; };
  var artistOn = function (v) { return !!v.showArtist; };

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
  var SHAPES = [['circle', 'Круг'], ['rounded', 'Скруглённый квадрат'], ['square', 'Квадрат']];
  var SIDES = [['left', 'Слева'], ['right', 'Справа']];

  var SCHEMA = { sections: [
    // ——— ОБЩИЕ ———
    SEC('g', 'look', 'Внешний вид', [
      N('scale', 'Масштаб всего виджета', 100, 50, 200, { unit: '%' }),
      C('ac', 'Цвет акцента', '#ff7a1a', { hint: 'Акцентом красятся столбики визуализатора и полоса прогресса, если выбран цвет «акцент».' }),
      S('wMode', 'Ширина блока', 'fit', [['fit', 'По содержимому (не шире слоя)'], ['full', 'Во всю ширину слоя']])
    ]),
    SEC('g', 'txt', 'Текст', [
      S('ff', 'Шрифт', 'sys', FONTS),
      T('ffCustom', 'Название своего шрифта', '', { max: 60, when: function (v) { return v.ff === 'custom'; }, hint: 'Шрифт должен быть установлен на этом компьютере: OBS берёт его из Windows.' }),
      S('lines', 'Название и исполнитель', 'stack', [['stack', 'В две строки'], ['inline', 'В одну строку']]),
      S('tAlign', 'Выравнивание текста', 'left', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']]),
      B('showArtist', 'Показывать исполнителя', true)
    ]),
    SEC('g', 'title', 'Название трека', [
      N('tFs', 'Размер', 20, 8, 96, { unit: 'px' }),
      S('tFw', 'Толщина', '800', WEIGHTS),
      C('tColor', 'Цвет', '#ffffff'),
      S('tCase', 'Регистр', 'normal', CASES)
    ]),
    SEC('g', 'artist', 'Исполнитель', [
      N('aFs', 'Размер', 15, 8, 96, { unit: 'px', when: artistOn }),
      S('aFw', 'Толщина', '500', WEIGHTS, { when: artistOn }),
      C('aColor', 'Цвет', '#aab2cc', { when: artistOn }),
      S('aCase', 'Регистр', 'normal', CASES, { when: artistOn }),
      S('aSep', 'Разделитель (в одну строку)', 'dash', [['dash', '—'], ['dot', '•'], ['bar', '|'], ['none', 'Пробел']], { when: function (v) { return v.showArtist && v.lines === 'inline'; } })
    ])
  ].concat(boxG).concat(SAW.blocks.fx()).concat([
    SEC('g', 'cover', 'Обложка', [
      B('showCover', 'Показывать обложку', true),
      S('cSide', 'Сторона', 'left', SIDES, { when: coverOn }),
      N('cSize', 'Размер', 56, 16, 400, { unit: 'px', when: coverOn }),
      S('cShape', 'Форма', 'circle', SHAPES, { when: coverOn }),
      N('cRadius', 'Скругление квадрата', 12, 0, 120, { unit: 'px', when: function (v) { return v.showCover && v.cShape === 'rounded'; } }),
      B('cSpin', 'Вращать, пока играет (как пластинка)', false, { when: function (v) { return v.showCover && v.cShape === 'circle'; } }),
      S('cNone', 'Если обложки нет', 'note', [['note', 'Показать значок ноты'], ['hide', 'Скрыть место под обложку']], { when: coverOn }),
      N('cBw', 'Рамка: толщина', 0, 0, 12, { unit: 'px', step: 0.5, when: coverOn }),
      C('cBc', 'Рамка: цвет', '#ffffff', { when: coverOn }),
      N('cBop', 'Рамка: непрозрачность', 25, 0, 100, { unit: '%', when: coverOn })
    ], { closed: true }),
    SEC('g', 'vis', 'Визуализатор', [
      B('showVis', 'Показывать', true),
      S('vReact', 'Движение', 'live', [['live', 'Реагируют на звук'], ['anim', 'Просто анимация']], { when: visOn,
        hint: 'Живой режим слушает весь звук компьютера (музыку, игру, уведомления) и двигает столбики в такт; сам звук нигде не сохраняется. Захват включается, только пока трек играет и виджет виден в OBS. Если звук недоступен, столбики работают как обычная анимация.' }),
      B('vAuto', 'Автоматическая чувствительность', true, { when: function (v) { return v.showVis && v.vReact === 'live'; },
        hint: 'Виджет сам подтягивает уровень так, чтобы столбики в среднем держались на заданной высоте: и при тихой, и при громкой музыке. В полной тишине усиление не растёт.' }),
      N('vTarget', 'Средняя высота столбиков', 45, 15, 85, { unit: '%', when: function (v) { return v.showVis && v.vReact === 'live' && v.vAuto; } }),
      N('vAutoSpeed', 'Скорость подстройки', 4, 1, 20, { unit: 'сек', when: function (v) { return v.showVis && v.vReact === 'live' && v.vAuto; },
        hint: 'За сколько секунд усиление догоняет изменение громкости. Меньше — быстрее реагирует, но столбики «дышат»; больше — ровнее.' }),
      N('vSens', 'Чувствительность', 1, 0.3, 3, { step: 0.1, unit: '×', when: function (v) { return v.showVis && v.vReact === 'live'; },
        hint: 'Множитель поверх автоподстройки (или вместо неё, если она выключена).' }),
      N('vSmooth', 'Плавность движения', 90, 20, 500, { unit: 'мс', step: 10, when: function (v) { return v.showVis && v.vReact === 'live'; } }),
      S('vStyle', 'Вид', 'bars', [['bars', 'Столбики'], ['mirror', 'Зеркальные столбики'], ['dots', 'Точки']], { when: visOn }),
      S('vSide', 'Сторона', 'right', SIDES, { when: visOn }),
      N('vCount', 'Сколько столбиков', 5, 2, 16, { when: visOn }),
      N('vW', 'Толщина столбика', 4, 1, 24, { unit: 'px', when: visOn }),
      N('vGap', 'Расстояние между ними', 3, 0, 24, { unit: 'px', when: visOn }),
      N('vH', 'Высота', 26, 6, 160, { unit: 'px', when: visOn }),
      S('vColorMode', 'Цвет', 'text', [['text', 'Как у названия'], ['accent', 'Цвет акцента'], ['fixed', 'Один цвет'], ['gradient', 'Градиент']], { when: visOn }),
      C('vColor', 'Цвет (первый)', '#ffffff', { when: function (v) { return v.showVis && (v.vColorMode === 'fixed' || v.vColorMode === 'gradient'); } }),
      C('vColor2', 'Цвет (второй)', '#60a5fa', { when: function (v) { return v.showVis && v.vColorMode === 'gradient'; } }),
      N('vOp', 'Непрозрачность', 100, 10, 100, { unit: '%', when: visOn }),
      N('vSpeed', 'Скорость анимации', 1, 0.3, 3, { step: 0.1, unit: '×', when: function (v) { return v.showVis && v.vReact === 'anim'; } }),
      S('vPause', 'На паузе', 'still', [['still', 'Замирают'], ['hide', 'Исчезают']], { when: visOn })
    ], { closed: true }),
    SEC('g', 'prog', 'Полоса прогресса и время', [
      B('showProg', 'Показывать полосу', false),
      S('pPos', 'Где', 'under', [['under', 'Под текстом'], ['bottom', 'По нижнему краю блока']], { when: progOn }),
      N('pH', 'Толщина', 3, 1, 24, { unit: 'px', when: progOn }),
      C('pColor', 'Цвет полосы', '#ff7a1a', { when: progOn }),
      C('pTrack', 'Цвет подложки', '#ffffff', { when: progOn }),
      N('pTrackOp', 'Непрозрачность подложки', 20, 0, 100, { unit: '%', when: progOn }),
      B('showTime', 'Показывать время (1:05 / 3:30)', false, { hint: 'Для времени раз в секунду обновляется одна надпись, и только пока трек играет.' }),
      N('tmSize', 'Размер времени', 12, 6, 48, { unit: 'px', when: function (v) { return v.showTime; } }),
      C('tmColor', 'Цвет времени', '#aab2cc', { when: function (v) { return v.showTime; } })
    ], { closed: true }),
    SEC('g', 'app', 'Значок приложения', [
      B('showApp', 'Показывать', false, { hint: 'Круг с нотой или первой буквой названия приложения, откуда идёт музыка (Spotify, браузер…).' }),
      S('iSide', 'Сторона', 'right', SIDES, { when: appOn }),
      S('iKind', 'Что показывать', 'note', [['note', 'Значок ноты'], ['letter', 'Первая буква приложения']], { when: appOn }),
      N('iSize', 'Размер', 44, 12, 200, { unit: 'px', when: appOn }),
      S('iShape', 'Форма', 'circle', SHAPES, { when: appOn }),
      N('iRadius', 'Скругление квадрата', 10, 0, 100, { unit: 'px', when: function (v) { return v.showApp && v.iShape === 'rounded'; } }),
      C('iBg', 'Цвет фона', '#000000', { when: appOn }),
      N('iBgOp', 'Непрозрачность фона', 100, 0, 100, { unit: '%', when: appOn }),
      C('iColor', 'Цвет значка', '#ffffff', { when: appOn }),
      N('iBw', 'Рамка: толщина', 0, 0, 12, { unit: 'px', step: 0.5, when: appOn }),
      C('iBc', 'Рамка: цвет', '#ffffff', { when: appOn }),
      N('iBop', 'Рамка: непрозрачность', 20, 0, 100, { unit: '%', when: appOn })
    ], { closed: true }),
    SEC('g', 'beh', 'Когда виджет виден', [
      S('idle', 'Когда музыка не играет совсем', 'hide', [['hide', 'Скрыть виджет'], ['show', 'Показать надпись']],
        { hint: '«Не играет совсем» — в Windows нет ни одного плеера с треком.' }),
      T('idleText', 'Надпись', 'Ничего не играет', { max: 80, when: function (v) { return v.idle === 'show'; } }),
      S('pause', 'Когда пауза', 'show', [['show', 'Показывать как есть'], ['dim', 'Приглушить'], ['hide', 'Скрыть']]),
      N('pauseDelay', 'Скрыть через (пауза)', 5, 0, 600, { unit: 'сек', when: function (v) { return v.pause === 'hide'; } }),
      N('dimOp', 'Прозрачность на паузе', 55, 10, 100, { unit: '%', when: function (v) { return v.pause === 'dim'; } }),
      B('popup', 'Показывать только при смене трека', false, { hint: 'Виджет появляется на несколько секунд, когда начинается новый трек, и снова исчезает.' }),
      N('popSec', 'Сколько секунд показывать', 10, 2, 300, { unit: 'сек', when: function (v) { return v.popup; } })
    ], { closed: true }),
    SEC('g', 'mq', 'Длинные названия', [
      B('marquee', 'Бегущая строка, если не помещается', true),
      N('mqSpeed', 'Скорость', 40, 10, 300, { unit: 'px/с', when: function (v) { return v.marquee; } })
    ], { closed: true }),
    SEC('g', 'anim', 'Появление и смена трека', [
      S('an', 'Как появляется', 'up', [['up', 'Снизу'], ['down', 'Сверху'], ['left', 'Слева'], ['right', 'Справа'], ['scale', 'Увеличение'], ['fade', 'Плавно'], ['none', 'Без анимации']]),
      N('adur', 'Длительность', 350, 0, 2000, { unit: 'мс', step: 10 }),
      S('tchg', 'При смене трека', 'fade', [['fade', 'Текст плавно меняется'], ['none', 'Без анимации']])
    ], { closed: true })
  ]).concat([
    // ——— РАСШИРЕННЫЕ ———
    SEC('a', 'pos', 'Положение и размеры', [
      S('align', 'Где стоит блок по горизонтали', 'left', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']]),
      S('valign', 'Где стоит блок по вертикали', 'center', [['top', 'Вверху слоя'], ['center', 'По центру'], ['bottom', 'Внизу слоя']]),
      N('gap', 'Расстояние между частями блока', 14, 0, 120, { unit: 'px' }),
      N('maxW', 'Максимальная ширина блока (0 — вся ширина слоя)', 0, 0, 2400, { unit: 'px' }),
      N('minW', 'Минимальная ширина блока', 0, 0, 2400, { unit: 'px' }),
      N('outT', 'Отступ от края слоя: сверху', 0, 0, 400, { unit: 'px' }),
      N('outR', 'Отступ от края слоя: справа', 0, 0, 400, { unit: 'px' }),
      N('outB', 'Отступ от края слоя: снизу', 0, 0, 400, { unit: 'px' }),
      N('outL', 'Отступ от края слоя: слева', 0, 0, 400, { unit: 'px' })
    ])
  ]).concat(boxA).concat([
    SEC('a', 'text', 'Текст: интервалы, тень, обводка', [
      N('lh', 'Высота строки', 1.25, 0.8, 2.5, { step: 0.05 }),
      N('ls', 'Расстояние между буквами', 0, -3, 12, { unit: 'px', step: 0.1 }),
      N('ws', 'Расстояние между словами', 0, -5, 30, { unit: 'px', step: 0.5 }),
      N('lineGap', 'Расстояние между названием и исполнителем', 2, 0, 40, { unit: 'px' }),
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
    SEC('a', 'vis2', 'Визуализатор подробно', [
      N('vRadius', 'Скругление столбика', 99, 0, 99, { unit: 'px' }),
      N('vMin', 'Минимальная высота столбика', 22, 5, 90, { unit: '%' })
    ]),
    SEC('a', 'prog2', 'Полоса прогресса подробно', [
      N('pRadius', 'Скругление полосы', 99, 0, 99, { unit: 'px' }),
      N('pMargin', 'Отступ полосы от текста', 6, 0, 40, { unit: 'px', when: function (v) { return v.pPos === 'under'; } })
    ]),
    SEC('a', 'anim2', 'Анимация подробно', [
      S('aease', 'Характер движения', 'out', [['out', 'Плавное замедление'], ['linear', 'Равномерно'], ['inout', 'Разгон и торможение'], ['spring', 'С отскоком']]),
      N('adist', 'Расстояние сдвига', 18, 0, 300, { unit: 'px' }),
      N('aout', 'Исчезновение', 350, 0, 3000, { unit: 'мс', step: 10 })
    ])
  ]) };

  // Эти настройки НЕ сбрасываются при выборе готового стиля (это поведение, а не оформление).
  var KEEP = ['scale', 'vReact', 'vAuto', 'vTarget', 'vAutoSpeed', 'vSens', 'vSmooth', 'idle', 'idleText', 'pause', 'pauseDelay', 'dimOp', 'popup', 'popSec', 'marquee', 'mqSpeed', 'wMode', 'showArtist'];

  // Основа готовых стилей из библиотеки образов: обычная капсула с обложкой слева. Цвет текста образа — название трека, второй — исполнитель.
  var LOOK_KEYS = { tcol: 'tColor', tcol2: 'aColor' };
  var LOOK_BASE = { tFs: 19, tFw: '800', aFs: 14, aFw: '500', showCover: true, cSide: 'left', cSize: 52, cShape: 'circle',
    showApp: false, showProg: false, gap: 14, bxPt: 9, bxPr: 26, bxPb: 9, bxPl: 9 };

  // ——— Готовые стили (по присланным образцам) ————————————————————————————
  var PRESETS = [
    { id: 'wave', name: 'Капсула с волной', values: {
      tFs: 17, tFw: '800', tCase: 'upper', tColor: '#ffffff', ls: 0.5, aFs: 12, aFw: '600', aCase: 'upper', aColor: '#b4c2f0',
      bxFillType: 'gradient', bxFill: '#0a1a4a', bxFill2: '#2563eb', bxAngle: 90, bxFillOp: 100, bxR: 40, bxPt: 10, bxPr: 10, bxPb: 10, bxPl: 26,
      bxShOn: true, bxShY: 6, bxShBlur: 22, bxShColor: '#1d4ed8', bxShOp: 35,
      showCover: true, cSide: 'right', cSize: 46, cShape: 'circle', showVis: true, vSide: 'right', vStyle: 'bars', vCount: 6, vW: 3, vGap: 3, vH: 16, vColorMode: 'text',
      showApp: false, showProg: false, gap: 18, lh: 1.15 } },
    { id: 'dark', name: 'Тёмная капсула с обложкой', values: {
      tFs: 20, tFw: '800', tColor: '#ffffff', aFs: 16, aFw: '500', aColor: '#a9a9b8',
      bxFill: '#12121c', bxFillOp: 60, bxR: 40, bxBw: 1, bxBc: '#ffffff', bxBop: 30, bxPt: 8, bxPr: 28, bxPb: 8, bxPl: 8,
      bxShOn: true, bxShY: 8, bxShBlur: 26, bxShOp: 40, bxInOn: true, bxInOp: 14, bxInY: 1,
      showCover: true, cSide: 'left', cSize: 54, cShape: 'circle', showVis: false, showApp: false, showProg: false, gap: 14, lh: 1.2 } },
    { id: 'card', name: 'Карточка с прогрессом', values: {
      tFs: 22, tFw: '800', tColor: '#ffffff', aFs: 14, aFw: '600', aColor: '#d9cff0', aCase: 'upper', ls: 0.3,
      bxFill: '#7352a8', bxFillOp: 80, bxR: 24, bxPt: 14, bxPr: 24, bxPb: 14, bxPl: 14, bxInOn: true, bxInOp: 10,
      showCover: true, cSide: 'left', cSize: 76, cShape: 'rounded', cRadius: 16, showVis: false, showApp: false,
      showProg: true, pPos: 'under', pH: 4, pColor: '#ffffff', pTrackOp: 22, showTime: true, tmSize: 12, tmColor: '#e7defa', gap: 16, lh: 1.2 } },
    { id: 'flat', name: 'Плоский (без фона)', values: {
      tFs: 22, tFw: '800', tColor: '#ffffff', aFs: 15, aFw: '500', aColor: '#d0d0dc',
      bxFillType: 'none', bxR: 0, bxPt: 0, bxPr: 0, bxPb: 0, bxPl: 0, tShOn: true, tShY: 1, tShBlur: 4, tShOp: 90,
      showCover: true, cSide: 'left', cSize: 60, cShape: 'square', showVis: true, vSide: 'right', vColorMode: 'accent', showApp: false,
      showProg: true, pPos: 'bottom', pH: 3, pColor: '#ff7a1a', gap: 14, lh: 1.2 } },
    { id: 'black', name: 'Чёрная плашка', values: {
      tFs: 19, tFw: '700', tColor: '#ffffff', aFs: 14, aFw: '500', aColor: '#9a9aa8',
      bxFill: '#000000', bxFillOp: 100, bxR: 10, bxPt: 10, bxPr: 18, bxPb: 10, bxPl: 10,
      showCover: true, cSide: 'left', cSize: 48, cShape: 'rounded', cRadius: 8, showVis: true, vSide: 'right', vStyle: 'mirror', vColorMode: 'accent', showApp: false, showProg: false, gap: 14, lh: 1.2 } },
    // ——— Новые стили с эффектами (общие образы из wfx.js: их же можно включить сразу на все виджеты через «Общий стиль») ———
  ].concat(SAW.fx.lookPresets('player', LOOK_KEYS, LOOK_BASE));

  // ——— Расчёт стиля (чистая функция) ———————————————————————————————————————
  var CASE = { normal: 'none', upper: 'uppercase', lower: 'lowercase' };
  var HALIGN = { left: 'flex-start', center: 'center', right: 'flex-end' };
  var VALIGN = { top: 'flex-start', center: 'center', bottom: 'flex-end' };
  var EASE = { out: 'cubic-bezier(.16,1,.3,1)', linear: 'linear', inout: 'ease-in-out', spring: 'cubic-bezier(.34,1.56,.64,1)' };
  var SEPS = { dash: ' — ', dot: ' • ', bar: ' | ', none: ' ' };

  function compile(raw, opts) {
    var v = SAW.clean(SCHEMA, raw);
    var app = !!(opts && opts.mode === 'app');
    var k = v.scale / 100;
    function px(n) { return (Math.round(n * k * 100) / 100) + 'px'; }
    var rgba = SAW.rgba, vars = {};

    var fam = v.ff === 'custom' && SAW.fontName(v.ffCustom) ? '"' + SAW.fontName(v.ffCustom) + '",' + STACKS.sys : (STACKS[v.ff] || STACKS.sys);
    vars['--ff'] = fam; vars['--lh'] = String(v.lh); vars['--ls'] = px(v.ls); vars['--ws'] = px(v.ws);
    vars['--fst'] = v.italic ? 'italic' : 'normal'; vars['--ta'] = v.tAlign;
    vars['--tsh'] = v.tShOn ? px(v.tShX) + ' ' + px(v.tShY) + ' ' + px(v.tShBlur) + ' ' + rgba(v.tShColor, v.tShOp) : 'none';
    vars['--tsw'] = px(v.otW); vars['--tsc'] = v.otColor;
    vars['--tfs'] = px(v.tFs); vars['--tfw'] = v.tFw; vars['--ttc'] = v.tColor; vars['--ttt'] = CASE[v.tCase];
    vars['--afs'] = px(v.aFs); vars['--afw'] = v.aFw; vars['--atc'] = v.aColor; vars['--att'] = CASE[v.aCase];
    vars['--lgap'] = px(v.lineGap);

    vars['--ha'] = HALIGN[v.align]; vars['--va'] = VALIGN[v.valign];
    vars['--gap'] = px(v.gap);
    vars['--maxw'] = v.maxW > 0 ? px(v.maxW) : '100%'; vars['--minw'] = px(v.minW);
    vars['--cardw'] = v.wMode === 'full' ? '100%' : 'auto';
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

    // обложка
    vars['--cs'] = px(v.cSize);
    vars['--cr'] = v.cShape === 'circle' ? '50%' : v.cShape === 'rounded' ? px(v.cRadius) : '0';
    vars['--cbd'] = v.cBw > 0 ? px(v.cBw) + ' solid ' + rgba(v.cBc, v.cBop) : 'none';
    // значок приложения
    vars['--is'] = px(v.iSize);
    vars['--ir'] = v.iShape === 'circle' ? '50%' : v.iShape === 'rounded' ? px(v.iRadius) : '0';
    vars['--ibg'] = rgba(v.iBg, v.iBgOp); vars['--iic'] = v.iColor;
    vars['--ibd'] = v.iBw > 0 ? px(v.iBw) + ' solid ' + rgba(v.iBc, v.iBop) : 'none';

    // визуализатор
    var vc = v.vColorMode === 'text' ? v.tColor : v.vColorMode === 'accent' ? v.ac : v.vColor;
    vars['--vw'] = px(v.vW); vars['--vgap'] = px(v.vGap); vars['--vh'] = px(v.vH);
    vars['--vr'] = px(v.vRadius); vars['--vop'] = String(v.vOp / 100); vars['--vlo'] = String(v.vMin / 100);
    vars['--vs'] = String(v.vSpeed); vars['--vsm'] = v.vSmooth + 'ms';
    vars['--vbg'] = v.vColorMode === 'gradient' ? 'linear-gradient(to top,' + v.vColor + ',' + v.vColor2 + ')' : vc;

    // полоса прогресса и время
    vars['--ph'] = px(v.pH); vars['--pr'] = px(v.pRadius); vars['--pm'] = px(v.pMargin);
    vars['--pc'] = v.pColor; vars['--ptrack'] = rgba(v.pTrack, v.pTrackOp);
    vars['--tmc'] = v.tmColor; vars['--tmfs'] = px(v.tmSize);

    // появление
    var dist = px(v.adist);
    var AIN = { up: 'translateY(' + dist + ')', down: 'translateY(calc(' + dist + ' * -1))', left: 'translateX(calc(' + dist + ' * -1))',
      right: 'translateX(' + dist + ')', scale: 'scale(.85)', fade: 'none', none: 'none' };
    vars['--ain'] = AIN[v.an];
    vars['--adur'] = (v.an === 'none' ? 0 : v.adur) + 'ms'; vars['--aout'] = (v.an === 'none' ? 0 : v.aout) + 'ms'; vars['--aease'] = EASE[v.aease];
    vars['--dim'] = String(v.dimOp / 100);

    var classes = ['vis-' + v.vStyle, 'prog-' + v.pPos, 'lines-' + v.lines, 'tchg-' + v.tchg];
    if (v.cSpin && v.cShape === 'circle') classes.push('spin');
    if (v.showVis && v.vReact === 'live') classes.push('react');
    classes = classes.concat(fxCls);
    return { values: v, vars: vars, classes: classes };
  }

  // ——— Данные о треке (чистые функции) ————————————————————————————————————
  var STATUSES = ['playing', 'paused', 'stopped', 'none'];
  var COVER_RE = /^data:image\/(png|jpeg|webp|gif);base64,[A-Za-z0-9+\/]+={0,2}$/;
  var COVER_MAX = 3000000;
  function str(x, max) { return typeof x === 'string' ? SAW.cleanText(x, max) : ''; }
  function ms(x) { x = typeof x === 'number' ? x : parseFloat(x); return isFinite(x) && x > 0 ? Math.min(x, 86400000 * 2) : 0; }
  // Любое состояние из чужих рук приводится к безопасному виду.
  function sanitize(s) {
    s = s && typeof s === 'object' ? s : {};
    var status = STATUSES.indexOf(s.status) >= 0 ? s.status : 'none';
    var cover = typeof s.cover === 'string' && s.cover.length <= COVER_MAX && COVER_RE.test(s.cover) ? s.cover : null;
    var dur = ms(s.dur), pos = ms(s.pos);
    if (dur > 0 && pos > dur) pos = dur;
    var title = str(s.title, 300);
    if (status === 'none') title = '';
    // заказанный трек: к исполнителю (каналу) добавляется «заказал …», так имя заказчика видно в любом виде виджета
    var artist = str(s.artist, 300), by = str(s.by, 80);
    if (by) artist = (artist ? artist + ' · ' : '') + 'заказал ' + by;
    return { status: status, title: title, artist: artist, album: str(s.album, 300), app: str(s.app, 80), cover: cover, pos: pos, dur: dur };
  }
  // Уровни визуализатора от Rust: до 64 чисел 0…255 → числа 0…1; всё остальное — «уровней нет» (null).
  function sanitizeLevels(b) {
    if (!Array.isArray(b) || b.length < 1 || b.length > 64) return null;
    var out = [];
    for (var i = 0; i < b.length; i++) {
      var x = typeof b[i] === 'number' ? b[i] : NaN;
      if (!isFinite(x)) return null;
      out.push(Math.max(0, Math.min(255, x)) / 255);
    }
    return out;
  }
  // Автоподстройка: усиление так, чтобы средняя высота столбиков держалась около target (0…1).
  // prev = { avg, gain } (avg — сглаженное среднее сырых уровней или null); mean — среднее текущего кадра;
  // dt — секунд с прошлого кадра; tau — время усреднения, секунд. В тишине (mean < 0.04) ничего не меняется,
  // чтобы шум не усиливался до полной высоты. Усиление ограничено от 0.3 до 6.
  var AUTO_SILENCE = 0.04, GAIN_MIN = 0.3, GAIN_MAX = 6;
  function autoGain(prev, mean, dt, target, tau) {
    var avg = prev && typeof prev.avg === 'number' ? prev.avg : null, gain = prev && prev.gain > 0 ? prev.gain : 1;
    if (!(mean >= AUTO_SILENCE)) return { avg: avg, gain: gain };
    if (avg === null) avg = mean;
    else avg += (mean - avg) * (1 - Math.exp(-Math.max(0, dt) / Math.max(0.2, tau)));
    gain = Math.max(GAIN_MIN, Math.min(GAIN_MAX, target / Math.max(avg, 0.02)));
    return { avg: avg, gain: gain };
  }
  // Высота i-го из n столбиков по полосам спектра: усреднение полос, которые ему достались; затем чувствительность и нижний предел.
  function barLevel(levels, i, n, sens, lo) {
    var m = levels.length, a = Math.floor(i * m / n), z = Math.max(a + 1, Math.floor((i + 1) * m / n)), s = 0;
    for (var k = a; k < z && k < m; k++) s = Math.max(s, levels[k]);
    var v = Math.max(0, Math.min(1, s * sens));
    return Math.round((lo + (1 - lo) * v) * 1000) / 1000;
  }
  function fmtTime(msec) {
    var t = Math.max(0, Math.floor((+msec || 0) / 1000)), h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), s = t % 60;
    var ss = (s < 10 ? '0' : '') + s;
    return h > 0 ? h + ':' + (m < 10 ? '0' : '') + m + ':' + ss : m + ':' + ss;
  }
  // Позиция трека сейчас: пока играет — растёт от позиции в момент получения.
  function progressAt(state, elapsedMs) {
    var pos = state.pos;
    if (state.status === 'playing') pos += Math.max(0, elapsedMs || 0);
    if (state.dur > 0 && pos > state.dur) pos = state.dur;
    return pos;
  }
  // Виден ли виджет и когда проверить это снова. ctx: { sinceChange, pausedFor } — миллисекунды.
  // Возвращает { show, dim, idle, next } (next — через сколько мс пересчитать, или null).
  function visibility(state, v, ctx) {
    ctx = ctx || {};
    var out = { show: true, dim: false, idle: false, next: null };
    var none = state.status === 'none' || state.status === 'stopped';
    if (none) {
      out.idle = true;
      out.show = v.idle === 'show';
      return out;
    }
    if (v.popup) {
      var left = v.popSec * 1000 - (ctx.sinceChange || 0);
      if (left <= 0) { out.show = false; return out; }
      out.next = left;
    }
    if (state.status === 'paused') {
      if (v.pause === 'hide') {
        var wait = v.pauseDelay * 1000 - (ctx.pausedFor || 0);
        if (wait <= 0) { out.show = false; out.next = null; return out; }
        out.next = out.next === null ? wait : Math.min(out.next, wait);
      } else if (v.pause === 'dim') out.dim = true;
    }
    return out;
  }
  // Образец для предпросмотра, когда настоящего трека нет.
  function demo() {
    return { status: 'playing', title: 'Midnight City', artist: 'M83', album: 'Hurry Up, We\'re Dreaming', app: 'Spotify', cover: null, pos: 62000, dur: 243000, demo: true };
  }

  // ——— Стили страницы ———————————————————————————————————————————————————————
  var CSS = [
    '.saplayer{position:relative;width:100%;height:100%;box-sizing:border-box;display:flex;justify-content:var(--ha);align-items:var(--va);padding:var(--out);font-family:var(--ff);font-style:var(--fst);line-height:var(--lh);letter-spacing:var(--ls);word-spacing:var(--ws);text-align:var(--ta);text-shadow:var(--tsh);-webkit-text-stroke:var(--tsw) var(--tsc);paint-order:stroke fill;overflow:visible}',
    '.saplayer *{box-sizing:border-box}',
    '.saplayer span{width:auto;height:auto;display:inline;place-items:normal}',   // защита от чужих правил вида «.wc span{…}» в окне программы
    '.sap-card{position:relative;display:flex;align-items:center;gap:var(--gap);width:var(--cardw);max-width:var(--maxw);min-width:min(100%,max(var(--minw),calc(var(--tfs)*7)));background:var(--bg);border:var(--bd);border-radius:var(--rad);box-shadow:var(--shadow);padding:var(--pad);overflow:hidden;-webkit-backdrop-filter:var(--blur);backdrop-filter:var(--blur);opacity:1;transform:none;transition:opacity var(--adur) var(--aease),transform var(--adur) var(--aease)}',
    '.saplayer.off .sap-card{opacity:0;transform:var(--ain);transition:opacity var(--aout) linear,transform var(--aout) var(--aease);pointer-events:none}',
    '.saplayer.dim .sap-card{opacity:var(--dim)}',
    '.sap-text{flex:1 1 auto;min-width:0;display:flex;flex-direction:column;gap:var(--lgap)}',
    '.sap-line{min-width:0;overflow:hidden;white-space:nowrap}',
    '.saplayer .sap-mq{display:inline-block;white-space:nowrap;padding:0 .14em 0 .5em;margin-left:-.5em;will-change:auto}',   // запас слева и справа: жирные буквы не обрезаются на краю
    '.saplayer .sap-line.mq{-webkit-mask-image:linear-gradient(90deg,transparent,#000 .5em,#000 calc(100% - .5em),transparent);mask-image:linear-gradient(90deg,transparent,#000 .5em,#000 calc(100% - .5em),transparent)}',
    '.saplayer .sap-line.mq .sap-mq{margin-left:0}',   // запас справа: жирные буквы чуть выступают за свою ширину
    '.saplayer .sap-line.mq .sap-mq{will-change:transform;animation:sap-mq var(--mqd) linear infinite alternate}',
    '.sap-title{font-size:var(--tfs);font-weight:var(--tfw);color:var(--ttc);text-transform:var(--ttt)}',
    '.sap-artist{font-size:var(--afs);font-weight:var(--afw);color:var(--atc);text-transform:var(--att)}',
    '.saplayer.lines-inline .sap-line{display:block}',
    '.saplayer.tchg-fade .sap-text.swap{animation:sap-swap var(--adur) var(--aease)}',
    '.sap-cover,.sap-appic{flex:0 0 auto;display:grid;place-items:center;overflow:hidden;text-shadow:none;-webkit-text-stroke:0}',
    '.sap-cover{width:var(--cs);height:var(--cs);border-radius:var(--cr);border:var(--cbd);background:rgba(255,255,255,.08);color:rgba(255,255,255,.7)}',
    '.sap-cover img{width:100%;height:100%;object-fit:cover;display:block}',
    '.sap-cover.demo{background:linear-gradient(135deg,#ff9a3c,#7c3aed 60%,#2563eb)}',
    '.sap-cover svg,.sap-appic svg{width:50%;height:50%;fill:currentColor}',
    '.saplayer.spin .sap-cover{animation:sap-spin 14s linear infinite}',
    '.saplayer.spin:not(.playing) .sap-cover{animation-play-state:paused}',
    '.sap-appic{width:var(--is);height:var(--is);border-radius:var(--ir);border:var(--ibd);background:var(--ibg);color:var(--iic)}',
    '.sap-appic .ltr{font-weight:800;font-size:calc(var(--is)*.46);line-height:1;text-transform:uppercase}',
    '.sap-vis{flex:0 0 auto;display:flex;align-items:center;gap:var(--vgap);height:var(--vh);opacity:var(--vop)}',
    '.sap-vis i{display:block;width:var(--vw);height:100%;border-radius:var(--vr);background:var(--vbg);transform-origin:50% 100%;transform:scaleY(var(--vlo));animation:sap-eq calc(var(--vd) / var(--vs)) ease-in-out var(--vdl) infinite alternate;animation-play-state:paused}',
    '.saplayer.playing .sap-vis i{animation-play-state:running}',
    '.saplayer.vis-mirror .sap-vis i{transform-origin:50% 50%}',
    // живой режим: высота столбика — из уровня звука (--lv от 0 до 1), без анимации; движение сглаживает переход
    '.saplayer.live .sap-vis i{animation:none;transform:scaleY(var(--lv,var(--vlo)));transition:transform var(--vsm) linear}',
    '.saplayer.live.vis-dots .sap-vis i{transform:translateY(calc(var(--vh) * (.3 - .6 * var(--lv,.3)))) scale(calc(.8 + .35 * var(--lv,.3)))}',
    '.saplayer.vis-dots .sap-vis i{height:var(--vw);border-radius:50%;transform-origin:50% 50%;transform:none;animation-name:sap-dot;margin:0}',
    '.saplayer.vis-dots .sap-vis{height:var(--vh);align-items:center}',
    '.sap-vis.hide{visibility:hidden}',
    '.sap-prog{position:relative;height:var(--ph);border-radius:var(--pr);background:var(--ptrack);overflow:hidden;flex:0 0 auto}',
    '.saplayer .sap-prog{display:block;box-sizing:border-box}',
    '.saplayer .sap-prog i{display:block;position:absolute;left:0;top:0;bottom:0;height:100%;margin:0;padding:0;width:0;background:var(--pc);border-radius:var(--pr);font-style:normal;box-sizing:border-box}',
    '.saplayer.prog-under .sap-prog{margin-top:var(--pm)}',
    '.saplayer.prog-bottom .sap-prog{position:absolute;left:0;right:0;bottom:0;border-radius:0;margin:0}',
    '.saplayer.prog-bottom .sap-prog i{border-radius:0}',
    '.sap-times{display:flex;justify-content:space-between;color:var(--tmc);font-size:var(--tmfs);font-weight:500;font-variant-numeric:tabular-nums;margin-top:2px}',
    '@keyframes sap-eq{from{transform:scaleY(var(--vlo))}to{transform:scaleY(1)}}',
    '@keyframes sap-dot{from{transform:translateY(calc(var(--vh) * -.3)) scale(.8)}to{transform:translateY(calc(var(--vh) * .3)) scale(1.15)}}',
    '@keyframes sap-spin{to{transform:rotate(360deg)}}',
    '@keyframes sap-swap{from{opacity:0}to{opacity:1}}',
    '@keyframes sap-mq{0%,14%{transform:translateX(0)}86%,100%{transform:translateX(var(--mqx))}}'
  ].join('\n');
  function ensureCss(doc) {
    SAW.fx.ensureCss(doc);
    if (doc.getElementById('saplayer-css')) return;
    var st = doc.createElement('style');
    st.id = 'saplayer-css'; st.textContent = CSS;
    (doc.head || doc.documentElement).appendChild(st);
  }

  // ——— Отрисовка ———————————————————————————————————————————————————————————
  var NS = 'http://www.w3.org/2000/svg';
  var NOTE = 'M12 3v10.55A4 4 0 1014 17V7h4V3h-6z';
  // Рисунок столбиков: у каждого своя длительность и сдвиг — они двигаются не в такт.
  var DURS = [0.9, 0.62, 1.1, 0.74, 0.96, 0.66, 1.04, 0.8, 0.58, 1.0, 0.7, 0.88, 0.64, 1.08, 0.78, 0.92];
  var DELAYS = [0, -0.35, -0.7, -0.15, -0.55, -0.9, -0.25, -0.6, -0.1, -0.8, -0.45, -0.05, -0.65, -0.3, -0.75, -0.5];
  function el(tag, cls) { var e = document.createElement(tag); if (cls) e.className = cls; return e; }
  function noteSvg() {
    var s = document.createElementNS(NS, 'svg');
    s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('aria-hidden', 'true');
    var p = document.createElementNS(NS, 'path'); p.setAttribute('d', NOTE); s.appendChild(p);
    return s;
  }

  // opts: { mode:'obs'|'app', w, h, k }  — w/h/k нужны только предпросмотру (как у чата).
  function create(host, values, opts) {
    opts = opts || {};
    ensureCss(host.ownerDocument || document);
    var rootEl = el('div', 'saplayer off');
    host.appendChild(rootEl);
    var st = { vals: values, c: null, s: sanitize(null), levels: null, auto: { avg: null, gain: 1 }, lvAt: 0, recvAt: 0, changedAt: 0, pausedAt: 0, timer: 0, tick: 0, dead: false, first: true };
    var nodes = {};   // ссылки на живые части: { card, text, title, artist, fill, cur, vis… }

    function applyLook() {
      st.c = compile(st.vals, opts);
      var vs = st.c.vars;
      Object.keys(vs).forEach(function (k) { rootEl.style.setProperty(k, vs[k]); });
      var keep = [];
      if (rootEl.classList.contains('off')) keep.push('off');
      if (rootEl.classList.contains('dim')) keep.push('dim');
      if (rootEl.classList.contains('playing')) keep.push('playing');
      if (rootEl.classList.contains('live')) keep.push('live');
      rootEl.className = 'saplayer ' + st.c.classes.concat(keep).join(' ');
    }
    function size(o) {
      if (o && o.w && o.h) {
        rootEl.style.width = o.w + 'px'; rootEl.style.height = o.h + 'px';
        rootEl.style.transform = 'scale(' + (o.k || 1) + ')'; rootEl.style.transformOrigin = '0 0';
      }
    }

    // Бегущая строка: если строка шире окна — одна CSS-анимация туда-обратно. Измеряем один раз после отрисовки.
    function measure() {
      if (st.dead || !nodes.card || !nodes.card.isConnected) return;
      var v = st.c.values;
      [].slice.call(rootEl.querySelectorAll('.sap-line')).forEach(function (line) {
        var inner = line.firstChild;
        line.classList.remove('mq');
        if (!inner || !v.marquee) return;
        var over = inner.offsetWidth - (parseFloat(getComputedStyle(inner).paddingLeft) || 0) - line.clientWidth;
        if (over > 2) {
          line.style.setProperty('--mqx', '-' + over + 'px');
          line.style.setProperty('--mqd', Math.max(2, Math.round(over / v.mqSpeed / 0.72 * 10) / 10) + 's');
          line.classList.add('mq');
        }
      });
    }
    function scheduleMeasure() {
      if (typeof requestAnimationFrame === 'function') requestAnimationFrame(function () { measure(); });
      else setTimeout(measure, 0);
    }

    function setBar(playing, pos, dur) {
      var f = nodes.fill;
      if (!f) return;
      var p = dur > 0 ? Math.min(1, pos / dur) : 0;
      f.style.transition = 'none';
      f.style.width = (p * 100) + '%';
      if (playing && dur > pos) {
        void f.offsetWidth;                       // применить стартовую ширину, потом запустить движение
        f.style.transition = 'width ' + (dur - pos) + 'ms linear';
        f.style.width = '100%';
      }
    }
    // Живые столбики: уровни от Rust (или null → вернуться к простой анимации).
    function paintLevels() {
      var v = st.c.values, on = !!(st.levels && nodes.vis && v.vReact === 'live' && st.s.status === 'playing');
      rootEl.classList.toggle('live', on);
      if (!on) return;
      var bars = nodes.vis.children, n = bars.length;
      var k = v.vSens * (v.vAuto ? st.auto.gain : 1);
      for (var i = 0; i < n; i++) bars[i].style.setProperty('--lv', String(barLevel(st.levels, i, n, k, v.vMin / 100)));
    }
    function stopTick() { if (st.tick) { clearInterval(st.tick); st.tick = 0; } }
    function showTime() {
      if (!nodes.cur) return;
      var s = st.s, pos = progressAt(s, performance.now() - st.recvAt);
      nodes.cur.textContent = fmtTime(pos);
    }

    function build() {
      var v = st.c.values, s = st.s, idleNow = s.status === 'none' || s.status === 'stopped';
      nodes = {};
      var card = el('div', 'sap-card'); nodes.card = card;
      SAW.fx.decorate(card, v);                     // слои эффектов (аврора, блик, зерно, рамка) — под содержимым карточки

      // части блока
      var cover = null;
      if (v.showCover) {
        if (s.cover || s.demo || v.cNone === 'note') {
          cover = el('div', 'sap-cover' + (s.demo && !s.cover ? ' demo' : ''));
          if (s.cover) { var img = el('img'); img.alt = ''; img.src = s.cover; cover.appendChild(img); }
          else if (!s.demo) cover.appendChild(noteSvg());
        }
      }
      var appic = null;
      if (v.showApp) {
        appic = el('div', 'sap-appic'); appic.title = s.app || '';
        if (v.iKind === 'letter' && s.app) { var l = el('span', 'ltr'); l.textContent = Array.from(s.app)[0] || '?'; appic.appendChild(l); }
        else appic.appendChild(noteSvg());
      }
      var vis = null;
      if (v.showVis) {
        vis = el('div', 'sap-vis');
        for (var i = 0; i < v.vCount; i++) {
          var b = el('i');
          b.style.setProperty('--vd', DURS[i % DURS.length] + 's');
          b.style.setProperty('--vdl', DELAYS[i % DELAYS.length] + 's');
          vis.appendChild(b);
        }
        nodes.vis = vis;
      }

      // текст
      var text = el('div', 'sap-text'); nodes.text = text;
      var title = idleNow ? v.idleText : s.title;
      function line(cls, parts) {
        var ln = el('div', 'sap-line ' + cls), inner = el('span', 'sap-mq');
        parts.forEach(function (p) {
          if (p.cls) { var sp = el('span', p.cls); sp.textContent = p.text; inner.appendChild(sp); }
          else inner.appendChild(document.createTextNode(p.text));
        });
        ln.appendChild(inner); return ln;
      }
      var showArtist = v.showArtist && !idleNow && s.artist;
      if (v.lines === 'inline' && showArtist) {
        text.appendChild(line('', [{ cls: 'sap-title', text: title }, { text: SEPS[v.aSep] }, { cls: 'sap-artist', text: s.artist }]));
      } else {
        text.appendChild(line('sap-title', [{ text: title }]));
        if (showArtist) text.appendChild(line('sap-artist', [{ text: s.artist }]));
      }
      if (v.showProg && v.pPos === 'under' && !idleNow) {
        var bar = el('div', 'sap-prog'), fill = el('i'); bar.appendChild(fill); nodes.fill = fill;
        text.appendChild(bar);
        if (v.showTime) {
          var tm = el('div', 'sap-times'), c = el('span'), d = el('span'); c.textContent = fmtTime(s.pos); d.textContent = s.dur > 0 ? fmtTime(s.dur) : '';
          tm.appendChild(c); tm.appendChild(d); text.appendChild(tm); nodes.cur = c;
        }
      }

      // порядок: слева значок → обложка → столбики → текст ← столбики ← обложка ← значок справа
      var left = [], right = [];
      if (appic) (v.iSide === 'left' ? left : right).push(appic);
      if (cover) (v.cSide === 'left' ? left : right).push(cover);
      if (vis) (v.vSide === 'left' ? left : right).push(vis);
      left.forEach(function (n) { card.appendChild(n); });
      card.appendChild(text);
      right.reverse().forEach(function (n) { card.appendChild(n); });
      if (v.showProg && v.pPos === 'bottom' && !idleNow) {
        var bar2 = el('div', 'sap-prog'), fill2 = el('i'); bar2.appendChild(fill2); nodes.fill = fill2; card.appendChild(bar2);
      }
      rootEl.replaceChildren(card);
      if (nodes.vis) nodes.vis.classList.toggle('hide', v.vPause === 'hide' && s.status !== 'playing');
      paintLevels();
    }

    // Показать / спрятать по правилам «Когда виджет виден»; запланировать следующую проверку.
    function refresh() {
      if (st.dead) return;
      clearTimeout(st.timer); st.timer = 0;
      var v = st.c.values, s = st.s, now = performance.now();
      var vis = visibility(s, v, { sinceChange: now - st.changedAt, pausedFor: s.status === 'paused' ? now - st.pausedAt : 0 });
      rootEl.classList.toggle('playing', s.status === 'playing');
      rootEl.classList.toggle('dim', vis.dim);
      paintLevels();
      if (nodes.vis) nodes.vis.classList.toggle('hide', v.vPause === 'hide' && s.status !== 'playing');
      var willShow = vis.show || !!opts.preview;   // в предпросмотре виджет виден всегда: правила «когда виден» нужны только OBS
      if (st.first && willShow) {                 // первое появление: стартуем из «спрятанного» состояния
        st.first = false;
        rootEl.classList.add('off');
        if (typeof requestAnimationFrame === 'function') requestAnimationFrame(function () { void rootEl.offsetWidth; rootEl.classList.remove('off'); });
        else rootEl.classList.remove('off');
      } else rootEl.classList.toggle('off', !willShow);
      if (vis.next !== null) st.timer = setTimeout(refresh, Math.max(50, vis.next + 20));

      // полоса и время
      var pos = progressAt(s, now - st.recvAt);
      setBar(s.status === 'playing', pos, s.dur);
      stopTick();
      if (nodes.cur && s.status === 'playing' && willShow) { showTime(); st.tick = setInterval(showTime, 1000); }
      else if (nodes.cur) showTime();
    }

    var api = {
      // Новое состояние трека от Rust (или образец).
      setState: function (raw) {
        if (st.dead) return;
        var next = sanitize(raw);
        if (raw && raw.demo === true) next.demo = true;
        var prev = st.s, now = performance.now();
        var trackChanged = next.title !== prev.title || next.artist !== prev.artist || (next.status === 'none') !== (prev.status === 'none');
        var shapeChanged = !!next.cover !== !!prev.cover || next.app !== prev.app || !!next.demo !== !!prev.demo ||
          (next.status === 'none' || next.status === 'stopped') !== (prev.status === 'none' || prev.status === 'stopped') || !st.built;
        if (trackChanged && next.status !== 'none') st.changedAt = now;
        if (next.status === 'paused' && prev.status !== 'paused') st.pausedAt = now;
        if (next.status !== 'playing') { st.levels = null; st.auto = { avg: null, gain: 1 }; st.lvAt = 0; }   // старые уровни после паузы не показываем: свежие придут от программы
        st.s = next; st.recvAt = now;
        if (trackChanged || shapeChanged || !nodes.card) {
          st.built = true;
          build();
          if (trackChanged && st.c.values.tchg === 'fade' && nodes.text && !st.first) {
            nodes.text.classList.add('swap');
          }
          scheduleMeasure();
        }
        refresh();
      },
      update: function (vals, o) {
        st.vals = vals; if (o) { opts = o; size(o); }
        applyLook(); st.built = true; build(); scheduleMeasure(); refresh();
      },
      // Уровни звука для живого визуализатора: массив чисел 0…255 или null.
      setLevels: function (b) {
        if (st.dead) return;
        st.levels = sanitizeLevels(b);
        var now = performance.now(), v = st.c.values;
        if (!st.levels) st.auto = { avg: null, gain: 1 };      // звука нет (пауза, новый трек): подстройка начинается заново
        else if (v.vAuto) {
          var mean = 0; for (var i = 0; i < st.levels.length; i++) mean += st.levels[i];
          st.auto = autoGain(st.auto, mean / st.levels.length, st.lvAt ? Math.min(1, (now - st.lvAt) / 1000) : 0, v.vTarget / 100, v.vAutoSpeed);
        }
        st.lvAt = st.levels ? now : 0;
        paintLevels();
      },
      // Нужен ли виджету звук (чтобы окно программы знало, включать ли захват).
      wantsLevels: function () { return !!(st.c.values.showVis && st.c.values.vReact === 'live'); },
      clear: function () { api.setState(null); },
      destroy: function () { st.dead = true; clearTimeout(st.timer); stopTick(); rootEl.remove(); },
      fit: function () { scheduleMeasure(); },   // для совместимости с чатом: пересчитать бегущую строку
      root: rootEl
    };
    applyLook(); size(opts);
    build(); st.built = true; refresh();
    return api;
  }

  var def = SAW.register({ id: 'player', kind: 'Плеер', name: 'Плеер', v: 1, schema: SCHEMA, presets: PRESETS, keep: KEEP, themeMap: LOOK_KEYS });
  // В редакторе виджет всегда должен быть виден и «замершим» от правил показа: иначе настроить вид нельзя.
  def.previewValues = function (v) {
    var o = Object.assign({}, v);
    o.idle = 'show'; o.pause = 'show'; o.popup = false;
    return o;
  };
  // Старые настройки плеера (до общего формата): st — стиль, cover — обложка, sz — размер текста в %, ac — название цвета.
  var OLD_STYLE = { 'Капсула': 'dark', 'Плоский': 'flat', 'Тёмный': 'black' };
  def.migrate = function (c) {
    var out = Object.assign({}, c || {});
    // сначала явные старые настройки, потом — оформление старого стиля для всего, что ещё не задано
    if (out.cover !== undefined) { if (out.showCover === undefined) out.showCover = !!out.cover; delete out.cover; }
    if (out.sz !== undefined) { if (out.scale === undefined) out.scale = out.sz; delete out.sz; }
    var names = { 'Оранжевый': '#ff7a1a', 'Фиолетовый': '#8b5cf6', 'Белый': '#f5f3f9' };
    if (names[out.ac]) out.ac = names[out.ac];
    if (out.st !== undefined) {
      var pid = OLD_STYLE[out.st];
      var p = PRESETS.filter(function (x) { return x.id === pid; })[0];
      if (p) Object.keys(p.values).forEach(function (k) { if (out[k] === undefined) out[k] = p.values[k]; });
      delete out.st;
    }
    return out;
  };
  SAW.player = { schema: SCHEMA, presets: PRESETS, keep: KEEP, compile: compile, create: create, demo: demo, css: CSS,
    sanitize: sanitize, sanitizeLevels: sanitizeLevels, barLevel: barLevel, autoGain: autoGain, visibility: visibility, progressAt: progressAt, fmtTime: fmtTime };
  if (typeof module !== 'undefined' && module.exports) module.exports = SAW.player;
})(typeof window !== 'undefined' ? window : globalThis);
