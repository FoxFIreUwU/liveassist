// Проверка скрипта «Войти через MemeAlerts» (src-tauri/ma-login/ma-login.js) без сети и без программы.
// Запуск: npm run test:ma-login   (Node 18+)
//
// Часть 1 — чистые функции поиска токена и ID: отдельные проверки на 0, 1 и несколько кандидатов.
// Часть 2 — настоящий файл скрипта, запущенный в песочнице с подставной «страницей»: чужой домен, вложенное окно,
//           «ровно одна отправка», ожидание ID, защита от повторов.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const FILE = path.join(__dirname, '..', 'src-tauri', 'ma-login', 'ma-login.js');
const SOURCE = fs.readFileSync(FILE, 'utf8');
const M = require(FILE);

const b64 = (o) => Buffer.from(JSON.stringify(o)).toString('base64url');
function jwt(payload, sig) {
  return b64({ alg: 'HS256', typ: 'JWT' }) + '.' + b64(payload) + '.' + (sig || 'c2lnbmF0dXJl');
}
const NOW = 1_800_000_000;
const ID1 = '5f0123456789abcdef012345';
const ID2 = '60aaaaaaaaaaaaaaaaaaaaaa';
const ID3 = '61bbbbbbbbbbbbbbbbbbbbbb';

// ---------------------------------------------------------------------------------------------
// Часть 1: токен
// ---------------------------------------------------------------------------------------------
test('токен: нет кандидатов', () => {
  assert.deepEqual(M.findToken([], NOW), { status: 'none' });
  assert.deepEqual(M.findToken([['a', 'hello'], ['b', '{"x":1}'], ['c', 'eyJ.only.two'], ['d', 'abc.def.ghi']], NOW), { status: 'none' });
});

test('токен: один кандидат (ключ может называться как угодно)', () => {
  const t = jwt({ id: ID1 });
  for (const key of ['token', 'x7f3k', 'persist:root', 'ma_auth', '']) {
    assert.deepEqual(M.findToken([['other', 'zzz'], [key, t]], NOW), { status: 'one', token: t }, 'ключ: ' + key);
  }
});

test('токен: значение в кавычках, с Bearer, внутри JSON', () => {
  const t = jwt({ a: 1 });
  assert.equal(M.findToken([['k', '"' + t + '"']], NOW).token, t);
  assert.equal(M.findToken([['k', 'Bearer ' + t]], NOW).token, t);
  assert.equal(M.findToken([['k', JSON.stringify({ auth: { token: t }, user: { name: 'x' } })]], NOW).token, t);
  assert.equal(M.findToken([['k', JSON.stringify(['a', { b: 'bearer ' + t }])]], NOW).token, t);
});

test('токен: один и тот же токен в двух местах — это один кандидат', () => {
  const t = jwt({ a: 1 });
  assert.equal(M.findToken([['a', t], ['b', JSON.stringify({ token: t })]], NOW).status, 'one');
});

test('токен: несколько кандидатов — не угадываем', () => {
  const r = M.findToken([['a', jwt({ a: 1 })], ['b', jwt({ a: 2 })]], NOW);
  assert.equal(r.status, 'many');
  assert.equal(r.count, 2);
  assert.equal(r.token, undefined);
});

test('токен: просроченный не считается, живой остаётся', () => {
  const old = jwt({ exp: NOW - 10 });
  const live = jwt({ exp: NOW + 3600 });
  assert.deepEqual(M.findToken([['a', old], ['b', live]], NOW), { status: 'one', token: live });
  assert.deepEqual(M.findToken([['a', old]], NOW), { status: 'none' });
  assert.equal(M.findToken([['a', jwt({ exp: NOW + 5 })]], NOW).status, 'one');
});

test('токен: слишком длинное и огромное значения не ломают поиск', () => {
  const huge = 'eyJ' + 'a'.repeat(5000) + '.bbb.ccc';
  assert.equal(M.findToken([['a', huge]], NOW).status, 'none');
  assert.equal(M.findToken([['a', '{"x":"' + 'y'.repeat(300000) + '"}']], NOW).status, 'none');
  const deep = '['.repeat(50) + '"' + jwt({ a: 1 }) + '"' + ']'.repeat(50);
  assert.equal(M.findToken([['a', deep]], NOW).status, 'none'); // глубже предела не ходим
});

// ---------------------------------------------------------------------------------------------
// Часть 1: ID
// ---------------------------------------------------------------------------------------------
test('ID: нет кандидатов', () => {
  const t = jwt({ name: 'x' });
  assert.deepEqual(M.findId(t, []), { status: 'none' });
  assert.deepEqual(M.findId(t, [['a', '{"x":"not-an-id"}'], ['b', '12345']]), { status: 'none' });
});

test('ID: один — из полезной части JWT (id, _id, userId, sub)', () => {
  for (const field of ['id', '_id', 'userId', 'sub']) {
    const p = {}; p[field] = ID1;
    assert.deepEqual(M.findId(jwt(p), []), { status: 'one', id: ID1, from: 'jwt' }, field);
  }
  // одно и то же значение в двух полях — один кандидат
  assert.equal(M.findId(jwt({ id: ID1, _id: ID1, sub: ID1.toUpperCase() }), []).status, 'one');
});

test('ID: JWT важнее хранилища', () => {
  const r = M.findId(jwt({ _id: ID1 }), [['u', JSON.stringify({ id: ID2 })]]);
  assert.deepEqual(r, { status: 'one', id: ID1, from: 'jwt' });
});

test('ID: в JWT нет — ровно один в JSON из хранилища', () => {
  const t = jwt({ name: 'x' });
  assert.deepEqual(M.findId(t, [['u', JSON.stringify({ user: { _id: ID2, name: 'n' } })]]), { status: 'one', id: ID2, from: 'storage' });
  assert.deepEqual(M.findId(t, [['u', ID3]]), { status: 'one', id: ID3, from: 'storage' });
  assert.equal(M.findId(t, [['u', JSON.stringify({ a: ID2 })], ['v', JSON.stringify([ID2])]]).status, 'one'); // тот же ID дважды
});

test('ID: несколько кандидатов — не угадываем', () => {
  const t = jwt({ name: 'x' });
  assert.deepEqual(M.findId(t, [['u', JSON.stringify({ a: ID2, b: ID3 })]]), { status: 'many' });
  assert.deepEqual(M.findId(t, [['u', JSON.stringify({ a: ID2 })], ['v', ID3]]), { status: 'many' });
  // два разных ID уже в JWT — дальше не ищем и не берём «первый»
  assert.deepEqual(M.findId(jwt({ id: ID1, sub: ID2 }), [['u', JSON.stringify({ a: ID3 })]]), { status: 'many' });
});

test('ID: поле JWT не из 24 hex не принимается', () => {
  assert.equal(M.findId(jwt({ id: '12345', sub: 'user@example.com', userId: ID1 + 'ff' }), []).status, 'none');
});

test('ID: токен не JWT-образный / без полезной части — ищем только в хранилище', () => {
  assert.equal(M.findId('eyJ.zzz.yyy', [['u', ID1]]).id, ID1);
});

// ---------------------------------------------------------------------------------------------
// Часть 1: то, что уходит в Rust
// ---------------------------------------------------------------------------------------------
test('формат передачи совпадает с образцом из Rust-теста', () => {
  const code = '0123456789abcdef0123456789abcdef';
  const token = 'eyJhbGciOiJIUzI1NiJ9.eyJpZCI6IjVmMDAifQ.c2lnbmF0dXJl';
  assert.equal(
    M.buildFragment(code, token, ID1),
    'c=0123456789abcdef0123456789abcdef&t=eyJhbGciOiJIUzI1NiJ9.eyJpZCI6IjVmMDAifQ.c2lnbmF0dXJl&i=5f0123456789abcdef012345'
  );
  assert.equal(M.buildFragment(code, token, null), 'c=' + code + '&t=' + token);
  // в передаче только знаки, которые Rust принимает: буквы, цифры, «.», «_», «-»
  assert.match(M.buildFragment(code, jwt({ id: ID1 }), ID1), /^[A-Za-z0-9._\-=&]+$/);
});

test('служебный адрес — тот же, что в Rust', () => {
  assert.equal(M.CB, 'https://streamassist.invalid/ma-login');
});

test('скрипт работает только на memealerts.com', () => {
  assert.equal(M.hostAllowed('https:', 'memealerts.com'), true);
  assert.equal(M.hostAllowed('https:', 'www.memealerts.com'), true);
  for (const h of ['evil-memealerts.com', 'memealerts.com.evil.org', 'api.memealerts.com', 'accounts.google.com', 'localhost', '', 'memealerts.co']) {
    assert.equal(M.hostAllowed('https:', h), false, h);
  }
  assert.equal(M.hostAllowed('http:', 'memealerts.com'), false);
});

test('в скрипте нет лишних каналов и логов', () => {
  for (const bad of ['console.', '__TAURI', 'XMLHttpRequest', 'fetch(', 'sendBeacon', 'document.cookie', 'WebSocket', 'postMessage', 'window.open']) {
    assert.ok(!SOURCE.includes(bad), 'в скрипте не должно быть: ' + bad);
  }
  assert.ok(SOURCE.includes('__SA_CODE__'));
});

// ---------------------------------------------------------------------------------------------
// Часть 2: настоящий скрипт на подставной странице
// ---------------------------------------------------------------------------------------------
// Таймеры свои: тест сам решает, когда «проходит время». Остальное — минимум браузера.
function makePage(opts) {
  opts = opts || {};
  const timers = [];
  const assigned = [];
  const listeners = [];
  function makeStore(initial) {
    const data = new Map(Object.entries(initial || {}));
    return {
      get length() { return data.size; },
      key(i) { return Array.from(data.keys())[i] ?? null; },
      getItem(k) { return data.has(k) ? data.get(k) : null; },
      setItem(k, v) { data.set(String(k), String(v)); },
      _set(k, v) { data.set(k, v); },
    };
  }
  const local = makeStore(opts.local);
  const session = makeStore(opts.session);
  // Storage.prototype.setItem в браузере общий для обоих хранилищ: воспроизводим это
  const proto = { setItem(k, v) { this._set(String(k), String(v)); } };
  Object.setPrototypeOf(local, proto);
  Object.setPrototypeOf(session, proto);
  delete local.setItem; delete session.setItem;

  const win = {
    Storage: { prototype: proto },
    localStorage: local,
    sessionStorage: session,
    addEventListener: (n, f) => listeners.push(['window', n, f]),
  };
  win.window = win;
  win.top = opts.framed ? {} : win;
  const doc = { addEventListener: (n, f) => listeners.push(['document', n, f]) };
  const sandbox = {
    window: win,
    document: doc,
    location: {
      protocol: opts.protocol || 'https:',
      hostname: opts.hostname || 'memealerts.com',
      assign: (u) => assigned.push(u),
    },
    atob: (s) => Buffer.from(s, 'base64').toString('binary'),
    Date: { now: () => NOW * 1000 },
    setTimeout: (f, ms) => { timers.push({ f, ms, live: true }); return timers.length; },
    // noCancel: имитация таймера, который уже стоит в очереди браузера, и отмена ему не мешает
    clearTimeout: (id) => { if (!opts.noCancel && timers[id - 1]) timers[id - 1].live = false; },
    JSON, Object, Math, Array, String, Number, RegExp,
  };
  sandbox.window.setTimeout = sandbox.setTimeout;
  const code = SOURCE.replace('__SA_CODE__', '0123456789abcdef0123456789abcdef');
  vm.runInNewContext(code, sandbox, { filename: 'ma-login.js' });
  return {
    win, local, session, assigned, listeners,
    // «проходит время»: запускаем все ожидающие таймеры (и те, что появятся по ходу), не больше 20 раз
    flush() {
      for (let n = 0; n < 20; n++) {
        const t = timers.find((x) => x.live);
        if (!t) return;
        t.live = false;
        t.f();
      }
    },
    // «проходит время» ровно для одного ожидающего таймера
    step() {
      const t = timers.find((x) => x.live);
      if (!t) return false;
      t.live = false;
      t.f();
      return true;
    },
    pending: () => timers.filter((x) => x.live).length,
  };
}

test('страница: чужой домен — скрипт ничего не слушает и не читает', () => {
  const page = makePage({ hostname: 'accounts.google.com', local: { t: jwt({ id: ID1 }) } });
  assert.equal(page.listeners.length, 0);
  assert.equal(page.pending(), 0);
  page.flush();
  assert.equal(page.assigned.length, 0);
});

test('страница: http вместо https — ничего не делает', () => {
  const page = makePage({ protocol: 'http:', local: { t: jwt({ id: ID1 }) } });
  assert.equal(page.listeners.length, 0);
  assert.equal(page.assigned.length, 0);
});

test('страница: вложенное окно (iframe) — ничего не делает', () => {
  const page = makePage({ framed: true, local: { t: jwt({ id: ID1 }) } });
  assert.equal(page.listeners.length, 0);
  assert.equal(page.assigned.length, 0);
});

test('страница: токен и ID уже в хранилище — одна отправка с токеном и ID', () => {
  const t = jwt({ id: ID1 });
  const page = makePage({ local: { whatever: t } });
  page.flush();
  assert.equal(page.assigned.length, 1);
  assert.equal(page.assigned[0], 'https://streamassist.invalid/ma-login#c=0123456789abcdef0123456789abcdef&t=' + t + '&i=' + ID1);
});

test('страница: ровно одна отправка, дальше скрипт молчит', () => {
  const t = jwt({ id: ID1 });
  const page = makePage({ local: { k: t } });
  page.flush();
  assert.equal(page.assigned.length, 1);
  // сайт продолжает писать в хранилище, окно получает фокус, страница перезагружается из кэша — новых отправок нет
  page.local.setItem('other', jwt({ id: ID2 }));
  page.session.setItem('x', 'y');
  for (const [, , f] of page.listeners) f();
  page.flush();
  assert.equal(page.assigned.length, 1);
});

test('страница: токена нет — ждём; запись токена после входа запускает одну отправку', () => {
  const page = makePage();
  page.flush();
  assert.equal(page.assigned.length, 0);
  const t = jwt({ sub: ID2 });
  page.local.setItem('auth', t); // перехваченный setItem планирует проверку
  assert.ok(page.pending() > 0, 'после записи в хранилище должна быть назначена проверка');
  page.flush();
  assert.equal(page.assigned.length, 1);
  assert.ok(page.assigned[0].endsWith('&t=' + t + '&i=' + ID2));
});

test('страница: сеансовое хранилище тоже читается', () => {
  const t = jwt({ id: ID1 });
  const page = makePage({ session: { s: t } });
  page.flush();
  assert.equal(page.assigned.length, 1);
});

test('страница: токен есть, ID нет — один раз ждём ID, потом отправляем токен без ID', () => {
  const t = jwt({ name: 'x' });
  const page = makePage({ local: { k: t } });
  // первая проверка: ID не найден, но отправки ещё нет — назначено ожидание
  const first = page.pending();
  assert.ok(first > 0);
  page.flush();
  assert.equal(page.assigned.length, 1);
  assert.equal(page.assigned[0], 'https://streamassist.invalid/ma-login#c=0123456789abcdef0123456789abcdef&t=' + t);
});

test('страница: ID появился, пока ждали, — уходит вместе с токеном', () => {
  const t = jwt({ name: 'x' });
  const page = makePage({ local: { k: t } });
  page.step();                                   // первая проверка: токен есть, ID нет → назначено ожидание ID
  assert.equal(page.assigned.length, 0, 'пока ID не найден, отправлять рано');
  page.local.setItem('profile', JSON.stringify({ user: { _id: ID3 } })); // сайт дописал профиль
  page.step();                                   // проверка после записи
  assert.equal(page.assigned.length, 1);
  assert.ok(page.assigned[0].endsWith('&t=' + t + '&i=' + ID3), page.assigned[0]);
  page.flush();                                  // ожидание ID отменено: второй отправки нет
  assert.equal(page.assigned.length, 1);
});

test('страница: уже стоящий в очереди таймер не даёт второй отправки (флаг «отправлено»)', () => {
  const t = jwt({ name: 'x' });
  const page = makePage({ local: { k: t }, noCancel: true });
  page.step();                                                             // токен есть, ID нет → в очередь встало ожидание ID
  page.local.setItem('profile', JSON.stringify({ user: { _id: ID3 } }));   // сайт дописал профиль → ещё одна проверка
  page.step();                                                             // уходит токен с ID
  assert.equal(page.assigned.length, 1);
  page.flush();                                                            // ожидание ID всё-таки срабатывает — но отправлять уже нельзя
  assert.equal(page.assigned.length, 1, 'вторая отправка недопустима');
});

test('страница: несколько ID в хранилище — отправляем токен без ID, не угадываем', () => {
  const t = jwt({ name: 'x' });
  const page = makePage({ local: { k: t, p: JSON.stringify({ a: ID1, b: ID2 }) } });
  page.flush();
  assert.equal(page.assigned.length, 1);
  assert.ok(!page.assigned[0].includes('&i='), page.assigned[0]);
});

test('страница: несколько токенов — не отправляем ничего', () => {
  const page = makePage({ local: { a: jwt({ n: 1 }), b: jwt({ n: 2 }) } });
  page.flush();
  assert.equal(page.assigned.length, 0);
});

test('страница: после отправки перехват setItem снимается', () => {
  const t = jwt({ id: ID1 });
  const page = makePage({ local: { k: t } });
  page.flush();
  assert.equal(page.assigned.length, 1);
  // setItem снова «родной»: запись не планирует проверок
  page.local.setItem('z', '1');
  assert.equal(page.pending(), 0);
});

test('страница: перехват setItem сохраняет поведение записи', () => {
  const page = makePage();
  page.local.setItem('a', 'b');
  assert.equal(page.local.getItem('a'), 'b');
});
