// Скрипт окна «Войти через MemeAlerts» (вшивается в программу, см. src-tauri/src/memealerts/mod.rs).
//
// Что он делает:
//  1. Работает ТОЛЬКО на https://memealerts.com (и www.): на любой другой странице в этом окне (например, на входе
//     через стороннюю службу) сразу выходит и ничего не читает.
//  2. Когда пользователь вошёл, ищет в localStorage и sessionStorage значение, похожее на JWT (eyJ…, три части через
//     точку). Имя ключа НЕ используется: оно не зашито и никому не известно заранее.
//  3. Ищет ID аккаунта: сначала в полезной части JWT (id, _id, userId, sub), затем в JSON из хранилища. Нужна строка
//     из 24 шестнадцатеричных знаков. Если кандидатов несколько или нет ни одного — НЕ угадывает: отдаёт токен без ID.
//  4. Передаёт найденное ОДИН раз и больше ничего не отправляет. Канал: попытка перехода на служебный адрес
//     (CB ниже), который программа перехватывает и отменяет. Данные лежат в части адреса после «#» — она никогда не
//     уходит в сеть. Страница не получает доступа ни к одной команде программы.
//
// Ничего не пишет в консоль и не создаёт глобальных переменных. Чистые функции (поиск) проверяет tests/ma-login.test.js.
(function () {
  'use strict';

  // Одноразовый код: Rust подставляет его при открытии окна. Без него программа отклонит данные.
  var CODE = '__SA_CODE__';
  // Служебный адрес. Должен совпадать с CB_HOST и CB_PATH в memealerts/login.rs (это проверяет тест на стороне Rust).
  var CB = 'https://streamassist.invalid/ma-login';
  var TOKEN_MAX = 4096;
  var MAX_VALUE = 200000;   // значения длиннее не разбираем
  var MAX_NODES = 5000;     // сколько строк берём из одного JSON
  var MAX_DEPTH = 8;
  var SCAN_DELAY_MS = 400;  // собираем подряд идущие записи в хранилище в одну проверку
  var ID_GRACE_MS = 4000;   // токен уже есть, ID ещё нет: ждём ID не дольше этого (один раз)

  var JWT_RE = /^eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$/;
  var HEX24 = /^[0-9a-fA-F]{24}$/;
  var ID_FIELDS = ['id', '_id', 'userId', 'sub'];

  // ------------------------------------------------------------------------------------------
  // Чистые функции (без страницы и сети)
  // ------------------------------------------------------------------------------------------

  // Страница, на которой скрипту можно работать.
  function hostAllowed(protocol, hostname) {
    return protocol === 'https:' && (hostname === 'memealerts.com' || hostname === 'www.memealerts.com');
  }

  function isJwt(s) {
    return typeof s === 'string' && s.length <= TOKEN_MAX && JWT_RE.test(s);
  }

  // Убирает кавычки и приставку «Bearer », если значение сохранено так.
  function stripToken(s) {
    if (typeof s !== 'string') return null;
    var t = s.trim();
    if (t.length > 1 && t.charAt(0) === '"' && t.charAt(t.length - 1) === '"') t = t.slice(1, -1);
    return t.replace(/^bearer\s+/i, '');
  }

  // Собирает все строковые значения из разобранного JSON (ключи не берутся).
  function walk(value, out, st, depth) {
    if (st.n >= MAX_NODES || depth > MAX_DEPTH) return;
    st.n++;
    if (typeof value === 'string') { out.push(value); return; }
    if (value && typeof value === 'object') {
      var keys = Object.keys(value);
      for (var i = 0; i < keys.length; i++) walk(value[keys[i]], out, st, depth + 1);
    }
  }

  // Все строки, которые могут лежать в одном значении хранилища: оно само и строки внутри JSON.
  function stringsOf(raw) {
    var out = [];
    if (typeof raw !== 'string' || raw.length > MAX_VALUE) return out;
    var t = raw.trim();
    out.push(t);
    var c = t.charAt(0);
    if (c === '{' || c === '[' || c === '"') {
      try { walk(JSON.parse(t), out, { n: 0 }, 0); } catch (e) { /* не JSON — ничего страшного */ }
    }
    return out;
  }

  function uniq(list) {
    var seen = {}, out = [];
    for (var i = 0; i < list.length; i++) {
      var k = list[i].toLowerCase();
      if (!seen[k]) { seen[k] = 1; out.push(list[i]); }
    }
    return out;
  }

  function b64urlToString(s) {
    s = s.replace(/-/g, '+').replace(/_/g, '/');
    while (s.length % 4) s += '=';
    return atob(s);
  }

  // Полезная часть JWT как объект или null.
  function payloadOf(token) {
    try {
      var p = JSON.parse(b64urlToString(token.split('.')[1]));
      return p && typeof p === 'object' && !Array.isArray(p) ? p : null;
    } catch (e) {
      return null;
    }
  }

  function expired(token, nowSec) {
    var p = payloadOf(token);
    return !!(p && typeof p.exp === 'number' && p.exp < nowSec);
  }

  // entries — пары [ключ, значение] из localStorage и sessionStorage. Ключ не используется.
  // Итог: {status:'none'} | {status:'one', token} | {status:'many', count}.
  // Просроченные (exp в прошлом) не считаются. Несколько живых — не угадываем.
  function findToken(entries, nowSec) {
    var seen = {}, all = [];
    for (var i = 0; i < entries.length; i++) {
      var strs = stringsOf(entries[i][1]);
      for (var j = 0; j < strs.length; j++) {
        var t = stripToken(strs[j]);
        if (isJwt(t) && !seen[t]) { seen[t] = 1; all.push(t); }
      }
    }
    var live = all.filter(function (t) { return !expired(t, nowSec); });
    if (live.length === 0) return { status: 'none' };
    if (live.length > 1) return { status: 'many', count: live.length };
    return { status: 'one', token: live[0] };
  }

  function idsFromPayload(p) {
    var out = [];
    if (!p) return out;
    for (var i = 0; i < ID_FIELDS.length; i++) {
      var v = p[ID_FIELDS[i]];
      if (typeof v === 'string' && HEX24.test(v)) out.push(v);
    }
    return out;
  }

  function idsFromEntries(entries) {
    var out = [];
    for (var i = 0; i < entries.length; i++) {
      var strs = stringsOf(entries[i][1]);
      for (var j = 0; j < strs.length; j++) {
        var t = strs[j].trim();
        if (HEX24.test(t)) out.push(t);
      }
    }
    return out;
  }

  // Итог: {status:'none'} | {status:'one', id, from:'jwt'|'storage'} | {status:'many'}.
  // Сначала полезная часть JWT. Несколько разных ID там — это уже неоднозначность, дальше не ищем.
  // Если в JWT ID нет — ищем в JSON из хранилища: подходит только ровно один кандидат.
  function findId(token, entries) {
    var fromJwt = uniq(idsFromPayload(payloadOf(token)));
    if (fromJwt.length === 1) return { status: 'one', id: fromJwt[0], from: 'jwt' };
    if (fromJwt.length > 1) return { status: 'many' };
    var fromStore = uniq(idsFromEntries(entries));
    if (fromStore.length === 1) return { status: 'one', id: fromStore[0], from: 'storage' };
    return { status: fromStore.length ? 'many' : 'none' };
  }

  // То, что уходит в часть адреса после «#». Только знаки, безопасные для адреса (JWT и 24 hex).
  function buildFragment(code, token, id) {
    return 'c=' + code + '&t=' + token + (id ? '&i=' + id : '');
  }

  // ------------------------------------------------------------------------------------------
  // Проверка вне браузера (npm run test:ma-login)
  // ------------------------------------------------------------------------------------------
  if (typeof location === 'undefined') {
    if (typeof module === 'object' && module && module.exports) {
      module.exports = {
        hostAllowed: hostAllowed, isJwt: isJwt, stripToken: stripToken, stringsOf: stringsOf, payloadOf: payloadOf,
        findToken: findToken, findId: findId, buildFragment: buildFragment, CB: CB
      };
    }
    return;
  }

  // ------------------------------------------------------------------------------------------
  // Работа на странице
  // ------------------------------------------------------------------------------------------
  if (window.top !== window) return;                              // только главная страница окна, не вложенные
  if (!hostAllowed(location.protocol, location.hostname)) return; // чужой сайт: ничего не читаем

  var sent = false;
  var scanTimer = 0;
  var graceTimer = 0;
  var restoreHook = function () {};

  function readStorage(getStore, out) {
    try {
      var st = getStore();
      for (var i = 0; i < st.length; i++) {
        var k = st.key(i);
        var v = st.getItem(k);
        if (typeof v === 'string') out.push([k, v]);
      }
    } catch (e) { /* хранилище недоступно — пропускаем */ }
  }

  function snapshot() {
    var out = [];
    readStorage(function () { return window.localStorage; }, out);
    readStorage(function () { return window.sessionStorage; }, out);
    return out;
  }

  function send(token, id) {
    if (sent) return;
    sent = true;                       // «ровно один раз»: дальше скрипт ничего не отправляет
    clearTimeout(scanTimer);
    clearTimeout(graceTimer);
    restoreHook();
    try { location.assign(CB + '#' + buildFragment(CODE, token, id)); } catch (e) { /* нечего делать */ }
  }

  function scan(last) {
    if (sent) return;
    var entries = snapshot();
    var t = findToken(entries, Math.floor(Date.now() / 1000));
    if (t.status !== 'one') return;    // токена нет или их несколько: не угадываем, ждём дальше
    var id = findId(t.token, entries);
    if (id.status === 'none' && !last) {
      // токен уже есть, а данные профиля могут появиться чуть позже: подождём один раз
      if (!graceTimer) graceTimer = setTimeout(function () { graceTimer = 0; scan(true); }, ID_GRACE_MS);
      return;
    }
    send(t.token, id.status === 'one' ? id.id : null);
  }

  function later() {
    if (sent || scanTimer) return;
    scanTimer = setTimeout(function () { scanTimer = 0; scan(false); }, SCAN_DELAY_MS);
  }

  // Сайт записывает токен уже после загрузки страницы. Событий «хранилище изменилось» в той же странице нет,
  // поэтому оборачиваем setItem: после каждой записи — одна проверка (не опрос по таймеру).
  try {
    var proto = window.Storage && window.Storage.prototype;
    var orig = proto && proto.setItem;
    if (typeof orig === 'function') {
      var wrapped = function () {
        var result = orig.apply(this, arguments);
        try {
          if (this === window.localStorage || this === window.sessionStorage) later();
        } catch (e) { /* игнорируем */ }
        return result;
      };
      proto.setItem = wrapped;
      restoreHook = function () { if (proto.setItem === wrapped) proto.setItem = orig; };
    }
  } catch (e) { /* без перехвата остаются проверки при загрузке и возврате в окно */ }

  document.addEventListener('DOMContentLoaded', later);
  window.addEventListener('load', later);
  window.addEventListener('pageshow', later);
  window.addEventListener('focus', later);
  window.addEventListener('popstate', later);
  window.addEventListener('hashchange', later);
  document.addEventListener('visibilitychange', later);
  later();
})();
