/* points.js — раздел «Баллы»: редактор сценариев нодами и связями.
   Что умеет: выделять несколько нод рамкой (правая кнопка мыши) и работать с ними вместе, масштабировать холст (колесо мыши, кнопки) и свободно двигать его, добавлять ноды из палитры (щелчок или перетаскивание), двигать их, соединять
   (потянуть от выхода к входу или от входа к выходу и отпустить на другой ноде), удалять (Delete), править настройки
   в инспекторе, держать несколько сценариев. Ноды «Медиа в оверлее» (картинка / GIF / видео) и «Звук» хранят только путь к файлу
   или ссылку https:// — сам файл в настройки не копируется.
   Сценарии ЗАПУСКАЕТ Rust (src-tauri/src/flows): в приложении каждое изменение уходит туда командой flows_save (файл flows.json
   в папке данных), при запуске редактор берёт сценарии оттуда. localStorage (ключ ffla-points1) остаётся запасной копией и
   единственным хранилищем в обычном браузере, где сценарии не запускаются. Токенов здесь нет.
   Любой введённый текст выводится только через textContent/value и ограничен по длине.
   Загружается после rewards.js. */
(function () {
  'use strict';
  var KEY = 'ffla-points1', NW = 168, GRID = 11, MAXSC = 20, MAXN = 60, ZMIN = 0.25, ZMAX = 2, CL = 10000;
  var $i = function (id) { return document.getElementById(id); };
  var say = function (m) { if (typeof flash === 'function') flash(m); };
  var NS = 'http://www.w3.org/2000/svg';

  function el(tag, cls, txt) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (txt != null) e.textContent = txt;
    return e;
  }
  function clone(o) { return JSON.parse(JSON.stringify(o)); }

  // ---- Виды нод --------------------------------------------------------------------------
  var WHAT = { comment: 'Комментарий зрителя', price: 'Цена награды', user: 'Ник зрителя' };
  var WSHORT = { comment: 'комментарий', price: 'цена', user: 'ник' };
  var OPS = {
    comment: [['filled', 'не пуст'], ['empty', 'пуст'], ['has', 'содержит'], ['eq', 'равен']],
    price: [['gte', 'не меньше'], ['lte', 'не больше'], ['eq', 'равна']],
    user: [['eq', 'равен'], ['has', 'содержит']]
  };
  // Медиа и звук: что можно показать / проиграть, где показать, какие расширения файлов допустимы (svg не допускается)
  var KINDS = { image: 'Картинка', gif: 'GIF', video: 'Видео' };
  var POS = { w: 'В рамке виджета «Медиа»', c: 'По центру кадра', tl: 'Сверху слева', tr: 'Сверху справа', bl: 'Снизу слева', br: 'Снизу справа' };
  var EXT = { image: ['png', 'jpg', 'jpeg', 'webp', 'gif'], gif: ['gif', 'webp'], video: ['mp4', 'webm'], sound: ['mp3', 'wav', 'ogg'] };
  var TY = {
    trigger: { g: 'Событие', n: 'Выкуп награды', d: 'точка входа сценария', c: '#2dd4bf', ins: 0, outs: ['выкуплено'], uniq: 1, def: { reward: '' } },
    evfollow: { g: 'Событие', n: 'Новый фоллоу', d: 'зритель подписался на канал', c: '#2dd4bf', ins: 0, outs: ['фоллоу'], uniq: 1, start: 1, def: {} },
    evsub: { g: 'Событие', n: 'Подписка', d: 'подписка, продление, подарок', c: '#2dd4bf', ins: 0, outs: ['подписка'], uniq: 1, start: 1, def: {} },
    evraid: { g: 'Событие', n: 'Рейд', d: 'на канал пришёл рейд', c: '#2dd4bf', ins: 0, outs: ['рейд'], uniq: 1, start: 1, def: { min: 0 } },
    cond: { g: 'Логика', n: 'Условие', d: 'комментарий, цена, зритель', c: '#e5b94a', ins: 1, outs: ['да', 'нет'], def: { what: 'comment', op: 'filled', val: '' } },
    rand: { g: 'Логика', n: 'Рандом', d: 'случайный шанс «да» или «нет»', c: '#e5b94a', ins: 1, outs: ['да', 'нет'], def: { pct: 50 } },
    pause: { g: 'Логика', n: 'Пауза', d: 'подождать N секунд', c: '#e5b94a', ins: 1, outs: ['далее'], def: { sec: 3 } },
    alert: { g: 'Действия', n: 'Алерт в оверлее', d: 'карточка в OBS', c: '#ff7a1a', ins: 1, outs: ['далее'], def: { text: '{user}: {reward}', sec: 6, cd: 0 } },
    media: { g: 'Действия', n: 'Медиа в оверлее', d: 'картинка, GIF или видео', c: '#ff7a1a', ins: 1, outs: ['далее'], def: { kind: 'image', src: '', sec: 0, pos: 'w', size: 50, vol: 80, cd: 0 } },
    sound: { g: 'Действия', n: 'Звук', d: 'проиграть звук в OBS', c: '#ff7a1a', ins: 1, outs: ['далее'], def: { src: '', vol: 80, sec: 0, wait: 'no', cd: 0 } },
    coins: { g: 'Действия', n: 'Выдать мемкоины', d: 'MemeAlerts, неофициальный способ', c: '#ff7a1a', ins: 1, outs: ['выдано', 'не выдано'], def: { coins: 50 } },
    track: { g: 'Действия', n: 'Заказ трека', d: 'в очередь (скоро)', c: '#ff7a1a', ins: 1, outs: [], stub: 'очередь не готова', def: {} },
    auction: { g: 'Действия', n: 'Лот аукциона', d: 'скоро', c: '#ff7a1a', ins: 1, outs: [], stub: 'аукцион не готов', def: {} },
    chat: { g: 'Действия', n: 'Ответ в чат', d: 'от имени стримера (нужен вход в Twitch)', c: '#60a5fa', ins: 1, outs: ['далее'], def: { text: '{user}, спасибо!' } },
    done: { g: 'Статус выкупа', n: 'Выполнено', d: 'закрыть выкуп', c: '#8b5cf6', ins: 1, outs: [], def: {} },
    refund: { g: 'Статус выкупа', n: 'Вернуть баллы', d: 'отменить выкуп', c: '#8b5cf6', ins: 1, outs: [], def: {} }
  };
  var ORDER = ['trigger', 'evfollow', 'evsub', 'evraid', 'cond', 'rand', 'pause', 'alert', 'media', 'sound', 'coins', 'track', 'auction', 'chat', 'done', 'refund'];
  var GROUPS = ['Событие', 'Логика', 'Действия', 'Статус выкупа'];

  // Путь или ссылка: убираем управляющие символы и кавычки (Проводник «Копировать как путь» добавляет их)
  function cleanSrc(v) {
    v = String(v == null ? '' : v).replace(/[\u0000-\u001f\u007f]/g, '').trim();
    if (v.length > 1 && v.charAt(0) === '"' && v.charAt(v.length - 1) === '"') v = v.slice(1, -1).trim();
    return v.slice(0, 300);
  }
  function srcName(src) {
    var s = String(src || '').split(/[?#]/)[0], i = Math.max(s.lastIndexOf('/'), s.lastIndexOf('\\'));
    return s.slice(i + 1);
  }
  // Возвращает '' если файл указан верно, иначе причину (на связи и запуск это не влияет — только подсказка)
  function srcProblem(n) {
    var src = n.p.src, kind = n.t === 'sound' ? 'sound' : n.p.kind;
    if (!src) return 'не указан файл или ссылка.';
    if (!/^https:\/\//i.test(src) && !/^[a-zA-Z]:[\\\/]/.test(src)) return 'нужен путь вида C:\\Папка\\файл.mp3 или ссылка https://…';
    var m = /\.([a-z0-9]{1,5})$/i.exec(srcName(src)), ext = m ? m[1].toLowerCase() : '';
    if (EXT[kind].indexOf(ext) < 0) return 'формат ' + (ext ? '.' + ext : 'не определён') + ' не подходит, нужен ' + EXT[kind].map(function (e) { return '.' + e; }).join(', ') + '.';
    return '';
  }
  function needVal(p) { return p.op !== 'filled' && p.op !== 'empty'; }

  // Перезарядка показа: общее поле для «Алерта», «Медиа» и «Звука»
  var CD = { k: 'cd', l: 'Перезарядка показа, сек', t: 'num', min: 0, max: 3600,
    hint: '0 — без перезарядки. Пока она идёт, нода ничего не показывает, а сценарий идёт дальше. Общая для всех зрителей; правка сценария сбрасывает её.' };

  // Награды, которые выдают мемкоины (вкладка «Мемкоины»): сценарии на них не запускаются. Список ведёт memecoins.js.
  function coinTitles() { return (window.SA && SA.coins && SA.coins.titles) || []; }
  function isCoinReward(name) {
    var s = String(name || '').trim().toLowerCase();
    return !!s && coinTitles().some(function (t) { return String(t).trim().toLowerCase() === s; });
  }
  var COIN_HINT = 'Эта награда выдаёт мемкоины (вкладка «Мемкоины»): монеты и закрытие выкупа делает та вкладка. Сценарий сработает (алерт, звук, картинка), но его ноды «Выдать мемкоины», «Выполнено» и «Вернуть баллы» для неё ничего не делают.';
  var COINS_MAX = 100000;   // тот же предел, что в Rust (flows::engine::COINS_MAX)
  var COINS_NOTE = 'Неофициальный способ, официального пока нет; MemeAlerts может изменить его без предупреждения.';
  function coinsNote() { return (window.SA && SA.coins && SA.coins.note) || COINS_NOTE; }
  var COINS_HELP = 'Выдаёт зрителю, который выкупил награду, столько мемкоинов в MemeAlerts. Выкуп эта нода сама НЕ закрывает: ' +
    'подключите «Выполнено» к выходу «выдано» и «Вернуть баллы» к выходу «не выдано». Выдача идёт общей очередью с вкладкой «Мемкоины», по одной. ' +
    'Ник в MemeAlerts берётся из комментария зрителя к награде (если комментария нет — имя в Twitch); у награды включите «Требовать ввод текста». ' +
    'Работает только для наград, созданных в StreamAssist, и пока выкуп ждёт решения; MemeAlerts должен быть подключён в «Подключениях». ' +
    'В «Тесте выкупа» монеты не выдаются, сценарий идёт по выходу «выдано».';
  function isStart(t) { return t === 'trigger' || !!(TY[t] && TY[t].start); }   // с чего начинается сценарий: выкуп или событие канала
  function hasStart(sc, t) { return sc.nodes.some(function (n) { return n.t === t || (isStart(t) && isStart(n.t)); }); }
  var COIN_ANY_HINT = 'Пусто — сработает на любую награду.';

  // Поля инспектора для ноды (для «Условия» зависят от выбранного)
  function fields(n) {
    var t = n.t, p = n.p;
    if (t === 'trigger') return [{ k: 'reward', l: 'Название награды', t: 'text', max: 45, ph: 'Любая награда',
      hint: isCoinReward(p.reward) ? COIN_HINT : (!String(p.reward || '').trim() && coinTitles().length ? COIN_ANY_HINT : 'Пусто — сработает на любую награду.') }];
    if (t === 'evraid') return [{ k: 'min', l: 'Не меньше зрителей', t: 'num', min: 0, max: 100000, hint: '0 — любой рейд. {user} — кто пришёл, {comment} — сообщение рейда.' }];
    if (isStart(t)) return [];
    if (t === 'cond') {
      var f = [
        { k: 'what', l: 'Что проверяем', t: 'sel', o: Object.keys(WHAT).map(function (k) { return [k, WHAT[k]]; }) },
        { k: 'op', l: 'Условие', t: 'sel', o: OPS[p.what] }
      ];
      if (needVal(p)) f.push(p.what === 'price'
        ? { k: 'val', l: 'Сколько', t: 'text', max: 9, digits: 1 }
        : { k: 'val', l: 'Текст', t: 'text', max: 100 });
      return f;
    }
    if (t === 'rand') return [{ k: 'pct', l: 'Шанс «да», %', t: 'num', min: 0, max: 100 }];
    if (t === 'pause') return [{ k: 'sec', l: 'Сколько секунд ждать', t: 'num', min: 1, max: 600 }];
    if (t === 'alert') return [
      { k: 'text', l: 'Текст карточки', t: 'text', max: 120, hint: '{user} — ник, {reward} — награда, {comment} — комментарий.' },
      { k: 'sec', l: 'Время показа, сек', t: 'num', min: 2, max: 15 }, CD];
    if (t === 'media') {
      var fm = [
        { k: 'kind', l: 'Что показать', t: 'sel', o: Object.keys(KINDS).map(function (k) { return [k, KINDS[k]]; }) },
        { k: 'src', l: 'Файл или ссылка', t: 'text', max: 300, clean: 1, pick: 1, ph: 'C:\\Папка\\файл или https://…',
          hint: 'Нажмите «Выбрать файл…» или вставьте путь / ссылку https://. Форматы: ' + EXT[p.kind].map(function (e) { return '.' + e; }).join(', ') + '. Сам файл в программу не копируется: если его переместить, показ не сработает.' },
        p.kind === 'video'
          ? { k: 'sec', l: 'Ограничить показ, сек', t: 'num', min: 0, max: 120, hint: '0 — видео идёт до конца: длину программа определяет сама. Число больше нуля обрежет показ на этой секунде (если видео короче — оно просто закончится раньше).' }
          : { k: 'sec', l: 'Время показа, сек', t: 'num', min: 0, max: 120, hint: '0 — автоматически (6 секунд). Длину картинки и GIF программа узнать не может, поэтому задайте время сами, если нужно иначе.' },
        { k: 'pos', l: 'Где показать', t: 'sel', o: Object.keys(POS).map(function (k) { return [k, POS[k]]; }),
          hint: p.pos === 'w' ? 'Место и размер задаёт рамка: добавьте виджет «Медиа из сценариев» в «Оверлее» и двигайте его на сцене. Нет рамки — покажем по центру.' : '' }];
      if (p.pos !== 'w') fm.push({ k: 'size', l: 'Размер, % от кадра', t: 'num', min: 10, max: 100 });
      if (p.kind === 'video') fm.push({ k: 'vol', l: 'Громкость видео, %', t: 'num', min: 0, max: 100 });
      fm.push(CD);
      return fm;
    }
    if (t === 'sound') return [
      { k: 'src', l: 'Файл или ссылка', t: 'text', max: 300, clean: 1, pick: 1, ph: 'C:\\Звуки\\fyr.mp3 или https://…',
        hint: 'Звук награды: выберите файл кнопкой ниже или вставьте ссылку https://. Форматы: .mp3, .wav, .ogg. Сам файл в программу не копируется: если его переместить, звука не будет.' },
      { k: 'vol', l: 'Громкость, %', t: 'num', min: 0, max: 100, hint: 'Следующая нода запускается сразу, не дожидаясь конца звука. Для ожидания поставьте после звука «Паузу».' },
      { k: 'sec', l: 'Ограничить звук, сек', t: 'num', min: 0, max: 120, hint: '0 — звук играет до конца: длину программа определяет сама (но не дольше 2 минут). Число больше нуля оборвёт звук на этой секунде.' }, CD];
    if (t === 'coins') return [{ k: 'coins', l: 'Сколько мемкоинов выдать', t: 'num', min: 1, max: COINS_MAX, hint: COINS_HELP }];
    if (t === 'chat') return [{ k: 'text', l: 'Сообщение', t: 'text', max: 200, hint: '{user} — ник зрителя.' }];
    return [];
  }

  // Приводит настройки ноды к допустимым (и при загрузке, и после правок)
  function normP(t, raw) {
    var p = clone(TY[t].def), r = raw && typeof raw === 'object' ? raw : {};
    Object.keys(p).forEach(function (k) { if (typeof r[k] === typeof p[k]) p[k] = r[k]; });
    if (t === 'cond') {
      if (!WHAT[p.what]) p.what = 'comment';
      if (!OPS[p.what].some(function (o) { return o[0] === p.op; })) p.op = OPS[p.what][0][0];
      if (p.what === 'price') p.val = String(p.val).replace(/\D/g, '');
    }
    if (t === 'media') {
      if (!KINDS[p.kind]) p.kind = 'image';
      if (!POS[p.pos]) p.pos = 'w';
    }
    if (t === 'sound') p.wait = 'no';   // «ждать конца звука» пока не поддерживается: следующая нода идёт сразу
    if (t === 'media' || t === 'sound') {
      p.src = cleanSrc(p.src);
      var vv = Math.round(Number(p.vol));   // громкость проверяем всегда, даже когда поле скрыто (у картинки)
      p.vol = isFinite(vv) ? Math.max(0, Math.min(100, vv)) : TY[t].def.vol;
    }
    fields({ t: t, p: p }).forEach(function (f) {
      if (f.t === 'num') {
        var v = Math.round(Number(p[f.k]));
        if (!isFinite(v)) v = TY[t].def[f.k];
        p[f.k] = Math.max(f.min, Math.min(f.max, v));
      } else if (f.t === 'text') p[f.k] = String(p[f.k]).slice(0, f.max);
    });
    return p;
  }

  // Короткая строка на ноде
  function summary(n) {
    var T = TY[n.t], p = n.p;
    if (T.stub) return T.stub;
    if (n.t === 'evraid') return p.min > 0 ? 'от ' + p.min + ' зрителей' : 'любой рейд';
    if (isStart(n.t) && n.t !== 'trigger') return 'любое событие';
    if (n.t === 'trigger') return (p.reward || 'любая награда') + (isCoinReward(p.reward) ? ' · выдаёт мемкоины (вкладка)' : '');
    if (n.t === 'cond') {
      var o = OPS[p.what].filter(function (x) { return x[0] === p.op; })[0];
      return WSHORT[p.what] + ' ' + (o ? o[1] : '') + (needVal(p) && p.val ? ' ' + p.val : '');
    }
    if (n.t === 'rand') return 'шанс «да» ' + p.pct + '%';
    if (n.t === 'pause') return p.sec + ' сек';
    if (n.t === 'alert') return (p.text || 'без текста') + ' · ' + p.sec + ' с';
    if (n.t === 'media') return KINDS[p.kind].toLowerCase() + ' · ' + (srcName(p.src) || 'файл не выбран') + (p.sec > 0 ? ' · ' + p.sec + ' с' : ' · авто');
    if (n.t === 'sound') return (srcName(p.src) || 'файл не выбран') + ' · ' + p.vol + '%' + (p.sec > 0 ? ' · ' + p.sec + ' с' : '');
    if (n.t === 'coins') return p.coins + ' шт. · MemeAlerts';
    if (n.t === 'chat') return p.text || 'пустое сообщение';
    return T.n;
  }

  // ---- Данные ----------------------------------------------------------------------------
  function demo() {
    function N(id, t, x, y, p) { return { id: id, t: t, x: x, y: y, p: normP(t, p) }; }
    return {
      name: 'Привет, здоровяк', on: false, seq: 9,   // пример: выключен, чтобы случайно не обработать настоящие выкупы
      nodes: [
        N('n1', 'trigger', 16, 160, { reward: 'Привет, здоровяк' }),
        N('n2', 'cond', 212, 140, {}),
        N('n3', 'alert', 408, 40, { text: '{user}: {reward}', sec: 6 }),
        N('n4', 'done', 604, 40, {}),
        N('n5', 'chat', 408, 230, { text: '{user}, нужен текст' }),
        N('n6', 'refund', 604, 230, {}),
        N('n7', 'track', 212, 340, {}),
        N('n8', 'auction', 408, 380, {})
      ],
      links: [{ a: 'n1', k: 0, b: 'n2' }, { a: 'n2', k: 0, b: 'n3' }, { a: 'n2', k: 1, b: 'n5' }, { a: 'n3', k: 0, b: 'n4' }, { a: 'n5', k: 0, b: 'n6' }]
    };
  }
  function emptySc(name) {
    // Новый сценарий создаётся выключенным, как пресеты: стример включает его сам, когда настроит (иначе сработает на любой выкуп)
    return { name: name, on: false, seq: 2, nodes: [{ id: 'n1', t: 'trigger', x: 40, y: 60, p: normP('trigger') }], links: [] };
  }
  function num(v, lo, hi, d) { v = Number(v); return isFinite(v) ? Math.max(lo, Math.min(hi, v)) : d; }

  function sanitizeSc(raw) {
    if (!raw || typeof raw !== 'object' || !Array.isArray(raw.nodes)) return null;
    var sc = { name: String(raw.name || 'Сценарий').slice(0, 40), on: raw.on !== false, seq: 1, nodes: [], links: [] }, ids = {};
    raw.nodes.slice(0, MAXN).forEach(function (r) {
      if (!r || !TY[r.t] || typeof r.id !== 'string' || !/^n\d{1,6}$/.test(r.id) || ids[r.id]) return;
      if (TY[r.t].uniq && hasStart(sc, r.t)) return;
      ids[r.id] = 1;
      sc.seq = Math.max(sc.seq, parseInt(r.id.slice(1), 10) + 1);
      sc.nodes.push({ id: r.id, t: r.t, x: num(r.x, -CL, CL, 0), y: num(r.y, -CL, CL, 0), p: normP(r.t, r.p) });
    });
    (Array.isArray(raw.links) ? raw.links : []).slice(0, 300).forEach(function (l) {
      if (!l) return;
      var a = byId(sc, l.a), b = byId(sc, l.b);
      if (a && b) tryAdd(sc, a, Number(l.k), b);
    });
    return sc;
  }
  // Собирает данные редактора из сохранённого (localStorage или Rust) с проверкой каждой ноды. null — там нет сценариев.
  function fromRaw(raw) {
    if (!raw || !Array.isArray(raw.sc)) return null;
    var X = { cur: 0, sc: raw.sc.slice(0, MAXSC).map(sanitizeSc).filter(Boolean) };
    if (!X.sc.length) return null;
    X.cur = Math.max(0, Math.min(X.sc.length - 1, parseInt(raw.cur, 10) || 0));
    X.z = num(raw.z, ZMIN, ZMAX, 1);
    X.px = num(raw.px, -1e5, 1e5, 30); X.py = num(raw.py, -1e5, 1e5, 30);
    return X;
  }
  var fromLocal = false;   // сценарии взяты из localStorage (а не демо): при первом запуске с Rust их нужно перенести
  function load() {
    var D = null;
    try { D = fromRaw(JSON.parse(localStorage.getItem(KEY))); } catch (e) { D = null; }
    fromLocal = !!D;
    if (!D) D = { cur: 0, z: 1, px: 30, py: 30, sc: [demo()] };
    return D;
  }

  var SAAPI = window.SA && window.SA.api, inApp = !!(SAAPI && SAAPI.inApp), touched = false, errAt = 0;
  var D = load(), selN = null, selL = null, selSet = {}, clip = null, z = 1, zm = D.z || 1, nodeEls = {}, saveT = 0;
  var cv, sz, inner, svg, delArm = 0;

  function cur() { return D.sc[D.cur]; }
  function byId(sc, id) { for (var i = 0; i < sc.nodes.length; i++) if (sc.nodes[i].id === id) return sc.nodes[i]; return null; }
  function save() {
    if (typeof refreshIssues === 'function') refreshIssues();
    clearTimeout(saveT);
    saveT = setTimeout(flush, 300);
  }
  function flush() {
    clearTimeout(saveT);
    touched = true;
    try { localStorage.setItem(KEY, JSON.stringify(D)); } catch (e) { /* хранилище недоступно — работаем без сохранения */ }
    // Ошибку уже показал sendRust() тостом; здесь её гасим, иначе необработанный promise после 3 правок открывает окно аварии (crash.js)
    sendRust().catch(function () {});
  }
  // В приложении сценарии хранит и запускает Rust: отправляем ему каждое сохранение (не чаще раза в 300 мс — так вызывается flush)
  function sendRust() {
    if (!inApp) return Promise.resolve();
    return SAAPI.flowsSave(clone(D)).catch(function (e) {
      if (Date.now() - errAt > 10000) { errAt = Date.now(); say('Сценарии не сохранены в программе: ' + (e && e.message ? e.message : 'неизвестная ошибка')); }
      throw e;
    });
  }
  // При запуске берём сценарии у Rust. Нет там ничего, а в localStorage были — переносим их, но ВЫКЛЮЧЕННЫМИ:
  // раньше они не запускались, и включать их на настоящих выкупах стример должен сам.
  function adopt() {
    if (!inApp) return;
    SAAPI.flowsGet().then(function (raw) {
      if (touched) return;   // за время ответа что-то успели поменять — не затираем
      var X = fromRaw(raw);
      if (X) { D = X; zm = D.z || 1; renderAll(true); return; }
      if (fromLocal) {
        D.sc.forEach(function (s) { s.on = false; });
        renderSwitch(); flush();
        say('Сценарии перенесены в программу и выключены. Включите нужные переключателем «Включён».');
      }
    }).catch(function () { /* Rust не ответил — работаем с тем, что в localStorage */ });
  }

  // ---- История: Ctrl+Z / Ctrl+Y, как в редакторе виджетов -----------------------------------
  // Снимок — все сценарии целиком (без положения холста). hist(ключ) вызывается ПЕРЕД правкой; одинаковый ключ подряд
  // (набор текста, стрелки) склеивается в один шаг. Не больше HMAX шагов.
  var HMAX = 60, past = [], future = [], hKey = '', hAt = 0;
  function snapStr() { return JSON.stringify({ cur: D.cur, sc: D.sc }); }
  function histBtns() {
    var u = $i('ptUndo'), r = $i('ptRedo');
    if (u) u.disabled = !past.length;
    if (r) r.disabled = !future.length;
  }
  function hist(key) {
    var now = Date.now();
    if (key && key === hKey && now - hAt < 1500) { hAt = now; return; }
    hKey = key || ''; hAt = now;
    past.push(snapStr());
    if (past.length > HMAX) past.shift();
    future = [];
    histBtns();
  }
  function histReset() { past = []; future = []; hKey = ''; histBtns(); }
  function restore(str) {
    var o = JSON.parse(str), keep = { px: D.px, py: D.py };
    D.sc = o.sc; D.cur = Math.max(0, Math.min(o.cur, D.sc.length - 1));
    D.px = keep.px; D.py = keep.py;
    hKey = ''; resetDel(); renderAll(true); save(); histBtns();
  }
  function undo() {
    var now = snapStr(), prev;
    while (past.length) { prev = past.pop(); if (prev !== now) break; prev = null; }
    if (!prev) { histBtns(); say('Нечего отменять'); return; }
    future.push(now); restore(prev);
  }
  function redo() {
    var now = snapStr(), nxt;
    while (future.length) { nxt = future.pop(); if (nxt !== now) break; nxt = null; }
    if (!nxt) { histBtns(); say('Нечего возвращать'); return; }
    past.push(now); restore(nxt);
  }

  // ---- Связи: правила --------------------------------------------------------------------
  function reaches(sc, fromId, toId) {
    var seen = {}, st = [fromId];
    while (st.length) {
      var id = st.pop();
      if (id === toId) return true;
      if (seen[id]) continue;
      seen[id] = 1;
      sc.links.forEach(function (l) { if (l.a === id) st.push(l.b); });
    }
    return false;
  }
  // Возвращает '' если связь можно сделать, иначе причину
  function why(sc, a, k, b) {
    if (a === b) return 'Нельзя соединить ноду саму с собой';
    if (!(k >= 0 && k < TY[a.t].outs.length)) return 'У ноды нет такого выхода';
    if (!TY[b.t].ins) return 'У ноды «' + TY[b.t].n + '» нет входа';
    if (reaches(sc, b.id, a.id)) return 'Так получится замкнутый круг';
    return '';
  }
  function tryAdd(sc, a, k, b) {
    if (why(sc, a, k, b)) return false;
    sc.links = sc.links.filter(function (l) { return !(l.a === a.id && l.k === k); }); // у выхода одна связь
    sc.links.push({ a: a.id, k: k, b: b.id });
    return true;
  }

  // ---- Геометрия -------------------------------------------------------------------------
  // Шапка 29, отступ 6, строки по 28, рамка сверху 3: считаем без чтения вёрстки, чтобы работало и на скрытой странице
  function pos(n, kind, k) {
    var T = TY[n.t], y0 = n.y + 3 + 29 + 6 + 14, r0 = T.ins ? 1 : 0;
    return kind === 'in' ? { x: n.x, y: y0 } : { x: n.x + NW, y: y0 + (r0 + 1 + k) * 28 };
  }
  function curve(a, b) {
    var dx = Math.max(40, Math.abs(b.x - a.x) / 2);
    return 'M' + a.x + ' ' + a.y + ' C' + (a.x + dx) + ' ' + a.y + ' ' + (b.x - dx) + ' ' + b.y + ' ' + b.x + ' ' + b.y;
  }
  function snap(v) { return Math.round(v / GRID) * GRID; }
  function sv(tag, cls) { var e = document.createElementNS(NS, tag); if (cls) e.setAttribute('class', cls); return e; }

  function nodeH(n) { return 3 + 29 + 6 + ((TY[n.t].ins ? 1 : 0) + 1 + TY[n.t].outs.length) * 28 + 9; }
  // Вид холста: сдвиг (px, py в пикселях окна) и масштаб zm. Холст бесконечный: двигать можно куда угодно,
  // ноды могут стоять и в отрицательных координатах.
  function fit() {
    inner.style.transform = 'translate(' + D.px + 'px,' + D.py + 'px) scale(' + zm + ')';
    cv.style.backgroundSize = 22 * zm + 'px ' + 22 * zm + 'px';
    cv.style.backgroundPosition = D.px + 'px ' + D.py + 'px';
  }
  function zoomLabel() { var b = $i('ptZr'); if (b) b.textContent = Math.round(zm * 100) + '%'; }
  // Масштаб вокруг точки (cx, cy — в пикселях окна холста): точка под курсором остаётся на месте
  function setZoom(nz, cx, cy) {
    nz = Math.max(ZMIN, Math.min(ZMAX, nz));
    if (Math.abs(nz - zm) < 0.001) return;
    if (cx == null) { cx = cv.clientWidth / 2; cy = cv.clientHeight / 2; }
    var lx = (cx - D.px) / zm, ly = (cy - D.py) / zm;
    zm = nz; D.z = nz;
    D.px = cx - lx * zm; D.py = cy - ly * zm;
    fit(); zoomLabel(); save();
  }
  // Показать все ноды сразу (по центру окна)
  function fitAll(noSave) {   // noSave: только вид, без сохранения (автоподгонка при первом показе не должна мешать adopt())
    var sc = cur();
    if (!sc.nodes.length) { zm = 1; D.z = 1; D.px = 30; D.py = 30; fit(); zoomLabel(); return; }
    var x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9;
    sc.nodes.forEach(function (n) {
      x0 = Math.min(x0, n.x); y0 = Math.min(y0, n.y);
      x1 = Math.max(x1, n.x + NW); y1 = Math.max(y1, n.y + nodeH(n));
    });
    var cw = cv.clientWidth || 800, ch = cv.clientHeight || 500;
    zm = Math.max(ZMIN, Math.min(1, cw / (x1 - x0 + 80), ch / (y1 - y0 + 80))); D.z = zm;
    D.px = (cw - (x1 - x0) * zm) / 2 - x0 * zm; D.py = (ch - (y1 - y0) * zm) / 2 - y0 * zm;
    fit(); zoomLabel(); if (!noSave) save();
  }

  function drawLinks() {
    var sc = cur();
    svg.textContent = '';
    var outs = {}, ins = {};
    sc.links.forEach(function (l) {
      var a = byId(sc, l.a), b = byId(sc, l.b);
      if (!a || !b) return;
      outs[l.a + ':' + l.k] = 1; ins[l.b] = 1;
      var d = curve(pos(a, 'out', l.k), pos(b, 'in', 0)), key = l.a + ':' + l.k;
      var v = sv('path', 'v' + (selL === key ? ' on' : ''));
      v.setAttribute('d', d); v.setAttribute('style', 'color:' + TY[a.t].c);
      var h = sv('path', 'h');
      h.setAttribute('d', d);
      h.addEventListener('pointerdown', function (e) { e.stopPropagation(); selectLink(key); });
      svg.appendChild(v); svg.appendChild(h);
    });
    Object.keys(nodeEls).forEach(function (id) {
      nodeEls[id].querySelectorAll('.pp').forEach(function (p) {
        var on = p.classList.contains('in') ? ins[id] : outs[id + ':' + p.dataset.k];
        p.classList.toggle('ln', !!on);
      });
    });
  }

  // ---- Рисование нод ---------------------------------------------------------------------
  function mkNode(n) {
    var T = TY[n.t], d = el('div', 'nd' + (T.stub ? ' stub' : '') + (selSet[n.id] ? ' sel' : ''));
    d.dataset.id = n.id; d.dataset.t = n.t;
    d.style.left = n.x + 'px'; d.style.top = n.y + 'px'; d.style.setProperty('--c', T.c);
    var h = el('h4'); h.appendChild(el('span', null, T.n));
    if (T.stub) h.appendChild(el('em', null, 'скоро'));
    d.appendChild(h);
    var nb = el('div', 'nb');
    if (T.ins) { var ri = el('div', 'pr i', 'вход'); ri.appendChild(portEl(n, 'in', 0)); nb.appendChild(ri); }
    var rt = el('div', 'pr t'), tx = el('span', 'tx', summary(n));
    tx.title = tx.textContent; rt.appendChild(tx); nb.appendChild(rt);
    T.outs.forEach(function (name, k) { var ro = el('div', 'pr o', name); ro.appendChild(portEl(n, 'out', k)); nb.appendChild(ro); });
    d.appendChild(nb);
    d.addEventListener('pointerdown', function (e) { nodeDown(e, n, d); });
    nodeEls[n.id] = d;
    inner.appendChild(d);
    return d;
  }
  function portEl(n, kind, k) {
    var p = el('i', 'pp ' + kind); p.dataset.k = k;
    p.addEventListener('pointerdown', function (e) { if (kind === 'out') portDown(e, n, k); else portDownIn(e, n); });
    return p;
  }
  function refreshNode(n) {
    var d = nodeEls[n.id]; if (!d) return;
    var tx = d.querySelector('.tx'); tx.textContent = summary(n); tx.title = tx.textContent;
  }

  // ---- Перетаскивание нод ----------------------------------------------------------------
  function nodeDown(e, n, d) {
    if (e.button !== 0 || (e.target.closest && e.target.closest('.pp'))) return;
    e.preventDefault(); e.stopPropagation();
    if (e.shiftKey || e.ctrlKey || e.metaKey) { toggleSel(n.id); return; } // добавить/убрать из выделения
    var wasMulti = !!selSet[n.id] && selCount() > 1;   // тянем уже выделенную группу — выделение не сбрасываем
    if (!wasMulti) selectNode(n.id);
    var sc = cur(), group = selIds().map(function (id) { return byId(sc, id); }).filter(Boolean)
      .map(function (m) { return { m: m, x: m.x, y: m.y }; });
    var sx = e.clientX, sy = e.clientY, ox = n.x, oy = n.y, moved = false;
    group.forEach(function (g) { nodeEls[g.m.id].style.zIndex = ++z; });
    function mv(ev) {
      var dx = (ev.clientX - sx) / zm, dy = (ev.clientY - sy) / zm;
      if (!moved && Math.abs(dx) + Math.abs(dy) < 4) return;
      if (!moved) { moved = true; hist(); group.forEach(function (g) { nodeEls[g.m.id].classList.add('drag'); }); }
      var ddx = snap(ox + dx) - ox, ddy = snap(oy + dy) - oy;   // вся группа двигается на одно и то же расстояние
      group.forEach(function (g) {
        g.m.x = Math.max(-CL, Math.min(CL, g.x + ddx)); g.m.y = Math.max(-CL, Math.min(CL, g.y + ddy));
        nodeEls[g.m.id].style.left = g.m.x + 'px'; nodeEls[g.m.id].style.top = g.m.y + 'px';
      });
      drawLinks();
    }
    function up() {
      document.removeEventListener('pointermove', mv);
      document.removeEventListener('pointerup', up);
      document.removeEventListener('pointercancel', up);
      group.forEach(function (g) { if (nodeEls[g.m.id]) nodeEls[g.m.id].classList.remove('drag'); });
      if (moved) save(); else if (wasMulti) selectNode(n.id);  // простой щелчок по группе — оставить только эту ноду
    }
    document.addEventListener('pointermove', mv);
    document.addEventListener('pointerup', up);
    document.addEventListener('pointercancel', up);
  }

  // ---- Протягивание связи ----------------------------------------------------------------
  function portDown(e, n, k) {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    selectNode(n.id);
    var sc = cur(), a = pos(n, 'out', k);
    var tmp = sv('path', 'tmp'); tmp.setAttribute('style', 'color:' + TY[n.t].c);
    svg.appendChild(tmp);
    inner.classList.add('pt-linking');
    function mv(ev) {
      var r = inner.getBoundingClientRect();
      tmp.setAttribute('d', curve(a, { x: (ev.clientX - r.left) / zm, y: (ev.clientY - r.top) / zm }));
    }
    function up(ev) {
      document.removeEventListener('pointermove', mv);
      document.removeEventListener('pointerup', up);
      document.removeEventListener('pointercancel', up);
      inner.classList.remove('pt-linking');
      tmp.remove();
      if (ev.type === 'pointercancel') return;
      var t = document.elementFromPoint(ev.clientX, ev.clientY), nd = t && t.closest ? t.closest('.nd') : null;
      if (!nd) return;
      var b = byId(sc, nd.dataset.id);
      if (!b) return;
      var bad = why(sc, n, k, b);
      if (bad) { say(bad); return; }
      hist(); tryAdd(sc, n, k, b);
      drawLinks(); renderInsp(); save();
    }
    document.addEventListener('pointermove', mv);
    document.addEventListener('pointerup', up);
    document.addEventListener('pointercancel', up);
  }

  // Связь «наоборот»: тянем от входа к выходу другой ноды (отпустить на кружке выхода или на самой ноде)
  function portDownIn(e, n) {
    if (e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    selectNode(n.id);
    var sc = cur(), b = pos(n, 'in', 0);
    var tmp = sv('path', 'tmp'); tmp.setAttribute('style', 'color:' + TY[n.t].c);
    svg.appendChild(tmp);
    inner.classList.add('pt-linking-r');
    function mv(ev) {
      var r = inner.getBoundingClientRect();
      tmp.setAttribute('d', curve({ x: (ev.clientX - r.left) / zm, y: (ev.clientY - r.top) / zm }, b));
    }
    function up(ev) {
      document.removeEventListener('pointermove', mv);
      document.removeEventListener('pointerup', up);
      document.removeEventListener('pointercancel', up);
      inner.classList.remove('pt-linking-r');
      tmp.remove();
      if (ev.type === 'pointercancel') return;
      var t = document.elementFromPoint(ev.clientX, ev.clientY), nd = t && t.closest ? t.closest('.nd') : null;
      if (!nd) return;
      var a = byId(sc, nd.dataset.id);
      if (!a) return;
      var k = -1, pp = t.closest('.pp');
      if (pp && pp.classList.contains('out')) k = parseInt(pp.dataset.k, 10);
      else if (TY[a.t].outs.length) { // отпустили на самой ноде: берём первый свободный выход
        k = 0;
        for (var i = 0; i < TY[a.t].outs.length; i++) {
          if (!sc.links.some(function (l) { return l.a === a.id && l.k === i; })) { k = i; break; }
        }
      }
      if (k < 0) { say('У ноды «' + TY[a.t].n + '» нет выхода'); return; }
      var bad = why(sc, a, k, n);
      if (bad) { say(bad); return; }
      tryAdd(sc, a, k, n);
      drawLinks(); renderInsp(); save();
    }
    document.addEventListener('pointermove', mv);
    document.addEventListener('pointerup', up);
    document.addEventListener('pointercancel', up);
  }

  // ---- Выделение, добавление, удаление ---------------------------------------------------
  function selIds() { return Object.keys(selSet); }
  function selCount() { return selIds().length; }
  // Выделение нод: ids — список id. quiet — не перерисовывать инспектор (во время рамки выделения)
  function setSel(ids, quiet) {
    selSet = {}; ids.forEach(function (i) { selSet[i] = 1; });
    selN = ids.length === 1 ? ids[0] : null; selL = null;
    Object.keys(nodeEls).forEach(function (k) { nodeEls[k].classList.toggle('sel', !!selSet[k]); });
    drawLinks();
    if (!quiet) renderInsp();
  }
  function selectNode(id) { setSel([id]); }
  function toggleSel(id) {
    var ids = selIds(), i = ids.indexOf(id);
    if (i >= 0) ids.splice(i, 1); else ids.push(id);
    setSel(ids);
  }
  function selectLink(key) {
    selL = key; selN = null; selSet = {};
    Object.keys(nodeEls).forEach(function (k) { nodeEls[k].classList.remove('sel'); });
    drawLinks(); renderInsp();
  }
  function deselect() {
    if (!selCount() && selL == null) return;
    setSel([]);
  }
  function addNode(type, at) {
    var sc = cur(), T = TY[type];
    if (T.uniq && hasStart(sc, type)) { say('У сценария уже есть начало — удалите его, чтобы поставить «' + T.n + '»'); return; }
    if (sc.nodes.length >= MAXN) { say('В сценарии не больше ' + MAXN + ' нод'); return; }
    hist();
    var c = sc.nodes.length % 8;
    var x = at ? at.x : (30 - D.px) / zm + c * 22, y = at ? at.y : (30 - D.py) / zm + c * 22;
    var n = { id: 'n' + sc.seq++, t: type, x: Math.max(-CL, Math.min(CL, snap(x))), y: Math.max(-CL, Math.min(CL, snap(y))), p: normP(type) };
    sc.nodes.push(n);
    mkNode(n).style.zIndex = ++z;
    fit(); selectNode(n.id); save();
  }
  function removeNodes(ids) {
    hist();
    var sc = cur(), gone = {};
    ids.forEach(function (i) { gone[i] = 1; });
    sc.nodes = sc.nodes.filter(function (n) { return !gone[n.id]; });
    sc.links = sc.links.filter(function (l) { return !gone[l.a] && !gone[l.b]; });
    ids.forEach(function (id) { if (nodeEls[id]) { nodeEls[id].remove(); delete nodeEls[id]; } });
    selN = null; selL = null; selSet = {};
    drawLinks(); renderInsp(); save();
  }
  function removeNode(id) { removeNodes([id]); }
  // Копирование: в памяти (между сценариями тоже работает). Связи копируются только между выбранными нодами.
  function copySel() {
    var sc = cur(), ids = selSet, nodes = sc.nodes.filter(function (n) { return ids[n.id]; });
    if (!nodes.length) return;
    clip = {
      n: 0,
      nodes: nodes.map(function (n) { return { id: n.id, t: n.t, x: n.x, y: n.y, p: clone(n.p) }; }),
      links: sc.links.filter(function (l) { return ids[l.a] && ids[l.b]; }).map(clone)
    };
  }
  function pasteClip() {
    if (!clip || !clip.nodes.length) { say('Сначала скопируйте ноды (Ctrl+C)'); return; }
    hist();
    var sc = cur(), off = GRID * 2 * (++clip.n), map = {}, made = [], full = false;
    clip.nodes.forEach(function (c) {
      if (TY[c.t].uniq && hasStart(sc, c.t)) return; // «Выкуп награды» в сценарии один
      if (sc.nodes.length >= MAXN) { full = true; return; }
      var n = { id: 'n' + sc.seq++, t: c.t, x: Math.max(-CL, Math.min(CL, c.x + off)), y: Math.max(-CL, Math.min(CL, c.y + off)), p: normP(c.t, c.p) };
      sc.nodes.push(n); mkNode(n).style.zIndex = ++z; map[c.id] = n.id; made.push(n.id);
    });
    clip.links.forEach(function (l) { if (map[l.a] && map[l.b]) sc.links.push({ a: map[l.a], k: l.k, b: map[l.b] }); });
    if (full) say('В сценарии не больше ' + MAXN + ' нод');
    if (!made.length) { if (!full) say('Нечего вставлять: «Выкуп награды» в сценарии уже есть'); return; }
    setSel(made); save();
  }
  function moveSel(dx, dy) {
    hist('mv');
    var sc = cur();
    selIds().forEach(function (id) {
      var n = byId(sc, id); if (!n) return;
      n.x = Math.max(-CL, Math.min(CL, n.x + dx)); n.y = Math.max(-CL, Math.min(CL, n.y + dy));
      nodeEls[id].style.left = n.x + 'px'; nodeEls[id].style.top = n.y + 'px';
    });
    drawLinks(); save();
  }
  function alignSel(axis) {
    var sc = cur(), ns = selIds().map(function (id) { return byId(sc, id); }).filter(Boolean);
    if (ns.length < 2) return;
    hist();
    var v = Math.min.apply(null, ns.map(function (n) { return n[axis]; }));
    ns.forEach(function (n) { n[axis] = v; nodeEls[n.id].style[axis === 'x' ? 'left' : 'top'] = v + 'px'; });
    drawLinks(); save();
  }
  function removeLink(key) {
    hist();
    var sc = cur();
    sc.links = sc.links.filter(function (l) { return l.a + ':' + l.k !== key; });
    selL = null; drawLinks(); renderInsp(); save();
  }

  // ---- Инспектор -------------------------------------------------------------------------
  function reachable(sc) {
    var seen = {}, st = [];
    sc.nodes.forEach(function (n) { if (isStart(n.t)) st.push(n.id); });
    while (st.length) {
      var id = st.pop();
      if (seen[id]) continue;
      seen[id] = 1;
      sc.links.forEach(function (l) { if (l.a === id) st.push(l.b); });
    }
    return seen;
  }
  function problems(sc) {
    var out = [], ok = reachable(sc);
    if (!sc.nodes.some(function (n) { return isStart(n.t); })) out.push('Нет начала: добавьте «Выкуп награды» или событие (фоллоу, подписка, рейд).');
    sc.nodes.forEach(function (n) {
      if (!isStart(n.t) && !ok[n.id]) out.push('Нода «' + TY[n.t].n + '» не связана с триггером.');
    });
    sc.nodes.forEach(function (n) {
      if (n.t !== 'coins' || !ok[n.id]) return;
      var linked = function (k) { return sc.links.some(function (l) { return l.a === n.id && l.k === k; }); };
      if (!linked(0)) out.push('«Выдать мемкоины»: к выходу «выдано» ничего не подключено — после выдачи выкуп останется в очереди Twitch (подключите «Выполнено»).');
      if (!linked(1)) out.push('«Выдать мемкоины»: к выходу «не выдано» ничего не подключено — если выдать не получится, баллы не вернутся (подключите «Вернуть баллы»).');
    });
    sc.nodes.forEach(function (n) {
      if (n.t !== 'media' && n.t !== 'sound') return;
      var b = srcProblem(n);
      if (b) out.push('«' + TY[n.t].n + '»: ' + b);
    });
    if (out.length > 4) { var more = out.length - 3; out = out.slice(0, 3); out.push('…и ещё ' + more); }
    return out;
  }
  // Что не так с нодой и что из-за этого будет: '' — всё в порядке. Показывается на самой ноде (значок ⚠) и в инспекторе.
  function nodeIssue(n, sc, ok) {
    var T = TY[n.t];
    if (n.t === 'trigger') {
      var rw = String(n.p.reward || '').trim();
      if (isCoinReward(rw)) return 'Награду ведёт вкладка «Мемкоины»: ноды выдачи и закрытия выкупа здесь ничего не делают.';
      var R = window.SA && SA.rewards, list = R && R.signed() ? R.list() : null;
      if (rw && list && !list.some(function (r) { return r.title.trim().toLowerCase() === rw.toLowerCase(); })) return 'Награды «' + rw + '» нет на Twitch: сценарий не сработает.';
      if (!sc.links.some(function (l) { return l.a === n.id; })) return 'К выходу ничего не подключено: после выкупа ничего не произойдёт.';
      return '';
    }
    if (isStart(n.t)) return sc.links.some(function (l) { return l.a === n.id; }) ? '' : 'К выходу ничего не подключено: при событии ничего не произойдёт.';
    if (!ok[n.id]) {
      // неверный файл показываем и у несвязанной ноды: иначе .exe, http:// или пустой путь заметят только после подключения
      var sp = (n.t === 'media' || n.t === 'sound') ? srcProblem(n) : '';
      return 'Не связана с «Выкупом награды»: нода будет проигнорирована.' + (sp ? ' ' + sp.charAt(0).toUpperCase() + sp.slice(1) : '');
    }
    if (T.stub) return T.outs.length ? 'Пока не работает: нода будет пропущена.' : 'Пока не работает: ветка здесь закончится, выкуп останется в очереди Twitch.';
    if (n.t === 'media' || n.t === 'sound') {
      var b = srcProblem(n);
      if (b) return b.charAt(0).toUpperCase() + b.slice(1) + ' Нода будет пропущена.';
    }
    return '';
  }
  // Перерисовывает значки проблем на всех нодах (дёшево: нод не больше 60)
  function refreshIssues() {
    var sc = cur(); if (!sc) return;
    var ok = reachable(sc);
    sc.nodes.forEach(function (n) {
      var d = nodeEls[n.id]; if (!d) return;
      var why = nodeIssue(n, sc, ok), h = d.querySelector('h4'), w = d.querySelector('.wn');
      d.classList.toggle('bad', !!why);
      if (why && !w) { w = el('b', 'wn', '⚠'); h.appendChild(w); }
      if (w) { if (why) { w.dataset.tip = why; w.setAttribute('aria-label', why); if (tipOn === w && tipEl) tipEl.textContent = why; } else { if (tipOn === w) tipHide(); w.remove(); } }
    });
  }
  function badBox(lines) {
    if (!lines.length) return null;
    var b = el('div', 'pt-bad');
    lines.forEach(function (t) { b.appendChild(el('div', null, t)); });
    return b;
  }
  // ---- Подсказки в формате «?» (как у заголовка «Слои»): значок рядом с названием, текст — во всплывающем окошке ----
  // Окошко одно на всю страницу и рисуется поверх всего (position: fixed), поэтому его не обрезает ни инспектор, ни холст.
  var tipEl = null, tipOn = null;
  function qmark(text) {
    var q = el('span', 'qh', '?');
    q.tabIndex = 0; q.setAttribute('role', 'note'); q.setAttribute('aria-label', text); q.dataset.tip = text;
    return q;
  }
  function capOf(label, hint) {   // подпись поля: текст + «?»
    var c = el('span', 'pt-cap'); c.appendChild(document.createTextNode(label));
    if (hint) c.appendChild(qmark(hint));
    return c;
  }
  function tipHide() { if (tipEl) tipEl.classList.remove('on'); tipOn = null; }
  function tipShow(t) {
    if (tipOn === t) return;
    if (!tipEl) { tipEl = el('div', 'qt pt-float'); tipEl.setAttribute('role', 'tooltip'); document.body.appendChild(tipEl); }
    tipEl.textContent = t.dataset.tip || '';
    tipEl.classList.add('on'); tipOn = t;
    var r = t.getBoundingClientRect(), w = tipEl.offsetWidth, h = tipEl.offsetHeight;
    var left = Math.max(8, Math.min(r.left - 4, window.innerWidth - w - 8)), top = r.bottom + 8;
    if (top + h > window.innerHeight - 8) top = Math.max(8, r.top - h - 8);
    tipEl.style.left = left + 'px'; tipEl.style.top = top + 'px';
  }
  function bindTips() {
    function find(e) { var t = e.target && e.target.closest ? e.target.closest('#points [data-tip]') : null; return t; }
    document.addEventListener('mouseover', function (e) { var t = find(e); if (t) tipShow(t); else if (tipOn) tipHide(); });
    document.addEventListener('focusin', function (e) { var t = find(e); if (t) tipShow(t); else if (tipOn) tipHide(); });
    document.addEventListener('focusout', tipHide);
    document.addEventListener('pointerdown', tipHide, true);
    document.addEventListener('scroll', tipHide, true);
    document.addEventListener('keydown', function (e) { if (e.key === 'Escape') tipHide(); });
  }

  // ---- «Выкуп награды»: любая / существующая / создать новую ---------------------------------
  // Режим — только вид окна (в сценарии хранится одно: название награды, пусто = любая).
  var tmode = {}, tform = {}, newArm = 0;
  function trigKey(n) { return D.cur + ':' + n.id; }
  function trigMode(n) { return tmode[trigKey(n)] || (n.p.reward ? 'existing' : 'any'); }
  function setReward(n, title) { hist(); n.p.reward = String(title || '').slice(0, 45); refreshNode(n); save(); }
  function rewardPicker(n) {
    var R = window.SA && SA.rewards, box = document.createDocumentFragment(), key = trigKey(n), mode = trigMode(n);
    var lab = el('label', 'fl'), sel = el('select');
    var f0 = fields(n)[0];
    lab.appendChild(capOf('Для какой награды', mode === 'any' ? f0.hint : ''));
    [['any', 'Любая награда'], ['existing', 'Существующая награда'], ['new', 'Создать новую награду']].forEach(function (o) {
      var op = el('option', null, o[1]); op.value = o[0]; sel.appendChild(op);
    });
    sel.value = mode;
    sel.addEventListener('change', function () {
      tmode[key] = sel.value;
      if (sel.value === 'any' && n.p.reward) setReward(n, '');
      if (sel.value === 'existing' && R && R.signed() && R.list() === null) R.load().then(null, function () {});
      renderInsp();
    });
    lab.appendChild(sel); box.appendChild(lab);
    if (mode === 'any') return box;
    if (mode === 'existing') {
      var list = R && R.signed() ? R.list() : null;
      if (!list) {
        box.appendChild(el('div', 'pt-hint', R && R.signed() ? 'Загружаем список наград…' : 'Войдите в Twitch в разделе «Подключения», чтобы выбрать награду из списка. Пока название можно ввести вручную.'));
        box.appendChild(mkField(n, f0, renderInsp));
        return box;
      }
      var l2 = el('label', 'fl'), rs = el('select');
      l2.appendChild(capOf('Награда', list.length ? f0.hint.replace('Пусто — сработает на любую награду.', 'Сценарий сработает на выбранную награду.') : ''));
      var cur0 = String(n.p.reward || ''), found = false;
      var ph = el('option', null, '— выберите награду —'); ph.value = ''; rs.appendChild(ph);
      list.forEach(function (r) {
        var op = el('option', null, r.title + ' · ' + r.cost + (r.enabled ? '' : ' · выключена')); op.value = r.title;
        if (r.title.trim().toLowerCase() === cur0.trim().toLowerCase()) found = true;
        rs.appendChild(op);
      });
      if (cur0 && !found) { var ex = el('option', null, '«' + cur0 + '» — нет на Twitch'); ex.value = cur0; rs.appendChild(ex); }
      rs.value = cur0;
      if (rs.value !== cur0) rs.value = '';
      rs.addEventListener('change', function () { setReward(n, rs.value); renderInsp(); });
      l2.appendChild(rs); box.appendChild(l2);
      var rr = el('button', 'pt-mb', '↻ Обновить список');
      rr.onclick = function () { rr.disabled = true; R.load().then(function () { renderInsp(); }, function (e) { say(e && e.message ? e.message : 'Не удалось обновить'); renderInsp(); }); };
      box.appendChild(rr);
      if (!list.length) box.appendChild(el('div', 'pt-hint', 'На канале пока нет наград — создайте новую.'));
      return box;
    }
    // создать новую
    var F = tform[key] || (tform[key] = { title: '', cost: '100', ask: false, busy: false });
    if (!R || !R.signed()) {
      box.appendChild(el('div', 'pt-hint', 'Войдите в Twitch в разделе «Подключения»: награду нужно создать на вашем канале.'));
      return box;
    }
    var lt = el('label', 'fl'), it = el('input');
    lt.appendChild(capOf('Название новой награды', 'Награда сразу появится на вашем канале Twitch (в черновик «Подключений» она не попадает). Создана в StreamAssist: выкупы можно выполнять и возвращать баллы.'));
    it.type = 'text'; it.maxLength = 45; it.value = F.title; it.placeholder = 'Например: Включить песню';
    it.addEventListener('input', function () { F.title = it.value.slice(0, 45); });
    lt.appendChild(it); box.appendChild(lt);
    var lc = el('label', 'fl'), ic = el('input');
    lc.appendChild(document.createTextNode('Цена в баллах'));
    ic.type = 'number'; ic.min = 1; ic.value = F.cost;
    ic.addEventListener('input', function () { F.cost = ic.value; });
    lc.appendChild(ic); box.appendChild(lc);
    var la = el('label', 'fl pt-chk'), ia = el('input');
    ia.type = 'checkbox'; ia.checked = F.ask;
    ia.addEventListener('change', function () { F.ask = ia.checked; });
    la.appendChild(ia); la.appendChild(document.createTextNode(' Зритель пишет комментарий при выкупе'));
    box.appendChild(la);
    var go = el('button', 'pt-rm', F.busy ? 'Создаём…' : 'Создать награду на Twitch');
    go.disabled = F.busy;
    go.onclick = function () {
      var title = F.title.trim(), cost = parseInt(F.cost, 10);
      if (!title) { say('Введите название награды.'); return; }
      if (!(cost >= 1)) { say('Цена — хотя бы 1 балл.'); return; }
      if (!newArm) { newArm = 1; go.textContent = 'Точно создать на Twitch?'; setTimeout(function () { newArm = 0; if (go.isConnected && !F.busy) go.textContent = 'Создать награду на Twitch'; }, 3000); return; }
      newArm = 0; F.busy = true; go.textContent = 'Создаём…'; go.disabled = true;
      R.create(title, cost, F.ask).then(function () {
        F.busy = false; delete tform[key];
        tmode[key] = 'existing';
        setReward(n, title);
        say('Награда «' + title + '» создана на Twitch и выбрана в ноде.');
        renderInsp();
      }, function (e) {
        F.busy = false;
        say(e && e.message ? e.message : 'Не удалось создать награду.');
        renderInsp();
      });
    };
    box.appendChild(go);
    return box;
  }
  // Кнопка «Выбрать файл…» под полем пути: окно выбора Windows вместо ручного ввода адреса (ссылку https:// по-прежнему можно вставить).
  function pickRow(n, f, inp, rebuild) {
    var kind = n.t === 'sound' ? 'sound' : n.p.kind, row = el('div', 'pt-pick'), bt = el('button', null, '📁 Выбрать файл…'), nm = el('span', 'mu');
    var names = { image: 'Картинки', gif: 'GIF', video: 'Видео', sound: 'Звуки' };
    function shown() { nm.textContent = n.p[f.k] ? srcName(n.p[f.k]) : 'файл не выбран'; nm.title = n.p[f.k] || ''; }
    shown();
    bt.onclick = function () {
      SAAPI.pickFile('Выберите файл: ' + names[kind].toLowerCase(), [{ name: names[kind], extensions: EXT[kind] }]).then(function (path) {
        if (!path) return;   // окно закрыли без выбора
        hist();
        n.p[f.k] = cleanSrc(path);
        refreshNode(n); save(); rebuild();
      }, function (e) { say(e && e.message ? e.message : 'Не удалось выбрать файл'); });
    };
    row.appendChild(bt); row.appendChild(nm);
    return row;
  }
  function mkField(n, f, rebuild) {
    var lab = el('label', 'fl'), inp, hintEl = null, cap = capOf(f.l, f.hint);
    hintEl = cap.querySelector('.qh');
    lab.appendChild(cap);
    if (f.t === 'sel') {
      inp = el('select');
      f.o.forEach(function (o) { var op = el('option', null, o[1]); op.value = o[0]; inp.appendChild(op); });
      inp.value = n.p[f.k];
      inp.addEventListener('change', function () {
        hist();
        n.p[f.k] = inp.value;
        n.p = normP(n.t, n.p);
        refreshNode(n); save(); rebuild();
      });
    } else if (f.t === 'num') {
      inp = el('input'); inp.type = 'number'; inp.min = f.min; inp.max = f.max; inp.value = n.p[f.k];
      inp.addEventListener('input', function () {
        var v = parseInt(inp.value, 10);
        if (isNaN(v)) return;
        hist('f' + n.id + f.k);
        n.p[f.k] = Math.max(f.min, Math.min(f.max, v));
        refreshNode(n); save();
      });
      inp.addEventListener('change', function () { inp.value = n.p[f.k]; });
    } else {
      inp = el('input'); inp.type = 'text'; inp.maxLength = f.max; inp.value = n.p[f.k];
      if (f.ph) inp.placeholder = f.ph;
      if (f.digits) inp.inputMode = 'numeric';
      if (f.clean) inp.addEventListener('change', function () {   // убрать кавычки и пробелы по краям, когда поле покинули
        hist('f' + n.id + f.k);
        n.p[f.k] = cleanSrc(inp.value); inp.value = n.p[f.k];
        refreshNode(n); save(); rebuild();
      });
      inp.addEventListener('input', function () {
        hist('f' + n.id + f.k);
        var v = inp.value;
        if (f.digits) { var c = v.replace(/\D/g, ''); if (c !== v) { v = c; inp.value = c; } }
        n.p[f.k] = v.slice(0, f.max);
        refreshNode(n); save();
        // у «Выкупа награды» подсказка зависит от названия (награда из таблицы мемкоинов): обновляем по мере ввода
        if (hintEl && n.t === 'trigger') { var nf = fields(n)[0]; if (nf && nf.hint) { hintEl.dataset.tip = nf.hint; hintEl.setAttribute('aria-label', nf.hint); } }
      });
    }
    lab.appendChild(inp);
    var box = document.createDocumentFragment();
    box.appendChild(lab);
    if (f.pick) box.appendChild(pickRow(n, f, inp, rebuild));
    return box;
  }
  // В узком окне (до 1100 px) инспектор лежит внизу и сворачивается до заголовка: нажатие на «Инспектор» раскрывает его.
  // В широком окне заголовок — просто надпись. Класс insp-off стоит на #ptWrap, поэтому переживает перерисовку инспектора.
  var narrow = window.matchMedia ? window.matchMedia('(max-width:1100px)') : null;
  function inspToggleAttrs(h) {
    var w = $i('ptWrap');
    if (narrow && narrow.matches && w) {
      h.setAttribute('role', 'button');
      h.tabIndex = 0;
      h.setAttribute('aria-expanded', w.classList.contains('insp-off') ? 'false' : 'true');
    }
  }
  function toggleInsp() {
    var w = $i('ptWrap');
    if (!w || !narrow || !narrow.matches) return;
    w.classList.toggle('insp-off');
    var h = $i('ptInsp').querySelector('.pt-ih'); // без перерисовки, чтобы не потерять фокус с клавиатуры
    if (h) h.setAttribute('aria-expanded', w.classList.contains('insp-off') ? 'false' : 'true');
  }
  function bindInsp() {
    var box = $i('ptInsp');
    box.addEventListener('click', function (e) { if (e.target.closest && e.target.closest('.pt-ih')) toggleInsp(); });
    box.addEventListener('keydown', function (e) {
      if ((e.key === 'Enter' || e.key === ' ') && e.target.classList && e.target.classList.contains('pt-ih')) { e.preventDefault(); toggleInsp(); }
    });
    if (narrow && narrow.addEventListener) narrow.addEventListener('change', renderInsp);
  }
  function renderInsp() {
    var box = $i('ptInsp'), sc = cur();
    tipHide();
    box.textContent = '';
    var ih = el('div', 'mu pt-ih', 'Инспектор');
    inspToggleAttrs(ih);
    box.appendChild(ih);
    var n = selN && byId(sc, selN);
    if (selCount() > 1) {
      box.appendChild(el('h2', null, 'Выбрано нод: ' + selCount()));
      box.appendChild(el('p', 'mu', 'Тяните любую из них — двигаются все вместе.'));
      [['Выровнять по левому краю', function () { alignSel('x'); }],
       ['Выровнять по верху', function () { alignSel('y'); }],
       ['Дублировать  (Ctrl+D)', function () { copySel(); pasteClip(); }]].forEach(function (b) {
        var bt = el('button', 'pt-rm pt-mb', b[0]); bt.onclick = b[1]; box.appendChild(bt);
      });
      var rm = el('button', 'pt-rm', 'Удалить выбранные');
      rm.onclick = function () { removeNodes(selIds()); };
      box.appendChild(rm);
      return;
    }
    if (selL) {
      var l = null;
      sc.links.forEach(function (x) { if (x.a + ':' + x.k === selL) l = x; });
      var a = l && byId(sc, l.a), b = l && byId(sc, l.b);
      if (a && b) {
        box.appendChild(el('h2', null, 'Связь'));
        box.appendChild(el('p', 'mu', TY[a.t].n + ' («' + TY[a.t].outs[l.k] + '») → ' + TY[b.t].n));
        var rl = el('button', 'pt-rm', 'Удалить связь');
        rl.onclick = function () { removeLink(selL); };
        box.appendChild(rl);
        return;
      }
    }
    if (n) {
      var h2n = el('h2', null, TY[n.t].n), tips = [];
      if (n.t === 'coins') tips.push(coinsNote());
      if (TY[n.t].stub) tips.push(TY[n.t].outs.length ? 'Скоро: пока эта нода ничего не делает, выкуп идёт дальше по связи «далее».' : 'Скоро: пока эта нода ничего не делает. Выкуп останется в очереди Twitch.');
      if (tips.length) h2n.appendChild(qmark(tips.join('\n\n')));
      box.appendChild(h2n);
      if (n.t === 'trigger') box.appendChild(rewardPicker(n));
      else fields(n).forEach(function (f) { box.appendChild(mkField(n, f, renderInsp)); });
      var iss = nodeIssue(n, sc, reachable(sc));
      if (iss) box.appendChild(badBox([iss]));
      var rn = el('button', 'pt-rm', 'Удалить ноду');
      rn.onclick = function () { removeNode(n.id); };
      box.appendChild(rn);
      return;
    }
    var h2s = el('h2', null, 'Сценарий');
    h2s.appendChild(qmark('Совет: Выкуп → Условие → Алерт → Выполнено. Ветка «нет» может ответить в чат и вернуть баллы.'));
    box.appendChild(h2s);
    var lab = el('label', 'fl'), inp = el('input');
    lab.appendChild(capOf('Название', ''));
    inp.type = 'text'; inp.maxLength = 40; inp.value = sc.name;
    inp.addEventListener('input', function () {
      hist('name' + D.cur);
      sc.name = inp.value.slice(0, 40);
      var opt = $i('ptSc').options[D.cur];
      if (opt) opt.textContent = sc.name || 'Без названия';
      save();
    });
    lab.appendChild(inp); box.appendChild(lab);
    box.appendChild(el('p', 'mu', 'Нод: ' + sc.nodes.length + ', связей: ' + sc.links.length));
    var pb = badBox(problems(sc));
    if (pb) box.appendChild(pb);
    var keys = el('div', 'pt-keys');
    keys.appendChild(document.createTextNode('Выделение и клавиши'));
    keys.appendChild(qmark(['Правая кнопка мыши и рамка — выделить несколько нод',
      'Shift или Ctrl + щелчок — добавить в выделение или убрать',
      'Ctrl+A — выделить все, Esc — снять выделение',
      'Ctrl+C / Ctrl+V — копировать и вставить, Ctrl+D — дублировать',
      'Ctrl+Z — отменить, Ctrl+Y (или Ctrl+Shift+Z) — вернуть',
      'Стрелки — сдвинуть выбранные (с Shift — крупнее)',
      'Delete — удалить выбранные'].join('\n')));
    box.appendChild(keys);
  }

  // ---- Палитра ---------------------------------------------------------------------------
  function buildPalette() {
    var pal = $i('ptPal');
    GROUPS.forEach(function (g) {
      pal.appendChild(el('h3', null, g));
      ORDER.filter(function (t) { return TY[t].g === g; }).forEach(function (t) {
        var T = TY[t], pi = el('div', 'pi');
        pi.dataset.t = t; pi.style.setProperty('--c', T.c); pi.tabIndex = 0; pi.setAttribute('role', 'button');
        pi.appendChild(el('b', null, T.n)); pi.appendChild(el('small', null, T.d));
        if (T.stub) {
          // «Скоро»: приглушён, не перетаскивается и не добавляется щелчком
          pi.classList.add('soon'); pi.setAttribute('aria-disabled', 'true'); pi.title = 'Скоро: этот вид ноды ещё не работает';
          pal.appendChild(pi);
          return;
        }
        pi.addEventListener('pointerdown', function (e) { palDown(e, t); });
        pi.addEventListener('keydown', function (e) {
          if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); addNode(t, null); }
        });
        pal.appendChild(pi);
      });
    });
  }
  // Щелчок — нода появляется в видимой части холста; перетаскивание — там, где отпустили
  function palDown(e, type) {
    if (e.button !== 0) return;
    e.preventDefault();
    var sx = e.clientX, sy = e.clientY, g = null;
    function mv(ev) {
      if (!g && Math.abs(ev.clientX - sx) + Math.abs(ev.clientY - sy) > 6) {
        g = el('div', 'pt-ghost', TY[type].n); g.style.setProperty('--c', TY[type].c);
        document.body.appendChild(g);
      }
      if (g) { g.style.left = ev.clientX + 12 + 'px'; g.style.top = ev.clientY + 12 + 'px'; }
    }
    function up(ev) {
      document.removeEventListener('pointermove', mv);
      document.removeEventListener('pointerup', up);
      document.removeEventListener('pointercancel', up);
      if (g) g.remove();
      if (ev.type === 'pointercancel') return;
      if (!g) { addNode(type, null); return; }
      var r = cv.getBoundingClientRect();
      if (ev.clientX >= r.left && ev.clientX <= r.right && ev.clientY >= r.top && ev.clientY <= r.bottom)
        { var ir = inner.getBoundingClientRect(); addNode(type, { x: (ev.clientX - ir.left) / zm - NW / 2, y: (ev.clientY - ir.top) / zm - 20 }); }
    }
    document.addEventListener('pointermove', mv);
    document.addEventListener('pointerup', up);
    document.addEventListener('pointercancel', up);
  }

  // ---- Холст: сдвиг пустого места и снятие выделения -------------------------------------
  function bindCanvas() {
    cv.addEventListener('contextmenu', function (e) { e.preventDefault(); }); // правая кнопка нужна для рамки выделения
    cv.addEventListener('pointerdown', function (e) {
      var bg = e.target === cv || e.target === sz || e.target === inner || e.target === svg;
      // Рамка выделения: правая кнопка (или Shift + левая) по пустому месту
      if (bg && (e.button === 2 || (e.button === 0 && e.shiftKey))) return marquee(e);
      // Двигать холст: левой кнопкой по пустому месту или средней кнопкой где угодно
      if (!((e.button === 0 && bg) || e.button === 1)) return;
      e.preventDefault();
      var sx = e.clientX, sy = e.clientY, ox = D.px, oy = D.py, moved = false;
      function mv(ev) {
        if (!moved && Math.abs(ev.clientX - sx) + Math.abs(ev.clientY - sy) < 4) return;
        moved = true; cv.classList.add('pan');
        D.px = ox + ev.clientX - sx; D.py = oy + ev.clientY - sy;
        fit();
      }
      function up() {
        document.removeEventListener('pointermove', mv);
        document.removeEventListener('pointerup', up);
        document.removeEventListener('pointercancel', up);
        cv.classList.remove('pan');
        if (moved) save(); else if (e.button === 0) deselect();
      }
      document.addEventListener('pointermove', mv);
      document.addEventListener('pointerup', up);
      document.addEventListener('pointercancel', up);
    });
    cv.addEventListener('wheel', function (e) {
      e.preventDefault();
      var r = cv.getBoundingClientRect();
      setZoom(zm * Math.exp(-e.deltaY * 0.0015), e.clientX - r.left, e.clientY - r.top);
    }, { passive: false });
    document.addEventListener('keydown', function (e) {
      var pg = $i('points');
      if (!pg || !pg.classList.contains('on')) return;
      var t = e.target && e.target.tagName;
      if (t === 'INPUT' || t === 'SELECT' || t === 'TEXTAREA') return;
      var mod = e.ctrlKey || e.metaKey, c = e.code; // по коду клавиши: работает и в русской раскладке
      if (e.key === 'Delete' || e.key === 'Backspace') {
        if (selL) { e.preventDefault(); removeLink(selL); }
        else if (selCount()) { e.preventDefault(); removeNodes(selIds()); }
      } else if (e.key === 'Escape') deselect();
      else if (mod && c === 'KeyZ') { e.preventDefault(); if (e.shiftKey) redo(); else undo(); }
      else if (mod && c === 'KeyY') { e.preventDefault(); redo(); }
      else if (mod && c === 'KeyA') { e.preventDefault(); setSel(cur().nodes.map(function (n) { return n.id; })); }
      else if (mod && c === 'KeyC') { if (selCount()) { e.preventDefault(); copySel(); say('Скопировано нод: ' + selCount()); } }
      else if (mod && c === 'KeyV') { e.preventDefault(); pasteClip(); }
      else if (mod && c === 'KeyD') { if (selCount()) { e.preventDefault(); copySel(); pasteClip(); } }
      else if (!mod && selCount() && /^Arrow(Left|Right|Up|Down)$/.test(c)) {
        e.preventDefault();
        var s = GRID * (e.shiftKey ? 4 : 1);
        moveSel(c === 'ArrowLeft' ? -s : c === 'ArrowRight' ? s : 0, c === 'ArrowUp' ? -s : c === 'ArrowDown' ? s : 0);
      }
    });
  }

  // Рамка выделения как в проводнике: нода выделяется, если рамка её хотя бы задела
  function marquee(e) {
    e.preventDefault();
    var add = e.shiftKey || e.ctrlKey || e.metaKey, base = add ? selIds() : [];
    var r0 = cv.getBoundingClientRect(), sx = e.clientX - r0.left, sy = e.clientY - r0.top, moved = false;
    var box = el('div', 'pt-mq'); cv.appendChild(box);
    var sc = cur();
    function mv(ev) {
      var cx = ev.clientX - r0.left, cy = ev.clientY - r0.top;
      if (!moved && Math.abs(cx - sx) + Math.abs(cy - sy) < 4) return;
      moved = true;
      var x0 = Math.min(sx, cx), y0 = Math.min(sy, cy), x1 = Math.max(sx, cx), y1 = Math.max(sy, cy);
      box.style.cssText = 'left:' + x0 + 'px;top:' + y0 + 'px;width:' + (x1 - x0) + 'px;height:' + (y1 - y0) + 'px';
      var lx0 = (x0 - D.px) / zm, ly0 = (y0 - D.py) / zm, lx1 = (x1 - D.px) / zm, ly1 = (y1 - D.py) / zm;
      var ids = base.slice();
      sc.nodes.forEach(function (n) {
        var hit = n.x < lx1 && n.x + NW > lx0 && n.y < ly1 && n.y + nodeH(n) > ly0;
        if (hit && ids.indexOf(n.id) < 0) ids.push(n.id);
      });
      setSel(ids, true);
    }
    function up() {
      document.removeEventListener('pointermove', mv);
      document.removeEventListener('pointerup', up);
      document.removeEventListener('pointercancel', up);
      box.remove();
      if (moved) renderInsp(); else if (!add) deselect(); // правый щелчок по пустому месту снимает выделение
    }
    document.addEventListener('pointermove', mv);
    document.addEventListener('pointerup', up);
    document.addEventListener('pointercancel', up);
  }

  // ---- Сценарии: панель сверху -----------------------------------------------------------
  function renderSwitch() {
    var b = $i('ptSw'), on = cur().on;
    b.setAttribute('aria-checked', on ? 'true' : 'false');
    b.querySelector('span').textContent = on ? 'Включён' : 'Выключен';
  }
  function renderAll(keepView) {
    var sel = $i('ptSc');
    sel.textContent = '';
    D.sc.forEach(function (s, i) { var o = el('option', null, s.name || 'Без названия'); o.value = i; sel.appendChild(o); });
    sel.value = D.cur;
    renderSwitch();
    Object.keys(nodeEls).forEach(function (k) { nodeEls[k].remove(); });
    nodeEls = {}; selN = null; selL = null; selSet = {};
    cur().nodes.forEach(mkNode);
    if (keepView) { fit(); zoomLabel(); } else fitAll();
    drawLinks(); renderInsp(); refreshIssues();
  }
  function resetDel() { delArm = 0; var b = $i('ptDel'); b.textContent = 'Удалить'; }
  function bindBar() {
    $i('ptSc').onchange = function () { D.cur = parseInt(this.value, 10) || 0; resetDel(); renderAll(); save(); };
    $i('ptNew').onclick = function () {
      if (D.sc.length >= MAXSC) { say('Сценариев не больше ' + MAXSC); return; }
      hist(); D.sc.push(emptySc('Сценарий ' + (D.sc.length + 1))); D.cur = D.sc.length - 1;
      renderAll(); save(); say('Сценарий создан выключенным: настройте ноды и включите его.');
    };
    $i('ptDup').onclick = function () {
      if (D.sc.length >= MAXSC) { say('Сценариев не больше ' + MAXSC); return; }
      hist(); var c = clone(cur()); c.name = (c.name + ' (копия)').slice(0, 40);
      D.sc.splice(D.cur + 1, 0, c); D.cur++;
      renderAll(); save(); say('Сделана копия сценария');
    };
    $i('ptDel').onclick = function () {
      var b = this;
      if (!delArm) { delArm = 1; b.textContent = 'Точно удалить?'; setTimeout(resetDel, 3000); return; }
      resetDel(); hist();
      D.sc.splice(D.cur, 1);
      if (!D.sc.length) D.sc.push(emptySc('Сценарий 1'));
      D.cur = Math.min(D.cur, D.sc.length - 1);
      renderAll(); save(); say('Сценарий удалён');
    };
    $i('ptZo').onclick = function () { setZoom(zm / 1.2); };
    $i('ptZi').onclick = function () { setZoom(zm * 1.2); };
    $i('ptZr').onclick = function () { setZoom(1); };
    $i('ptZf').onclick = fitAll;
    $i('ptUndo').onclick = undo;
    $i('ptRedo').onclick = redo;
    $i('ptSw').onclick = function () { hist(); cur().on = !cur().on; renderSwitch(); save(); };
    var tb = $i('ptTest');
    if (tb && inApp) {
      tb.disabled = false;
      tb.title = 'Прогнать этот сценарий с выдуманным зрителем: алерты, картинки и звуки пойдут в оверлей, выкуп в Twitch не трогается, шаги видны в ленте событий';
      tb.onclick = function () {
        clearTimeout(saveT); touched = true;
        sendRust().then(function () { return SAAPI.flowsTest(D.cur); })
          .then(function () { say('Тест запущен: смотрите оверлей в OBS и ленту событий.'); })
          .catch(function (e) { if (e && e.message) say(e.message); });
      };
    }
  }


  // ---- Быстрые пресеты: готовые сценарии одним выбором. Создаются выключенными, чтобы не сработать на настоящие выкупы.
  function PN(id, t, x, y, p) { return { id: id, t: t, x: x, y: y, p: p || {} }; }
  function L(a, k, b) { return { a: a, k: k, b: b }; }
  var PRESETS = [
    { id: 'reward', name: 'Награда: алерт', desc: 'выкуп → алерт → выполнено', build: function () { return { name: 'Награда: алерт', on: false,
      nodes: [PN('n1', 'trigger', 16, 60), PN('n2', 'alert', 212, 40, { text: '{user}: {reward}', sec: 6 }), PN('n3', 'done', 408, 40)],
      links: [L('n1', 0, 'n2'), L('n2', 0, 'n3')] }; } },
    { id: 'random', name: 'Рандомный приз', desc: 'шанс 50%: приз или возврат баллов', build: function () { return { name: 'Рандомный приз', on: false,
      nodes: [PN('n1', 'trigger', 16, 120), PN('n2', 'rand', 212, 120, { pct: 50 }), PN('n3', 'alert', 408, 40, { text: '{user} выиграл приз!', sec: 6 }), PN('n4', 'done', 604, 40), PN('n5', 'refund', 408, 220)],
      links: [L('n1', 0, 'n2'), L('n2', 0, 'n3'), L('n3', 0, 'n4'), L('n2', 1, 'n5')] }; } },
    { id: 'coins', name: 'Награда: мемкоины', desc: 'выкуп → мемкоины → выполнено или возврат', build: function () { return { name: 'Награда: мемкоины', on: false,
      nodes: [PN('n1', 'trigger', 16, 100), PN('n2', 'coins', 212, 100, { coins: 50 }), PN('n3', 'done', 408, 40), PN('n4', 'refund', 408, 200)],
      links: [L('n1', 0, 'n2'), L('n2', 0, 'n3'), L('n2', 1, 'n4')] }; } },
    { id: 'follow', name: 'Новый фоллоу', desc: 'алерт, когда зритель подписался', build: function () { return { name: 'Новый фоллоу', on: false,
      nodes: [PN('n1', 'evfollow', 16, 60), PN('n2', 'alert', 212, 60, { text: '{user} теперь с нами!', sec: 6 })],
      links: [L('n1', 0, 'n2')] }; } },
    { id: 'sub', name: 'Подписка', desc: 'алерт на подписку, продление и подарок', build: function () { return { name: 'Подписка', on: false,
      nodes: [PN('n1', 'evsub', 16, 60), PN('n2', 'alert', 212, 60, { text: '{user}: спасибо за подписку!', sec: 7 })],
      links: [L('n1', 0, 'n2')] }; } },
    { id: 'raid', name: 'Рейд', desc: 'алерт, когда пришёл рейд', build: function () { return { name: 'Рейд', on: false,
      nodes: [PN('n1', 'evraid', 16, 60), PN('n2', 'alert', 212, 60, { text: 'Рейд от {user}!', sec: 8 })],
      links: [L('n1', 0, 'n2')] }; } }
  ];
  function addPreset(id, quiet) {
    var pr = PRESETS.filter(function (x) { return x.id === id; })[0];
    if (!pr || D.sc.length >= MAXSC) { if (!quiet) say('Сценариев не больше ' + MAXSC); return false; }
    var sc = sanitizeSc(pr.build()); if (!sc) return false;
    D.sc.push(sc); D.cur = D.sc.length - 1;
    return true;
  }
  function addStarter() {   // для лиса: все пресеты разом, возвращает сколько добавлено
    hist(); var n = 0;
    PRESETS.forEach(function (x) { if (addPreset(x.id, true)) n++; });
    if (n) { renderAll(); save(); }
    return n;
  }
  window.SA = window.SA || {};
  window.SA.pointsPresets = { starter: addStarter, count: PRESETS.length };
  function bindPresets() {
    var nb = $i('ptNew'), sel = el('select'); sel.id = 'ptPre'; sel.setAttribute('aria-label', 'Быстрый пресет');
    sel.title = 'Быстрые пресеты: готовый сценарий одним выбором (создаётся выключенным)';
    var o0 = el('option', null, '＋ Пресет…'); o0.value = ''; sel.appendChild(o0);
    PRESETS.forEach(function (x) { var o = el('option', null, x.name + ' — ' + x.desc); o.value = x.id; sel.appendChild(o); });
    sel.onchange = function () {
      var id = sel.value; sel.value = ''; if (!id) return;
      hist();
      if (addPreset(id)) { renderAll(); save(); say('Пресет добавлен выключенным: проверьте ноды и включите сценарий.'); }
    };
    nb.parentNode.appendChild(sel);
  }

  // ---- Запуск ----------------------------------------------------------------------------
  function init() {
    cv = $i('ptCv'); sz = $i('ptSz'); inner = $i('ptIn'); svg = $i('ptSvg');
    if (!cv || !sz || !inner || !svg) return;
    buildPalette(); bindTips(); bindCanvas(); bindBar(); bindPresets(); bindInsp(); renderAll(true); adopt();
    // При запуске холст скрыт (размер 0), поэтому сохранённый вид может не попадать в окно: ноды уходят под инспектор.
    // Когда холст впервые получил размер, проверяем, видны ли все ноды, и если нет — «Вписать». Видимый вид пользователя не трогаем.
    if (window.ResizeObserver) {
      var ro = new ResizeObserver(function () {
        var cw = cv.clientWidth, ch = cv.clientHeight, sc = cur();
        if (!cw || !ch || !sc) return;
        ro.disconnect();
        var out = sc.nodes.some(function (n) {
          var x = n.x * zm + D.px, y = n.y * zm + D.py;
          return x < 0 || y < 0 || x + NW * zm > cw || y + nodeH(n) * zm > ch;
        });
        if (out) fitAll(true);
      });
      ro.observe(cv);
    }
    window.addEventListener('pagehide', flush);
    if (window.SA && SA.rewards) SA.rewards.on(function () {
      refreshIssues();
      var pg = $i('points');
      if (pg && pg.classList.contains('on') && !(document.activeElement && /^(INPUT|SELECT|TEXTAREA)$/.test(document.activeElement.tagName))) renderInsp();
    });
    // Таблица мемкоинов изменилась: пересчитать пометки на нодах «Выкуп награды» и подсказку в инспекторе.
    window.addEventListener('sa-memecoins', function () {
      var sc = cur();
      if (sc) sc.nodes.forEach(function (n) { if (n.t === 'trigger') refreshNode(n); });
      refreshIssues(); renderInsp();
    });
  }
  init();
})();
