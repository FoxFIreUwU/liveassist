/* chat.js — лента единого чата в «Окне стримера» (Twitch + YouTube).
   Сообщения приходят из Rust готовыми частями «текст / картинка», поэтому лента строится
   через textContent и createElement — чужая разметка в окно попасть не может.
   Порядок строк — по времени сообщения на площадке (поздно пришедшее сообщение YouTube встаёт
   на своё место). Пока окно свёрнуто или скрыто, лента не перерисовывается: при возвращении
   она строится заново из памяти. Работает через SA.api (api.js). */
(function () {
  'use strict';
  var SA = window.SA, api = SA.api;
  var KEEP = 150;      // сообщений держим в памяти окна (в Rust ещё 500 — это только запас для истории)
  var DOM_MAX = 50;    // строк показываем в ленте
  var list = [];       // по возрастанию времени (при равенстве — по номеру)
  var have = {};       // номера уже принятых сообщений: защита от повторов
  var dirty = false;   // пока окно скрыто, ленту не рисуем
  var PLATFORM = { twitch: { color: '#9146ff', name: 'Twitch' }, youtube: { color: '#ff4e45', name: 'YouTube' } };
  var EMPTY = 'Сообщений пока нет. Они появятся здесь, когда вы подключите Twitch или YouTube в разделе «Подключения».';

  // Текст для кнопок «Отправить» и «Тест»: отправка в чат от бота в плане не реализована.
  SA.chatSendNote = 'Отправка сообщений в чат пока недоступна: чат только читается (для отправки нужен вход в Twitch).';

  function feedEl() { return typeof $ === 'function' ? $('#ch') : document.getElementById('ch'); }
  function plain(parts) { return parts.map(function (p) { return p.text; }).join(''); }
  function hexColor(c) { return typeof c === 'string' && /^#[0-9a-fA-F]{6}$/.test(c) ? c : null; }

  // Разбор, защита и рисование частей сообщения — общие с виджетом «Чат» (wchat.js, SAW.chat.fmt): одни правила для окна и OBS.
  // Ленту окна рисуем с настройками «по умолчанию» (картинки, события, гифки — включены; ссылки как написаны).
  var FMT = window.SAW && window.SAW.chat && window.SAW.chat.fmt;
  var V = FMT ? window.SAW.clean(window.SAW.chat.schema, {}) : null;
  function norm(m) { return FMT ? FMT.normMsg(m) : (m && Array.isArray(m.parts) ? m : null); }
  function partNode(p) {
    if (FMT) return FMT.partNode(p, V);
    return document.createTextNode(p.text);
  }

  function node(m) {
    var d = document.createElement('div');
    d.setAttribute('data-seq', String(m.seq));
    if (m.kind === 'system') {
      d.className = 'csys';
      d.textContent = (PLATFORM[m.platform] ? PLATFORM[m.platform].name + ': ' : '') + plain(m.parts);
      return d;
    }
    if (m.kind === 'superchat' || m.kind === 'member' || m.kind === 'event' || m.event) d.className = 'cpaid';
    if (m.reply && (m.reply.author || m.reply.text)) {
      var rp = document.createElement('div');
      rp.className = 'creply'; rp.textContent = '↩ ' + (m.reply.author ? '@' + m.reply.author + ': ' : '') + m.reply.text;
      d.appendChild(rp);
    }
    var pl = PLATFORM[m.platform];
    if (pl) {
      var dot = document.createElement('i');
      dot.className = 'dot'; dot.style.background = pl.color; dot.title = pl.name;
      d.appendChild(dot);
    }
    (m.badges || []).forEach(function (b) {
      var t = document.createElement('span');
      t.className = b.role === 'broadcaster' ? 'tag ac' : 'tag';
      t.textContent = b.label;
      d.appendChild(t);
    });
    var who = document.createElement('b');
    who.style.color = hexColor(m.color) || 'var(--ac)';
    if (FMT && FMT.isCreator && FMT.isCreator(m)) { d.className = (d.className ? d.className + ' ' : '') + 'cfox'; who.className = 'cfoxn'; }
    who.textContent = m.author;
    d.appendChild(who);
    if (m.amount) {
      var amt = document.createElement('span');
      amt.className = 'tag ac'; amt.style.marginLeft = '6px'; amt.textContent = m.amount;
      d.appendChild(amt);
    }
    if (m.flags && m.flags.indexOf('first') >= 0) {
      var fl = document.createElement('span');
      fl.className = 'tag'; fl.style.marginLeft = '6px'; fl.textContent = 'первое сообщение';
      d.appendChild(fl);
    }
    d.appendChild(document.createTextNode(' '));
    if (m.event) {
      var ev = document.createElement('span');
      ev.className = 'cev'; ev.textContent = [m.event.title, m.event.text].filter(Boolean).join(': ') + (m.parts.length ? ' — ' : '');
      d.appendChild(ev);
    }
    var tx = d;
    if (m.action) { tx = document.createElement('i'); d.appendChild(tx); }
    m.parts.forEach(function (p) { var n = partNode(p); if (n) tx.appendChild(n); });
    return d;
  }

  function atBottom(f) { return f.scrollHeight - f.scrollTop - f.clientHeight < 40; }

  // Полная перерисовка последних DOM_MAX строк (вызывается и из app.js как rCh()).
  function render() {
    var f = feedEl();
    if (!f) return;
    if (document.hidden) { dirty = true; return; }
    dirty = false;
    var stick = atBottom(f);
    var nodes = list.slice(-DOM_MAX).map(node);
    if (!nodes.length) {
      var e = document.createElement('div');
      e.className = 'cempty'; e.textContent = EMPTY;
      nodes = [e];
    }
    f.replaceChildren.apply(f, nodes);
    if (stick) f.scrollTop = f.scrollHeight;
  }
  SA.chatRender = render;

  // Для предпросмотра виджета «Чат» в «Оверлее»: настоящие сообщения вместо образцов.
  var live = [];
  SA.chatMessages = function () { return list.slice(); };
  SA.onChatLive = function (cb) {
    live.push(cb);
    return function () { live = live.filter(function (f) { return f !== cb; }); };
  };

  // Добавляет сообщение. Возвращает true, если его нужно показать в конце ленты без перерисовки.
  function add(m) {
    m = norm(m);
    if (!m || have[m.seq]) return null;
    have[m.seq] = true;
    var i = list.length;
    while (i > 0 && list[i - 1].ts > m.ts) i--;
    list.splice(i, 0, m);
    if (list.length > KEEP) { var gone = list.shift(); delete have[gone.seq]; i--; }
    return i === list.length - 1 ? 'tail' : 'middle';
  }

  function onMessage(raw) {
    var m = norm(raw), where = add(m);
    if (!where) return;
    live.slice().forEach(function (f) { try { f(m); } catch (e) { /* предпросмотр не должен мешать ленте */ } });
    var f = feedEl();
    if (!f) return;
    if (document.hidden) { dirty = true; return; }
    if (where === 'middle' || f.querySelector('.cempty')) { render(); return; }
    var stick = atBottom(f);
    f.appendChild(node(m));
    while (f.children.length > DOM_MAX) f.removeChild(f.firstChild);
    if (stick) f.scrollTop = f.scrollHeight;
  }

  document.addEventListener('visibilitychange', function () { if (!document.hidden && dirty) render(); });

  // Сначала подписка, потом история: ничего не потеряется, повторы отсекает `have`.
  api.onChatMessage(onMessage).then(function () {
    return api.chatSnapshot(0);
  }).then(function (all) {
    (all || []).forEach(add);
    render();
  }, function () { render(); });
  render();
})();
