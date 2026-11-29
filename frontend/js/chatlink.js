/* chatlink.js — предупреждение «связь с чатом потеряна». Rust шлёт событие chat-link {platform, state, since, recovered}:
   down — связь пропала (плашка висит, пока связи нет), up — вернулась, recovered — подтянуто N пропущенных сообщений.
   Опросов нет. Плашка видна только в окне программы, в OBS ничего не попадает. */
(function () {
  'use strict';
  var SA = window.SA || (window.SA = {}), api = SA.api || window.api;
  if (!api || !api.onChatLink) return;
  var NAME = { twitch: 'Twitch', youtube: 'YouTube' }, down = {}, bar = null, toast = null, tt = 0, ac = null, rep = 0, KEY = 'sa.linkSound';

  // Звук: WebAudio, без файлов. Контекст создаётся после первого клика (правило браузера), поэтому звука нет, пока по окну не кликали.
  function soundOn() { try { return localStorage.getItem(KEY) !== '0'; } catch (e) { return true; } }
  function unlock() {
    try {
      var C = window.AudioContext || window.webkitAudioContext;
      if (!C) return;
      ac = ac || new C();
      if (ac.state === 'suspended') ac.resume();
    } catch (e) {}
  }
  ['pointerdown', 'keydown'].forEach(function (n) { document.addEventListener(n, unlock, { once: false, passive: true }); });
  function tone(f, t0, len, vol) {
    var o = ac.createOscillator(), g = ac.createGain();
    o.type = 'sine'; o.frequency.value = f;
    g.gain.setValueAtTime(0.0001, t0); g.gain.exponentialRampToValueAtTime(vol, t0 + 0.02); g.gain.exponentialRampToValueAtTime(0.0001, t0 + len);
    o.connect(g); g.connect(ac.destination); o.start(t0); o.stop(t0 + len + 0.05);
  }
  function play(kind) {
    if (!soundOn() || !ac || ac.state !== 'running') return;
    try {
      var t = ac.currentTime + 0.02;
      if (kind === 'down') { tone(880, t, 0.18, 0.25); tone(660, t + 0.22, 0.18, 0.25); tone(440, t + 0.44, 0.3, 0.25); }
      else { tone(523, t, 0.14, 0.18); tone(784, t + 0.16, 0.22, 0.18); }
    } catch (e) {}
  }

  function hm(ms) { var d = new Date(ms); return ('0' + d.getHours()).slice(-2) + ':' + ('0' + d.getMinutes()).slice(-2); }
  function word(n) { var m = n % 10, h = n % 100; return h > 10 && h < 15 ? 'сообщений' : m === 1 ? 'сообщение' : m > 1 && m < 5 ? 'сообщения' : 'сообщений'; }

  function box(role) {
    var e = document.createElement('div');
    e.setAttribute('role', role);
    e.style.cssText = 'position:fixed;left:50%;transform:translateX(-50%);z-index:9999;max-width:min(640px,92vw);padding:10px 16px;border-radius:var(--r-sm,4px);font-size:14px;box-shadow:0 6px 24px rgba(0,0,0,.4)';
    document.body.appendChild(e);
    return e;
  }

  function paintBar() {
    var keys = Object.keys(down);
    if (!keys.length) { if (bar) bar.style.display = 'none'; clearInterval(rep); rep = 0; return; }
    if (!rep) rep = setInterval(function () { play('down'); }, 30000); // пока связи нет — напоминание раз в 30 с
    bar = bar || box('alert');
    bar.style.cssText += ';top:44px;background:#2a1a1a;border:1px solid var(--bad,#e5615a);color:var(--tx,#fff);display:block';
    bar.textContent = '⚠ Нет связи с чатом ' + keys.map(function (k) { return NAME[k] + ' (с ' + hm(down[k]) + ')'; }).join(' и ') +
      '. Сообщения могут не отображаться — после восстановления программа подтянет пропущенные.';
  }

  function say(text) {
    toast = toast || box('status');
    toast.style.cssText += ';bottom:56px;background:var(--panel,#131020);border:1px solid var(--line2,rgba(255,255,255,.14));color:var(--tx,#fff);display:block';
    toast.textContent = text;
    clearTimeout(tt); tt = setTimeout(function () { toast.style.display = 'none'; }, 5000);
  }

  function handle(p) {
    if (!p || !NAME[p.platform]) return;
    if (p.state === 'down') { var fresh = !down[p.platform]; down[p.platform] = p.since || Date.now(); paintBar(); if (fresh) play('down'); }
    else if (p.state === 'up') { delete down[p.platform]; paintBar(); play('up'); say('Связь с чатом ' + NAME[p.platform] + ' восстановлена' + (p.recovered ? '. Подтянуто: ' + p.recovered + ' ' + word(p.recovered) : '')); }
    else if (p.state === 'recovered' && p.recovered > 0) say('Чат ' + NAME[p.platform] + ': подтянуто пропущенных — ' + p.recovered + ' ' + word(p.recovered));
  }
  api.onChatLink(function (ev) { handle(ev && ev.payload); });
  var sg = document.getElementById('linkSoundTg'), st = document.getElementById('linkSoundTest');
  if (sg) { sg.checked = soundOn(); sg.onchange = function () { try { localStorage.setItem(KEY, this.checked ? '1' : '0'); } catch (e) {} }; }
  if (st) st.onclick = function () { unlock(); setTimeout(function () { if (soundOn()) play('down'); else say('Звук выключен — включите переключатель выше'); }, 50); };
  // Настройки → Режим разработчика → «Тест обрыва связи»: только картинка в окне, соединения не затрагиваются
  var tb = document.getElementById('linkTest');
  if (tb) tb.onclick = function () {
    handle({ platform: 'twitch', state: 'down', since: Date.now() });
    setTimeout(function () { handle({ platform: 'twitch', state: 'up', since: 0, recovered: 0 }); handle({ platform: 'twitch', state: 'recovered', recovered: 7 }); }, 4000);
  };
})();
