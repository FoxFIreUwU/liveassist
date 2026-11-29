/* rewards.js — карточка «Награды за баллы канала» в группе «Баллы» → «Настройки» (вход в Twitch остаётся в «Подключениях»).
   Показывает награды из Twitch, даёт выбрать действие, проверить алерт и закрыть выкуп.
   Создание, изменение цены/названия/включённости и удаление награды идут ЧЕРЕЗ ЧЕРНОВИК: правка сначала ложится в черновик
   (SA.api.draft*), панель «Изменений: N» и окно подтверждения со списком и галочками; на Twitch уходит только после кнопки
   «Отправить выбранные». «Группы наград» (шаблоны) кладут сразу несколько наград в тот же черновик одним действием. Выбор действия награды (алерт и т. п.) — локальная настройка, без подтверждения.
   Всё решает Rust (SA.api.*): сюда не приходят ни токены, ни служебные ключи.
   Весь текст зрителей (ник, комментарий) выводится только через textContent.
   Загружается после connections.js. */
(function () {
  'use strict';
  var SA = window.SA, api = SA.api;
  var $id = function (id) { return document.getElementById(id); };
  var say = function (m) { if (typeof flash === 'function') flash(m); };

  // Действия наград: алерт, заказ трека, ставка в аукцион.
  var ACTIONS = [
    { v: '', t: 'Без действия' },
    { v: 'alert', t: 'Алерт в оверлее' },
    { v: 'track', t: 'Заказ трека в очередь' },
    { v: 'auction', t: 'Ставка в аукцион' }
  ];
  var STUB = {
    track: 'При выкупе зритель должен указать ссылку на одно видео YouTube или название трека. Для новой награды включите поле комментария.',
    auction: 'Зритель при выкупе пишет в комментарии номер лота, ставка равна цене награды. На вкладке «Аукцион» включите «Принимать ставки за баллы канала». Для новой награды включите поле комментария.'
  };
  var STATUS = { unfulfilled: 'ждёт', fulfilled: 'выполнен', canceled: 'баллы возвращены' };

  var signedIn = false;      // вошёл ли стример (из состояния подключений)
  var rewards = null;        // null — список ещё не запрашивали
  var note = null;           // пояснение, если наград нет
  var errorText = null;      // последняя ошибка (показывается в строке под заголовком)
  var info = null;           // итог последней отправки на Twitch (показывается, пока нет ошибки)
  var busy = false;
  var formOpen = false;
  var recent = [];
  var draft = null;          // черновик от Rust: {items:[{id,kind,rewardId,lines[],stale}], count, creates, updates, deletes, rewardsLoaded, note}
  var selId = null;          // выбранная награда: её настройки видны в панели справа
  var insp = null;           // несохранённые правки в панели: {id, base, title, cost, enabled, saved}
  var groups = null;         // окно «Группы наград»: {list:[{id,name,builtin,items:[{title,cost,coins}]}], prices:{id:[строки]}, mode:'list'|'new', form:{name,rows:[{title,cost,coins}]}, armed:id|null, error, sending}
  var confirmState = null;   // окно подтверждения: {mode:'pick', checked:{id:bool}} | {mode:'sending'} | {mode:'done', res, err}

  function el(tag, props, kids) {
    var n = document.createElement(tag);
    Object.keys(props || {}).forEach(function (k) { n[k] = props[k]; });
    (kids || []).forEach(function (c) { n.appendChild(typeof c === 'string' ? document.createTextNode(c) : c); });
    return n;
  }
  function btn(label, cls, onClick, disabled) {
    var b = el('button', { textContent: label });
    if (cls) b.className = cls;
    b.disabled = !!(busy || disabled);
    b.addEventListener('click', onClick);
    return b;
  }
  function fail(e) { errorText = e && e.message ? e.message : 'Что-то пошло не так.'; say(errorText); }
  function go(promise, ok) {
    busy = true; errorText = null; info = null; render();
    return promise.then(ok || function () {}, fail).then(function () { busy = false; render(); });
  }
  var subs = [];             // подписчики на смену списка наград (редактор сценариев в «Баллах»)
  function notify() { subs.slice().forEach(function (f) { try { f(); } catch (e) { /* подписчик не должен ломать список */ } }); }
  function setRewards(r) {
    rewards = (r && r.rewards) || [];
    note = (r && r.note) || null;
    notify();
  }
  function setDraft(d) { draft = d && d.items ? d : null; }
  function draftItems() { return (draft && draft.items) || []; }
  function itemFor(rewardId) {
    var l = draftItems();
    for (var i = 0; i < l.length; i++) if (l[i].rewardId === rewardId) return l[i];
    return null;
  }
  function pluralChanges(n) {
    var m10 = n % 10, m100 = n % 100;
    return (m10 === 1 && m100 !== 11) ? 'изменение' : ((m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) ? 'изменения' : 'изменений');
  }
  // Положить правку в черновик. На Twitch при этом ничего не уходит.
  function addToDraft(request, done) {
    return go(api.draftAdd(request), function (d) {
      setDraft(d);
      if (d && d.note) say(d.note);
      else say('Добавлено в черновик. На Twitch ничего не ушло: отправьте изменения кнопкой «Отправить на Twitch».');
      if (done) done();
    });
  }

  function actionSelect(current, onChange) {
    var s = el('select', {});
    s.setAttribute('aria-label', 'Действие награды');
    ACTIONS.forEach(function (a) { s.appendChild(el('option', { value: a.v, textContent: a.t })); });
    s.value = current || '';
    s.disabled = busy;
    s.addEventListener('change', function () { onChange(s.value); });
    return s;
  }

  function pluralWord(n, one, few, many) {
    var m10 = n % 10, m100 = n % 100;
    return (m10 === 1 && m100 !== 11) ? one : ((m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) ? few : many);
  }
  // Маленькая круглая кнопка со значком (изменить / удалить): текст остаётся в подсказке и для экранных чтецов
  var IC_EDIT = 'M4 20h4L19 9l-4-4L4 16zM13.500 6.500l4 4';
  var IC_DEL = 'M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12M10 11v5M14 11v5';
  function iconBtn(path, label, cls, onClick) {
    var NS = 'http://www.w3.org/2000/svg', svg = document.createElementNS(NS, 'svg'), p = document.createElementNS(NS, 'path');
    svg.setAttribute('viewBox', '0 0 24 24'); svg.setAttribute('aria-hidden', 'true');
    p.setAttribute('d', path); svg.appendChild(p);
    var b = el('button', { type: 'button', className: 'rwi ' + cls, title: label });
    b.setAttribute('aria-label', label);
    b.appendChild(svg);
    b.disabled = !!busy;
    b.addEventListener('click', onClick);
    return b;
  }

  function renderList() {
    var box = $id('rwList');
    if (!signedIn || rewards === null) { box.replaceChildren(); return; }
    ensureSel();
    var rows = [];
    if (rewards.length) {
      rows.push(el('div', { className: 'rwh', 'aria-hidden': 'true' }, [
        el('span', { textContent: 'Награда' }), el('span', { textContent: 'Цена' }), el('span', { textContent: 'Что делать' }), el('span', {})
      ]));
    }
    rewards.forEach(function (r) {
      var it = itemFor(r.id);
      // Вся «служебная» информация — значки под названием; длинное пояснение про происхождение — в подсказке значка
      var meta = el('div', { className: 'rwm' }, [
        el('span', {
          className: 'tag rws', textContent: r.manageable ? 'StreamAssist' : 'Twitch',
          title: r.manageable
            ? 'Создана в StreamAssist: выкупы можно выполнять и возвращать баллы'
            : 'Создана на сайте Twitch: статус выкупов программа менять не может'
        })
      ]);
      if (!r.enabled) meta.appendChild(el('span', { className: 'tag', textContent: 'выключена' }));
      if (it) meta.appendChild(el('span', { className: 'tag ac', textContent: it.kind === 'delete' ? 'будет удалена' : 'изменено, в черновике' }));
      if (it && it.lines && it.lines.length) meta.appendChild(el('span', { className: 'mu rwl', textContent: it.lines.join(' · ') }));
      var name = el('div', { className: 'rwn' }, [el('b', { textContent: r.title, title: r.title }), meta]);
      var cost = el('div', { className: 'rwc' }, [
        el('b', { textContent: String(r.cost) }),
        el('span', { className: 'mu', textContent: ' ' + pluralWord(r.cost, 'балл', 'балла', 'баллов') })
      ]);
      var sel = actionSelect(r.action, function (v) {
        go(api.twitchRewardSetAction(r.id, v || null), function (res) {
          setRewards(res);
          if (STUB[v]) say(STUB[v]);
        });
      });
      var tools = el('div', { className: 'rwt' }, []);
      if (r.manageable) {
        if (it && it.kind === 'delete') {
          tools.appendChild(btn('Не удалять', '', function () { removeItem(it.id); }));
        } else {
          tools.appendChild(iconBtn(IC_EDIT, 'Изменить награду «' + r.title + '»', '', function () {
            selectReward(r.id);
            var f = $id('rwInsp').querySelector('[data-f="title"]');
            if (f) { f.focus(); f.select(); }
          }));
          tools.appendChild(iconBtn(IC_DEL, 'Удалить награду «' + r.title + '»', 'del', function () { addToDraft({ kind: 'delete', rewardId: r.id }); }));
        }
      }
      var row = el('div', { className: 'rwr' + (r.enabled ? '' : ' off') + (r.action ? ' act' : '') + (it && it.kind === 'delete' ? ' gone' : '') + (selId === r.id ? ' sel' : ''), tabIndex: 0 }, [name, cost, sel, tools]);
      row.setAttribute('data-id', r.id);
      row.setAttribute('aria-label', 'Награда «' + r.title + '»: показать настройки');
      // Выбор строки не пересобирает список (иначе закрылся бы открытый выпадающий список): меняется только подсветка и панель справа
      row.addEventListener('click', function () { selectReward(r.id); });
      row.addEventListener('keydown', function (e) {
        if (e.target === row && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); selectReward(r.id); }
      });
      rows.push(row);
    });
    // Новые награды из черновика: на Twitch их ещё нет.
    draftItems().filter(function (i) { return i.kind === 'create'; }).forEach(function (i) {
      rows.push(el('div', { className: 'rwr new' }, [
        el('div', { className: 'rwn' }, [
          el('div', { className: 'rwm' }, [
            el('span', { className: 'tag ac', textContent: 'новая, в черновике' }),
            el('span', { className: 'mu rwl', textContent: i.lines.join(' · ') })
          ])
        ]),
        btn('Убрать', '', function () { removeItem(i.id); })
      ]));
    });
    box.replaceChildren.apply(box, rows);
  }


  // ---- Панель выбранной награды (справа от списка) ----
  var ACTION_INFO = {
    '': 'Выкуп появится в ленте, больше ничего не произойдёт.',
    alert: 'При выкупе в оверлее покажется алерт: ник зрителя, название награды и цена. Нужен виджет «Алерты Twitch» в сцене оверлея.',
    track: STUB.track,
    auction: STUB.auction
  };
  function ensureSel() {
    if (!rewards || !rewards.length) { selId = null; return; }
    for (var i = 0; i < rewards.length; i++) if (rewards[i].id === selId) return;
    selId = rewards[0].id;
  }
  function selectedReward() {
    if (!rewards) return null;
    for (var i = 0; i < rewards.length; i++) if (rewards[i].id === selId) return rewards[i];
    return null;
  }
  function selectReward(id) {
    if (selId === id) return;
    selId = id;
    insp = null;
    [].forEach.call($id('rwList').querySelectorAll('.rwr[data-id]'), function (n) {
      n.classList.toggle('sel', n.getAttribute('data-id') === id);
    });
    renderInsp();
  }
  function sig(v) { return JSON.stringify([String(v.title).trim(), parseInt(v.cost, 10) || 0, !!v.enabled]); }
  function inspFor(r) {
    var base = sig({ title: r.title, cost: r.cost, enabled: r.enabled });
    if (!insp || insp.id !== r.id || insp.base !== base) {
      insp = { id: r.id, base: base, title: r.title, cost: String(r.cost), enabled: !!r.enabled, saved: null };
    }
    return insp;
  }
  function pSec(title, kids) {
    return el('section', { className: 'rp-sec' }, [el('h3', { className: 'rp-st', textContent: title })].concat(kids));
  }
  function pTile(label, value, sub) {
    return el('div', { className: 'rp-tile' }, [
      el('span', { className: 'rp-tl', textContent: label }),
      el('b', { textContent: value }),
      el('span', { className: 'mu rp-ts', textContent: sub || '' })
    ]);
  }

  function renderInsp() {
    var box = $id('rwInsp');
    var show = signedIn && rewards !== null;
    box.hidden = !show;
    $id('rwX').classList.toggle('noinsp', !show);
    if (!show) { box.replaceChildren(); return; }
    ensureSel();
    var r = selectedReward();
    if (!r) {
      box.replaceChildren(el('div', { className: 'rp-empty' }, [
        el('b', { textContent: 'Выберите награду' }),
        el('p', { className: 'mu', textContent: 'Здесь появятся все её настройки: название, цена, действие, выкупы. Пока на канале нет ни одной награды — создайте первую кнопкой «Создать награду».' })
      ]));
      return;
    }
    var it = itemFor(r.id);
    if (insp && insp.id === r.id && insp.saved && !it) insp = null;   // черновик очищен или отправлен — показываем настоящие значения
    var f = inspFor(r);
    var mine = !!r.manageable;
    var gone = !!(it && it.kind === 'delete');
    var mineRed = recent.filter(function (x) { return x.redemption.rewardId === r.id; });
    var waiting = mineRed.filter(function (x) { return x.redemption.status === 'unfulfilled'; });
    var nodes = [];

    // Шапка
    var tags = [el('span', { className: 'tag rws', textContent: mine ? 'StreamAssist' : 'Twitch',
      title: mine ? 'Создана в StreamAssist: выкупы можно выполнять и возвращать баллы' : 'Создана на сайте Twitch: статус выкупов программа менять не может' })];
    tags.push(el('span', { className: 'tag' + (r.enabled ? ' ok' : ''), textContent: r.enabled ? 'включена' : 'выключена' }));
    if (it) tags.push(el('span', { className: 'tag ac', textContent: gone ? 'будет удалена' : 'изменено, в черновике' }));
    nodes.push(el('header', { className: 'rp-h' }, [
      el('span', { className: 'rp-k', textContent: 'Выбранная награда' }),
      el('h2', { textContent: r.title, title: r.title }),
      el('div', { className: 'rwm' }, tags)
    ]));
    nodes.push(el('div', { className: 'rp-tiles' }, [
      pTile('Цена', String(r.cost), pluralWord(r.cost, 'балл', 'балла', 'баллов')),
      pTile('Выкупов', String(mineRed.length), 'в ленте'),
      pTile('Ждут', String(waiting.length), waiting.length ? 'не закрыты' : 'всё закрыто')
    ]));

    // Основное: название, цена, включена (уходит в черновик)
    var title = el('input', { type: 'text', value: f.title, maxLength: 45, autocomplete: 'off', disabled: !mine || busy });
    title.setAttribute('data-f', 'title'); title.setAttribute('aria-label', 'Название награды');
    var cost = el('input', { type: 'number', value: f.cost, disabled: !mine || busy });
    cost.min = '1'; cost.setAttribute('data-f', 'cost'); cost.setAttribute('aria-label', 'Цена награды в баллах');
    var on = el('input', { type: 'checkbox', className: 'sw', checked: !!f.enabled, disabled: !mine || busy });
    on.setAttribute('data-f', 'enabled'); on.setAttribute('aria-label', 'Награда включена');
    var save = el('button', { type: 'button', className: 'pri' });
    function refresh() {
      var cur = sig(f), done = f.saved && cur === f.saved;
      save.textContent = done ? 'В черновике' : 'В черновик';
      save.disabled = !!(busy || !mine || gone || cur === (f.saved || f.base));
    }
    title.addEventListener('input', function () { f.title = title.value; refresh(); });
    cost.addEventListener('input', function () { f.cost = cost.value; refresh(); });
    on.addEventListener('change', function () { f.enabled = on.checked; refresh(); });
    save.addEventListener('click', function () {
      var t = f.title.trim(), c = parseInt(f.cost, 10);
      if (!t) { say('Введите название награды.'); return; }
      if (!(c >= 1)) { say('Цена — хотя бы 1 балл.'); return; }
      var req = { kind: 'update', rewardId: r.id };
      if (t !== r.title) req.title = t;
      if (c !== r.cost) req.cost = c;
      if (f.enabled !== !!r.enabled) req.enabled = f.enabled;
      if (req.title === undefined && req.cost === undefined && req.enabled === undefined) { say('Ничего не изменено.'); return; }
      addToDraft(req, function () { f.saved = sig(f); });
    });
    refresh();
    var main = [
      el('label', { className: 'fl' }, ['Название (до 45 знаков)', title]),
      el('label', { className: 'fl' }, ['Цена в баллах', cost]),
      el('label', { className: 'rp-sw' }, [el('span', { textContent: 'Награда включена' }), on])
    ];
    if (mine) {
      main.push(el('div', { className: 'rp-row' }, [save]));
      main.push(el('p', { className: 'mu rp-n', textContent: 'Изменения попадут в черновик. На Twitch они уйдут только после подтверждения.' }));
    } else {
      main.push(el('p', { className: 'mu rp-n', textContent: 'Награда создана на сайте Twitch, поэтому программа не может менять её название, цену и включённость. Это делается на сайте Twitch.' }));
    }
    if (it && it.lines && it.lines.length) main.push(el('p', { className: 'rp-draft', textContent: 'В черновике: ' + it.lines.join(' · ') }));
    nodes.push(pSec('Награда', main));

    // Что делать при выкупе (локальная настройка, без подтверждения)
    var sel = actionSelect(r.action, function (v) {
      go(api.twitchRewardSetAction(r.id, v || null), function (res) {
        setRewards(res);
        if (STUB[v]) say(STUB[v]);
      });
    });
    var act = [sel, el('p', { className: 'mu rp-n', textContent: ACTION_INFO[r.action || ''] || '' })];
    if (r.action === 'alert') {
      act.push(el('p', { className: 'mu rp-n', textContent: mine
        ? 'После показа алерта выкуп закроется сам (будет отмечен выполненным).'
        : 'Выкуп останется в очереди Twitch: закрыть его можно только на сайте Twitch.' }));
    }
    act.push(el('p', { className: 'mu rp-n', textContent: 'Если для этой награды есть сценарий в «Баллы → Ноды», работает он, а не это действие. Выбор действия сохраняется сразу.' }));
    var acts = [];
    if (r.action === 'alert') {
      acts.push(btn('Тест алерта', '', function () {
        go(api.twitchAlertTest(), function () { say('Алерт отправлен в оверлей. Он виден в OBS, если оверлей не скрыт.'); });
      }));
    }
    acts.push(btn('Сценарий в нодах →', '', function () {
      var a = document.querySelector('#nav a[data-p="points"]');
      if (a) a.click();
    }));
    act.push(el('div', { className: 'rp-row' }, acts));
    nodes.push(pSec('Что делать при выкупе', act));

    // Выкупы именно этой награды
    var redKids;
    if (!mineRed.length) {
      redKids = [el('p', { className: 'mu rp-n', textContent: 'Этой наградой пока не выкупали (в ленте последних выкупов её нет).' })];
    } else {
      redKids = mineRed.slice(0, 5).map(function (x) {
        var q = x.redemption, open = q.status === 'unfulfilled';
        var kids = [el('div', { className: 'rp-who' }, [
          el('b', { textContent: q.userName }),
          el('span', { className: 'mu', textContent: ' · ' + (STATUS[q.status] || q.status) })
        ])];
        if (q.userInput) kids.push(el('div', { className: 'mu rp-q', textContent: q.userInput }));
        if (open) {
          kids.push(el('div', { className: 'rp-row' }, [
            btn('Выполнено', '', function () { setStatus(q.id, 'fulfilled'); }),
            btn('Вернуть баллы', '', function () { setStatus(q.id, 'canceled'); })
          ]));
        }
        return el('div', { className: 'rp-red' }, kids);
      });
    }
    nodes.push(pSec('Выкупы этой награды', redKids));

    // Опасная зона
    if (mine) {
      nodes.push(pSec('Удаление', [
        gone
          ? btn('Не удалять', '', function () { removeItem(it.id); })
          : btn('Удалить награду', 'rp-del', function () { addToDraft({ kind: 'delete', rewardId: r.id }); }),
        el('p', { className: 'mu rp-n', textContent: 'Удаление тоже идёт через черновик и подтверждение. Удалённую награду вернуть нельзя.' })
      ]));
    }
    box.replaceChildren.apply(box, nodes);
  }

  function removeItem(id) {
    go(api.draftRemove(id), function (d) { setDraft(d); });
  }

  // Панель «Изменений: N · Отправить на Twitch · Отменить».
  function renderDraftPanel() {
    var box = $id('rwDraft');
    var items = draftItems();
    if (!signedIn || !items.length) { box.hidden = true; box.replaceChildren(); return; }
    box.hidden = false;
    var kinds = [];
    if (draft.creates) kinds.push('создать: ' + draft.creates);
    if (draft.updates) kinds.push('изменить: ' + draft.updates);
    if (draft.deletes) kinds.push('удалить: ' + draft.deletes);
    var head = el('div', { className: 'row' }, [
      el('span', {}, [
        el('b', { textContent: 'Изменений: ' + draft.count }),
        el('span', { className: 'mu', textContent: ' · ' + kinds.join(' · ') + ' · на Twitch пока ничего не отправлено' })
      ]),
      el('span', {}, [
        btn('Отправить на Twitch', 'pri', openConfirm),
        document.createTextNode(' '),
        btn('Отменить', '', function () { go(api.draftClear(), function (d) { setDraft(d); }); })
      ])
    ]);
    var rows = [head];
    items.forEach(function (i) {
      var kids = [el('span', {}, i.lines.map(function (l) { return el('div', { textContent: l }); })
        .concat(i.stale ? [el('div', { className: 'mu', style: 'font-size:12px', textContent: 'Устарело: ' + i.stale })] : []))];
      kids.push(btn('Убрать', '', function () { removeItem(i.id); }));
      rows.push(el('div', { className: 'row' }, kids));
    });
    box.replaceChildren.apply(box, rows);
  }

  // ---- Окно подтверждения ----
  function openConfirm() {
    var checked = {};
    draftItems().forEach(function (i) { checked[i.id] = !i.stale; });
    confirmState = { mode: 'pick', checked: checked };
    renderConfirm();
    if (typeof openM === 'function') openM('rwConfirm');
  }
  function closeConfirm() {
    confirmState = null;
    if (typeof closeM === 'function') closeM();
  }
  function chosenIds() {
    return draftItems().filter(function (i) { return confirmState && confirmState.checked[i.id] && !i.stale; })
      .map(function (i) { return i.id; });
  }
  function sendSelected() {
    var ids = chosenIds();
    if (!ids.length || busy) return;
    confirmState = { mode: 'sending' };
    busy = true; errorText = null; info = null;
    render(); renderConfirm();
    api.draftApply(ids).then(function (res) {
      setRewards(res.rewards);
      setDraft(res.draft);
      confirmState = { mode: 'done', res: res };
      info = 'Отправлено на Twitch: ' + res.sent + (res.failed ? '. Не вышло: ' + res.failed + ' (они остались в черновике).' : '.');
    }, function (e) {
      confirmState = { mode: 'done', err: e && e.message ? e.message : 'Что-то пошло не так.' };
    }).then(function () {
      busy = false;
      return api.draftGet().then(function (d) { setDraft(d); }, function () {});
    }).then(function () { render(); renderConfirm(); });
  }
  function renderConfirm() {
    var box = $id('rwcBody');
    if (!confirmState) { box.replaceChildren(); return; }
    var nodes = [];
    if (confirmState.mode === 'pick') {
      var items = draftItems();
      nodes.push(el('p', { className: 'mu', textContent: 'Эти изменения уйдут на Twitch. Снимите галочку у того, что отправлять не нужно. Удалённую награду вернуть нельзя.' }));
      items.forEach(function (i) {
        var cb = el('input', { type: 'checkbox', checked: !!confirmState.checked[i.id] && !i.stale, disabled: !!i.stale });
        cb.style.cssText = 'display:inline;width:auto;margin-right:8px';
        cb.setAttribute('aria-label', i.lines.join('; '));
        cb.addEventListener('change', function () { confirmState.checked[i.id] = cb.checked; renderConfirm(); });
        var text = el('span', {}, i.lines.map(function (l) { return el('div', { textContent: l }); })
          .concat(i.stale ? [el('div', { className: 'mu', style: 'font-size:12px', textContent: 'Устарело, не будет отправлено: ' + i.stale })] : []));
        nodes.push(el('label', { className: 'row', style: 'justify-content:flex-start' }, [cb, text]));
      });
      var n = chosenIds().length;
      var go1 = btn('Отправить выбранные (' + n + ')', 'pri', sendSelected, n === 0);
      nodes.push(el('div', { style: 'margin-top:12px' }, [go1, document.createTextNode(' '), btn('Отмена', '', closeConfirm)]));
    } else if (confirmState.mode === 'sending') {
      nodes.push(el('p', { textContent: 'Отправляем на Twitch по одному пункту. Подождите, окно закрывать не нужно…' }));
    } else {
      if (confirmState.err) {
        nodes.push(el('p', { textContent: confirmState.err }));
      } else {
        var res = confirmState.res;
        nodes.push(el('p', { textContent: 'Отправлено: ' + res.sent + '. Не вышло: ' + res.failed + (res.failed ? '. Эти пункты остались в черновике.' : '.') }));
        res.results.forEach(function (r) {
          nodes.push(el('div', { className: 'row', style: 'justify-content:flex-start;align-items:flex-start' }, [
            el('b', { textContent: r.ok ? '✓ ' : '✕ ' }),
            el('span', {}, r.lines.map(function (l) { return el('div', { textContent: l }); })
              .concat([el('div', { className: 'mu', style: 'font-size:12px', textContent: r.text })]))
          ]));
        });
      }
      nodes.push(el('div', { style: 'margin-top:12px' }, [btn('Закрыть', 'pri', closeConfirm)]));
    }
    box.replaceChildren.apply(box, nodes);
  }

  // ---- Группы (шаблоны) наград ----
  var GROUP_ROWS_MAX = 20;
  function priceOk(v) { var n = Number(v); return /^\d+$/.test(String(v).trim()) && n >= 1 && n <= 1000000000; }
  function openGroups() {
    groups = { list: [], prices: {}, mode: 'list', form: null, armed: null, error: null, sending: false };
    renderGroups();
    if (typeof openM === 'function') openM('rwGroups');
    api.templateList().then(function (r) { loadGroups(r); }, function (e) { groups.error = e && e.message ? e.message : 'Что-то пошло не так.'; renderGroups(); });
  }
  function loadGroups(r) {
    if (!groups) return;
    groups.list = (r && r.templates) || [];
    var keep = groups.prices;
    groups.prices = {};
    groups.list.forEach(function (t) {
      groups.prices[t.id] = t.items.map(function (it, i) {
        if (keep[t.id] && keep[t.id][i] !== undefined) return keep[t.id][i];
        return it.cost > 0 ? String(it.cost) : '';
      });
    });
    renderGroups();
  }
  function closeGroups() {
    groups = null;
    if (typeof closeM === 'function') closeM();
  }
  function groupErr(e) { groups.error = e && e.message ? e.message : 'Что-то пошло не так.'; groups.sending = false; renderGroups(); }
  function useGroup(t) {
    if (groups.sending) return;
    var costs = groups.prices[t.id].map(function (v) { return parseInt(v, 10); });
    groups.sending = true; groups.error = null; renderGroups();
    api.templateUse(t.id, costs).then(function (d) {
      setDraft(d);
      info = null; errorText = null;
      say((d && d.note) || 'Группа добавлена в черновик. На Twitch ничего не ушло.');
      closeGroups();
      render();
    }, groupErr);
  }
  function saveGroup() {
    var f = groups.form;
    var items = [];
    for (var i = 0; i < f.rows.length; i++) {
      var r = f.rows[i];
      if (!r.title.trim() && !String(r.cost).trim() && !String(r.coins).trim()) continue;
      if (!priceOk(r.cost)) { groups.error = 'У награды «' + (r.title.trim() || '…') + '» укажите цену в баллах: целое число от 1.'; renderGroups(); return; }
      var c = String(r.coins).trim();
      if (c && !priceOk(c)) { groups.error = 'У награды «' + (r.title.trim() || '…') + '» число монет — целое число от 1 (или оставьте пустым).'; renderGroups(); return; }
      items.push({ title: r.title.trim(), cost: parseInt(r.cost, 10), coins: c ? parseInt(c, 10) : null });
    }
    if (!items.length) { groups.error = 'Добавьте хотя бы одну награду.'; renderGroups(); return; }
    groups.sending = true; groups.error = null; renderGroups();
    api.templateSave(f.name.trim(), items).then(function (r) {
      groups.sending = false; groups.mode = 'list'; groups.form = null;
      loadGroups(r);
      say('Группа сохранена.');
    }, groupErr);
  }
  function deleteGroup(t) {
    if (groups.armed !== t.id) { groups.armed = t.id; renderGroups(); return; }
    groups.armed = null; groups.sending = true; renderGroups();
    api.templateDelete(t.id).then(function (r) { groups.sending = false; loadGroups(r); }, groupErr);
  }
  function gbtn(label, cls, onClick, disabled) {
    var b = el('button', { textContent: label });
    if (cls) b.className = cls;
    b.disabled = !!(groups.sending || disabled);
    b.addEventListener('click', onClick);
    return b;
  }
  function groupCard(t) {
    var inputs = [];
    var useBtn = null;
    var valid = function () { return groups.prices[t.id].every(priceOk); };
    var hasCoins = t.items.some(function (i) { return i.coins; });
    var rows = t.items.map(function (it, i) {
      var inp = el('input', { type: 'number', value: groups.prices[t.id][i] || '', placeholder: 'цена в баллах' });
      inp.min = '1';
      inp.style.cssText = 'width:130px';
      inp.setAttribute('aria-label', 'Цена в баллах: ' + it.title);
      inp.addEventListener('input', function () {
        groups.prices[t.id][i] = inp.value;
        if (useBtn) useBtn.disabled = !!groups.sending || !valid();
      });
      inputs.push(inp);
      return el('div', { className: 'row' }, [
        el('span', {}, [el('b', { textContent: it.title }), el('span', { className: 'mu', textContent: it.coins ? ' · ' + it.coins + ' мемкоинов' : '' })]),
        el('span', {}, [inp, el('span', { className: 'mu', textContent: ' баллов' })])
      ]);
    });
    useBtn = gbtn('Создать группу (' + t.items.length + ')', 'pri', function () { useGroup(t); }, !valid());
    var head = el('div', { className: 'row' }, [
      el('span', {}, [el('b', { textContent: t.name }), el('span', { className: 'mu', textContent: t.builtin ? ' · встроенная группа' : ' · своя группа' })]),
      el('span', {}, [])
    ]);
    var foot = [useBtn];
    if (!t.builtin) {
      foot.push(document.createTextNode(' '));
      foot.push(gbtn(groups.armed === t.id ? 'Точно удалить группу?' : 'Удалить группу', '', function () { deleteGroup(t); }));
    }
    var kids = [head].concat(rows);
    if (hasCoins) kids.push(el('div', { className: 'mu', style: 'font-size:12px;margin-top:6px', textContent: 'Число монет сохраняется вместе с группой. Выдача мемкоинов за награду подключится позже (вкладка «Мемкоины»): сейчас это обычные награды Twitch.' }));
    kids.push(el('div', { style: 'margin-top:10px' }, foot));
    return el('div', { style: 'padding:10px 0;border-bottom:1px solid var(--line)' }, kids);
  }
  function groupForm() {
    var f = groups.form;
    var name = el('input', { type: 'text', value: f.name, maxLength: 40, autocomplete: 'off' });
    name.setAttribute('aria-label', 'Название группы');
    name.addEventListener('input', function () { f.name = name.value; });
    var nodes = [el('label', { className: 'fl' }, ['Название группы (до 40 знаков)', name])];
    f.rows.forEach(function (r, i) {
      var t = el('input', { type: 'text', value: r.title, maxLength: 45, placeholder: 'Название награды', autocomplete: 'off' });
      t.setAttribute('aria-label', 'Название награды ' + (i + 1));
      t.addEventListener('input', function () { r.title = t.value; });
      var c = el('input', { type: 'number', value: r.cost, placeholder: 'Цена в баллах' });
      c.min = '1'; c.style.cssText = 'width:150px';
      c.setAttribute('aria-label', 'Цена награды ' + (i + 1));
      c.addEventListener('input', function () { r.cost = c.value; });
      var m = el('input', { type: 'number', value: r.coins, placeholder: 'Монет (необяз.)' });
      m.min = '1'; m.style.cssText = 'width:165px';
      m.setAttribute('aria-label', 'Число мемкоинов награды ' + (i + 1));
      m.addEventListener('input', function () { r.coins = m.value; });
      nodes.push(el('div', { className: 'row' }, [t, el('span', { style: 'display:flex;gap:8px;flex-wrap:wrap' }, [c, m])]));
    });
    nodes.push(el('div', { style: 'margin-top:10px' }, [
      gbtn('+ строка', '', function () { if (f.rows.length < GROUP_ROWS_MAX) { f.rows.push({ title: '', cost: '', coins: '' }); renderGroups(); } }, f.rows.length >= GROUP_ROWS_MAX),
      document.createTextNode(' '),
      gbtn('Сохранить группу', 'pri', saveGroup),
      document.createTextNode(' '),
      gbtn('Отмена', '', function () { groups.mode = 'list'; groups.form = null; groups.error = null; renderGroups(); })
    ]));
    return nodes;
  }
  function renderGroups() {
    var box = $id('rwgBody');
    if (!groups) { box.replaceChildren(); return; }
    var nodes = [];
    nodes.push(el('p', { className: 'mu', textContent: groups.mode === 'new'
      ? 'Своя группа: название, награды и цена каждой в баллах. Число монет можно не указывать.'
      : 'Группа кладёт сразу несколько наград в черновик. На Twitch они уйдут только после подтверждения: либо добавятся все, либо ни одной.' }));
    if (groups.error) nodes.push(el('p', { textContent: groups.error, role: 'alert' }));
    if (groups.mode === 'new') {
      nodes = nodes.concat(groupForm());
    } else {
      if (!groups.list.length) nodes.push(el('p', { className: 'mu', textContent: 'Загружаем группы…' }));
      groups.list.forEach(function (t) { nodes.push(groupCard(t)); });
      nodes.push(el('div', { style: 'margin-top:12px' }, [
        gbtn('Новая группа', '', function () {
          groups.mode = 'new'; groups.error = null;
          groups.form = { name: '', rows: [{ title: '', cost: '', coins: '' }, { title: '', cost: '', coins: '' }] };
          renderGroups();
        }),
        document.createTextNode(' '),
        gbtn('Закрыть', '', closeGroups)
      ]));
    }
    box.replaceChildren.apply(box, nodes);
  }

  function renderRecent() {
    var box = $id('rwRecent');
    if (!signedIn) { box.replaceChildren(); return; }
    if (!recent.length) {
      box.replaceChildren(el('p', { className: 'mu', textContent: 'Выкупов пока не было.' }));
      return;
    }
    var rows = recent.map(function (item) {
      var r = item.redemption;
      var open = r.status === 'unfulfilled';
      var left = el('span', {}, [
        el('b', { textContent: r.userName }),
        el('span', { className: 'mu', textContent: ' — ' + r.title + ' (' + r.cost + ') · ' + (STATUS[r.status] || r.status) }),
        r.userInput ? el('div', { className: 'mu', style: 'font-size:12px', textContent: r.userInput }) : ''
      ]);
      var b = el('span', {}, []);
      if (open) {
        b.appendChild(btn('Выполнено', '', function () { setStatus(r.id, 'fulfilled'); }));
        b.appendChild(document.createTextNode(' '));
        b.appendChild(btn('Вернуть баллы', '', function () { setStatus(r.id, 'canceled'); }));
      }
      return el('div', { className: 'row' }, [left, b]);
    });
    box.replaceChildren.apply(box, rows);
  }

  function setStatus(id, status) {
    go(api.twitchRedemptionStatus(id, status), function () { return loadRecent(); });
  }

  function renderButtons() {
    var box = $id('rwBtns');
    var b = [];
    if (signedIn) {
      if (formOpen) {
        b.push(btn('В черновик', 'pri', submitCreate));
        b.push(btn('Отмена', '', function () { formOpen = false; render(); }));
      } else {
        b.push(btn('Обновить список', '', loadList));
        b.push(btn('Создать награду', 'pri', function () { formOpen = true; render(); $id('rwTitle').focus(); }));
        b.push(btn('Группы наград', '', openGroups));
        b.push(btn('Тест алерта', '', function () {
          go(api.twitchAlertTest(), function () { say('Алерт отправлен в оверлей. Он виден в OBS, если оверлей не скрыт.'); });
        }));
      }
    }
    var nodes = [];
    b.forEach(function (x, i) { if (i) nodes.push(document.createTextNode(' ')); nodes.push(x); });
    box.replaceChildren.apply(box, nodes);
  }

  function render() {
    var msg;
    if (!signedIn) msg = 'Войдите в Twitch, чтобы увидеть награды за баллы.';
    else if (errorText) msg = errorText;
    else if (info) msg = info;
    else if (rewards === null) msg = 'Загружаем награды…';
    else if (note) msg = note;
    else if (draftItems().length) msg = 'В черновике ' + draft.count + ' ' + pluralChanges(draft.count) + '. На Twitch они уйдут только после кнопки «Отправить на Twitch».';
    else msg = 'Выберите действие для награды. «Алерт в оверлее» работает уже сейчас: нужен виджет «Алерты Twitch» в сцене оверлея (иначе алерт появится сверху по центру).';
    $id('rwMsg').textContent = msg;
    $id('rwDot').className = signedIn && !errorText && rewards !== null ? 'dot ok' : (signedIn && errorText ? 'dot off' : 'dot');
    $id('rwForm').hidden = !(signedIn && formOpen);
    renderList(); renderInsp(); renderDraftPanel(); renderRecent(); renderButtons();
  }

  function loadList() {
    return go(api.twitchRewardsList(), function (r) {
      setRewards(r);
      return api.draftGet().then(function (d) { setDraft(d); }, function () {}).then(loadRecent);
    });
  }
  function loadRecent() {
    return api.twitchRedemptionsRecent().then(function (l) { recent = (l || []).filter(function (i) { return i && i.redemption; }); }, function () {});
  }

  function submitCreate() {
    var title = $id('rwTitle').value.trim();
    var cost = parseInt($id('rwCost').value, 10);
    if (!title) { say('Введите название награды.'); return; }
    if (!(cost >= 1)) { say('Цена — хотя бы 1 балл.'); return; }
    var action = $id('rwAct').value;
    if (action === 'track' && !$id('rwAsk').checked) { say('Для заказа трека включите поле комментария: зритель должен отправить ссылку YouTube или название трека.'); return; }
    addToDraft({ kind: 'create', title: title, cost: cost, action: action || null, askInput: $id('rwAsk').checked }, function () {
      formOpen = false;
      $id('rwTitle').value = '';
      if (STUB[action]) say(STUB[action]);
    });
  }

  // Состояние входа берём из «Подключений»: вошли — загружаем награды один раз, вышли — всё забываем.
  function onConnections(v) {
    var now = !!(v && v.twitchAuth && v.twitchAuth.state === 'in');
    if (now === signedIn) return;
    signedIn = now;
    if (!signedIn) { rewards = null; notify(); note = null; errorText = null; info = null; recent = []; formOpen = false; draft = null; selId = null; insp = null; confirmState = null; groups = null; render(); return; }
    render();
    loadList();
  }

  // Мост для раздела «Баллы» (выбор награды в ноде «Выкуп награды»). Токенов и служебных ключей здесь нет.
  // create: создаёт награду на Twitch сразу (по явному нажатию стримера) через тот же черновик и ту же отправку, что и «Подключения».
  SA.rewards = {
    signed: function () { return signedIn; },
    list: function () { return rewards === null ? null : rewards.map(function (r) { return { id: r.id, title: r.title, cost: r.cost, enabled: !!r.enabled }; }); },
    load: function () { return signedIn ? loadList() : Promise.resolve(); },
    on: function (cb) { subs.push(cb); return function () { subs = subs.filter(function (f) { return f !== cb; }); }; },
    create: function (title, cost, ask) {
      if (!signedIn) return Promise.reject(new Error('Войдите в Twitch в разделе «Подключения».'));
      if (busy) return Promise.reject(new Error('Подождите: идёт другая операция с наградами.'));
      var made = null;
      return api.draftAdd({ kind: 'create', title: title, cost: cost, action: null, askInput: !!ask }).then(function (d) {
        setDraft(d);
        var l = draftItems();
        for (var i = l.length - 1; i >= 0; i--) if (l[i].kind === 'create') { made = l[i]; break; }
        if (!made) throw new Error('Не удалось подготовить награду.');
        return api.draftApply([made.id]);
      }).then(function (res) {
        setRewards(res.rewards); setDraft(res.draft);
        if (res.failed) {
          var why = res.results && res.results[0] && res.results[0].text ? res.results[0].text : 'Twitch не принял награду.';
          return api.draftRemove(made.id).then(function (d) { setDraft(d); }, function () {}).then(function () { render(); throw new Error(why); });
        }
        render();
      });
    }
  };

  ACTIONS.forEach(function (a) { $id('rwAct').appendChild(el('option', { value: a.v, textContent: a.t })); });

  api.onConnections(onConnections);
  api.connectionsGet().then(onConnections, function () {});
  // Новый выкуп или смена статуса — обновляем «Последние выкупы».
  api.onEventsNew(function (p) {
    if (signedIn && p && p.item && p.item.redemption) loadRecent().then(render);
  });
  api.onRedemptionUpdated(function () { if (signedIn) loadRecent().then(render); });
  render();
})();
