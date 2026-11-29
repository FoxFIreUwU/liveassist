/* wchat.js — виджет «Чат» на общем формате стиля (wstyle.js).
   Файл общий для окна программы (предпросмотр) и оверлея OBS: никаких вызовов Tauri и сети.
   Сообщения приходят уже разобранными (ChatMessage из Rust: parts «текст / картинка», badges, kind…)
   и строятся через createElement/textContent — чужая разметка в страницу попасть не может.

   Состав:
     SCHEMA   — все настройки (Общие / Расширенные), см. docs/WIDGET_FORMAT.md
     PRESETS  — готовые стили (по присланным образцам)
     compile  — значения → набор CSS-переменных и классов (чистая функция, есть тесты)
     accept   — фильтр сообщений (чистая функция, есть тесты)
     create   — живой виджет: push / update / clear / destroy
   В OBS размытие фона (backdrop-filter) не применяется — mode 'obs' (по умолчанию). */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW) throw new Error('wchat.js: сначала подключите wstyle.js');
  if (!SAW.fx) throw new Error('wchat.js: сначала подключите wfx.js');
  var F = SAW.F, N = F.num, C = F.color, S = F.select, B = F.bool, T = F.text, SEC = F.section;

  // ——— Схема ——————————————————————————————————————————————————————————————
  // Вся подложка блока (заливка и градиент, рамка, углы, тень, подсветка, отступы, размытие) — в «Общих», целиком.
  // Правило: одна тема — одна вкладка. Раньше цвет и градиент были в «Общих», а рамка и тень — в «Расширенных».
  var box = SAW.blocks.box('bx', { fill: '#0b0b10', fillOp: 85, r: 16, pt: 8, pr: 14, pb: 8, pl: 14 });
  var BOX_TITLES = { bxFill: 'Фон блока: заливка и градиент', bxBorder: 'Фон блока: рамка', bxCorners: 'Фон блока: углы',
    bxShadow: 'Фон блока: тень', bxInner: 'Фон блока: подсветка внутри', bxPad: 'Фон блока: отступы внутри', bxBlur: 'Фон блока: размытие' };
  // «Общие»: заливка, углы, рамка, тень, подсветка — всё, чем собирают вид блока. В «Расширенные» уходят отступы внутри
  // и размытие фона (в OBS оно не работает) — их трогают редко. Раскрыта только заливка, остальное разворачивается по клику.
  var BOX_ADV = { bxPad: 1, bxBlur: 1 };
  box.forEach(function (s) {
    s.lvl = BOX_ADV[s.id] ? 'a' : 'g'; s.title = BOX_TITLES[s.id] || s.title;
    if (s.id !== 'bxFill') s.closed = true;
  });
  var boxG = box.filter(function (s) { return s.lvl === 'g'; }), boxA = box.filter(function (s) { return s.lvl === 'a'; });
  var isInline = function (v) { return v.nameLine === 'inline'; };
  var mediaOn = function (v) { return !!v.showMedia; };

  // Значок площадки / аватар — всё про него в одном месте: показывать ли, сторона, высота, размер, цвета, рамка.
  var MEDIA = [
    SEC('g', 'media', 'Значок площадки / аватар', [
      B('showMedia', 'Показывать значок площадки', true),
      S('mSide', 'Сторона', 'auto', [['auto', 'Автоматически (как выравнивание блоков)'], ['left', 'Слева'], ['right', 'Справа']], { when: mediaOn,
        hint: 'Автоматически: блоки прижаты влево или стоят по центру — значок слева, блоки прижаты вправо — справа. В этом режиме вместе со значком зеркально меняются отступы, градиент, углы и сдвиг тени. Если выбрать сторону вручную, всё применяется как задано, без зеркала.' }),
      S('mAlign', 'По высоте блока', 'center', [['start', 'Сверху'], ['center', 'По центру'], ['end', 'Снизу']], { when: mediaOn }),
      S('mKind', 'Что показывать', 'platform', [['platform', 'Значок площадки'], ['letter', 'Первая буква ника']], { when: mediaOn }),
      N('mSize', 'Размер', 40, 12, 160, { unit: 'px', when: mediaOn }),
      S('mShape', 'Форма', 'circle', [['circle', 'Круг'], ['rounded', 'Скруглённый квадрат'], ['square', 'Квадрат']], { when: mediaOn }),
      N('mRadius', 'Скругление квадрата', 10, 0, 80, { unit: 'px', when: function (v) { return v.showMedia && v.mShape === 'rounded'; } }),
      N('mGap', 'Расстояние до текста', 12, 0, 80, { unit: 'px', when: mediaOn }),
      B('mUsePlat', 'Фон — цвет площадки', false, { when: mediaOn }),
      C('mBg', 'Цвет фона', '#ffffff', { when: function (v) { return v.showMedia && !v.mUsePlat; } }),
      N('mBgOp', 'Непрозрачность фона', 12, 0, 100, { unit: '%', when: mediaOn }),
      B('mIcPlat', 'Значок цветом площадки', false, { when: mediaOn }),
      C('mIc', 'Цвет значка / буквы', '#ffffff', { when: function (v) { return v.showMedia && !v.mIcPlat; } }),
      N('mBw', 'Рамка: толщина', 0, 0, 12, { unit: 'px', step: 0.5, when: mediaOn }),
      C('mBc', 'Рамка: цвет', '#ffffff', { when: mediaOn }),
      N('mBop', 'Рамка: непрозрачность', 20, 0, 100, { unit: '%', when: mediaOn })
    ], { closed: true })
  ];
  // Аватарка зрителя на фоне карточки сообщения (только в режиме «Каждое — отдельный блок»).
  var avOn = function (v) { return !!v.bgAvOn; };
  var AVBG = [
    SEC('g', 'avbg', 'Аватарка на фоне блока', [
      B('bgAvOn', 'Аватарка зрителя вместо фона блока', false,
        { hint: 'Работает в режиме «Каждое — отдельный блок». Аватарка берётся с площадки (YouTube — всегда; Twitch — если вы вошли через Twitch в «Подключениях»). Нет аватарки или она не загрузилась — рисуется красивая заглушка.' }),
      S('bgAvMode', 'Как показывать', 'full', [['full', 'На весь блок'], ['fade', 'Справа, с плавным переходом']], { when: avOn }),
      N('bgAvDim', 'Затемнение (чтобы читался текст)', 55, 0, 90, { unit: '%', when: avOn }),
      N('bgAvBlur', 'Размытие', 6, 0, 20, { unit: 'px', when: avOn, hint: 'Размытие чуть нагружает OBS. 0 — выключено, картинка чёткая.' }),
      S('bgAvFb', 'Если аватарки нет или она не загрузилась', 'grad', [['grad', 'Цветной градиент (свой для каждого ника)'], ['plat', 'Цвет площадки'], ['none', 'Ничего (обычный фон блока)']], { when: avOn }),
      B('bgAvLetter', 'Большая буква ника на заглушке', true, { when: function (v) { return v.bgAvOn && v.bgAvFb !== 'none'; } })
    ], { closed: true })
  ];
  // Значки ролей (стример, модератор, VIP…) — тоже целиком в одном месте.
  var bdOn = function (v) { return !!v.showBadges; };
  var emOn = function (v) { return !!v.showEmotes; };
  var BADGES = [
    SEC('g', 'badges', 'Значки ролей (модератор, VIP…)', [
      B('showBadges', 'Показывать значки ролей', true),
      S('bdPos', 'Сторона', 'auto', [['auto', 'Автоматически (как выравнивание блоков)'], ['before', 'Слева от ника'], ['after', 'Справа от ника']], { when: bdOn,
        hint: 'Автоматически: блоки прижаты влево или стоят по центру — значки слева от ника, блоки прижаты вправо — справа от ника.' }),
      S('bdStyle', 'Вид', 'image', [['image', 'Картинки (стример, модератор — как на Twitch)'], ['icon', 'Цветной значок'], ['pill', 'Подпись'], ['dot', 'Точка']], { when: bdOn,
        hint: 'Картинки есть у стримера, модератора и ведущего модератора. Остальные роли (VIP, подписчик…) в этом виде рисуются цветным значком — цвета ниже.' }),
      N('bdSize', 'Размер', 16, 6, 60, { unit: 'px', when: bdOn }),
      N('bdRadius', 'Скругление', 4, 0, 30, { unit: 'px', when: bdOn }),
      C('bcBroadcaster', 'Цвет: стример', '#ffb703', { when: bdOn }),
      C('bcModerator', 'Цвет: модератор', '#3ea6ff', { when: bdOn }),
      C('bcVip', 'Цвет: VIP', '#c084fc', { when: bdOn }),
      C('bcSub', 'Цвет: подписчик / спонсор', '#e2820a', { when: bdOn }),
      C('bcPartner', 'Цвет: подтверждённый', '#22c55e', { when: bdOn }),
      C('bcStaff', 'Цвет: сотрудник', '#ef4444', { when: bdOn })
    ], { closed: true })
  ];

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

  // Порядок «Общих» — как стример настраивает чат: сначала общий вид, текст и ник, потом фон блока (рамка, тень…),
  // значки, расположение, что показывать, особые сообщения (платные, действия модераторов, время), появление.
  // Что нужно редко — в «Расширенных». Раскрыты только главные разделы, остальные разворачиваются по клику.
  var SCHEMA = { sections: [
    // ——— ОБЩИЕ ———
    SEC('g', 'look', 'Внешний вид', [
      S('layout', 'Как выглядят сообщения', 'bubbles', [['bubbles', 'Каждое — отдельный блок'], ['panel', 'Одна общая панель'], ['plain', 'Без фона (просто текст)']]),
      N('scale', 'Масштаб всего виджета', 100, 50, 200, { unit: '%' }),
      C('ac', 'Цвет акцента', '#ff7a1a'),
      B('showEmotes', 'Смайлы картинками', true)
    ]),
    SEC('g', 'txt', 'Текст', [
      S('ff', 'Шрифт', 'sys', FONTS),
      T('ffCustom', 'Название своего шрифта', '', { max: 60, when: function (v) { return v.ff === 'custom'; }, hint: 'Шрифт должен быть установлен на этом компьютере: OBS берёт его из Windows.' }),
      S('fw', 'Толщина', '500', WEIGHTS),
      N('fs', 'Размер текста', 18, 10, 72, { unit: 'px' }),
      C('textColor', 'Цвет текста', '#ffffff')
    ]),
    SEC('g', 'nick', 'Ник', [
      S('nameLine', 'Где ник', 'stack', [['stack', 'Над текстом'], ['inline', 'В одной строке с текстом']]),
      S('nameColorMode', 'Цвет ника', 'author', [['author', 'Как в чате'], ['platform', 'По площадке'], ['accent', 'Цвет акцента'], ['fixed', 'Один цвет']]),
      C('nameColor', 'Цвет ника (один цвет)', '#ffffff', { when: function (v) { return v.nameColorMode === 'fixed'; } }),
      N('nameSize', 'Размер ника', 16, 8, 72, { unit: 'px' }),
      S('nameCase', 'Регистр ника', 'normal', CASES)
    ])
  ].concat(boxG).concat(SAW.blocks.fx({ goo: true, layerNote: 'В режиме «Общая панель» этот эффект не рисуется — только в «Отдельных блоках».' })).concat(MEDIA).concat(AVBG).concat(BADGES).concat([
    SEC('g', 'place', 'Расположение', [
      S('align', 'Выравнивание блоков', 'left', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']]),
      S('dir', 'Новые сообщения', 'bottom', [['bottom', 'Снизу'], ['top', 'Сверху']])
    ]),
    SEC('g', 'flt', 'Какие сообщения', [
      S('src', 'Площадка', 'all', [['all', 'Twitch и YouTube'], ['twitch', 'Только Twitch'], ['youtube', 'Только YouTube']]),
      N('max', 'Сколько сообщений на экране', 12, 1, 40),
      N('life', 'Убирать сообщение через (0 — не убирать)', 0, 0, 600, { unit: 'сек' }),
      B('always', 'Всегда на экране (не убирать по времени)', false, { hint: 'Сообщения не пропадают сами, даже если выше задан срок. Старые уходят только когда не хватает места (см. «Сколько сообщений на экране»).' }),
      B('bots', 'Скрывать сообщения ботов', true),
      B('hideCmd', 'Скрывать команды (начинаются с «!»)', true)
    ]),
    SEC('g', 'cont', 'Что показывать в сообщении', [
      B('showEvents', 'События (подписки, подарки, рейды, объявления)', true),
      B('showReply', 'Строка «в ответ на…»', true),
      B('showFirst', 'Метка «первое сообщение»', true),
      S('links', 'Ссылки в тексте', 'show', [['show', 'Показывать как написано'], ['short', 'Заменять на «[ссылка]»'], ['hide', 'Скрывать']]),
      B('paidTint', 'Цвет суперчата брать у YouTube', true, { hint: 'Если выключено, все платные сообщения красятся «Цветом акцента» из раздела «Платные сообщения».' })
    ], { closed: true }),
    SEC('g', 'media2', 'Эмоуты, гифки, эмодзи', [
      B('em7tv', 'Эмоуты 7TV', true, { when: emOn }),
      B('emBttv', 'Эмоуты BetterTTV', true, { when: emOn }),
      B('emFfz', 'Эмоуты FrankerFaceZ', true, { when: emOn, hint: 'Выключенный источник просто не рисуется: слово остаётся текстом или берётся эмоут из следующего источника.' }),
      B('showGifs', 'Гифки из чата Twitch', true, { hint: 'Гифки, которые зрители отправляют через «GIF-клавиатуру» Twitch. Выключено — вместо картинки остаётся подпись.' }),
      B('gifAnim', 'Анимация гифок и эмоутов', true),
      B('loadAnim', 'Анимация загрузки картинок', true, { hint: 'Пока гифка или эмоут ещё грузится, на её месте мерцает заглушка. Если картинка уже была загружена раньше и появилась сразу, заглушки нет.' }),
      N('gifMax', 'Сколько анимаций одновременно (старые замирают)', 20, 1, 100, { when: function (v) { return v.gifAnim; } }),
      B('bigEmoji', 'Увеличивать сообщения только из эмодзи', true),
      N('bigEmojiK', 'Во сколько раз крупнее', 2, 1, 4, { step: 0.1, when: function (v) { return v.bigEmoji; } })
    ], { closed: true }),
    SEC('g', 'paid', 'Платные сообщения (суперчат, новые участники)', [
      B('paidOn', 'Выделять', true),
      S('paidMode', 'Как выделять', 'style', [['style', 'В стиле блока + акцент (рамка, свечение, блик)'], ['fill', 'Сплошной цвет фона']], { when: function (v) { return v.paidOn; } }),
      C('paidFill', 'Цвет акцента / фона', '#ffb703', { when: function (v) { return v.paidOn; },
        hint: 'В режиме «в стиле блока» — цвет рамки, свечения и «таблетки» с суммой. В режиме «сплошной цвет» — заливка всего блока.' }),
      N('paidOp', 'Непрозрачность фона', 95, 0, 100, { unit: '%', when: function (v) { return v.paidOn && v.paidMode === 'fill'; } }),
      C('paidText', 'Цвет текста (на сумме / на сплошном фоне)', '#1a1200', { when: function (v) { return v.paidOn; } }),
      B('paidGlow', 'Свечение вокруг', true, { when: function (v) { return v.paidOn && v.paidMode === 'style'; } }),
      B('paidSheen', 'Бегущий блик', true, { when: function (v) { return v.paidOn && v.paidMode === 'style'; } })
    ], { closed: true }),
    SEC('g', 'sys', 'Действия модераторов', [
      B('showSys', 'Показывать (бан, таймаут…)', false),
      C('sysColor', 'Цвет', '#a0a0b0', { when: function (v) { return v.showSys; } }),
      N('sysSize', 'Размер', 14, 6, 40, { unit: 'px', when: function (v) { return v.showSys; } }),
      B('sysItalic', 'Курсив', true, { when: function (v) { return v.showSys; } })
    ], { closed: true }),
    SEC('g', 'time', 'Время сообщения', [
      B('showTime', 'Показывать время', false),
      S('tmFmt', 'Формат', '24', [['24', '14:36'], ['12', '2:36 PM']], { when: function (v) { return v.showTime; } }),
      N('tmSize', 'Размер', 13, 6, 40, { unit: 'px', when: function (v) { return v.showTime; } }),
      C('tmColor', 'Цвет', '#9aa0b4', { when: function (v) { return v.showTime; } })
    ], { closed: true }),
    SEC('g', 'anim', 'Появление', [
      S('an', 'Анимация', 'up', [['up', 'Снизу'], ['down', 'Сверху'], ['left', 'Слева'], ['right', 'Справа'], ['scale', 'Увеличение'], ['fade', 'Плавно'],
        ['pop', 'Всплытие с отскоком'], ['flip', 'Переворот'], ['wipe', 'Раскрытие слева направо'], ['skew', 'Выезд с наклоном'],
        ['drop', 'Падение'], ['stamp', 'Штамп'], ['blur', 'Из размытия'], ['tilt', 'Подъём с поворотом'], ['none', 'Без анимации']]),
      N('adur', 'Длительность', 250, 0, 2000, { unit: 'мс', step: 10 })
    ], { closed: true })
  ]).concat([
    // ——— РАСШИРЕННЫЕ ———
    SEC('a', 'pos', 'Положение и размеры', [
      S('anchor', 'Где держатся сообщения', 'bottom', [['top', 'Вверху виджета'], ['center', 'По центру'], ['bottom', 'Внизу виджета']]),
      N('maxW', 'Максимальная ширина блока (0 — вся ширина)', 0, 0, 2400, { unit: 'px' }),
      N('minW', 'Минимальная ширина блока', 0, 0, 2400, { unit: 'px' }),
      N('gap', 'Расстояние между сообщениями', 8, 0, 120, { unit: 'px' }),
      S('textAlign', 'Выравнивание текста внутри блока', 'left', [['left', 'Слева'], ['center', 'По центру'], ['right', 'Справа']]),
      N('outT', 'Отступ от края виджета: сверху', 0, 0, 400, { unit: 'px' }),
      N('outR', 'Отступ от края виджета: справа', 0, 0, 400, { unit: 'px' }),
      N('outB', 'Отступ от края виджета: снизу', 0, 0, 400, { unit: 'px' }),
      N('outL', 'Отступ от края виджета: слева', 0, 0, 400, { unit: 'px' })
    ])
  ]).concat(boxA).concat([
    SEC('a', 'text', 'Текст: интервалы, тень, обводка', [
      N('lh', 'Высота строки', 1.3, 0.8, 2.5, { step: 0.05 }),
      N('ls', 'Расстояние между буквами', 0, -3, 12, { unit: 'px', step: 0.1 }),
      N('ws', 'Расстояние между словами', 0, -5, 30, { unit: 'px', step: 0.5 }),
      S('tcase', 'Регистр', 'normal', CASES),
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
    SEC('a', 'name', 'Ник: толщина, интервалы', [
      S('nameWeight', 'Толщина', '700', WEIGHTS),
      N('nameLs', 'Расстояние между буквами', 0, -2, 12, { unit: 'px', step: 0.1 }),
      S('nameSep', 'Разделитель после ника', 'none', [['none', 'Нет'], ['colon', ':'], ['dash', '—'], ['arrow', '›']], { when: isInline })
    ]),
    SEC('a', 'anim2', 'Анимация подробно', [
      S('aease', 'Характер движения', 'out', [['out', 'Плавное замедление'], ['linear', 'Равномерно'], ['inout', 'Разгон и торможение'], ['spring', 'С отскоком']]),
      N('adist', 'Расстояние сдвига', 16, 0, 300, { unit: 'px' }),
      N('aout', 'Исчезновение', 300, 0, 3000, { unit: 'мс', step: 10 }),
      S('aoutT', 'Как исчезает', 'fade', [['fade', 'Растворяется'], ['shrink', 'Уменьшается'], ['up', 'Уплывает вверх'], ['slide', 'Уезжает в сторону']]),
      S('ain', 'Внутри блока', 'none', [['none', 'Всё сразу'], ['cascade', 'По очереди: значок, ник, текст']]),
      B('aflow', 'Плавно сдвигать остальные сообщения', true)
    ]),
    SEC('a', 'flt2', 'Фильтры подробно', [
      T('botNames', 'Имена ботов (через запятую)', 'nightbot, streamelements, streamlabs, moobot, fossabot, wizebot', { max: 600, multi: true }),
      T('blockNames', 'Скрывать этих людей (через запятую)', '', { max: 600, multi: true })
    ])
  ]) };

  // Эти настройки НЕ сбрасываются при выборе готового стиля (это поведение, а не оформление).
  var KEEP = ['scale', 'max', 'life', 'always', 'bots', 'hideCmd', 'showSys', 'src', 'botNames', 'blockNames', 'bgAvOn', 'bgAvFb',
    'showEvents', 'showReply', 'showFirst', 'links', 'paidTint', 'em7tv', 'emBttv', 'emFfz', 'showGifs', 'gifAnim', 'loadAnim', 'gifMax', 'bigEmoji', 'bigEmojiK'];

  // Основа готовых стилей из библиотеки образов (wfx.js, wlooks.js): отдельные блоки с нужными отступами и расстоянием.
  // Цвет текста образа — textColor, второй цвет — ник (тогда ник одного цвета, а не цвета автора).
  var LOOK_KEYS = { tcol: 'textColor', tcol2: 'nameColor' };
  function chatBase(l) {
    return { layout: 'bubbles', gap: 10, fs: 19, fw: '600', bxPt: 9, bxPr: 18, bxPb: 9, bxPl: 16,
      nameColorMode: l.values.tcol2 ? 'fixed' : 'accent', nameSize: 15, nameWeight: '800', showMedia: false, mSide: 'auto', mAlign: 'center', bdPos: 'auto' };
  }

  // ——— Готовые стили (по присланным образцам) ————————————————————————————
  var PRESETS = [
    { id: 'bubbles', name: 'Тёмные пузыри', values: {
      layout: 'bubbles', fs: 20, fw: '600', nameColorMode: 'fixed', nameColor: '#ffffff', nameSize: 15, nameWeight: '800', nameCase: 'upper', nameLs: 0.4,
      bxFill: '#000000', bxFillOp: 90, bxR: 20, bxPt: 9, bxPr: 16, bxPb: 11, bxPl: 16, gap: 12, align: 'left', nameLine: 'stack',
      bdSize: 15, bdRadius: 4, showMedia: false, lh: 1.25, mSide: 'auto', mAlign: 'center', bdPos: 'auto' } },
    { id: 'glass', name: 'Стеклянная капсула', values: {
      layout: 'bubbles', fs: 15, fw: '500', textColor: '#c9c9d6', nameColorMode: 'fixed', nameColor: '#ffffff', nameSize: 18, nameWeight: '700',
      bxFill: '#12121c', bxFillOp: 58, bxR: 36, bxBw: 1, bxBc: '#ffffff', bxBop: 30, bxPt: 10, bxPr: 26, bxPb: 10, bxPl: 10,
      bxShOn: true, bxShY: 8, bxShBlur: 26, bxShOp: 40, bxInOn: true, bxInOp: 14, bxInY: 1, gap: 10,
      showMedia: true, mSize: 46, mShape: 'circle', mBg: '#05050a', mBgOp: 85, mBw: 1, mBop: 16, mGap: 14, mIcPlat: false, showBadges: false, lh: 1.25, mSide: 'auto', mAlign: 'center', bdPos: 'auto' } },
    { id: 'music', name: 'Градиентная капсула', values: {
      layout: 'bubbles', fs: 12, fw: '600', tcase: 'upper', ls: 0.6, textColor: '#b4c2f0', nameColorMode: 'fixed', nameColor: '#ffffff', nameSize: 17, nameWeight: '800', nameCase: 'upper', nameLs: 0.5,
      bxFillType: 'gradient', bxFill: '#0a1a4a', bxFill2: '#2563eb', bxAngle: 270, bxFillOp: 100, bxR: 40, bxPt: 10, bxPr: 26, bxPb: 10, bxPl: 10,
      bxShOn: true, bxShY: 6, bxShBlur: 22, bxShColor: '#1d4ed8', bxShOp: 35, gap: 10,
      showMedia: true, mSize: 46, mShape: 'circle', mBg: '#000000', mBgOp: 100, mIcPlat: true, mGap: 20, showBadges: false, lh: 1.2, mSide: 'auto', mAlign: 'center', bdPos: 'auto' } },
    { id: 'card', name: 'Карточка', values: {
      layout: 'bubbles', fs: 19, fw: '800', nameColorMode: 'fixed', nameColor: '#d9cff0', nameSize: 12, nameWeight: '600', nameCase: 'upper', nameLs: 1.3,
      bxFill: '#7352a8', bxFillOp: 80, bxR: 24, bxPt: 16, bxPr: 28, bxPb: 16, bxPl: 16, gap: 12,
      bxInOn: true, bxInOp: 10, showMedia: true, mSize: 54, mShape: 'circle', mBg: '#ffffff', mBgOp: 14, mGap: 16, mIcPlat: false, showBadges: false, lh: 1.25, mSide: 'auto', mAlign: 'center', bdPos: 'auto' } },
    { id: 'classic', name: 'Классика без фона', values: {
      layout: 'plain', fs: 20, fw: '600', nameLine: 'inline', nameSep: 'colon', nameSize: 20, nameWeight: '800', nameColorMode: 'author',
      tShOn: true, tShY: 1, tShBlur: 3, tShOp: 90, gap: 5, showMedia: false, bxPt: 0, bxPr: 0, bxPb: 0, bxPl: 0, bdSize: 17, lh: 1.25, mSide: 'auto', mAlign: 'center', bdPos: 'auto' } },
    // ——— Библиотека образов (wfx.js, wlooks.js): те же образы можно включить сразу на все виджеты через «Общий стиль» ———
  ].concat(SAW.fx.lookPresets('chat', LOOK_KEYS, chatBase));

  // ——— Расчёт стиля (чистая функция) ———————————————————————————————————————
  var PLATFORMS = { twitch: { name: 'Twitch', color: '#9146ff' }, youtube: { name: 'YouTube', color: '#ff4e45' } };
  var CASE = { normal: 'none', upper: 'uppercase', lower: 'lowercase' };
  var ALIGN = { left: 'flex-start', center: 'center', right: 'flex-end' };
  var VALIGN = { start: 'flex-start', center: 'center', end: 'flex-end' };
  var ANCHOR = { top: 'flex-start', center: 'center', bottom: 'flex-end' };
  var EASE = { out: 'cubic-bezier(.16,1,.3,1)', linear: 'linear', inout: 'ease-in-out', spring: 'cubic-bezier(.34,1.56,.64,1)' };
  var ANIM = { up: 'sachat-up', down: 'sachat-down', left: 'sachat-left', right: 'sachat-right', scale: 'sachat-scale', fade: 'sachat-fade',
              pop: 'sachat-pop', flip: 'sachat-flip', wipe: 'sachat-wipe', skew: 'sachat-skew', drop: 'sachat-drop', stamp: 'sachat-stamp',
              blur: 'sachat-blur', tilt: 'sachat-tilt', none: 'none' };
  var AORIGIN = { flip: '50% 100%', tilt: '0% 100%', stamp: '50% 50%', pop: '50% 100%', skew: '0% 50%' };
  var SEPS = { none: '', colon: ':', dash: '—', arrow: '›' };

  function compile(raw, opts) {
    var v = SAW.clean(SCHEMA, raw);
    var app = !!(opts && opts.mode === 'app');
    var k = v.scale / 100;
    function px(n) { return (Math.round(n * k * 100) / 100) + 'px'; }
    var rgba = SAW.rgba;
    var vars = {}, name;

    // Сторона значка площадки: «авто» — справа, только если блоки прижаты вправо. В авто-режиме оформление зеркалится
    // вместе со значком (за основу взят значок слева), чтобы справа получалось то же самое, а не «кривое».
    var side = v.mSide === 'auto' ? (v.align === 'right' ? 'right' : 'left') : v.mSide;
    v.mSideR = side;
    // Значки ролей (модератор, VIP…): «авто» — справа от ника, только если блоки прижаты вправо.
    v.bdPosR = v.bdPos === 'auto' ? (v.align === 'right' ? 'after' : 'before') : v.bdPos;
    var flip = v.mSide === 'auto' && side === 'right' && v.showMedia && v.layout === 'bubbles';

    var fam = v.ff === 'custom' && SAW.fontName(v.ffCustom) ? '"' + SAW.fontName(v.ffCustom) + '",' + STACKS.sys : (STACKS[v.ff] || STACKS.sys);
    vars['--fs'] = px(v.fs); vars['--tc'] = v.textColor; vars['--ac'] = v.ac; vars['--ff'] = fam;
    vars['--fw'] = v.fw; vars['--lh'] = String(v.lh); vars['--ls'] = px(v.ls); vars['--ws'] = px(v.ws);
    vars['--fst'] = v.italic ? 'italic' : 'normal'; vars['--tt'] = CASE[v.tcase]; vars['--ta'] = v.textAlign;
    vars['--tsh'] = v.tShOn ? px(v.tShX) + ' ' + px(v.tShY) + ' ' + px(v.tShBlur) + ' ' + rgba(v.tShColor, v.tShOp) : 'none';
    vars['--tsw'] = px(v.otW); vars['--tsc'] = v.otColor;

    vars['--anchor'] = ANCHOR[v.anchor]; vars['--align'] = ALIGN[v.align];
    vars['--gap'] = px(v.gap);
    vars['--maxw'] = v.maxW > 0 ? px(v.maxW) : '100%'; vars['--minw'] = px(v.minW);
    vars['--pw'] = v.maxW > 0 ? px(v.maxW) : '100%';
    vars['--out'] = px(v.outT) + ' ' + px(v.outR) + ' ' + px(v.outB) + ' ' + px(v.outL);
    vars['--hgap'] = px(6);

    // подложка
    var bg = 'transparent';
    if (v.bxFillType === 'solid') bg = rgba(v.bxFill, v.bxFillOp);
    else if (v.bxFillType === 'gradient') bg = 'linear-gradient(' + (flip ? (360 - v.bxAngle) % 360 : v.bxAngle) + 'deg,' + rgba(v.bxFill, v.bxFillOp) + ',' + rgba(v.bxFill2, v.bxFillOp) + ')';
    vars['--bg'] = bg;
    vars['--bd'] = v.bxBw > 0 ? px(v.bxBw) + ' ' + v.bxBs + ' ' + rgba(v.bxBc, v.bxBop) : 'none';
    vars['--rad'] = v.bxREach ? (flip ? px(v.bxRtr) + ' ' + px(v.bxRtl) + ' ' + px(v.bxRbl) + ' ' + px(v.bxRbr) : px(v.bxRtl) + ' ' + px(v.bxRtr) + ' ' + px(v.bxRbr) + ' ' + px(v.bxRbl)) : px(v.bxR);
    var sh = [];
    if (v.bxShOn) sh.push(px(flip ? -v.bxShX : v.bxShX) + ' ' + px(v.bxShY) + ' ' + px(v.bxShBlur) + ' ' + px(v.bxShSpread) + ' ' + rgba(v.bxShColor, v.bxShOp));
    if (v.bxInOn) sh.push('inset 0 ' + px(v.bxInY) + ' ' + px(v.bxInBlur) + ' ' + px(v.bxInSpread) + ' ' + rgba(v.bxInColor, v.bxInOp));
    vars['--shadow'] = sh.length ? sh.join(',') : 'none';
    vars['--pad'] = flip ? px(v.bxPt) + ' ' + px(v.bxPl) + ' ' + px(v.bxPb) + ' ' + px(v.bxPr) : px(v.bxPt) + ' ' + px(v.bxPr) + ' ' + px(v.bxPb) + ' ' + px(v.bxPl);
    vars['--blur'] = app && v.bxBlur > 0 ? 'blur(' + px(v.bxBlur) + ')' : 'none';
    var fxCls = SAW.fx.merge(v, px, vars);        // общие эффекты (wfx.js): свечение, жидкая форма, слои, слияние капель

    // ник, значки, время
    vars['--nfs'] = px(v.nameSize); vars['--nfw'] = v.nameWeight; vars['--ntt'] = CASE[v.nameCase]; vars['--nls'] = px(v.nameLs);
    vars['--bs'] = px(v.bdSize); vars['--br'] = px(v.bdRadius);
    vars['--tmc'] = v.tmColor; vars['--tmfs'] = px(v.tmSize);

    // аватар / значок площадки
    vars['--ms'] = px(v.mSize); vars['--mgap'] = px(v.mGap); vars['--mal'] = VALIGN[v.mAlign];
    vars['--mr'] = v.mShape === 'circle' ? '50%' : v.mShape === 'rounded' ? px(v.mRadius) : '0';
    vars['--mbg'] = rgba(v.mBg, v.mBgOp);
    vars['--mbd'] = v.mBw > 0 ? px(v.mBw) + ' solid ' + rgba(v.mBc, v.mBop) : 'none';
    vars['--mic'] = v.mIc;

    // аватарка на фоне блока: затемнение, размытие (blur на самой картинке, не backdrop-filter) и запас масштаба под размытые края
    var avOnNow = !!v.bgAvOn && v.layout === 'bubbles';
    vars['--avdim'] = rgba('#000000', v.bgAvDim);
    vars['--avf'] = v.bgAvBlur > 0 ? 'blur(' + px(v.bgAvBlur) + ')' : 'none';
    vars['--avsc'] = v.bgAvBlur > 0 ? '1.14' : '1';

    // платные и системные
    vars['--pdbg'] = rgba(v.paidFill, v.paidOp); vars['--pdtc'] = v.paidText;
    vars['--pdsoft'] = rgba(v.paidFill, 24); vars['--pdline'] = rgba(v.paidFill, 90); vars['--pdfill'] = v.paidFill;
    // --pdsh (тень стиля + свечение акцента) считается ниже, после SAW.fx.merge: он дописывает свечение эффектов в --shadow
    vars['--sysc'] = v.sysColor; vars['--sysfs'] = px(v.sysSize); vars['--sysfst'] = v.sysItalic ? 'italic' : 'normal';

    // анимация
    vars['--aname'] = ANIM[v.an]; vars['--adur'] = v.adur + 'ms'; vars['--aease'] = EASE[v.aease];
    vars['--adist'] = px(v.adist); vars['--aout'] = v.aout + 'ms';
    vars['--aorg'] = AORIGIN[v.an] || '50% 100%';

    var psh = vars['--shadow'] && vars['--shadow'] !== 'none' ? [vars['--shadow']] : [];
    if (v.paidGlow) psh.push('0 0 ' + px(16) + ' ' + rgba(v.paidFill, 45));
    vars['--pdsh'] = psh.length ? psh.join(',') : 'none';

    var classes = ['is-' + v.layout, 'name-' + v.nameLine, 'dir-' + v.dir];
    if (v.paidOn) classes.push('paid-on', v.paidMode === 'fill' ? 'paid-fill' : 'paid-style');
    if (v.paidOn && v.paidMode === 'style' && v.paidSheen) classes.push('paid-sheen');
    if (avOnNow) classes.push('av-on', 'av-' + v.bgAvMode);
    classes.push('out-' + v.aoutT);
    if (v.ain === 'cascade' && v.an !== 'none') classes.push('in-casc');
    classes = classes.concat(fxCls);
    return { values: v, vars: vars, classes: classes };
  }

  // ——— Фильтр сообщений (чистая функция) ——————————————————————————————————
  function nameList(s) {
    return String(s || '').split(/[,;\n]+/).map(function (x) { return x.trim().toLowerCase(); }).filter(Boolean);
  }
  function plainText(m) { return (m.parts || []).map(function (p) { return p.text; }).join(''); }
  function accept(m, v) {
    if (!m || !Array.isArray(m.parts)) return false;
    if (m.kind === 'system') return !!v.showSys && (v.src === 'all' || v.src === m.platform);
    if (v.src !== 'all' && v.src !== m.platform) return false;
    if (m.kind === 'event' && v.showEvents === false) return false;
    var a = String(m.author || '').toLowerCase();
    if (v.bots && nameList(v.botNames).indexOf(a) >= 0) return false;
    if (nameList(v.blockNames).indexOf(a) >= 0) return false;
    var special = m.kind === 'superchat' || m.kind === 'member' || m.kind === 'event' || !!m.event;
    if (v.hideCmd && !special && /^\s*!/.test(plainText(m))) return false;
    return true;
  }

  // ——— Стили страницы ———————————————————————————————————————————————————————
  var CSS = [
    '.sachat{position:relative;width:100%;height:100%;box-sizing:border-box;overflow:visible;display:flex;flex-direction:column;justify-content:var(--anchor);padding:var(--out);color:var(--tc);font-family:var(--ff);font-size:var(--fs);font-weight:var(--fw);font-style:var(--fst);line-height:var(--lh);letter-spacing:var(--ls);word-spacing:var(--ws);text-align:var(--ta);text-shadow:var(--tsh);-webkit-text-stroke:var(--tsw) var(--tsc);paint-order:stroke fill}',
    '.sachat *{box-sizing:border-box}',
    '.sachat-list{display:flex;flex-direction:column;gap:var(--gap);min-height:0;max-height:100%;overflow:visible;align-items:var(--align);width:100%}',
    '.sachat.dir-bottom .sachat-list{justify-content:flex-end}.sachat.dir-top .sachat-list{justify-content:flex-start}',
    '.sachat-msg{display:flex;align-items:var(--mal);gap:var(--mgap);flex:0 0 auto;width:fit-content;max-width:var(--maxw);min-width:var(--minw)}',
    '.sachat.is-bubbles .sachat-msg.k-chat,.sachat.is-bubbles .sachat-msg.k-paid{background:var(--bg);border:var(--bd);border-radius:var(--rad);box-shadow:var(--shadow);padding:var(--pad);-webkit-backdrop-filter:var(--blur);backdrop-filter:var(--blur)}',
    '.sachat.is-panel .sachat-list{align-self:var(--align);width:var(--pw);background:var(--bg);border:var(--bd);border-radius:var(--rad);box-shadow:var(--shadow);padding:var(--pad);-webkit-backdrop-filter:var(--blur);backdrop-filter:var(--blur)}',
    '.sachat.is-panel .sachat-msg{width:100%;max-width:none;min-width:0}',
    '.sachat.is-plain .sachat-msg{padding:0}',
    '.sachat.paid-fill .sachat-msg.k-paid{background:var(--pdbg);color:var(--pdtc);border-radius:var(--rad);padding:var(--pad)}',
    // «в стиле блока»: фон, углы и эффекты стиля остаются; сверху — тёплый оттенок, кольцо цвета акцента, свечение и блик
    '.sachat.paid-style .sachat-msg.k-paid{position:relative;background:linear-gradient(120deg,var(--pdsoft),rgba(0,0,0,0) 70%),var(--bg);box-shadow:var(--pdsh)}',
    '.sachat.paid-style .sachat-msg.k-paid:before{content:\"\";position:absolute;left:0;top:0;right:0;bottom:0;border-radius:inherit;box-shadow:inset 0 0 0 1.5px var(--pdline);pointer-events:none}',
    '.sachat.paid-sheen .sachat-msg.k-paid:after{content:\"\";position:absolute;left:0;top:0;right:0;bottom:0;border-radius:inherit;pointer-events:none;' +
      'background:linear-gradient(105deg,rgba(255,255,255,0) 38%,rgba(255,255,255,.05) 44%,rgba(255,255,255,.17) 50%,rgba(255,255,255,.05) 56%,rgba(255,255,255,0) 62%) 0 0/300% 100% no-repeat;animation:sachat-shine 7s cubic-bezier(.45,0,.25,1) infinite}',
    '@keyframes sachat-shine{0%{background-position:100% 0}30%,100%{background-position:-100% 0}}',
    '.sachat.paid-style .sachat-amt{background:var(--pdfill);color:var(--pdtc);border-radius:99px;padding:.02em .65em;box-shadow:0 1px 4px rgba(0,0,0,.3)}',
    '.sachat.is-panel.paid-on .sachat-msg.k-paid,.sachat.is-plain.paid-on .sachat-msg.k-paid{border-radius:calc(var(--rad))}',
    '.sachat-body{min-width:0;flex:1 1 auto;overflow-wrap:anywhere}',
    '.sachat-head{display:flex;flex-wrap:wrap;align-items:center}',
    '.sachat-head>*{margin-right:var(--hgap)}.sachat-head>*:last-child{margin-right:0}',
    '.sachat.name-inline .sachat-head,.sachat.name-inline .sachat-text{display:inline}',
    '.sachat.name-inline .sachat-head>*{display:inline-flex;vertical-align:middle}',
    '.sachat.name-inline .sachat-head>.sachat-name{display:inline;vertical-align:baseline}',
    '.sachat-name{font-size:var(--nfs);font-weight:var(--nfw);text-transform:var(--ntt);letter-spacing:var(--nls);line-height:1.2}',
    '.sachat-text{text-transform:var(--tt)}',
    '.sachat-emote{height:1.5em;width:auto;vertical-align:middle}',
    '.sachat-emote.big{height:4.2em}',
    '.sachat-ld{color:transparent;border-radius:.3em;background:linear-gradient(90deg,rgba(255,255,255,.08) 25%,rgba(255,255,255,.24) 50%,rgba(255,255,255,.08) 75%);background-size:200% 100%;animation:sachat-sh 1.1s linear infinite}',
    '.sachat-emote.sachat-ld{min-width:1.5em}.sachat-emote.big.sachat-ld{min-width:4.2em}.sachat-sticker.sachat-ld{min-width:5em}.sachat-gif.sachat-ld{min-width:7em;min-height:5em}',
    '@keyframes sachat-sh{to{background-position:-200% 0}}',
    '.sachat-gif{display:block;max-height:7em;max-width:100%;width:auto;border-radius:.4em;margin-top:.2em}',
    '.sachat-sticker{height:5em;width:auto;vertical-align:middle}',
    '.sachat-cheer{display:inline-flex;align-items:center;gap:.12em;vertical-align:middle;white-space:nowrap}.sachat-cheer-n{font-weight:800}',
    '.sachat-mention{font-weight:700;color:var(--ac)}.sachat-link{text-decoration:underline;opacity:.85}',
    '.sachat-clip{display:inline-flex;align-items:center;gap:.55em;vertical-align:middle;max-width:100%;padding:.3em .8em .3em .35em;border-radius:.7em;background:linear-gradient(135deg,#9146ff,#5b2bd6);color:#fff;text-shadow:none;-webkit-text-stroke:0;box-shadow:0 2px 10px rgba(145,70,255,.45),inset 0 0 0 1px rgba(255,255,255,.22);line-height:1.15}',
    '.sachat-clip-pl{flex:0 0 auto;width:1.9em;height:1.9em;border-radius:.5em;background:rgba(0,0,0,.32);position:relative}',
    '.sachat-clip-pl:after{content:\"\";position:absolute;left:50%;top:50%;margin:-.38em 0 0 -.2em;border-style:solid;border-width:.38em 0 .38em .62em;border-color:transparent transparent transparent #fff}',
    '.sachat-clip-tx{display:flex;flex-direction:column;min-width:0}.sachat-clip-t{font-size:.62em;font-weight:800;text-transform:uppercase;letter-spacing:.08em;opacity:.8}',
    '.sachat-clip-n{font-weight:800;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}',
    '.sachat-msg.k-fox{--fx1:#ff7a1a;--fx2:#ffd166}',
    '.sachat-msg.k-fox .sachat-name{background:linear-gradient(100deg,var(--fx1),var(--fx2),#ff4d6d,var(--fx2),var(--fx1));background-size:250% 100%;-webkit-background-clip:text;background-clip:text;-webkit-text-fill-color:transparent;color:transparent!important;text-shadow:none;-webkit-text-stroke:0;filter:drop-shadow(0 0 .35em rgba(255,122,26,.65));animation:sachat-fox 5s linear infinite}',
    '@keyframes sachat-fox{to{background-position:-250% 0}}',
    '.sachat.is-bubbles .sachat-msg.k-fox.k-chat{box-shadow:var(--shadow),inset 0 0 36px rgba(255,122,26,.2),0 0 0 1.5px rgba(255,150,40,.85),0 0 16px rgba(255,122,26,.45)}',
    '.sachat.is-panel .sachat-msg.k-fox,.sachat.is-plain .sachat-msg.k-fox{background:linear-gradient(90deg,rgba(255,122,26,.26),rgba(255,122,26,0) 75%);box-shadow:inset 3px 0 0 #ff8a1f;padding-left:.6em;border-radius:.3em}',
    '.sachat-msg.k-fox .sachat-text{text-shadow:0 0 .6em rgba(255,150,40,.35)}',
    '.sachat-text.act{font-style:italic}',
    '.sachat-text.big-only{font-size:calc(1em * var(--bek,2));line-height:1.15}',
    '.sachat-reply{font-size:.78em;opacity:.7;font-weight:500;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:100%;margin-bottom:2px}',
    '.sachat-flag{flex:0 0 auto;white-space:nowrap;overflow-wrap:normal;font-size:.62em;font-weight:800;text-transform:uppercase;letter-spacing:.06em;padding:.15em .55em;border-radius:99px;background:var(--ac);color:#111;text-shadow:none;-webkit-text-stroke:0}',
    '.sachat-ev{display:flex;flex-wrap:wrap;align-items:baseline;gap:.1em .5em;margin-bottom:2px}',
    '.sachat-evt{font-size:.68em;font-weight:800;text-transform:uppercase;letter-spacing:.06em;padding:.12em .6em;border-radius:99px;background:var(--evc,var(--ac));color:var(--evtc,#111);text-shadow:none;-webkit-text-stroke:0}',
    '.sachat.is-bubbles .sachat-msg.k-hl.k-chat{box-shadow:0 0 0 2px var(--ac)}',
    '.sachat-time{white-space:nowrap;flex:0 0 auto;color:var(--tmc);font-size:var(--tmfs);font-weight:500;text-shadow:none}',
    '.sachat-amt{white-space:nowrap;flex:0 0 auto;font-weight:800;padding:0 .4em;border-radius:.4em;background:rgba(0,0,0,.22)}',
    '.sachat-bd{display:inline-flex;align-items:center;justify-content:center;flex:0 0 auto;color:#fff;text-shadow:none;-webkit-text-stroke:0}',
    '.sachat-bd.image{width:var(--bs);height:var(--bs);border-radius:var(--br);display:block;object-fit:cover}',
    '.sachat-bd.icon{width:var(--bs);height:var(--bs);border-radius:var(--br)}',
    '.sachat-bd.icon svg{width:68%;height:68%;fill:currentColor}',
    '.sachat-bd.pill{height:calc(var(--bs)*1.1);padding:0 .55em;border-radius:var(--br);font-size:calc(var(--bs)*.68);font-weight:700;line-height:1;text-transform:none;letter-spacing:0}',
    '.sachat-bd.dot{width:calc(var(--bs)*.62);height:calc(var(--bs)*.62);border-radius:50%}',
    '.sachat-media{flex:0 0 auto;width:var(--ms);height:var(--ms);border-radius:var(--mr);background:var(--mbg);border:var(--mbd);display:grid;place-items:center;overflow:hidden;color:var(--mic);text-shadow:none;-webkit-text-stroke:0}',
    '.sachat-media svg{width:56%;height:56%;fill:currentColor}',
    '.sachat-media .ltr{font-weight:800;font-size:calc(var(--ms)*.46);line-height:1;text-transform:uppercase}',
    // аватарка на фоне карточки: слой под содержимым (z-index:-1), заглушка лежит под картинкой всегда, картинка плавно проявляется
    '.sachat-msg.has-av{position:relative;isolation:isolate}',
    '.sachat-av{position:absolute;left:0;top:0;right:0;bottom:0;border-radius:inherit;overflow:hidden;pointer-events:none;z-index:-1;text-shadow:none;-webkit-text-stroke:0}',
    '.sachat-av-pic{position:absolute;left:0;top:0;right:0;bottom:0}',
    '.sachat.av-fade .sachat-av-pic{left:38%;-webkit-mask-image:linear-gradient(90deg,rgba(0,0,0,0),#000 72%);mask-image:linear-gradient(90deg,rgba(0,0,0,0),#000 72%)}',
    '.sachat-av-ph{position:absolute;left:0;top:0;right:0;bottom:0;background:var(--avbg1)}',
    '.sachat-av-ph .ltr{position:absolute;right:.12em;bottom:-.14em;font-size:4.4em;font-weight:900;line-height:1;color:#fff;opacity:.14;text-transform:uppercase;font-style:normal;letter-spacing:0}',
    '.sachat-av-img{position:absolute;left:0;top:0;width:100%;height:100%;object-fit:cover;object-position:50% 28%;opacity:0;transition:opacity .4s ease;filter:var(--avf);transform:scale(var(--avsc))}',
    '.sachat-av.is-ok .sachat-av-img{opacity:1}',
    '.sachat-av.is-fast .sachat-av-img{transition:none}',
    '.sachat-av-dim{position:absolute;left:0;top:0;right:0;bottom:0;background:var(--avdim)}',
    '.sachat-msg.k-sys{display:block;width:100%;max-width:var(--maxw);padding:2px 4px;color:var(--sysc);font-size:var(--sysfs);font-style:var(--sysfst);background:none;border:0;box-shadow:none}',
    '.sachat-list{position:relative;z-index:1}',
    // слитая форма (эффект «слияние капель»): под списком лежит его «призрак» — те же блоки без текста, на который накладывается SVG-фильтр
    '.sachat-gooroot{position:absolute;left:0;top:0;width:100%;height:100%;box-sizing:border-box;display:flex;flex-direction:column;justify-content:var(--anchor);padding:var(--out);pointer-events:none;z-index:0;filter:var(--fx-goo-f,none);opacity:var(--fx-goo-op,1)}',
    '.sachat-gooroot .sachat-msg>*{visibility:hidden}',
    '.sachat.is-goo.is-bubbles .sachat-msg.k-chat{background:none;box-shadow:none;border-color:transparent}',
    '.sachat.is-goo.is-bubbles .sachat-gooroot .sachat-msg.k-chat{background:var(--fx-goo-bg);box-shadow:none;border-color:transparent}',
    '.sachat.is-goo.is-bubbles .sachat-gooroot .sachat-msg.k-paid{background:none;box-shadow:none;border-color:transparent}',
    '.sachat-msg.is-new{animation:var(--aname) var(--adur) var(--aease) backwards;transform-origin:var(--aorg)}',
    '.sachat-msg.is-out{opacity:0;transition:opacity var(--aout) linear,transform var(--aout) cubic-bezier(.4,0,.2,1)}',
    '.sachat.out-shrink .sachat-msg.is-out{transform:scale(.86)}',
    '.sachat.out-up .sachat-msg.is-out{transform:translateY(calc(var(--adist)*-1 - 8px))}',
    '.sachat.out-slide .sachat-msg.is-out{transform:translateX(calc(var(--adist) + 24px))}',
    '@keyframes sachat-up{from{opacity:0;transform:translateY(var(--adist))}to{opacity:1;transform:none}}',
    '@keyframes sachat-down{from{opacity:0;transform:translateY(calc(var(--adist)*-1))}to{opacity:1;transform:none}}',
    '@keyframes sachat-left{from{opacity:0;transform:translateX(calc(var(--adist)*-1))}to{opacity:1;transform:none}}',
    '@keyframes sachat-right{from{opacity:0;transform:translateX(var(--adist))}to{opacity:1;transform:none}}',
    '@keyframes sachat-scale{from{opacity:0;transform:scale(.8)}to{opacity:1;transform:none}}',
    '@keyframes sachat-fade{from{opacity:0}to{opacity:1}}',
    // новые эффекты: только transform и opacity (дёшево для OBS); blur — короткий и в конце снимается совсем
    '@keyframes sachat-pop{0%{opacity:0;transform:translateY(var(--adist)) scale(.6)}55%{opacity:1;transform:translateY(calc(var(--adist)*-.25)) scale(1.05)}100%{opacity:1;transform:none}}',
    '@keyframes sachat-flip{from{opacity:0;transform:perspective(700px) rotateX(-80deg)}60%{opacity:1}to{opacity:1;transform:none}}',
    '@keyframes sachat-wipe{from{opacity:.2;clip-path:inset(-80px 100% -80px -80px)}to{opacity:1;clip-path:inset(-80px)}}',
    '@keyframes sachat-skew{from{opacity:0;transform:translateX(calc(var(--adist)*-2)) skewX(-18deg)}to{opacity:1;transform:none}}',
    '@keyframes sachat-drop{0%{opacity:0;transform:translateY(calc(var(--adist)*-3))}55%{opacity:1;transform:translateY(5px)}78%{transform:translateY(-2px)}100%{opacity:1;transform:none}}',
    '@keyframes sachat-stamp{0%{opacity:0;transform:scale(1.55)}60%{opacity:1;transform:scale(.97)}100%{opacity:1;transform:none}}',
    '@keyframes sachat-blur{from{opacity:0;filter:blur(8px);transform:translateY(calc(var(--adist)*.5))}to{opacity:1;filter:none;transform:none}}',
    '@keyframes sachat-tilt{from{opacity:0;transform:translateY(var(--adist)) rotate(-5deg) scale(.92)}to{opacity:1;transform:none}}',
    // «по очереди»: значок выскакивает, ник выезжает, текст проявляется — с небольшими задержками
    '.sachat.in-casc .sachat-msg.is-new .sachat-media{animation:sachat-cpop calc(var(--adur)*1.1) cubic-bezier(.34,1.56,.64,1) backwards}',
    '.sachat.in-casc .sachat-msg.is-new .sachat-name{animation:sachat-cname var(--adur) var(--aease) calc(var(--adur)*.22) backwards}',
    '.sachat.in-casc .sachat-msg.is-new .sachat-text{animation:sachat-ctext var(--adur) var(--aease) calc(var(--adur)*.4) backwards}',
    '@keyframes sachat-cpop{from{opacity:0;transform:scale(.3) rotate(-25deg)}to{opacity:1;transform:none}}',
    '@keyframes sachat-cname{from{opacity:0;transform:translateX(-10px)}to{opacity:1;transform:none}}',
    '@keyframes sachat-ctext{from{opacity:0;transform:translateY(6px)}to{opacity:1;transform:none}}'
  ].join('\n');
  function ensureCss(doc) {
    SAW.fx.ensureCss(doc);
    if (doc.getElementById('sachat-css')) return;
    var st = doc.createElement('style');
    st.id = 'sachat-css'; st.textContent = CSS;
    (doc.head || doc.documentElement).appendChild(st);
  }

  // ——— Отрисовка одного сообщения ——————————————————————————————————————————
  // Основные значки ролей — готовые картинки 72×72, встроены в код (data:), поэтому работают офлайн и в OBS.
  var BADGE_IMG = {
    broadcaster: 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEgAAABICAYAAABV7bNHAAACvklEQVR42u3c30rbUBwH8O85LnFddhFBRnsR0CfQC0Eab9a9gH/q5lsMmXqtvdYO9xgdG84nmBdrymCwvIGFCO1AaRirlYbmtwtR1OnaxDbG9Pe9KqSlJ5/+cn4n9LQCN1JLj78UQiwIiHkAExiO2EKQ3fG9QqbuVq8eEBcPDnVd11LKJkGsYogjQbt/Wl5h0nXdS6BDXdefpdSvAKbBAQD7tNXOTbquKwFASymbjHMt08/PTSBqaX1CCvWQTf6NT35OSqFsMcXtEUIsSAhMMcUdQBDz4lfmBTHF/7oah4EYiIEYiIEYiIGGM0+CPFkxTTx9vQLVnMOIYUQ60I7joG1ZaL7fhu840a2me11Ja2vr0NY2YvGpNos7aBa343OJxQkn6vF0rSBpGBj//iOW80MjvwivYj1sBcWpcm4m9WYl9GsV04T+ae/+k7SaNWMLpJhzoWC0dxtQzd7OqytQ1N0qSIKMLShMqDb/GBMWJvFA94VJLFC/YBIH1G+YxAANCiYxQGM9rGX4bp6BGIiBGIiBGIjDQAzEQAzEQAzEQAzESQ7Q79W36Azwu/pHD3T2sYST2ZmBQSXmEruAauQX0a6UGeiueBULbn6pb1CJnaT7BZX4LnZfqK5AnSMnticfZFK+BmV9A4j6A+RZ5RhXRzlcRS3n0VheOofqkq4bqJSsibHPe7EEOpmdGegaqLcKqliR7QcMkmZxZ+A4PU/SUW6ajNt4Av1ebMQwoK2tQ8k+wDbgIwdtq4yzUmng+xJDA/HNKoeBGIiBGIiBGIiBhguoygx3rKIBWxJonyluj0+wJRF9YYrbQ5AFmakfHxDoA3PcxKHdTL1elQAwOuptQZDNLJf52Wp5hcsuNlZ1XVX1clxJIALtnrbar679ydvV1NLpCcDfkoKmADH94JUezbtUO4L2BdF+pn58cPXQXxL2D3UMil8FAAAAAElFTkSuQmCC',
    lead_moderator: 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEgAAABICAYAAABV7bNHAAAE4ElEQVR42u3cv08bZxgH8O+9NpJlpHKpUkVi6L2R6ECH2BWRmkgNYFGpLIAtFHXDpuwkaedimz8gId0JmB0ZR6raIch2MjRDkewuLEjcZaBDLXGOGquSf1wG18EQDPfjfe+Mfc+EbHx3/uh53vd93jtZwNlIeyfRwBzQCAMCRT+EphUgCAWQgSQi/8ntbwknMKIIvI2jITxEX4ewBlJLIgL1BCgtiqj/m4WgBeFGM6M8jRAiUEnzlbdxF6c9iYQgGt54M4PSPopG9dBVOSeIECJoVOOuRIeoI0ygCW5pdSw1bY64Y8+FQYmtZ/NTHE4f4HD6ANR/NZZYxE6c7PgLUD899bcLdAbnotf6EugiiKuARJzCuSpIxEmcs/8rDoj9AWQmK6if4smtx70PJA6ISN/ZNlUy4eHZrssiwhone28XQTFg+vPBoUBvAlnF+VBqg7T3gFjhNMciqfeANsbWmeAAgGQwg3gvD4h1nGcID88xu6DgJwFdGbsx9gzHMyUcTh/geKaEJ7cecxngBWx7NCs4MWmB+UWFXk4hV8obXkLk/skj9GqqOzKIFw4AbNxeN9WaTH42gZgUZXotHnxPEkYH5N+++ZVpWZ13jocjy6B+ipuDEnzEB+qnSN+9fH2l1srIHGWYXYvX6AfSd7cxeX3ClhmkmaHGsvSad8jZEhO93dcvtcfO38+dBYq8nodckbsSR67I2GFYXqaA5IqM0MtvoVbVrsPhcV3E/MVMdQ1SC4dHZpue5gvlYlcg8cSxvJLuBqTFP5e4jomWW40WklMDN+/u38viIIVyETd/H8Hk9QkExQCon0IalED9lPv+Du/jW+rF9HbbMWkB8dEVLsdXqyq+2r3NLYMNtxpmvkCulEe5qmL6xnfMj+/z+BAenkVRLUKuKFcvg9rjeKbEdc9ZrsgolIuQ3ylQKjIKahGFctHSJOKFjZE5eo4opx2AVjmf18xuKlt49NePpqBsfXjBqZkuJi0ge2/XVPbaCuTkeikoBkwh2QYUHApwm8l4IhG7cLLju11xU7CFpHezn/QTzikknbfGSb/htM942fEXzgFFpWjX4rQipWw5sw6KSlFsjq3r7+XUIlJvUqB+irnhWVueFUruryKxv2r/StoMTujV6S2TxOgK1xlPLw7zXowFDgDkSnlcGxBx59OvHcVhmkFGcXaOMljcW+q4eBQHRBzPlBzFYTZIG8VJKVuIvJ6/cGWtVlWmrYkZHCZAZnBiez/o7N0UR3EsA/HEAQDlneIojiUg3jgsun+rOKaBHowsc8cBmo+zOIljCig+uoI1A4/rmsUBmjcDzGQRKxzDQPHRFSQMLOCs4LRmssgf84b2kVjiGAKyG6c9i/TenGSNoxvIKRwjSDxwdAHFPo8awknurzLF0YPEC0cX0IMvlh2r//OQHhV/svWcl2536L21y/tCW7H5JtUs+y9/RkrZ4n7OS5tVPTf77MJxIi4tsct23XoZRxfQ2sEvHRdrvY6jC6j1BFdK2fowg+RKeSzuLfU8jq4xqN+DAJBdhg6hCQUCQci4Ep3qSysQ1LHjSnSqr3qS4H4tB0146mp8VF5PEYHcnMU8tQQEreCqnIw98NQSJ9N8BCqERsjNpP8zx1MLnf6Rt/ZIg6LuSYAIAWh989tCMjQhAw07uF/Ltb/xHmh6a7Ia1CUAAAAAAElFTkSuQmCC',
    moderator: 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEgAAABICAYAAABV7bNHAAADsElEQVR42u2cv07bUBTGv3sTllYqXrqwNEOWLBDK1KGUlAcIUYU60wcIlAdI7ExVBxTYqz5ARVNGhiiUqUMrAktEhdSwFamDaSukisS3QwSYKH/859r3WPhMUezE9/58vu+cey2ZoT8+YAEsuQRm5QGWwl0IIZpgrAneNVBA236IXX+qQQN4GRZbw50OVsXvjoEVmDeAatDQTTbARBZx9DLqj5XDCkze+4aXYzj2JGJZPEiWexlUQwpW4kdMZUBYLMfRTegxiWGZZC1xgM3EJIZKLc9j7xkZqWSURruaLqI6vSE3ST6ORsAjcyvvPYKeKYV+3UgA0iY0NJ7WoU1oMaBBUc6UkLqvZtVDHtBquoi1dFHZ9UkDUuU7kQCk0nciAUil75AHpNp3SAOi4DtkAVHxHbKAqPgOSUCUfIccIGq+QwoQRd8hBYii75ABRNV3SACi7DvKAVH3HeWAqPuOUkBUfMe8NPH6aH3seQzbCRGm7xwsflMurfbFKXL7z9G+OKWTQVR8Z/NkC7P1OUdwACC0xz6qfce8NGG0KqiebLn6XSiAVPuOG0lJk9hquojs5Pin1qr7HbeSkgKonCmhOr2Bxnx9JCSVvnNVpdaO1mFemuGV+XKmdJ0R2oQ2EpIq32lfnGK2Pufab3wDssO5lSUDIKnyHb+S8twHDYLTn9K5/UU0zw+V9Dteq5QUQOPg2AdZ+PIC7x+/C1VafqqUFEDZyRk05mkuLjdPtqC3Kr6M2LcHNc8PkdtfDGwQKquU1LUYlUwKUlK+qhiFTJJdpaT3QaoghSUpadsdYcotTElJW4uFlUlhS0rqflCQkFRJSprEgpSbSklJzaCryE/lpcFRLan+8L1h5nQZomotpRSQLDiUJCVNYrLgAMDK11ck4XgGJBMOANSebDvavo0EINlwgPE7k5EB5BaO0apgtj7nqI+hCokHCUdvVVw1kxQh8SDheOm4qUHiQcPxCmlpKh8NQMzFnw2D4xbSuP8hBUhvVWA4GKzTSY2DRAmOYw8aB8ntpIZBogbHVRUbBsnrpPohUYQDAAm85LrTk/d+fQYDsPDwmZRJ/fx3ht2zXRz/Pcab729JdtKe9oOuqhrFO04C0F0KDtx+oVActhCiySHETkximL5Yk0PwTzGJYfrqGhzLnT0IthnT6JcXq6KAdq8PSnR0MNGMqVx7zwESHeOmUSzABLNycSZBQLAqEtZzFOwvebNHDaneW6nEDBjLKhtouJdrQ/AdCOxgubNnP/If0eYiZ8z2rLsAAAAASUVORK5CYII='
  };
  var NS = 'http://www.w3.org/2000/svg';
  var ICONS = {
    twitch: 'M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714z',
    youtube: 'M23.498 6.186a3.016 3.016 0 0 0-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 0 0 .502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 0 0 2.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 0 0 2.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z',
    broadcaster: 'M12 5a7 7 0 100 14 7 7 0 000-14z',
    moderator: 'M12 2l8 3v6c0 5-3.4 9-8 11-4.6-2-8-6-8-11V5z',
    lead_moderator: 'M12 2l8 3v6c0 5-3.4 9-8 11-4.6-2-8-6-8-11V5z',
    vip: 'M12 2.5l8.5 8.5L12 21.5 3.5 11z',
    subscriber: 'M12 2.5l2.9 6 6.6.9-4.8 4.6 1.2 6.5L12 17.4 6.1 20.5l1.2-6.5L2.5 9.4l6.6-.9z',
    partner: 'M9.2 16.6L4.9 12.3l-1.6 1.6 5.9 5.9L21.2 7.8l-1.6-1.6z',
    staff: 'M12 2l8.7 5v10L12 22l-8.7-5V7z'
  };
  function svg(d) {
    var s = document.createElementNS(NS, 'svg');
    s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('aria-hidden', 'true');
    var p = document.createElementNS(NS, 'path'); p.setAttribute('d', d);
    s.appendChild(p); return s;
  }
  function hexOk(c) { return typeof c === 'string' && /^#[0-9a-fA-F]{6}$/.test(c) ? c.toLowerCase() : null; }
  function isLight(hex) {
    var r = parseInt(hex.slice(1, 3), 16), g = parseInt(hex.slice(3, 5), 16), b = parseInt(hex.slice(5, 7), 16);
    return (0.299 * r + 0.587 * g + 0.114 * b) > 170;
  }
  function el(tag, cls) { var e = document.createElement(tag); if (cls) e.className = cls; return e; }
  function pad2(n) { return n < 10 ? '0' + n : '' + n; }
  function timeText(ts, fmt) {
    var d = new Date(ts); if (isNaN(d.getTime())) return '';
    var h = d.getHours(), m = pad2(d.getMinutes());
    if (fmt === '12') return (h % 12 || 12) + ':' + m + ' ' + (h < 12 ? 'AM' : 'PM');
    return pad2(h) + ':' + m;
  }
  var GOO_N = 0;      // номер для уникального id SVG-фильтра (на странице может быть несколько чатов)
  var ROLE_KEY = { broadcaster: 'bcBroadcaster', moderator: 'bcModerator', lead_moderator: 'bcModerator', vip: 'bcVip', subscriber: 'bcSub', partner: 'bcPartner', staff: 'bcStaff' };

  // ——— Единый формат сообщений (v2) и защита ——————————————————————————————————
  // Описание — docs/CHAT_FORMAT.md. Всё, что приходит снаружи (из Rust, из оверлея, из импорта), сначала проходит normMsg():
  // длина и «странный» текст урезаются, картинки пускаются только с https:// и только с известных адресов (IMG_HOSTS),
  // неизвестные виды частей и событий становятся обычным текстом. Старые сообщения (только parts «текст / картинка») читаются как раньше.
  var IMG_HOSTS = ['static-cdn.jtvnw.net', 'cdn.7tv.app', 'cdn.betterttv.net', 'cdn.frankerfacez.com', 'd3aqoihi2n8ty8.cloudfront.net',
    'yt3.ggpht.com', 'yt4.ggpht.com', 'lh3.googleusercontent.com', 'www.gstatic.com', 'i.giphy.com', 'media.tenor.com', 'c.tenor.com'];
  var IMG_HOST_RE = /^media\d*\.giphy\.com$/;
  var IMG_PATH = { 'www.gstatic.com': '/youtube/' };           // у этого адреса пускаем только папку YouTube
  function imageOk(u) {
    if (typeof u !== 'string' || u.length > 400 || u.indexOf('https://') !== 0) return false;
    if (/[\s"'<>\\\u0000-\u001f\u007f]/.test(u)) return false;
    var rest = u.slice(8), host = rest.split(/[\/?#]/)[0].toLowerCase();
    if (!host || host.indexOf('@') >= 0 || host.indexOf(':') >= 0) return false;
    if (IMG_HOSTS.indexOf(host) < 0 && !IMG_HOST_RE.test(host)) return false;
    return !IMG_PATH[host] || rest.slice(host.length).indexOf(IMG_PATH[host]) === 0;
  }
  var BAD_CH = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u061c\u200b\u200c\u200e\u200f\u202a-\u202e\u2060-\u2064\u2066-\u206f\ufeff\ufff9-\ufffb]/g;
  var MARKS = /[\u0300-\u036f\u0483-\u0489\u0591-\u05bd\u0610-\u061a\u064b-\u065f\u1ab0-\u1aff\u1dc0-\u1dff\u20d0-\u20ff\ufe20-\ufe2f]{3,}/g;
  // Чистит чужой текст: переводы строк → пробел; управляющие знаки и «перевороты» направления письма убираются;
  // «горы» значков над буквами (zalgo) — не больше двух; повтор одного знака — не больше 16; слово — не длиннее 100; всё — не длиннее max.
  function cleanText(s, max) {
    s = String(s == null ? '' : s).replace(/[\r\n\t]+/g, ' ').replace(BAD_CH, '');
    s = s.replace(MARKS, function (x) { return x.slice(0, 2); });
    s = s.replace(/(.)\1{15,}/gu, function (x, c) { return new Array(17).join(c); });
    s = s.replace(/\S{100,}/g, function (x) { return x.slice(0, 100); });
    if (s.length > max) s = s.slice(0, max).replace(/[\ud800-\udbff]$/, '');
    return s;
  }
  var PTYPES = { text: 1, emote: 1, cheer: 1, mention: 1, link: 1, sticker: 1, gif: 1 };
  var SRCS = { twitch: 1, '7tv': 1, bttv: 1, ffz: 1, youtube: 1 };
  var FLAGS = { first: 1, highlighted: 1, gigantified: 1, animated: 1 };
  var KINDS = { message: 1, chat: 1, superchat: 1, member: 1, system: 1, event: 1 };
  function normPart(p) {
    if (!p || typeof p !== 'object') return null;
    var o = { text: cleanText(p.text, 200) }, t = PTYPES[p.type] ? p.type : (p.image ? 'emote' : 'text'), img = imageOk(p.image) ? p.image : null;
    if (img) {
      o.image = img; o.src = SRCS[p.src] ? p.src : 'twitch';
      var alts = [];
      if (Array.isArray(p.alts)) p.alts.slice(0, 3).forEach(function (a) { if (a && imageOk(a.image) && SRCS[a.src]) alts.push({ src: a.src, image: a.image }); });
      if (alts.length) o.alts = alts;
    } else if (t === 'emote' || t === 'sticker' || t === 'gif') t = 'text';
    o.type = t;
    if (t === 'cheer') { var a = Number(p.amount); o.amount = isFinite(a) && a > 0 ? Math.min(Math.floor(a), 1e9) : 0; }
    if (p.big === true) o.big = true;
    return o;
  }
  function num(x, max) { x = Number(x); return isFinite(x) && x >= 0 ? Math.min(Math.floor(x), max || 1e9) : 0; }
  function normEvent(e) {
    if (!e || typeof e !== 'object' || !/^[a-z0-9_]{1,24}$/.test(String(e.type || ''))) return null;
    var o = { type: e.type, title: cleanText(e.title, 40), text: cleanText(e.text, 200), paid: e.paid === true };
    ['count', 'months', 'viewers', 'streak'].forEach(function (k) { if (e[k] !== undefined) o[k] = num(e[k]); });
    if (e.tier) o.tier = cleanText(e.tier, 12);
    if (e.to) o.to = cleanText(e.to, 40);
    if (hexOk(e.color)) o.color = hexOk(e.color);
    return o;
  }
  function normMsg(m) {
    if (!m || typeof m !== 'object' || !Array.isArray(m.parts)) return null;
    var parts = [], total = 0, i, p;
    for (i = 0; i < m.parts.length && parts.length < 60; i++) {
      p = normPart(m.parts[i]); if (!p) continue;
      total += p.text.length; if (total > 800) break;
      parts.push(p);
    }
    var o = { seq: m.seq, id: m.id, platform: /^[a-z]{2,12}$/.test(String(m.platform || '')) ? m.platform : 'twitch', kind: KINDS[m.kind] ? m.kind : 'message',
      author: cleanText(m.author, 40), color: hexOk(m.color), badges: [], parts: parts, ts: Number(m.ts) || 0,
      amount: m.amount ? cleanText(m.amount, 24) : null, avatar: m.avatar, demo: m.demo };
    (Array.isArray(m.badges) ? m.badges : []).slice(0, 12).forEach(function (b) {
      if (b && typeof b === 'object') o.badges.push({ role: /^[a-z_]{2,20}$/.test(String(b.role || '')) ? b.role : 'dot', label: cleanText(b.label, 40) });
    });
    if (m.action === true) o.action = true;
    if (m.reply && typeof m.reply === 'object') o.reply = { author: cleanText(m.reply.author, 40), text: cleanText(m.reply.text, 100) };
    if (Array.isArray(m.flags)) { o.flags = m.flags.filter(function (f) { return FLAGS[f]; }).slice(0, 4); }
    if (m.bits !== undefined) o.bits = num(m.bits);
    if (hexOk(m.tint)) o.tint = hexOk(m.tint);
    var ev = normEvent(m.event);
    if (ev) o.event = ev;
    else if (o.kind === 'event') o.kind = 'message';        // событие без описания — обычное сообщение, а не пустая карточка
    return o;
  }

  var SRC_KEY = { '7tv': 'em7tv', bttv: 'emBttv', ffz: 'emFfz' };
  // Какую картинку взять: основную или запасную — по включённым источникам (7TV / BTTV / FFZ). Своих эмоутов Twitch и YouTube это не касается.
  function pickImage(p, v) {
    var c = [{ src: p.src, image: p.image }].concat(p.alts || []), i, k;
    for (i = 0; i < c.length; i++) { k = SRC_KEY[c[i].src]; if (!k || v[k] !== false) return c[i]; }
    return null;
  }
  var CHEER_COL = [[100000, '#ffb703'], [10000, '#f43021'], [5000, '#0099fe'], [1000, '#1db2a5'], [100, '#9c3ee8'], [0, '#979797']];
  function cheerColor(n) { for (var i = 0; i < CHEER_COL.length; i++) if (n >= CHEER_COL[i][0]) return CHEER_COL[i][1]; return '#979797'; }
  // Картинка части сообщения. anim — её анимацию можно «заморозить» (см. animLimit в create()).
  // ld — показывать заглушку, пока картинка грузится (настройка «Анимация загрузки картинок»). Заглушка настоящая: если картинка уже в кэше
  // или пришла за ~150 мс, её нет вовсе; иначе мерцает до события load/error.
  function loadHint(i) {
    if (i.complete && i.naturalWidth) return;
    var t = setTimeout(function () { if (!(i.complete && i.naturalWidth)) i.classList.add('sachat-ld'); }, 150);
    function done() { clearTimeout(t); i.classList.remove('sachat-ld'); }
    i.addEventListener('load', done); i.addEventListener('error', done);
  }
  function img(cls, url, alt, anim, ld) {
    var i = el('img', cls); i.src = url; i.alt = alt; i.title = alt; i.loading = 'lazy'; i.decoding = 'async';
    if (anim) i.setAttribute('data-anim', '1');
    if (ld) loadHint(i);
    i.addEventListener('error', function () { i.replaceWith(document.createTextNode(alt)); });
    return i;
  }
  // Ссылка на клип Twitch → компактная карточка (канал берётся из адреса вида twitch.tv/<канал>/clip/<код>).
  var CLIP_RE = /^(?:https?:\/\/)?(?:(?:www\.|m\.)?twitch\.tv\/([A-Za-z0-9_]{1,25})\/clip\/([A-Za-z0-9_-]{4,100})|clips\.twitch\.tv\/([A-Za-z0-9_-]{4,100}))(?:[/?#]\S*)?$/i;
  function clipNode(text) {
    var m = CLIP_RE.exec(String(text || '').trim());
    if (!m) return null;
    var c = el('span', 'sachat-clip'), pl = el('span', 'sachat-clip-pl'), tx = el('span', 'sachat-clip-tx'), t = el('span', 'sachat-clip-t'), n = el('span', 'sachat-clip-n');
    t.textContent = 'Клип Twitch'; n.textContent = m[1] || 'clips.twitch.tv';
    tx.appendChild(t); tx.appendChild(n); c.appendChild(pl); c.appendChild(tx); return c;
  }
  function isCreator(m) { return !!m && m.platform === 'twitch' && String(m.author || '').toLowerCase() === 'foxfire_uwu'; }
  // Одна часть сообщения → узел страницы. Только createElement/textContent: чужая разметка в страницу попасть не может.
  function partNode(p, v) {
    var t = p.type, s, c;
    if (t === 'link') {
      if (v.links === 'hide') return null;
      if (v.links !== 'short' && (s = clipNode(p.text))) return s;
      s = el('span', 'sachat-link'); s.textContent = v.links === 'short' ? '[ссылка]' : p.text; return s;
    }
    if (t === 'mention') { s = el('span', 'sachat-mention'); s.textContent = p.text; return s; }
    if (t === 'cheer') {
      s = el('span', 'sachat-cheer'); s.title = p.text;
      if (p.image && v.showEmotes) s.appendChild(img('sachat-emote sachat-cheer-img', p.image, '', true, v.loadAnim));
      var n = el('b', 'sachat-cheer-n'); n.textContent = p.amount ? String(p.amount) : p.text; n.style.color = cheerColor(p.amount);
      s.appendChild(n); return s;
    }
    if (t === 'gif') return p.image && v.showGifs !== false ? img('sachat-gif', p.image, p.text, true, v.loadAnim) : document.createTextNode(p.text);
    if (t === 'sticker') return p.image && v.showEmotes ? img('sachat-sticker', p.image, p.text || 'стикер', true, v.loadAnim) : document.createTextNode(p.text || '[стикер]');
    if (p.image) {
      c = v.showEmotes ? pickImage(p, v) : null;
      return c ? img('sachat-emote' + (p.big ? ' big' : ''), c.image, p.text, true, v.loadAnim) : document.createTextNode(p.text);
    }
    return document.createTextNode(p.text);
  }
  var EMOJI_ONLY = /^[\p{Extended_Pictographic}\u{1F1E6}-\u{1F1FF}\u{1F3FB}-\u{1F3FF}\u200d\ufe0f\u20e3\s]+$/u;
  // Сообщение целиком из эмодзи и/или эмоутов (не больше 8 штук) — его можно показать крупнее.
  function emojiOnly(m, v) {
    var n = 0;
    for (var i = 0; i < m.parts.length; i++) {
      var p = m.parts[i];
      if (p.type === 'emote' && p.image) { if (!v.showEmotes || !pickImage(p, v)) return false; n++; }
      else if (p.type === 'text') {
        var t = p.text.replace(/\s/g, ''); if (!t) continue;
        if (!EMOJI_ONLY.test(t)) return false;
        n += Array.from(t).filter(function (ch) { return !/[\u200d\ufe0f\u20e3\u{1F3FB}-\u{1F3FF}]/u.test(ch); }).length;
      } else return false;
    }
    return n >= 1 && n <= 8;
  }
  function nameColor(m, v) {
    switch (v.nameColorMode) {
      case 'platform': return (PLATFORMS[m.platform] || {}).color || v.ac;
      case 'accent': return v.ac;
      case 'fixed': return v.nameColor;
      default: return hexOk(m.color) || v.ac;
    }
  }
  // ——— Аватарка на фоне карточки ————————————————————————————————————————
  // Правила: адрес — только https:// (в <img>, не в CSS), без пробелов и кавычек; нет адреса или он «битый» — заглушка;
  // «битые» адреса помнятся 5 минут (чтобы не долбить сеть на каждое сообщение), потом пробуются снова.
  var AV_LAST = {}, AV_ORDER = [], AV_BAD = {}, AV_BAD_N = 0, AV_OK = {}, AV_OK_N = 0, AV_MAX = 600, BAD_MS = 5 * 60 * 1000;
  function avKey(m) { return String(m.platform || '') + ':' + String(m.author || '').toLowerCase(); }
  function avClean(m) {
    var u = m && m.avatar;
    if (typeof u !== 'string') return null;
    if (m.demo === true && (u === 'demo:err' || /^demo:[0-5]$/.test(u))) return u;       // образцы для предпросмотра
    if (u.length > 400 || u.indexOf('https://') !== 0 || /[\s"'<>\\]/.test(u)) return null;
    return u;
  }
  function demoAv(i) {
    var h = [210, 330, 150, 30, 270, 180][i % 6];
    var svgs = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 64 64'><defs><linearGradient id='g' x1='0' y1='0' x2='1' y2='1'><stop offset='0' stop-color='hsl(" + h + ",70%,58%)'/><stop offset='1' stop-color='hsl(" + (h + 50) + ",70%,32%)'/></linearGradient></defs><rect width='64' height='64' fill='url(#g)'/><circle cx='32' cy='25' r='11' fill='#fff' fill-opacity='.85'/><path d='M10 64c2-14 12-20 22-20s20 6 22 20z' fill='#fff' fill-opacity='.85'/></svg>";
    return 'data:image/svg+xml;utf8,' + encodeURIComponent(svgs);
  }
  function avRemember(key, url) {
    if (!AV_LAST[key]) { AV_ORDER.push(key); if (AV_ORDER.length > AV_MAX) delete AV_LAST[AV_ORDER.shift()]; }
    AV_LAST[key] = url;
  }
  function avIsBad(u) { var t = AV_BAD[u]; if (!t) return false; if (Date.now() - t > BAD_MS) { delete AV_BAD[u]; AV_BAD_N--; return false; } return true; }
  function avMarkBad(u) {
    if (!AV_BAD[u]) { if (AV_BAD_N >= AV_MAX) { AV_BAD = {}; AV_BAD_N = 0; } AV_BAD_N++; }
    AV_BAD[u] = Date.now();
  }
  function avMarkOk(u) { if (!AV_OK[u]) { if (AV_OK_N >= AV_MAX) { AV_OK = {}; AV_OK_N = 0; } AV_OK_N++; AV_OK[u] = 1; } }
  // Адрес аватарки для сообщения: свой, а если его нет — последний известный этого человека (пришёл в прошлом сообщении).
  function avFor(m) {
    var key = avKey(m), u = avClean(m);
    if (u) { if (u.indexOf('demo:') !== 0) avRemember(key, u); return u; }
    return AV_LAST[key] || null;
  }
  // Цвета заглушки: у каждого ника свой оттенок (стабильный), либо цвет площадки.
  function hueOf(str) { var h = 7, i; str = String(str || ''); for (i = 0; i < str.length; i++) h = (h * 31 + str.charCodeAt(i)) % 360; return h; }
  function avPlaceholder(m, v) {
    var plat = PLATFORMS[m.platform];
    if (v.bgAvFb === 'none') return 'transparent';
    if (v.bgAvFb === 'plat' && plat) return 'linear-gradient(135deg,' + SAW.rgba(plat.color, 85) + ',' + SAW.rgba(plat.color, 40) + ')';
    var h = hueOf(String(m.platform || '') + String(m.author || ''));
    return 'linear-gradient(135deg,hsl(' + h + ',52%,36%),hsl(' + ((h + 48) % 360) + ',58%,20%))';
  }
  // Подставляет картинку в слой: нет адреса — заглушка; ошибка загрузки — тоже заглушка (слой не пропадает и не «рвётся»).
  function avFill(layer, url) {
    var pic = layer.firstChild, old = pic.querySelector('.sachat-av-img');
    if (old) old.remove();
    layer.classList.remove('is-ph', 'is-load', 'is-ok', 'is-bad', 'is-fast');
    if (!url) { layer.classList.add('is-ph'); return; }
    if (url === 'demo:err' || avIsBad(url)) { layer.classList.add('is-bad'); return; }
    var img = el('img', 'sachat-av-img'), src = url.indexOf('demo:') === 0 ? demoAv(+url.slice(5)) : url;
    img.alt = ''; img.decoding = 'async'; img.setAttribute('referrerpolicy', 'no-referrer');
    layer.classList.add('is-load');
    if (AV_OK[url]) layer.classList.add('is-fast');          // уже грузилась: без повторного «проявления»
    img.addEventListener('load', function () { avMarkOk(url); layer.classList.remove('is-load'); layer.classList.add('is-ok'); });
    img.addEventListener('error', function () {
      if (url.indexOf('demo:') !== 0) avMarkBad(url);
      img.remove(); layer.classList.remove('is-load', 'is-ok'); layer.classList.add('is-bad');
    });
    img.src = src;
    pic.appendChild(img);
    if (img.complete && img.naturalWidth > 0) { layer.classList.remove('is-load'); layer.classList.add('is-ok'); }
  }
  function avLayer(m, v) {
    var layer = el('div', 'sachat-av'), pic = el('div', 'sachat-av-pic'), ph = el('div', 'sachat-av-ph'), dim = el('div', 'sachat-av-dim');
    layer.setAttribute('aria-hidden', 'true');
    layer.setAttribute('data-ak', avKey(m));
    ph.style.setProperty('--avbg1', avPlaceholder(m, v));
    if (v.bgAvLetter && v.bgAvFb !== 'none') {
      var l = el('span', 'ltr'); l.textContent = Array.from(String(m.author || '?'))[0] || '?'; ph.appendChild(l);
    }
    pic.appendChild(ph); layer.appendChild(pic); layer.appendChild(dim);
    avFill(layer, avFor(m));
    return layer;
  }

  function renderMsg(m, v) {
    var d = el('div', 'sachat-msg');
    d.setAttribute('data-seq', String(m.seq));
    if (m.kind === 'system') {
      d.className += ' k-sys';
      d.textContent = ((PLATFORMS[m.platform] || {}).name ? PLATFORMS[m.platform].name + ': ' : '') + plainText(m);
      return d;
    }
    var ev = m.event, paid = (m.kind === 'superchat' || m.kind === 'member' || (ev && ev.paid)) && v.paidOn;
    d.className += paid ? ' k-paid' : ' k-chat';
    if (m.flags && m.flags.indexOf('highlighted') >= 0) d.className += ' k-hl';
    if (isCreator(m)) d.className += ' k-fox';
    var tint = v.paidTint !== false ? hexOk(m.tint) : null;        // цвет суперчата / объявления от площадки
    if (tint && paid) {
      d.style.setProperty('--pdfill', tint); d.style.setProperty('--pdline', SAW.rgba(tint, 90)); d.style.setProperty('--pdsoft', SAW.rgba(tint, 24));
      d.style.setProperty('--pdbg', SAW.rgba(tint, v.paidOp)); d.style.setProperty('--pdtc', isLight(tint) ? '#111' : '#fff');
    }

    var media = null;
    if (v.showMedia) {
      media = el('div', 'sachat-media');
      var plat = PLATFORMS[m.platform] || { color: v.ac };
      if (v.mUsePlat) media.style.background = SAW.rgba(plat.color, v.mBgOp);
      if (v.mKind === 'letter') {
        var l = el('span', 'ltr');
        l.textContent = Array.from(String(m.author || '?'))[0] || '?';
        l.style.color = v.mIcPlat ? plat.color : (hexOk(m.color) || v.mIc);
        media.appendChild(l);
      } else {
        if (ICONS[m.platform]) media.appendChild(svg(ICONS[m.platform]));
        media.style.color = v.mIcPlat ? plat.color : v.mIc;
      }
      media.title = (PLATFORMS[m.platform] || {}).name || '';
    }

    var body = el('div', 'sachat-body'), head = el('div', 'sachat-head');
    if (m.reply && v.showReply !== false && (m.reply.author || m.reply.text)) {
      var rp = el('div', 'sachat-reply'); rp.textContent = '↩ ' + (m.reply.author ? '@' + m.reply.author + ': ' : '') + m.reply.text; body.appendChild(rp);
    }
    if (v.showTime) { var t = el('span', 'sachat-time'); t.textContent = timeText(m.ts, v.tmFmt); head.appendChild(t); }
    function addBadges() {
      if (!v.showBadges) return;
      var roles = (m.badges || []).map(function (b) { return b.role; });
      (m.badges || []).forEach(function (b) {
        if (b.role === 'moderator' && roles.indexOf('lead_moderator') >= 0) return;   // ведущий модератор — уже модератор
        var role = ROLE_KEY[b.role] ? b.role : 'dot', c = v[ROLE_KEY[b.role]] || v.ac;
        var s, img = v.bdStyle === 'image' ? BADGE_IMG[b.role] : null;
        if (img) {                                  // готовая картинка роли
          s = el('img', 'sachat-bd image'); s.src = img; s.alt = b.label || ''; s.title = b.label || '';
          head.appendChild(s); return;
        }
        s = el('span', 'sachat-bd ' + (v.bdStyle === 'image' ? 'icon' : v.bdStyle));   // у роли нет картинки — цветной значок
        s.style.background = c; s.title = b.label || '';
        if (v.bdStyle === 'icon' || v.bdStyle === 'image') { s.style.color = isLight(c) ? '#111' : '#fff'; s.appendChild(svg(ICONS[role] || ICONS.broadcaster)); }
        else if (v.bdStyle === 'pill') { s.style.color = isLight(c) ? '#111' : '#fff'; s.textContent = b.label || ''; }
        head.appendChild(s);
      });
    }
    if (v.bdPosR === 'before') addBadges();
    var who = el('b', 'sachat-name');
    who.textContent = String(m.author || '') + (v.nameLine === 'inline' && SEPS[v.nameSep] ? SEPS[v.nameSep] : '');
    if (!paid || v.paidMode === 'style') who.style.color = nameColor(m, v);
    head.appendChild(who);
    if (v.bdPosR === 'after') addBadges();
    if (m.flags && m.flags.indexOf('first') >= 0 && v.showFirst !== false) { var fl = el('span', 'sachat-flag'); fl.textContent = 'первое сообщение'; head.appendChild(fl); }
    if (m.amount) { var a = el('span', 'sachat-amt'); a.textContent = String(m.amount); head.appendChild(a); }
    body.appendChild(head);
    if (v.nameLine === 'inline') body.appendChild(document.createTextNode(' '));

    if (ev) {                                  // событие: подписка, подарок, рейд, объявление, членство…
      var evr = el('div', 'sachat-ev'), evt = el('span', 'sachat-evt'), evx = el('span', 'sachat-evx'), evc = hexOk(ev.color) || tint;
      evt.textContent = ev.title; evx.textContent = ev.text;
      if (evc) { evr.style.setProperty('--evc', evc); evr.style.setProperty('--evtc', isLight(evc) ? '#111' : '#fff'); }
      if (ev.title) evr.appendChild(evt);
      if (ev.text) evr.appendChild(evx);
      body.appendChild(evr);
    }
    if (m.parts.length || !ev) {
      var tx = el('div', 'sachat-text');
      m.parts.forEach(function (p) { var n = partNode(p, v); if (n) tx.appendChild(n); });
      if (m.action) { tx.className += ' act'; tx.style.color = nameColor(m, v); }
      if (v.bigEmoji !== false && !m.action && emojiOnly(m, v)) { tx.className += ' big-only'; tx.style.setProperty('--bek', String(v.bigEmojiK || 2)); }
      body.appendChild(tx);
    }

    var mside = v.mSideR || (v.mSide === 'right' ? 'right' : 'left');
    if (media && mside === 'left') d.appendChild(media);
    d.appendChild(body);
    if (media && mside === 'right') d.appendChild(media);
    if (v.layout === 'bubbles') SAW.fx.decorate(d, v);      // слои эффектов (аврора, блик, зерно, рамка) — под содержимым блока
    if (v.bgAvOn && v.layout === 'bubbles') {                // аватарка — самый нижний слой: эффекты лежат поверх неё
      d.className += ' has-av';
      d.insertBefore(avLayer(m, v), d.firstChild);
    }
    return d;
  }

  // ——— Живой виджет ———————————————————————————————————————————————————————
  // opts: { mode:'obs'|'app', w, h, k }  — w/h/k нужны только предпросмотру: виджет рисуется
  // в натуральном размере w×h пикселей оверлея и уменьшается на k, чтобы пиксели совпали с OBS.
  function create(host, values, opts) {
    opts = opts || {};
    ensureCss(host.ownerDocument || document);
    var rootEl = el('div', 'sachat'), listEl = el('div', 'sachat-list');
    rootEl.appendChild(listEl); host.appendChild(rootEl);
    var st = { c: compile(values, opts), list: [], have: {}, timers: {}, dead: false };

    // Слияние капель. Фильтр нельзя вешать на сам список: он размыл бы и текст. Поэтому под списком лежит «призрак» —
    // копия блоков без текста (только заливка), и фильтр накладывается на него. Копия обновляется из списка по событиям
    // (MutationObserver), без таймеров: блоки, которые уже есть, не пересоздаются — их анимация не повторяется.
    var goo = { id: 'sawgoo' + (++GOO_N), svg: null, root: null, list: null, mo: null };
    function gooOn() { return SAW.fx.isGoo(st.c.values); }
    function gooClone(r, fresh) {
      var g = r.cloneNode(true);
      if (!fresh) g.classList.remove('is-new');
      Array.prototype.forEach.call(g.querySelectorAll('img'), function (i) { i.loading = 'eager'; });
      return g;
    }
    function gooSync() {
      if (!goo.root || st.dead) return;
      var real = listEl.children, have = {}, want = [], i, n = goo.list.children;
      for (i = 0; i < n.length; i++) have[n[i].getAttribute('data-seq')] = n[i];
      for (i = 0; i < real.length; i++) {
        var seq = real[i].getAttribute('data-seq'), g = have[seq];
        if (g) { delete have[seq]; if (g.className !== real[i].className) g.className = real[i].className; }
        else g = gooClone(real[i], true);
        want.push(g);
      }
      Object.keys(have).forEach(function (k) { goo.list.removeChild(have[k]); });
      for (i = 0; i < want.length; i++) if (goo.list.children[i] !== want[i]) goo.list.insertBefore(want[i], goo.list.children[i] || null);
    }
    // смайл догрузился или не загрузился: размер блока изменился — копия этого блока делается заново
    function gooRefresh(ev) {
      if (!goo.root || !ev.target || !ev.target.closest) return;
      var r = ev.target.closest('.sachat-msg');
      if (!r || r.parentNode !== listEl) return;
      var seq = r.getAttribute('data-seq'), old = goo.list.querySelector('[data-seq="' + seq + '"]');
      if (old) goo.list.replaceChild(gooClone(r, false), old);
    }
    function gooSetup() {
      var doc = rootEl.ownerDocument || document;
      if (!gooOn()) {
        if (goo.root) {
          goo.mo.disconnect(); goo.mo = null;
          goo.root.remove(); goo.svg.remove(); goo.root = goo.list = goo.svg = null;
          rootEl.style.removeProperty('--fx-goo-f');
        }
        return;
      }
      var k = st.c.values.scale / 100;
      if (!goo.root) {
        goo.svg = SAW.fx.goo.svg(doc, goo.id, st.c.values, k);
        goo.root = el('div', 'sachat-gooroot'); goo.root.setAttribute('aria-hidden', 'true');
        goo.list = el('div', 'sachat-list');
        goo.root.appendChild(goo.list);
        rootEl.insertBefore(goo.root, listEl); rootEl.insertBefore(goo.svg, rootEl.firstChild);
        goo.mo = new MutationObserver(gooSync);
        goo.mo.observe(listEl, { childList: true, attributes: true, attributeFilter: ['class'], subtree: true });
      } else SAW.fx.goo.update(goo.svg, st.c.values, k);
      rootEl.style.setProperty('--fx-goo-f', 'url(#' + goo.id + ') ' + st.c.vars['--fx-goo-ds']);
      gooSync();
    }

    function applyLook() {
      st.c = compile(st.vals, opts);
      var vs = st.c.vars;
      Object.keys(vs).forEach(function (k) { rootEl.style.setProperty(k, vs[k]); });
      rootEl.className = 'sachat ' + st.c.classes.join(' ');
      gooSetup();
    }
    function size(o) {
      if (o && o.w && o.h) {
        rootEl.style.width = o.w + 'px'; rootEl.style.height = o.h + 'px';
        rootEl.style.transform = 'scale(' + (o.k || 1) + ')'; rootEl.style.transformOrigin = '0 0';
      }
    }
    st.vals = values; applyLook(); size(opts);

    function visible() {
      var v = st.c.values, out = st.list.filter(function (m) { return accept(m, v); });
      return out.slice(-v.max);
    }
    function clearTimers() { Object.keys(st.timers).forEach(function (k) { clearTimeout(st.timers[k]); }); st.timers = {}; }
    // Плавный сдвиг: перед изменением списка запоминаем, где стоит каждый блок, после — подъезжаем со старого места на новое.
    // Меряем по offsetTop (он не зависит от transform) от корня виджета: список сам сдвигается внутри него (при «Внизу» он прижат ко дну), двигаем свойством translate: оно складывается с анимацией появления,
    // а не перебивает её. В старом браузере без этих возможностей всё просто встаёт на место сразу, как раньше.
    function flow(mutate) {
      var v = st.c.values;
      if (!v.aflow || v.an === 'none' || !(v.adur > 0) || gooOn() || !listEl.animate) { mutate(); return; }
      var kids = Array.prototype.slice.call(listEl.children), base = listEl.offsetTop, first = kids.map(function (k) { return base + k.offsetTop; }), i, k, d;
      mutate();
      for (i = 0; i < kids.length; i++) {
        k = kids[i];
        if (!k.isConnected || k.classList.contains('is-out')) continue;
        d = first[i] - (listEl.offsetTop + k.offsetTop);
        if (d) k.animate([{ translate: '0 ' + d + 'px' }, { translate: '0 0' }], { duration: Math.max(150, v.adur), easing: EASE[v.aease], composite: 'add' });
      }
    }
    function drop(seq) {
      var i = st.list.findIndex(function (m) { return m.seq === seq; });
      if (i >= 0) st.list.splice(i, 1);
      delete st.timers[seq];
      var n = listEl.querySelector('[data-seq="' + seq + '"]');
      if (!n) return;
      var out = st.c.values.aout;
      if (out > 0) { n.classList.add('is-out'); setTimeout(function () { flow(function () { if (n.parentNode) n.remove(); }); }, out + 30); }
      else n.remove();
    }
    function arm(m) {
      var life = st.c.values.always ? 0 : st.c.values.life;
      if (life > 0 && !st.timers[m.seq]) st.timers[m.seq] = setTimeout(function () { drop(m.seq); }, life * 1000);
    }
    // Сообщения не режутся пополам: что не помещается в блок целиком — убирается (самое старое).
    // Считаем по offsetHeight (без transform), поэтому анимация появления не влияет на расчёт.
    // Место берём от самого виджета, а не от высоты списка: список по высоте равен своему содержимому, и сравнение «сумма высот
    // блоков» с «высотой списка» из-за округления до целых пикселей (у блоков высота дробная) давало лишний пиксель — старые блоки
    // убирались, хотя места хватало, и на экране оставался один блок. Остаток округления (до 0,5 px на блок) допускается.
    function fit() {
      if (st.dead || !listEl.isConnected) return;
      var cs = getComputedStyle(listEl), rs = getComputedStyle(rootEl), f = parseFloat, gap = f(cs.rowGap) || 0,
          room = rootEl.clientHeight - (f(rs.paddingTop) || 0) - (f(rs.paddingBottom) || 0) -
                 (f(cs.paddingTop) || 0) - (f(cs.paddingBottom) || 0) - (f(cs.borderTopWidth) || 0) - (f(cs.borderBottomWidth) || 0),
          top = st.c.values.dir === 'top', kids = listEl.children, total = 0, i;
      if (!(room > 0)) return;
      for (i = 0; i < kids.length; i++) total += kids[i].offsetHeight + (i ? gap : 0);
      var slack = 0.5 + Math.min(3, kids.length * 0.5);
      while (total > room + slack && kids.length > 1) {
        var old = top ? listEl.lastChild : listEl.firstChild;
        total -= old.offsetHeight + gap; old.remove();
      }
    }
    // Анимированные картинки (гифки, смайлы): оживлены только самые новые gifMax штук, остальные замирают на первом кадре
    // (рисуется в <canvas>). «Анимация» выключена — замирают все. При «слиянии капель» не трогаем: копия-призрак не умеет повторять холст.
    function freeze(i) {
      if (i.getAttribute('data-fz')) return;
      i.setAttribute('data-fz', '1');
      function go() {
        try {
          var c = document.createElement('canvas'); c.width = i.naturalWidth || 1; c.height = i.naturalHeight || 1;
          c.getContext('2d').drawImage(i, 0, 0);
          c.className = i.className; c.title = i.title; c.setAttribute('role', 'img'); c.setAttribute('aria-label', i.alt);
          if (i.parentNode) i.replaceWith(c);
        } catch (e) { /* не вышло — картинка просто остаётся живой */ }
      }
      if (i.complete && i.naturalWidth) go(); else i.addEventListener('load', go, { once: true });
    }
    function animLimit() {
      if (st.dead || gooOn()) return;
      var v = st.c.values, imgs = listEl.querySelectorAll('img[data-anim]'), n = imgs.length, keep = v.gifAnim === false ? 0 : Math.max(1, v.gifMax || 20), k;
      for (k = keep; k < n; k++) freeze(v.dir === 'top' ? imgs[k] : imgs[n - 1 - k]);   // k-я по новизне: у «Сверху» новые в начале списка
    }
    listEl.addEventListener('load', fit, true);   // картинка (смайл) догрузилась и изменила высоту
    listEl.addEventListener('load', gooRefresh, true);
    listEl.addEventListener('error', gooRefresh, true);
    function paint(fresh) {
      var v = st.c.values, vis = visible(), nodes;
      if (v.dir === 'top') vis = vis.slice().reverse();
      nodes = vis.map(function (m) {
        var n = renderMsg(m, v);
        if (fresh && fresh === m.seq) n.classList.add('is-new');
        return n;
      });
      listEl.replaceChildren.apply(listEl, nodes);
      fit(); animLimit();
    }
    // Пришла аватарка человека, а в уже нарисованных его сообщениях была заглушка — подставляем её туда же.
    function adopt(key, url) {
      var layers = listEl.querySelectorAll('.sachat-av.is-ph'), i;
      for (i = 0; i < layers.length; i++) if (layers[i].getAttribute('data-ak') === key) avFill(layers[i], url);
    }
    var api = {
      push: function (m) {
        m = st.dead ? null : normMsg(m);
        if (!m || st.have[m.seq]) return;
        st.have[m.seq] = true;
        var avu = avClean(m);
        if (avu && avu.indexOf('demo:') !== 0) { var avk = avKey(m); if (AV_LAST[avk] !== avu) { avRemember(avk, avu); adopt(avk, avu); } }
        var i = st.list.length;
        while (i > 0 && st.list[i - 1].ts > m.ts) i--;
        st.list.splice(i, 0, m);
        if (st.list.length > 120) { var gone = st.list.shift(); delete st.have[gone.seq]; }
        if (!accept(m, st.c.values)) return;
        var v = st.c.values, tail = i === st.list.length - 1;
        if (tail) {
          var n = renderMsg(m, v); n.classList.add('is-new');
          flow(function () {
            if (v.dir === 'top') listEl.insertBefore(n, listEl.firstChild); else listEl.appendChild(n);
            while (listEl.children.length > v.max) {
              var old = v.dir === 'top' ? listEl.lastChild : listEl.firstChild; old.remove();
            }
            fit(); animLimit();
          });
        } else paint(m.seq);
        arm(m);
      },
      setMessages: function (arr) {
        clearTimers(); st.list = []; st.have = {};
        (arr || []).forEach(function (m) {
          m = normMsg(m);
          if (!m || st.have[m.seq]) return;
          st.have[m.seq] = true; st.list.push(m);
        });
        st.list.sort(function (a, b) { return a.ts - b.ts || a.seq - b.seq; });
        paint(0);
        visible().forEach(arm);
      },
      update: function (vals, o) { st.vals = vals; if (o) { opts = o; size(o); } applyLook(); paint(0); visible().forEach(arm); },
      // Аватарка человека пришла отдельно от сообщения (для будущих источников): запоминаем и обновляем уже нарисованное.
      setAvatar: function (platform, author, url) {
        var probe = { platform: platform, author: author, avatar: url }, u = avClean(probe), key = avKey(probe);
        if (!u) return;
        avRemember(key, u); adopt(key, u);
      },
      clear: function () { clearTimers(); st.list = []; st.have = {}; listEl.replaceChildren(); },
      destroy: function () { st.dead = true; clearTimers(); if (goo.mo) goo.mo.disconnect(); if (st.ro) st.ro.disconnect(); rootEl.remove(); },
      fit: fit,   // пересчитать, что помещается (если виджет создан до вставки в страницу)
      root: rootEl
    };
    // Размер области виджета изменился (окно, панель настроек, сцена, кадр OBS). `fit` убирает старые блоки, которым не хватило
    // места, и сам их не возвращает: если сообщение пришло, пока область была маленькой, на экране оставался один блок
    // даже после возврата размера. Поэтому при смене размера лента перерисовывается из памяти (без таймеров: только событие).
    if (typeof ResizeObserver === 'function') {
      var rsW = -1, rsH = -1, rsRaf = 0;
      st.ro = new ResizeObserver(function () {
        if (st.dead) return;
        var w = rootEl.clientWidth, h = rootEl.clientHeight, first = rsW < 0;
        if (w === rsW && h === rsH) return;
        rsW = w; rsH = h;
        if (first || rsRaf) return;
        rsRaf = requestAnimationFrame(function () {
          rsRaf = 0;
          if (!st.dead && rootEl.isConnected && rootEl.clientHeight > 0) paint(0);
        });
      });
      st.ro.observe(rootEl);
    }
    return api;
  }

  // ——— Образцы сообщений для предпросмотра ————————————————————————————————
  // Образцы аватарок для предпросмотра: часть картинками, часть «нет аватарки», одна — «не загрузилась» (видно все три вида заглушки).
  var DEMO_AV = { 1: 'demo:0', 3: 'demo:2', 5: 'demo:err', 7: 'demo:4', 9: 'demo:5' };   // у № 6 аватарки нет совсем
  function demo(now) {
    now = now || Date.now();
    function m(seq, platform, author, color, text, extra) {
      var o = { seq: seq, id: 'demo' + seq, platform: platform, kind: 'chat', author: author, color: color, badges: [], parts: [{ text: text }], ts: now - (12 - seq) * 20000, amount: null, demo: true, avatar: DEMO_AV[seq] || null };
      if (extra) Object.keys(extra).forEach(function (k) { o[k] = extra[k]; });
      return o;
    }
    return [
      m(1, 'twitch', 'mint_fox', '#ff6b9d', 'Привет всем! Как настроение?', { badges: [{ role: 'subscriber', label: 'Подписчик' }] }),
      m(2, 'twitch', 'Nightbot', '#5aa0ff', 'Добро пожаловать на стрим! Правила — в описании.', { badges: [{ role: 'moderator', label: 'Модератор' }] }),
      m(3, 'youtube', 'Tysune_42', null, 'Классный трек, подскажите название?', { badges: [{ role: 'partner', label: 'Подтверждён' }] }),
      m(4, 'twitch', 'from_north', '#7cf0a8', '!song Nightcall', { badges: [{ role: 'lead_moderator', label: 'Ведущий модератор' }, { role: 'moderator', label: 'Модератор' }] }),
      m(5, 'twitch', 'Фоксяндрия', '#ffb703', 'Спасибо за стрим, очень нравится атмосфера!', { badges: [{ role: 'broadcaster', label: 'Стример' }, { role: 'vip', label: 'VIP' }] }),
      m(6, 'youtube', 'kit_fox', '#c084fc', 'Когда будет аукцион?', { kind: 'chat', badges: [{ role: 'lead_moderator', label: 'Ведущий модератор' }] }),
      m(7, 'youtube', 'Заяц Иван', '#ffffff', 'Держи, на новый микрофон!', { kind: 'superchat', amount: '500 ₽', badges: [{ role: 'subscriber', label: 'Спонсор канала' }] }),
      m(8, 'twitch', 'ModBot', null, 'from_north получил таймаут на 10 минут', { kind: 'system' }),
      m(9, 'twitch', 'long_nick_example', '#3ea6ff', 'Очень длинное сообщение, чтобы проверить, как блок переносит строки и держит ширину при большом количестве текста.'),
      m(10, 'twitch', 'mint_fox', '#ff6b9d', 'это же моя любимая песня', { reply: { author: 'Фоксяндрия', text: 'Сейчас играет Nightcall' }, flags: ['first'] }),
      m(11, 'twitch', 'from_north', '#7cf0a8', 'машет рукой', { action: true }),
      m(12, 'twitch', 'kit_fox', '#c084fc', '', { kind: 'event', parts: [], event: { type: 'sub', title: 'Подписка', text: 'подписался(-ась) на уровне 1', paid: true } }),
      m(13, 'twitch', 'Заяц Иван', '#ffffff', '😀😀😀')
    ];
  }

  var def = SAW.register({ id: 'chat', kind: 'Чат', name: 'Чат', v: 1, schema: SCHEMA, presets: PRESETS, keep: KEEP, themeMap: LOOK_KEYS });
  // старые настройки чата (до общего формата): sz — размер текста в %, ac — название цвета
  def.migrate = function (c) {
    var out = Object.assign({}, c || {});
    if (out.sz !== undefined && out.scale === undefined) out.scale = out.sz;
    delete out.sz;
    var names = { 'Оранжевый': '#ff7a1a', 'Фиолетовый': '#8b5cf6', 'Белый': '#f5f3f9' };
    if (names[out.ac]) out.ac = names[out.ac];
    return out;
  };
  SAW.chat = { schema: SCHEMA, presets: PRESETS, keep: KEEP, compile: compile, accept: accept, create: create, demo: demo, css: CSS, renderMsg: renderMsg, avClean: avClean, hueOf: hueOf,
    fmt: { isCreator: isCreator, normMsg: normMsg, normPart: normPart, cleanText: cleanText, imageOk: imageOk, partNode: partNode, emojiOnly: emojiOnly, pickImage: pickImage, cheerColor: cheerColor, IMG_HOSTS: IMG_HOSTS } };
  if (typeof module !== 'undefined' && module.exports) module.exports = SAW.chat;
})(typeof window !== 'undefined' ? window : globalThis);
