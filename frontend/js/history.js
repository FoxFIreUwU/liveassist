/* history.js — «История эфиров» в Обзоре: карточки выбранного эфира, график зрителей и таблица.
   Данные приходят от Rust (history_list / history_session). Опросов нет: обновление по событиям live-stats и events-new
   (не чаще раза в 3 с), и только если Обзор открыт. График — один SVG без библиотек. */
(function () {
  'use strict';
  var SA = window.SA || (window.SA = {}), api = SA.api || window.api;
  var root = document.getElementById('hist');
  var home = document.getElementById('home');
  if (!root || !api || !api.historyList) return;
  var sel = null, timer = 0, rows = [], all = [], test = false, fake = null;

  // Тест статистики (Настройки → Режим разработчика): выдуманные данные только в памяти окна, на диск и в Rust не попадают.
  function mkFake() {
    var seed = 7, now = Date.now(), names = ['xX_Mishka_Xx', 'darkpelmen', 'КотЛеопольд77', 'nightowl_ru', 'Sweet_Kefir', 'burger_king_228', 'ЛунныйЗайка', 'pixel_frog', 'Dedushka_Gamer', 'vanilla_sky42'], out = { rows: [], ses: {}, all: [] }, i, j, n;
    function rnd() { seed = (seed * 16807) % 2147483647; return seed / 2147483647; }
    for (i = 0; i < 9; i++) {
      var secs = Math.round(3600 + rnd() * 9000), id = now - i * 172800000 - (i ? 0 : secs * 1000), v = 6 + Math.round(rnd() * 8), pts = [], mx = 0, sum = 0, step = Math.max(45, Math.round(secs / 120)), ch = [], msgs = 0;
      for (j = 0; j * step <= secs; j++) { v = Math.max(1, v + Math.round((rnd() - 0.48) * 4)); pts.push([j * step, v]); mx = Math.max(mx, v); sum += v; }
      for (j = 0; j < names.length; j++) { n = Math.round(rnd() * 60); if (n) { ch.push([names[j], n]); msgs += n; } }
      var jc = Math.round(secs * (0.6 + rnd() * 0.4));
      out.ses[id] = { start: id, pts: pts, cats: [['Just Chatting', jc], ['League of Legends', secs - jc]], chatters: ch, msgs: msgs };
      out.rows.push({ id: id, live: i === 0, title: 'тестовый эфир ' + (9 - i), game: 'Just Chatting', secs: secs, max: mx, avg: Math.round(sum / pts.length), follows: Math.round(rnd() * 8), donations: Math.round(rnd() * 3) * 500, msgs: msgs, chatters: ch.length });
    }
    for (j = 0; j < names.length; j++) out.all.push([names[j], 900 - j * 70]);
    return out;
  }

  function esc(s) { return String(s == null ? '' : s).replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; }); }
  function dur(s) { var h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60); return h ? h + 'ч ' + m + 'м' : Math.max(m, 1) + 'м'; }
  function rub(n) { return Number(n || 0).toLocaleString('ru-RU') + ' ₽'; }
  function date(ms) { var d = new Date(ms); return ('0' + d.getDate()).slice(-2) + '.' + ('0' + (d.getMonth() + 1)).slice(-2) + '.' + d.getFullYear(); }

  function chart(pts) {
    if (pts.length < 2) return '<p class="mu">Пока мало данных для графика.</p>';
    var W = 1000, H = 220, L = 34, B = 18, mx = 1, last = pts[pts.length - 1][0] || 1, i, x, y, d = '';
    for (i = 0; i < pts.length; i++) if (pts[i][1] > mx) mx = pts[i][1];
    for (i = 0; i < pts.length; i++) {
      x = L + pts[i][0] / last * (W - L - 6); y = H - B - pts[i][1] / mx * (H - B - 10);
      d += (i ? 'L' : 'M') + x.toFixed(1) + ' ' + y.toFixed(1);
    }
    var area = d + 'L' + (W - 6) + ' ' + (H - B) + 'L' + L + ' ' + (H - B) + 'Z';
    return '<svg viewBox="0 0 ' + W + ' ' + H + '" width="100%" height="220" preserveAspectRatio="none" role="img" aria-label="Зрители по времени">' +
      '<line x1="' + L + '" x2="' + W + '" y1="10" y2="10" stroke="currentColor" opacity=".15"/>' +
      '<line x1="' + L + '" x2="' + W + '" y1="' + (H - B) + '" y2="' + (H - B) + '" stroke="currentColor" opacity=".15"/>' +
      '<text x="0" y="14" fill="currentColor" opacity=".6" font-size="12">' + mx + '</text><text x="0" y="' + (H - B) + '" fill="currentColor" opacity=".6" font-size="12">0</text>' +
      '<path d="' + area + '" fill="var(--acc, #00d9a6)" opacity=".15"/>' +
      '<path d="' + d + '" fill="none" stroke="var(--acc, #00d9a6)" stroke-width="2.5" vector-effect="non-scaling-stroke" stroke-linejoin="round"/></svg>';
  }

  function cats(list, total) {
    if (!list || !list.length) return '';
    return '<div class="mu" style="margin-top:10px">' + list.slice().sort(function (a, b) { return b[1] - a[1]; }).map(function (c) {
      return esc(c[0]) + ' — ' + dur(c[1]) + (total ? ' (' + Math.round(c[1] / total * 100) + '%)' : '');
    }).join(' · ') + '</div>';
  }

  function top(list, n) {
    if (!list || !list.length) return '<p class="mu">Пока пусто</p>';
    return list.slice(0, n).map(function (c, i) {
      return '<div class="row"><span><span class="mu">' + (i + 1) + '</span>&nbsp; ' + esc(c[0]) + '</span><span class="mu">' + c[1] + ' сообщ.</span></div>';
    }).join('');
  }

  function draw(s) {
    var r = rows, i, cur = null, h;
    for (i = 0; i < r.length; i++) if (r[i].id === sel) cur = r[i];
    h = '<div class="card" style="margin-top:14px"><h2>Статистика Twitch' + (test ? ' <span class="tag">ТЕСТ: выдуманные данные</span>' : '') + '</h2>';
    if (!cur) {
      h += '<p class="mu">Пока нет сохранённых эфиров. Они появятся здесь сами, когда вы выйдете в эфир на Twitch (нужно, чтобы канал был подключён).</p></div>';
      root.innerHTML = h; return;
    }
    h += '<p class="mu" style="margin:0 0 10px">' + (cur.live ? 'Идёт эфир: ' : 'Эфир: ') + esc(cur.title || 'без названия') + ' · ' + date(cur.id) + '</p>' +
      '<div class="st" style="grid-template-columns:repeat(auto-fit,minmax(120px,1fr))">' +
      [[dur(cur.secs), 'Длительность'], [cur.max, 'Макс. зрители'], [cur.avg, 'Сред. зрители'], [cur.follows, 'Новые фолловы'], [cur.msgs, 'Сообщений в чате'], [cur.chatters, 'Писали в чат'], [rub(cur.donations), 'Донаты эфира']]
        .map(function (t) { return '<div><div class="big num" style="font-size:22px">' + esc(t[0]) + '</div><div class="mu">' + t[1] + '</div></div>'; }).join('') + '</div>' +
      '<h2 style="margin:16px 0 6px">Зрители</h2>' + (s ? chart(s.pts || []) + cats(s.cats, cur.secs) : '') + '</div>';
    var ch = s && s.chatters ? s.chatters.slice().sort(function (a, b) { return b[1] - a[1]; }) : [];
    h += '<div class="grid g2" style="margin-top:14px"><div class="card"><h2>Активный чат (эфир)</h2><p class="mu" style="margin:0 0 8px">По сообщениям с начала эфира</p>' + top(ch, 10) +
      '</div><div class="card"><h2>Активный чат (всё время)</h2><p class="mu" style="margin:0 0 8px">Самые активные участники</p>' + top(all, 10) + '</div></div>';
    h += '<div class="card" style="margin-top:14px;overflow-x:auto"><h2>История эфиров</h2><table><thead><tr><th>Дата</th><th>Название</th><th>Категория</th><th>Длит.</th><th>Макс.</th><th>Сред.</th><th>Фолловы</th><th>Донаты</th></tr></thead><tbody>' +
      r.map(function (e) {
        return '<tr data-id="' + e.id + '" style="cursor:pointer' + (e.id === sel ? ';background:rgba(var(--ov-rgb),0.05)' : '') + '"><td>' + date(e.id) + '</td><td>' + esc(e.title || '—') + (e.live ? ' <span class="tag">в эфире</span>' : '') +
          '</td><td>' + esc(e.game || '—') + '</td><td>' + dur(e.secs) + '</td><td class="num">' + e.max + '</td><td class="num">' + e.avg + '</td><td class="num">' + e.follows + '</td><td class="num">' + rub(e.donations) + '</td></tr>';
      }).join('') + '</tbody></table></div>';
    root.innerHTML = h;
  }

  function load() {
    if (test) {
      fake = fake || mkFake(); rows = fake.rows; all = fake.all;
      if (!fake.ses[sel]) sel = rows[0].id;
      return draw(fake.ses[sel]);
    }
    api.historyChatAll(10).then(function (a) { all = a || []; }).catch(function () {});
    api.historyList().then(function (r) {
      rows = r || [];
      if (!rows.some(function (e) { return e.id === sel; })) sel = rows.length ? rows[0].id : null;
      if (sel == null) return draw(null);
      return api.historySession(sel).then(draw);
    }).catch(function () {});
  }

  function later() {
    if (!home || !home.classList.contains('on')) return;
    if (timer) return; // не чаще раза в 3 с, даже если чат бурлит
    timer = setTimeout(function () { timer = 0; load(); }, 3000);
  }

  root.addEventListener('click', function (e) {
    var tr = e.target.closest ? e.target.closest('tr[data-id]') : null;
    if (!tr) return;
    sel = Number(tr.getAttribute('data-id')); load();
  });
  var tg = document.getElementById('statTest'), dv = document.getElementById('devTg');
  if (tg) tg.onchange = function () { test = this.checked; sel = null; load(); };
  if (dv) dv.addEventListener('change', function () { if (!this.checked && test) { test = false; sel = null; if (tg) tg.checked = false; load(); } });
  api.onLiveStats(later); api.onEventsNew(later);
  if (api.onChatMessage) api.onChatMessage(later);
  if (home) new MutationObserver(function () { if (home.classList.contains('on')) load(); }).observe(home, { attributes: true, attributeFilter: ['class'] });
  load();
})();
