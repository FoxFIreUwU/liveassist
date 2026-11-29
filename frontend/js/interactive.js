/* interactive.js — вкладки «Аукцион» и «Колесо фортуны».
   Состояние хранится на этом компьютере (localStorage), таймер аукциона переживает перезапуск (считается по времени конца).
   Ставки принимаются вручную и командой из чата («!ставка 2 150»). Любое изменение отправляется в оверлей OBS
   (api.overlaySetInter → Rust → виджеты «Аукцион» и «Колесо», см. winter.js). */
(function () {
  var LS = 'ffla_interactive2', Q = function (x) { return document.querySelector(x); };
  var I = window.SAW && SAW.inter; if (!I) return;
  var FR = I.FR, MAXW = I.MAXW, MINW = I.MINW, TP = Math.PI * 2;
  var DS = ['Dark Souls III', 'Hades II', 'Celeste', 'Hollow Knight', 'Outer Wilds', 'Cuphead'];
  var lots = [{ n: 'Dark Souls III', v: 0, c: 0 }, { n: 'Hades II', v: 0, c: 0 }, { n: 'Celeste', v: 0, c: 0 }];
  var seg = DS.map(function (n) { return { n: n, w: 1 }; });
  var A = { st: 'idle', left: 300, endsAt: 0, dur: 5, ext: 30, min: 10, chat: true, pts: false, cur: '₽', log: [], bid: {}, win: null, last: null };
  var W = { ang: 0, om: 0, spin: false, hist: [], win: -1, kick: 0, chg: 0, charging: false, max: false, last: -1, ph: 0, t: 0, tt: 0, fr: 1, hide: 12, show: false, rev: 0 };
  var tmr = null, hideT = null, WC = SAW.wheel.cfgOf({});   // WC — вид колеса из настроек виджета (цвета, обод), см. syncWheelCfg
  function esc2(s) { return String(s).replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; }); }
  var E = window.esc || esc2, nf = I.nf, tm = I.tm;
  function ci(v, a, b, d) { v = Math.round(+v); if (!isFinite(v)) v = d; return Math.max(a, Math.min(b, v)); }

  // ——— сохранение ———
  function load() {
    try {
      var o = JSON.parse(localStorage.getItem(LS) || 'null');
      if (!o) { var old = JSON.parse(localStorage.getItem('ffla_interactive') || 'null'); if (old) { if (old.lots) lots = old.lots.map(function (l) { return { n: String(l.n), v: 0, c: 0 }; }); if (old.seg) seg = old.seg; if (old.st) { W.fr = old.st[2] | 0; } } return; }
      if (o.lots && o.lots.length) lots = o.lots; if (o.seg && o.seg.length) seg = I.clean(o.seg); if (o.a) Object.keys(o.a).forEach(function (k) { A[k] = o.a[k]; });
      if (o.w) { W.fr = o.w.fr | 0; W.hide = o.w.hide == null ? 12 : o.w.hide | 0; W.hist = o.w.hist || []; }
      if (o.sw) { Q('#wRm').checked = !!o.sw[0]; Q('#wSnd').checked = o.sw[1] !== false; }
    } catch (e) {}
    if (!FR[W.fr]) W.fr = 1;
  }
  function save() {
    try { localStorage.setItem(LS, JSON.stringify({ lots: lots, seg: seg, a: A, w: { fr: W.fr, hide: W.hide, hist: W.hist.slice(0, 10) }, sw: [Q('#wRm').checked, Q('#wSnd').checked] })); } catch (e) {}
  }
  // ——— отправка в оверлей ———
  var pushT = null;
  function leftNow() { return A.st === 'run' ? Math.max(0, (A.endsAt - Date.now()) / 1000) : A.left; }
  function topLot() { var b = -1; lots.forEach(function (l, i) { if (l.v > 0 && (b < 0 || l.v > lots[b].v)) b = i; }); return b; }
  function topBidders() { return Object.keys(A.bid).map(function (k) { return { who: k, amt: A.bid[k] }; }).sort(function (a, b) { return b.amt - a.amt; }).slice(0, 5); }
  function snap() {
    return { a: { st: A.st, left: Math.round(leftNow() * 10) / 10, cur: A.cur, lots: lots.map(function (l) { return { n: l.n, v: l.v, c: l.c }; }), last: A.last, win: A.win, top: topBidders() },
      w: { segs: seg, fr: W.fr, ang: W.ang, om: W.om, spin: W.spin, win: W.win, show: W.show, rev: W.rev } };
  }
  function push(now) {
    clearTimeout(pushT);
    var go = function () { try { var s = SA && SA.api; if (s && s.overlaySetInter) { var p = s.overlaySetInter(JSON.stringify(snap())); if (p && p.catch) p.catch(function () {}); } } catch (e) {} };
    if (now) go(); else pushT = setTimeout(go, 60);
  }
  // ——— Аукцион ———
  function durSet() { if (A.st === 'idle') A.left = A.dur * 60; }
  function rA() {
    var mx = Math.max.apply(null, lots.map(function (l) { return l.v; }).concat([1])), top = topLot(), total = 0;
    lots.forEach(function (l) { total += l.v; });
    Q('#aLots').innerHTML = lots.length ? lots.map(function (l, i) {
      return '<div class="ial' + (i === top && A.st !== 'idle' ? ' top' : '') + '" data-i="' + i + '"><i class="f" style="width:' + Math.round(l.v / mx * 100) + '%"></i><span class="rk">' + (i + 1) + '</span><span class="nm">' + E(l.n) + '<small>' + (l.c ? l.c + ' ' + plural(l.c) : '') + '</small></span><span class="vv num">' + nf(l.v) + ' ' + E(A.cur) + '<button data-x="' + i + '" title="Удалить лот" aria-label="Удалить лот">×</button></span></div>';
    }).join('') : '<p class="ia-emp">Добавьте первый лот</p>';
    Q('#aSum').textContent = total ? 'Всего: ' + nf(total) + ' ' + A.cur : '';
    var sv = Q('#aSel').value; Q('#aSel').innerHTML = lots.map(function (l, i) { return '<option value="' + i + '">' + (i + 1) + '. ' + E(l.n) + '</option>'; }).join(''); if (sv && lots[sv]) Q('#aSel').value = sv;
    Q('#aStage').dataset.s = A.st;
    Q('#aSt').textContent = A.st === 'done' ? 'Завершён' : A.st === 'run' ? 'Идёт приём ставок' : A.st === 'pause' ? 'Пауза' : 'Остановлен';
    Q('#aGo').textContent = A.st === 'run' ? 'Пауза' : A.st === 'pause' ? 'Продолжить' : A.st === 'done' ? 'Начать заново' : 'Запустить';
    var hs = []; if (A.chat) hs.push('Чат: !ставка ' + (lots.length ? '1 ' : '') + A.min); if (A.pts) hs.push('Баллы: номер лота в комментарии');
    Q('#aHint').textContent = hs.length ? hs.join(' · ') : 'Приём ставок выключен';
    Q('#aLog').innerHTML = A.log.length ? A.log.slice(0, 8).map(function (b) { return '<div class="row"><span>' + E(b[0]) + ' → ' + E(b[1]) + '</span><span class="num">+' + nf(b[2]) + '</span></div>'; }).join('') : '<p class="ia-emp">Ставок пока нет</p>';
    var tb = topBidders(); Q('#aTop').innerHTML = tb.length ? tb.map(function (b, i) { return '<div class="row"><span>' + (i + 1) + '. ' + E(b.who) + '</span><span class="num">' + nf(b.amt) + ' ' + E(A.cur) + '</span></div>'; }).join('') : '<p class="ia-emp">Пока никого</p>';
    var w = Q('#aWin');
    if (A.st === 'done') { w.hidden = false; w.innerHTML = A.win ? '<div class="mu">Победил лот</div><div class="big">' + E(A.win.n) + '</div><div class="num mu">' + nf(A.win.v) + ' ' + E(A.cur) + ' собрано' + (A.win.who ? ' · больше всех внёс ' + E(A.win.who) : '') + '</div><div class="ia-wb"><button id="aToW">Добавить лоты в колесо</button></div>' : '<div class="mu">Ставок не было — победителя нет</div>'; } else w.hidden = true;
    tick();
  }
  function plural(n) { var a = n % 10, b = n % 100; return a == 1 && b != 11 ? 'ставка' : a >= 2 && a <= 4 && (b < 10 || b >= 20) ? 'ставки' : 'ставок'; }
  function tick() {
    var l = leftNow(), t = Q('#aT'); t.textContent = tm(l); t.classList.toggle('low', A.st === 'run' && l <= 10);
    Q('#aPr').style.width = Math.max(0, Math.min(100, l / (A.dur * 60) * 100)) + '%';
    var h = Q('#aHome'); if (h) h.textContent = A.st === 'run' || A.st === 'pause' ? tm(l) : A.st === 'done' ? 'Завершён' : '—';
    var q = Q('#qAuc'); if (q) { q.classList.toggle('on', A.st === 'run'); var b = q.querySelector('b'); if (b) b.textContent = A.st === 'run' ? 'Аукцион идёт' : 'Запустить аукцион'; }
  }
  function loop() { clearInterval(tmr); tmr = null; if (A.st === 'run') tmr = setInterval(function () { if (leftNow() <= 0) endA(); else tick(); }, 250); }
  function endA() {
    clearInterval(tmr); tmr = null; var b = topLot(), who = '';
    if (b >= 0) { var best = null; A.log.forEach(function (x) { if (x[1] === lots[b].n && (!best || x[2] > best[2])) best = x; }); who = best ? best[0] : ''; }
    A.st = 'done'; A.left = 0; A.win = b >= 0 ? { n: lots[b].n, v: lots[b].v, who: who } : null;
    if (b >= 0) ev('аукцион', 'Победил лот «' + lots[b].n + '» — ' + nf(lots[b].v) + ' ' + A.cur); else flash('Аукцион завершён без ставок');
    save(); rA(); push(true);
  }
  function startA() {
    if (A.st === 'run') { A.left = leftNow(); A.st = 'pause'; loop(); save(); rA(); push(true); return; }
    if (A.st === 'done') rstA(true);
    if (!lots.length) { flash('Добавьте хотя бы один лот'); return; }
    if (A.st === 'idle' || A.left <= 0) A.left = A.dur * 60;
    A.endsAt = Date.now() + A.left * 1000; A.st = 'run'; loop();
    ev('аукцион', 'Аукцион запущен'); save(); rA(); push(true);
  }
  function rstA(quiet) {
    clearInterval(tmr); A.st = 'idle'; A.log = []; A.bid = {}; A.win = null; A.last = null; lots.forEach(function (l) { l.v = 0; l.c = 0; }); A.left = A.dur * 60; save(); rA(); push(true);
  }
  function bid(who, i, amt, src) {
    if (A.st !== 'run') { if (src !== 'chat') flash('Сначала запустите аукцион'); return false; }
    var l = lots[i]; if (!l) { if (src !== 'chat') flash('Такого лота нет'); return false; }
    amt = Math.round(+amt); if (!(amt >= A.min)) { if (src !== 'chat') flash('Минимальная ставка — ' + A.min); return false; }
    l.v += amt; l.c++; A.bid[who] = (A.bid[who] || 0) + amt; A.endsAt += Math.max(0, A.ext) * 1000;
    A.last = { who: who, lot: l.n, amt: amt }; A.log.unshift([who, l.n, amt]); if (A.log.length > 30) A.log.length = 30;
    ev('ставка', who + ' → ' + l.n + ' +' + nf(amt)); save(); rA(); push(); return true;
  }
  // «!ставка 2 150» / «!ставка Hades 150» / «!ставка 150»
  function chatBid(m) {
    if (!A.chat || A.st !== 'run' || !m || m.event || !m.parts) return;
    var txt = m.parts.map(function (p) { return p.text || ''; }).join('').trim(), r = /^!(?:ставка|bid|лот)\s+(.+?)\s*$/i.exec(txt); if (!r) return;
    var args = r[1], mm = /^(.*?)\s*(\d{1,9})$/.exec(args); if (!mm) return;
    var amt = +mm[2], key = mm[1].trim(), i = -1;
    if (!key) i = Math.max(0, topLot());
    else if (/^\d{1,2}$/.test(key)) i = +key - 1;
    else { var k = key.toLowerCase(); lots.forEach(function (l, j) { if (i < 0 && l.n.toLowerCase().indexOf(k) >= 0) i = j; }); }
    if (i >= 0) bid(m.author || 'зритель', i, amt, 'chat');
  }
  // Ставка баллами канала: награда с действием «Ставка в аукцион» (Rust шлёт `auction-bid`).
  // Сумма ставки = цена награды, номер лота = первое число в комментарии зрителя. Ставка принята — выкуп выполняется,
  // нет — баллы возвращаются (если награду можно закрыть из программы). Других проверок нет.
  function pointsBid(p) {
    if (!p) return;
    var m = /\d+/.exec(p.text || ''), ok = !!(A.pts && m && bid(p.who || 'зритель', +m[0] - 1, p.cost, 'points'));
    if (p.close && p.id) { try { var r = SA.api.twitchRedemptionStatus(p.id, ok ? 'fulfilled' : 'canceled'); if (r && r.catch) r.catch(function () {}); } catch (e) {} }
    if (!ok && (!A.pts || !m)) flash(!A.pts ? 'Ставки за баллы выключены' : 'В комментарии нет номера лота');
  }
  function addLot() { var i = Q('#aNew'), n = i.value.trim(); if (!n) return; lots.push({ n: n.slice(0, 60), v: 0, c: 0 }); i.value = ''; save(); rA(); push(); }
  Q('#aGo').onclick = startA; Q('#aEnd').onclick = function () { if (A.st === 'done') { flash('Аукцион уже завершён'); return; } if (A.st === 'idle') { flash('Аукцион не запущен'); return; } endA(); };
  Q('#aRst').onclick = function () { rstA(); };
  Q('#aBid').onclick = function () { var who = Q('#aWho').value.trim() || 'зритель'; bid(who, +Q('#aSel').value, Q('#aAmt').value, 'manual'); };
  Q('#aAdd').onclick = addLot; Q('#aNew').onkeydown = function (e) { if (e.key == 'Enter') addLot(); };
  Q('#aLots').onclick = function (e) { var b = e.target.closest('[data-x]'); if (!b) return; if (A.st === 'run') { flash('Нельзя удалять лоты, пока идёт аукцион'); return; } lots.splice(+b.dataset.x, 1); save(); rA(); push(); };
  Q('#aStage').onclick = function (e) { if (e.target.id === 'aToW') importLots(); };
  Q('#aDur').onchange = function () { A.dur = ci(this.value, 1, 120, 5); this.value = A.dur; durSet(); save(); rA(); push(); };
  Q('#aExt').onchange = function () { A.ext = ci(this.value, 0, 300, 30); this.value = A.ext; save(); };
  Q('#aMin').onchange = function () { A.min = ci(this.value, 1, 1e7, 10); this.value = A.min; save(); rA(); };
  Q('#aCur').onchange = function () { A.cur = (this.value.trim() || '₽').slice(0, 4); this.value = A.cur; save(); rA(); push(); };
  Q('#aChat').onchange = function () { A.chat = this.checked; save(); rA(); };
  Q('#aPts').onchange = function () { A.pts = this.checked; save(); rA(); };
  function bindChat() { if (window.SA && SA.onChatLive) SA.onChatLive(chatBid); if (window.SA && SA.api && SA.api.onAuctionBid) SA.api.onAuctionBid(pointsBid); }

  // ——— Колесо ———
  var AC = null, cv = Q('#wC');
  function tot() { return I.total(seg); }
  function resTxt(m, nm) { Q('#wRes').innerHTML = m == 'idle' ? '<small>Готово к вращению</small>' : m == 'spin' ? '<small>Колесо вращается…</small>' : '<small>Выпало</small><div class="win">' + E(nm) + '</div>'; }
  function setBtn() { var b = Q('#wGo'); b.textContent = W.spin ? (W.max ? 'Максимальная скорость' : 'Подкрутить +') : W.charging ? 'Отпустите, чтобы крутить' : 'Удерживайте — набрать силу'; b.classList.toggle('mx', W.max); }
  // Цвета, обод, торможение и скрытие колеса живут в настройках виджета на сцене (и в общем стиле).
  // Страница только показывает выбранное, чтобы картинка совпадала с оверлеем.
  function syncWheelCfg() {
    var L = window.L || [], S = window.S, wd = window.SAW && SAW.forKind('Колесо');
    if (!wd || !SAW.wheel || !L.length) return false;
    var l = null;
    for (var i = 0; i < L.length; i++) { if (L[i] && L[i].k === 'Колесо') { l = L[i]; break; } }
    if (!l) return false;
    var c = SAW.wheel.compile(SAW.theme.resolve(wd, S && S.theme, l.c, l.th)).values;
    WC = SAW.wheel.cfg(c); W.fr = ci(c.fr, 0, FR.length - 1, W.fr); W.hide = ci(c.hideSec, 0, 120, W.hide);
    return true;
  }
  function openWidgetSettings(kind, label) {
    var L = window.L || [], i = -1;
    for (var j = 0; j < L.length; j++) { if (L[j] && L[j].k === kind) { i = j; break; } }
    if (i < 0) { flash('На сцене нет виджета «' + label + '» — добавьте его в «Оверлее»'); return; }
    if (typeof window.openWS === 'function') window.openWS(i);
    else flash('Настройки виджетов сейчас недоступны');
  }
  function dW() { I.draw(cv, Object.assign({}, WC, { segs: seg, ang: W.ang, kick: W.kick, ph: W.ph, win: W.win, spin: W.spin, max: W.max })); }
  function rSeg() {
    var pal = WC.cols, n = seg.length;
    Q('#wSeg').innerHTML = n ? seg.map(function (s, i) {
      return '<div class="iws"><i style="background:' + I.colAt(pal, i, n) + '"></i><input type="text" value="' + E(s.n) + '" data-n="' + i + '" maxlength="60" aria-label="Название сегмента"><input type="number" min="1" max="99" value="' + s.w + '" data-w="' + i + '" title="Вес" aria-label="Вес"><button data-x="' + i + '" title="Удалить" aria-label="Удалить сегмент">×</button></div>';
    }).join('') : '<p class="ia-emp">Сегментов нет</p>';
    var t = tot(); Q('#wSum').textContent = n ? n + ' шт., вес ' + t : ''; dW();
  }
  function rH() { Q('#wHist').innerHTML = W.hist.length ? W.hist.map(function (h, i) { return '<div class="row"><span>' + E(h) + '</span><span class="mu num">' + (W.hist.length - i) + '</span></div>'; }).join('') : '<p class="ia-emp">Вращений пока не было</p>'; }
  function tk() { var n = performance.now(); if (n - W.tt < 28 || !Q('#wSnd').checked) return; W.tt = n; try { if (!AC) return; var t = AC.currentTime, o = AC.createOscillator(), g = AC.createGain(); o.type = 'triangle'; o.frequency.value = 1000 + Math.random() * 160; g.gain.setValueAtTime(.05, t); g.gain.exponentialRampToValueAtTime(.0001, t + .045); o.connect(g); g.connect(AC.destination); o.start(t); o.stop(t + .05); } catch (e) {} }
  function fanfare() { if (!Q('#wSnd').checked) return; try { if (!AC) return; [523, 659, 784, 1047].forEach(function (f, i) { var t = AC.currentTime + i * .09, o = AC.createOscillator(), g = AC.createGain(); o.type = 'sine'; o.frequency.value = f; g.gain.setValueAtTime(.001, t); g.gain.exponentialRampToValueAtTime(.09, t + .02); g.gain.exponentialRampToValueAtTime(.0001, t + .35); o.connect(g); g.connect(AC.destination); o.start(t); o.stop(t + .4); }); } catch (e) {} }
  function fin(i) {
    var s = seg[i]; W.win = i; resTxt('win', s.n); W.hist.unshift(s.n); if (W.hist.length > 10) W.hist.pop(); ev('колесо', 'Выпало: ' + s.n); rH(); fanfare(); push(true);
    clearTimeout(hideT); if (W.hide > 0) hideT = setTimeout(function () { if (!W.spin) { W.show = false; push(true); } }, W.hide * 1000);
    if (Q('#wRm').checked && seg.length > 2) setTimeout(function () { if (!W.spin && seg[i] === s) { seg.splice(i, 1); W.win = -1; save(); rSeg(); push(true); } }, 1800); else save();
  }
  function launch(p) {
    if (seg.length < 2) { flash('Нужно минимум два сегмента'); return; }
    clearTimeout(hideT); W.spin = true; W.win = -1; W.show = true; W.rev++; W.om = Math.min(MAXW, (MINW + (MAXW - MINW) * p) * (.96 + Math.random() * .08)); W.last = I.segAt(seg, W.ang); resTxt('spin'); setBtn(); push(true);
  }
  function boost() { if (!W.spin) return; if (W.om >= MAXW * .985) { flash('Максимальная скорость — сильнее раскрутить нельзя'); return; } W.om = Math.min(MAXW, W.om + 9); W.rev++; push(); }
  function spin(p) { try { AC = AC || new (window.AudioContext || window.webkitAudioContext)(); } catch (e) {} if (W.spin) { boost(); return; } launch(typeof p == 'number' ? p : .7 + Math.random() * .3); }
  function frame(now) {
    var dt = Math.min(.05, (now - (W.t || now)) / 1000); W.t = now; W.ph += dt * (W.spin ? 3 : 1);
    if (W.spin) {
      var alive = I.step(W, dt), k = I.segAt(seg, W.ang); if (k != W.last) { W.last = k; W.kick = 1; tk(); }
      if (!alive) { W.spin = false; W.om = 0; setBtn(); fin(I.segAt(seg, W.ang)); }
    }
    if (W.charging) W.chg = Math.min(1, (now - W.ct) / 1600);
    W.kick *= Math.exp(-dt * 9);
    var pc = W.spin ? W.om / MAXW : W.charging ? W.chg : 0, mx = W.spin ? W.om >= MAXW * .9 : (W.charging && W.chg >= 1);
    if (mx != W.max) { W.max = mx; Q('#wBox').classList.toggle('maxs', mx); Q('#wPwr').classList.toggle('mx', mx); setBtn(); }
    if (Q('#wheel').classList.contains('on')) { Q('#wPw').style.width = Math.round(pc * 100) + '%'; Q('#wPl').textContent = W.max ? 'МАКСИМУМ' : (W.spin ? 'Скорость ' : 'Сила ') + Math.round(pc * 100) + '%'; dW(); }
    requestAnimationFrame(frame);
  }
  var gb = Q('#wGo');
  function press() { try { AC = AC || new (window.AudioContext || window.webkitAudioContext)(); if (AC.state == 'suspended') AC.resume(); } catch (e) {} if (W.spin) { boost(); return; } if (seg.length < 2) { flash('Нужно минимум два сегмента'); return; } W.charging = true; W.chg = 0; W.ct = performance.now(); setBtn(); }
  function release() { if (!W.charging) return; W.charging = false; var p = W.chg; W.chg = 0; if (p < .08) p = .35 + Math.random() * .2; launch(p); }
  gb.onpointerdown = function (e) { e.preventDefault(); try { gb.setPointerCapture(e.pointerId); } catch (x) {} press(); };
  gb.onpointerup = release; gb.onpointercancel = function () { W.charging = false; W.chg = 0; setBtn(); };
  gb.onkeydown = function (e) { if ((e.key == ' ' || e.key == 'Enter') && !e.repeat) { e.preventDefault(); press(); } };
  gb.onkeyup = function (e) { if (e.key == ' ' || e.key == 'Enter') { e.preventDefault(); release(); } };
  cv.onclick = function () { if (W.spin) boost(); };
  function addSeg() { var i = Q('#wNew'), n = i.value.trim(); if (!n || W.spin) return; seg.push({ n: n.slice(0, 60), w: 1 }); i.value = ''; save(); rSeg(); push(); }
  Q('#wAdd').onclick = addSeg; Q('#wNew').onkeydown = function (e) { if (e.key == 'Enter') addSeg(); };
  Q('#wSeg').onclick = function (e) { var b = e.target.closest('[data-x]'); if (!b || W.spin) return; seg.splice(+b.dataset.x, 1); W.win = -1; save(); rSeg(); push(); };
  Q('#wSeg').onchange = function (e) {
    var t = e.target; if (W.spin) { rSeg(); return; }
    if (t.dataset.w != null) seg[+t.dataset.w].w = ci(t.value, 1, 99, 1); else if (t.dataset.n != null) { var v = t.value.trim(); if (!v) { rSeg(); return; } seg[+t.dataset.n].n = v.slice(0, 60); }
    W.win = -1; save(); rSeg(); push();
  };
  function importLots() { if (W.spin) return; if (!lots.length) { flash('В аукционе нет лотов'); return; } seg = lots.map(function (l) { return { n: l.n, w: 1 }; }); W.win = -1; save(); rSeg(); push(); flash('Лоты аукциона добавлены в колесо'); }
  Q('#wImp').onclick = importLots;
  Q('#wShf').onclick = function () { if (W.spin) return; for (var i = seg.length - 1; i > 0; i--) { var j = Math.floor(Math.random() * (i + 1)), t = seg[i]; seg[i] = seg[j]; seg[j] = t; } W.win = -1; save(); rSeg(); push(); };
  Q('#wRst').onclick = function () { if (W.spin) return; seg = DS.map(function (n) { return { n: n, w: 1 }; }); W.hist = []; W.ang = 0; W.win = -1; W.show = false; resTxt('idle'); save(); rSeg(); rH(); push(true); };
  Q('#wRm').onchange = Q('#wSnd').onchange = save;
  Q('#aCfg').onclick = function () { openWidgetSettings('Аукцион', 'Аукцион'); };
  Q('#wCfg').onclick = function () { openWidgetSettings('Колесо', 'Колесо'); };

  // ——— Группа «Интерактив» в меню ———
  function goPage(p) { var a = Q('#nav a[data-p="' + p + '"]'); if (a && (a.hidden || a.closest('[hidden]'))) { flash('Эта вкладка недоступна'); return; } if (a) a.click(); }
  window.goPage = goPage; window.wheelSpin = spin;
  document.querySelectorAll('#nav .ng>.gh').forEach(function (h) { h.onclick = function () { h.parentNode.classList.toggle('open'); }; });
  document.querySelectorAll('#nav a[data-p]').forEach(function (a) { a.addEventListener('click', function () {
    var p = a.dataset.p; document.querySelectorAll('#nav .ng').forEach(function (ng) { var g = !!ng.querySelector('.gb a[data-p="' + p + '"]'); ng.classList.toggle('has', g); if (g) ng.classList.add('open'); });
    document.querySelectorAll('.gsw button').forEach(function (b) { b.classList.toggle('on', b.dataset.go == p); });
    if (p === 'wheel') { syncWheelCfg(); rSeg(); rH(); } }); });
  document.querySelectorAll('.gsw button').forEach(function (b) { b.onclick = function () { goPage(b.dataset.go); }; });
  // быстрая кнопка «Запустить аукцион» на главной и в «Окне стримера»
  var qa = Q('#qAuc'); if (qa) qa.onclick = function () { if (A.st === 'run') endA(); else startA(); };
  // оверлей, открытый позже, получает состояние сразу при подключении (Rust хранит последнее), но после перезапуска программы шлём заново
  load();
  Q('#aDur').value = A.dur; Q('#aExt').value = A.ext; Q('#aMin').value = A.min; Q('#aCur').value = A.cur; Q('#aChat').checked = !!A.chat; Q('#aPts').checked = !!A.pts;
  if (A.st === 'run') { if (A.endsAt <= Date.now()) { A.st = 'run'; A.endsAt = Date.now(); } loop(); } else if (A.st === 'idle') A.left = A.dur * 60;
  syncWheelCfg(); rA(); rH(); resTxt('idle'); setBtn(); setTimeout(bindChat, 0); setTimeout(function () { push(true); if (A.st === 'run' && leftNow() <= 0) endA(); }, 1500);
  requestAnimationFrame(frame);
})();
