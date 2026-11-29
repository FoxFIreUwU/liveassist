/* agent.js — вкладка «Агент»: голос, команды, картинки на стрим.

   Как устроено (Rust — единственный источник правды о процессе):
   • Rust (agent.rs) запускает Python-сайдкар и сообщает событием `agent-status` порт и токен;
   • голос, микрофон и поиск картинок — в Python по локальному HTTP + SSE (адрес 127.0.0.1, доступ по токену);
   • показать картинку в OBS умеет только Rust: api.agentShowMedia();
   • команды разбирает parse() ниже обычными правилами — ни нейросети, ни токенов, ни сети для этого не нужно.
   Работает через SA.api (api.js). Настройки голоса хранит сам Python (agent.json), остальное — localStorage `ffla-agent`. */
(function () {
  'use strict';
  var SA = window.SA, api = SA && SA.api, root = document.getElementById('agent');
  if (!api || !root) return;
  var $ = function (id) { return document.getElementById(id); };
  var KEY = 'ffla-agent';
  var DEF = { auto: false, rwOn: true, rw: 'озвуч', hlOn: false, who: true, max: 200, wake: 'огонёк', mic: false,
    reply: true, imgSec: 12, imgSize: 60, imgPos: 'c', follow: 7 };
  var P = load();
  var RS = null;                       // состояние процесса от Rust
  var AG = null;                       // состояние Python (голоса, модели, задача)
  var conn = { port: 0, token: '' };
  var es = null, talking = false, followUntil = 0, lastQ = '', micAsked = false, devLoaded = false;
  var seen = {}, seenN = 0, timers = {};

  function load() {
    var d = {}, k;
    for (k in DEF) d[k] = DEF[k];
    try { var r = JSON.parse(localStorage.getItem(KEY)); if (r && typeof r === 'object') for (k in DEF) if (typeof r[k] === typeof DEF[k]) d[k] = r[k]; } catch (e) { /* пусто */ }
    return d;
  }
  function save() { try { localStorage.setItem(KEY, JSON.stringify(P)); } catch (e) { /* нет места — не страшно */ } }
  function jlog(m) { addLog('[интерфейс ' + new Date().toTimeString().slice(0, 8) + '] ' + m); }
  function say(m) { jlog('сообщение: ' + m); if (typeof window.flash === 'function') window.flash(m); }
  function fail(e) { jlog('ОШИБКА: ' + (e && (e.stack || e.message) || e)); say(e && e.message ? e.message : 'Не получилось. Попробуйте ещё раз.'); }
  function esc(s) { return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'); }
  function norm(s) { return String(s || '').toLowerCase().replace(/ё/g, 'е').replace(/[^a-zа-я0-9]+/g, ' ').trim(); }
  function debounce(k, fn, ms) { clearTimeout(timers[k]); timers[k] = setTimeout(fn, ms || 250); }
  function running() { return !!(RS && RS.state === 'running' && conn.port); }

  // ---------- связь с Python ----------
  function call(path, body) {
    if (!conn.port) return Promise.reject(new Error('Агент не запущен: нажмите «Запустить» во вкладке «Агент».'));
    var o = { headers: { 'X-Agent-Token': conn.token } };
    if (body !== undefined) { o.method = 'POST'; o.headers['Content-Type'] = 'application/json'; o.body = JSON.stringify(body); }
    jlog('-> ' + (o.method || 'GET') + ' ' + path + (body !== undefined ? ' ' + JSON.stringify(body).slice(0, 160) : ''));
    var ac = new AbortController(), to = setTimeout(function () { ac.abort(); }, 20000);
    o.signal = ac.signal;
    return fetch('http://127.0.0.1:' + conn.port + path, o).then(function (r) { clearTimeout(to); return r.json(); }).then(function (j) {
      jlog('<- ' + path + ' ' + JSON.stringify(j).slice(0, 160)); return j;
    }, function (e) {
      clearTimeout(to);
      jlog('сеть: ' + path + ' не ответил за 20 с (' + e + '). Агент завис — смотрите строки [agent] выше: на каком «импорт…» остановились.');
      throw new Error('Агент не отвечает (см. журнал внизу вкладки).');
    });
  }
  function patch(p) { return call('/config', p).catch(fail); }
  function connect() {
    if (es || !conn.port) return;
    jlog('подключаюсь к потоку событий, порт ' + conn.port);
    es = new EventSource('http://127.0.0.1:' + conn.port + '/events?t=' + encodeURIComponent(conn.token));
    es.onopen = function () { jlog('поток событий подключён'); };
    es.onerror = function () { jlog('поток событий: обрыв или ошибка (если агент запущен — переподключится сам)'); };
    es.addEventListener('status', function (e) { AG = JSON.parse(e.data); paint(); afterStatus(); });
    es.addEventListener('speaking', function (e) {
      var d = JSON.parse(e.data); talking = !!d.on; jlog('голос: ' + (d.on ? 'начал говорить' : 'закончил'));
      if (d.on && d.text) bubble((d.user ? d.user + ': ' : '') + d.text);
      paintFox();
    });
    es.addEventListener('heard', function (e) { onHeard(JSON.parse(e.data).text || ''); });
    es.addEventListener('fail', function (e) { say(JSON.parse(e.data).msg || 'Ошибка агента.'); });
  }
  function disconnect() { if (es) { es.close(); es = null; } AG = null; talking = false; devLoaded = false; micAsked = false; }

  function onRust(st) {
    if (!st) return;
    RS = st;
    if (st.state === 'running' && st.port) { conn.port = st.port; conn.token = st.token; connect(); }
    else { disconnect(); conn.port = 0; conn.token = ''; }
    if (st.log && !$('agLog').textContent) st.log.forEach(addLog);
    paint();
  }

  // ---------- отрисовка ----------
  var STATE_T = { stopped: 'Остановлен', starting: 'Запускается…', running: 'Работает', stopping: 'Останавливается…', error: 'Ошибка' };
  var FOX = { idle: 'fox-idle', talk: 'fox-happy', listen: 'fox-surprised', busy: 'fox-idle', error: 'fox-sad' };
  function paintFox() {
    var s = 'idle';
    if (RS && RS.state === 'error') s = 'error';
    else if (talking) s = 'talk';
    else if (AG && AG.task) s = 'busy';
    else if (AG && AG.listening) s = 'listen';
    $('agFox').dataset.s = s;
    var img = $('agFoxImg'), want = 'assets/mascot/' + FOX[s] + '.png';
    if (img.getAttribute('src') !== want) img.setAttribute('src', want);
  }
  function bubble(t) { var b = $('agBubble'); b.textContent = t; b.hidden = !t; }
  function setVal(el, v) { if (el && document.activeElement !== el) el.value = v; }
  function label(id, txt) { var e = $(id); if (e) e.textContent = txt; }

  function paint() {
    var st = RS ? RS.state : 'stopped', on = st === 'running' || st === 'starting';
    $('agPill').dataset.s = st === 'error' ? 'crashed' : st;
    $('agState').textContent = STATE_T[st] || st;
    $('agMsg').textContent = RS && RS.message ? RS.message : '';
    $('agStart').disabled = on || st === 'stopping';
    $('agStop').disabled = !on;
    $('agHush').disabled = !running();
    $('agTest').disabled = !running();
    $('agAuto').checked = !!P.auto;
    paintFox();
    if (!AG) { $('agInfo').textContent = ''; $('agTask').hidden = true; return; }
    var c = AG.cfg, eng = c.engine, ec = c[eng];
    $('agInfo').textContent = (eng === 'piper' ? 'Лёгкая ИИ (Piper)' : 'Мощная ИИ (Silero v5)') + (AG.loaded[eng] ? ' · в памяти' : '') + (AG.queue ? ' · в очереди: ' + AG.queue : '');
    [].forEach.call(document.getElementsByName('agEng'), function (r) { r.checked = r.value === eng; });
    $('agAdvS').hidden = eng !== 'silero';
    $('agAdvP').hidden = eng !== 'piper';

    // состояние моделей
    var v = AG.voices, cur = (v.piper.filter(function (x) { return x.id === c.piper_voice; })[0]) || {};
    $('agStP').textContent = !AG.deps.piper ? 'Нужно установить библиотеки' : cur.installed ? 'Готово к работе' : 'Голос «' + (cur.label || '?') + '» не скачан';
    $('agStS').textContent = !AG.deps.silero ? 'Нужно установить библиотеки' : v.silero_model ? 'Готово к работе' : 'Модель не скачана';
    btn('inst-piper', !AG.deps.piper); btn('dl-piper', !cur.installed);
    btn('inst-silero', !AG.deps.silero); btn('dl-silero', !v.silero_model);
    var busy = !!AG.task;
    [].forEach.call(root.querySelectorAll('[data-ag]'), function (b) { b.disabled = busy; });
    $('agSttBtn').hidden = AG.deps.stt;

    // выбор голоса
    var sel = $('agVoice'), html = '', opts = eng === 'piper' ? v.piper : v.silero;
    opts.forEach(function (o) {
      html += '<option value="' + o.id + '">' + o.label + (o.sex ? ' (' + o.sex + ')' : '') + (eng === 'piper' && !o.installed ? ' — не скачан' : '') + '</option>';
    });
    if (sel.innerHTML !== html) sel.innerHTML = html;
    sel.value = eng === 'piper' ? c.piper_voice : c.silero_speaker;
    label('agVoiceHint', eng === 'piper' ? 'Голоса Piper скачиваются по одному (~60 МБ)' : 'Silero v5: пять голосов в одной модели');

    // ползунки: у режимов общие speed/volume/pause, остальное — у своего движка
    [['agSpeed', 'speed', 'agSpeedV'], ['agVol', 'volume', 'agVolV'], ['agPause', 'pause', 'agPauseV'],
      ['agComma', 'comma_pause_ms', 'agCommaV'], ['agNoise', 'noise_scale', 'agNoiseV'], ['agNoiseW', 'noise_w', 'agNoiseWV']].forEach(function (r) {
      var sec = r[1] === 'comma_pause_ms' ? c.silero : (r[1] === 'noise_scale' || r[1] === 'noise_w') ? c.piper : ec, val = sec[r[1]];
      if (val === undefined) return;
      setVal($(r[0]), val);
      label(r[2], fmt(r[1], val));
    });
    var sc = c.silero;
    setVal($('agRate'), sc.sample_rate); setVal($('agThreads'), sc.cpu_threads);
    [].forEach.call(root.querySelectorAll('#agAdvS input[type=checkbox][data-cfg]'), function (cb) { cb.checked = !!sc[cb.dataset.cfg]; });
    setVal($('agIdle'), String(c.idle_unload_sec)); setVal($('agQueue'), String(c.max_queue)); setVal($('agWh'), c.whisper);
    $('agMic').checked = !!AG.listening;
    label('agMicHint', AG.listening ? 'Слушаю. Скажите: «' + (P.wake || 'огонёк') + ', найди фотографии…»' : AG.deps.stt ? 'Команды голосом: сначала слово-обращение, потом команда' : 'Для голосовых команд нужно распознавание речи — кнопка ниже');

    // загрузка / установка
    var t = AG.task;
    $('agTask').hidden = !t;
    if (t) {
      label('agTaskT', t.msg || t.name);
      $('agBar').parentNode.classList.toggle('ind', t.pct == null);
      $('agBar').style.transform = t.pct == null ? '' : 'scaleX(' + Math.max(0, Math.min(1, t.pct / 100)) + ')';
    }
    paintFox();
  }
  function fmt(k, v) {
    v = Number(v);
    return k === 'comma_pause_ms' ? v + ' мс' : k === 'pause' ? v.toFixed(2) + ' с' : (k === 'speed' || k === 'volume' ? '×' : '') + v.toFixed(2);
  }
  function btn(k, show) { var b = root.querySelector('[data-ag="' + k + '"]'); if (b) b.hidden = !show; }

  function afterStatus() {
    if (!devLoaded) {
      devLoaded = true;
      call('/devices').then(function (d) {
        fillDev($('agDev'), d.out, AG && AG.cfg.device); fillDev($('agMicDev'), d.in, AG && AG.cfg.mic);
      }).catch(function () {});
      call('/dict').then(function (d) {
        var s = ''; Object.keys(d.items || {}).forEach(function (k) { s += k + ' = ' + d.items[k] + '\n'; });
        $('agDict').value = s;
      }).catch(function () {});
    }
    if (P.mic && !micAsked && AG) { micAsked = true; micApply(); }
  }
  function fillDev(sel, list, cur) {
    var h = '<option value="">По умолчанию</option>';
    (list || []).forEach(function (d) { h += '<option value="' + d.id + '">' + d.name.replace(/</g, '&lt;') + '</option>'; });
    sel.innerHTML = h; sel.value = cur == null ? '' : String(cur);
  }

  // ---------- журналы ----------
  function addLog(line) {
    var pre = $('agLog'), at = pre.scrollTop + pre.clientHeight >= pre.scrollHeight - 8;
    pre.textContent += (pre.textContent ? '\n' : '') + line;
    var l = pre.textContent.split('\n'); if (l.length > 200) pre.textContent = l.slice(-200).join('\n');
    if (at) pre.scrollTop = pre.scrollHeight;
  }
  function hist(line) {
    var pre = $('agHist'), t = new Date(), p = function (n) { return (n < 10 ? '0' : '') + n; };
    var l = (pre.textContent ? pre.textContent.split('\n') : []);
    l.unshift(p(t.getHours()) + ':' + p(t.getMinutes()) + ':' + p(t.getSeconds()) + '  ' + line);
    pre.textContent = l.slice(0, 40).join('\n');
  }

  // ---------- озвучка ----------
  function speak(text, user, interrupt) {
    return call('/speak', { text: text, user: user || '', interrupt: !!interrupt }).then(function (r) {
      if (r && r.error) say(r.error); else if (r && r.ok === false) hist('очередь полна — фраза пропущена');
      return r;
    }, fail);
  }
  function reply(t) { if (P.reply && running()) speak(t, '', false); }

  // ---------- команды ----------
  function scenes() { try { return (typeof S === 'object' && S && S.ov) ? S : null; } catch (e) { return null; } }
  var SYN = { 'плеер': ['музык', 'трек'], 'счетчик': ['онлайн', 'зрител'], 'цель': ['донат'] };
  function stems(name) {
    var n = norm(name), out = n.split(' ').filter(function (w) { return w.length >= 3; }).map(function (w) { return w.length <= 4 ? w : w.slice(0, Math.max(4, w.length - 2)); });
    Object.keys(SYN).forEach(function (k) { if (n.indexOf(k) >= 0) out = out.concat(SYN[k]); });
    return out;
  }
  function pickLayers(phrase) {
    var sc = scenes(), best = 0, hits = [];
    if (!sc) return [];
    sc.ov.forEach(function (o) {
      (o.layers || []).forEach(function (l) {
        var n = stems(l.k || '').filter(function (s) { return phrase.indexOf(s) >= 0; }).length;
        if (n > 0) { hits.push({ l: l, n: n }); if (n > best) best = n; }
      });
    });
    return hits.filter(function (h) { return h.n === best; }).map(function (h) { return h.l; });
  }

  function parse(raw) {
    var t = norm(raw), m;
    if (!t) return { a: 'none' };
    if (/^(замолчи|помолчи|хватит|стоп|тихо|прекрати|замолкни)( |$)/.test(t)) return { a: 'hush' };
    if ((m = t.match(/^(?:скажи|произнеси|озвучь|прочитай вслух) (.+)$/)) && !/^(справк|ответ|выделен|буфер|текст|скопирован)/.test(m[1])) return { a: 'say', text: m[1] };
    if (/^(зачитай|прочитай|прочти|озвучь|читай) (.* )?(справк|ответ|обзор|выделен|текст|буфер|скопирован|это|ее)/.test(t)) return { a: 'read' };
    if (/(легк[а-я]*|быстр[а-я]*) (режим|ии|голос)/.test(t)) return { a: 'engine', e: 'piper' };
    if (/(мощн[а-я]*|умн[а-я]*|живой) (режим|ии|голос)/.test(t)) return { a: 'engine', e: 'silero' };
    if (/^(скрой|убери|выключи|отключи|спрячь) (весь |все )?оверлей/.test(t)) return { a: 'overlay', hide: true };
    if (/^(верни|включи|покажи|открой) (весь |все )?оверлей/.test(t)) return { a: 'overlay', hide: false };
    if (/(выключи|отключи|убери|заглуши) звук алерт/.test(t)) return { a: 'alerts', mute: true };
    if (/(включи|верни) звук алерт/.test(t)) return { a: 'alerts', mute: false };
    if (/^(а )?(еще|другую|другое|следующую|следующее|давай другую)( (одну|раз|одно))?( (картинку|фото|фотографию|изображение))?$/.test(t)) return { a: 'next' };
    if ((m = t.match(/^(?:найди|покажи|открой|поищи|выведи|дай|давай)(?: мне)?(?: на стриме| на экране| в стрим)? (?:фото[а-я]*|картин[а-я]*|изображен[а-я]*|снимк[а-я]*)(?: (?:с|со|про|на тему|о|об))? ?(.*)$/))) return { a: 'image', q: m[1].trim() };
    if ((m = t.match(/^(выключи|отключи|скрой|убери|спрячь|включи|покажи|верни|открой)(?: виджет| слой| блок)? (.+)$/))) {
      var off = /^(выключи|отключи|скрой|убери|спрячь)$/.test(m[1]);
      if (pickLayers(m[2]).length) return { a: 'widget', name: m[2], off: off };
      if (/^(покажи|открой)$/.test(m[1])) return { a: 'image', q: m[2].replace(/^на стриме /, '') };
      return { a: 'widget', name: m[2], off: off };
    }
    if ((m = t.match(/^(?:найди|поищи) (?:на стриме )?(.+)$/))) return { a: 'image', q: m[1] };
    return { a: 'none' };
  }

  function exec(c, raw) {
    switch (c.a) {
      case 'hush': return call('/stop', {}).catch(fail);
      case 'say': return speak(c.text, '', true);
      case 'read': return readSelection();
      case 'image': return showImage(c.q, false);
      case 'next': return showImage(lastQ, true);
      case 'engine': hist('режим: ' + (c.e === 'piper' ? 'лёгкая ИИ' : 'мощная ИИ')); return patch({ engine: c.e });
      case 'overlay':
        hist(c.hide ? 'оверлей скрыт' : 'оверлей показан');
        return api.overlaySetHidden(c.hide).then(function () { reply(c.hide ? 'Скрываю' : 'Показываю'); }, fail);
      case 'alerts':
        hist(c.mute ? 'звук алертов выключен' : 'звук алертов включён');
        return api.alertsSetMuted(c.mute).then(function () { reply('Готово'); }, fail);
      case 'widget': return toggleWidgets(c);
      default: hist('не понял: «' + raw + '»'); return null;
    }
  }
  function run(raw) {
    followUntil = Date.now() + P.follow * 1000;
    var c = parse(raw);
    jlog('команда «' + raw + '» -> ' + JSON.stringify(c));
    return exec(c, raw);
  }

  function toggleWidgets(c) {
    var ls = pickLayers(c.name), names = {};
    if (!ls.length) { say('Не нашёл такой виджет в оверлее.'); hist('виджет «' + c.name + '» не найден'); reply('Не нашёл виджет'); return null; }
    ls.forEach(function (l) { l.off = c.off; names[l.k] = 1; });
    try { if (typeof window.persist === 'function') window.persist(); if (typeof draw === 'function') draw(); } catch (e) { /* сохранение не должно ронять команду */ }
    var n = Object.keys(names).join(', ');
    hist((c.off ? 'выключен: ' : 'включён: ') + n);
    reply(c.off ? 'Выключила' : 'Включила');
    return null;
  }

  function showImage(q, next) {
    if (!q) { say('Что показать? Например: «найди фотографии зимнего Лондона».'); return null; }
    return call('/image', { query: q, next: !!next }).then(function (r) {
      if (!r.ok) throw new Error(r.error || 'Не получилось найти картинку.');
      lastQ = q;
      return api.agentShowMedia(r.path, P.imgSec, P.imgPos, P.imgSize).then(function () {
        hist('картинка: ' + q + (r.title ? ' — ' + r.title : '') + ' (' + (r.idx + 1) + ' из ' + r.n + ')');
        reply('Вот');
      });
    }).catch(function (e) { fail(e); hist('картинка: ' + (e && e.message)); });
  }

  function readSelection() {
    return call('/grab', { overview: true, max: 1500 }).then(function (r) {
      if (!r.ok || !r.text) {
        say('Не нашёл текста: выделите справку мышкой или скопируйте её и повторите.');
        hist('читать нечего'); reply('Нет выделенного текста'); return;
      }
      hist('читаю ' + (r.source === 'selection' ? 'выделенное' : 'буфер обмена') + ' (' + r.text.length + ' зн.)');
      return speak(r.text, '', true);
    }).catch(fail);
  }

  // ---------- микрофон ----------
  function stripWake(raw) {
    var t = norm(raw), w = norm(P.wake);
    if (!w) return { woke: true, rest: t };
    var m = t.match(new RegExp('(?:^| )' + esc(w) + '(?: (.*))?$'));
    return m ? { woke: true, rest: (m[1] || '').trim() } : { woke: false, rest: t };
  }
  function onHeard(text) {
    var w = stripWake(text), now = Date.now();
    jlog('услышано «' + text + '», обращение найдено: ' + w.woke + ', окно ответа ещё ' + Math.max(0, followUntil - now) + ' мс');
    hist('слышу: «' + text + '»');
    bubble('🎤 ' + text);
    if (w.woke) {
      if (!w.rest) { followUntil = now + P.follow * 1000; reply('Слушаю'); return; }
      run(w.rest);
    } else if (now < followUntil) run(w.rest);
  }
  function micApply() {
    if (!conn.port) return;
    if (P.mic && AG && !AG.deps.stt) { P.mic = false; save(); say('Сначала установите распознавание речи.'); paint(); return; }
    call('/listen', { on: !!P.mic }).catch(fail);
  }

  // ---------- чат за баллы ----------
  function chatSpeak(user, text) {
    if (!running()) return;
    text = String(text || '').replace(/\s+/g, ' ').trim().slice(0, P.max);
    if (!text) return;
    speak((P.who && user ? user + ' пишет: ' : '') + text, user, false);
  }
  function once(id) {
    if (!id) return true;
    if (seen[id]) return false;
    seen[id] = 1;
    if (++seenN > 300) { seen = {}; seenN = 0; }
    return true;
  }
  api.onEventsNew(function (p) {
    var r = p && p.item && p.item.redemption;
    if (!P.rwOn || !r || !r.userInput || r.status === 'canceled') return;
    var w = norm(P.rw);
    if (w && norm(r.title).indexOf(w) < 0) return;
    if (once(r.id ? 'r' + r.id : '')) { hist('за баллы: ' + r.userName + ' — «' + r.title + '»'); chatSpeak(r.userName, r.userInput); }
  });
  api.onChatMessage(function (raw) {
    if (!P.hlOn || !running()) return;
    var f = window.SAW && SAW.chat && SAW.chat.fmt && SAW.chat.fmt.normMsg, m = f ? f(raw) : raw;
    if (!m || (m.kind && m.kind !== 'message') || !(m.flags || []).some(function (x) { return x === 'highlighted'; })) return;
    var text = (m.parts || []).filter(function (x) { return !x.type || x.type === 'text' || x.type === 'mention'; }).map(function (x) { return x.text || ''; }).join('');
    var cid = m.id || m.seq;
    if (once(cid ? 'c' + cid : '')) chatSpeak(m.author, text);
  });

  // ---------- управление ----------
  $('agStart').onclick = function () { api.agentStart().catch(fail); };
  $('agStop').onclick = function () { api.agentStop().catch(fail); };
  $('agHush').onclick = function () { call('/stop', {}).catch(fail); };
  $('agAuto').onchange = function () { P.auto = this.checked; save(); };
  $('agTest').onclick = function () { speak($('agTestT').value, '', true); };
  $('agCmd').onclick = function () { var v = $('agCmdT').value.trim(); if (v) { hist('команда: «' + v + '»'); run(v); $('agCmdT').value = ''; } };
  $('agCmdT').onkeydown = function (e) { if (e.key === 'Enter') $('agCmd').click(); };
  $('agTestT').onkeydown = function (e) { if (e.key === 'Enter') $('agTest').click(); };
  $('agCopy').onclick = function () { api.copyText($('agLog').textContent).then(function () { say('Журнал скопирован'); }, fail); };

  [].forEach.call(document.getElementsByName('agEng'), function (r) { r.onchange = function () { if (this.checked) patch({ engine: this.value }); }; });
  $('agVoice').onchange = function () {
    var eng = AG && AG.cfg.engine; if (!eng) return;
    patch(eng === 'piper' ? { piper_voice: this.value } : { silero_speaker: this.value });
  };
  $('agDev').onchange = function () { patch({ device: this.value === '' ? null : Number(this.value) }); };
  $('agMicDev').onchange = function () { patch({ mic: this.value === '' ? null : Number(this.value) }); };
  $('agIdle').onchange = function () { patch({ idle_unload_sec: Number(this.value) }); };
  $('agQueue').onchange = function () { patch({ max_queue: Number(this.value) }); };
  $('agWh').onchange = function () { patch({ whisper: this.value }); if (AG && AG.listening) say('Новая модель применится при следующем включении микрофона.'); };
  [].forEach.call(root.querySelectorAll('[data-cfg]'), function (el) {
    var h = function () {
      if (!AG) return;
      var sec = el.closest('#agAdvS') ? 'silero' : el.closest('#agAdvP') ? 'piper' : AG.cfg.engine, k = el.dataset.cfg, v;
      v = el.type === 'checkbox' ? el.checked : Number(el.value);
      var o = {}; o[sec] = {}; o[sec][k] = v;
      AG.cfg[sec][k] = v;
      if (el.type === 'range') label(el.id + 'V', fmt(k, v));
      debounce('cfg' + sec + k, function () { patch(o); }, 250);
    };
    el.addEventListener(el.type === 'range' ? 'input' : 'change', h);
  });
  [].forEach.call(root.querySelectorAll('[data-ag]'), function (b) {
    b.onclick = function () {
      var k = b.dataset.ag, req = null;
      if (k === 'inst-piper') req = ['/install', { what: 'piper' }];
      else if (k === 'inst-silero') req = ['/install', { what: 'silero' }];
      else if (k === 'inst-stt') req = ['/install', { what: 'stt' }];
      else if (k === 'dl-piper') req = ['/download', { what: 'piper', id: AG && AG.cfg.piper_voice }];
      else if (k === 'dl-silero') req = ['/download', { what: 'silero' }];
      if (req) call(req[0], req[1]).then(function (r) { if (r && r.ok === false) say('Подождите: уже идёт другая загрузка.'); }).catch(fail);
    };
  });
  $('agMic').onchange = function () { P.mic = this.checked; save(); micApply(); };
  $('agDictSave').onclick = function () {
    var items = {};
    $('agDict').value.split('\n').forEach(function (ln) {
      var i = ln.indexOf('='); if (i < 1) return;
      var k = ln.slice(0, i).trim(), v = ln.slice(i + 1).trim(); if (k) items[k] = v;
    });
    call('/dict', { items: items }).then(function () { say('Словарь сохранён'); }, fail);
  };

  // настройки вкладки (хранятся здесь)
  function bindPref(id, key, type) {
    var el = $(id);
    if (type === 'bool') { el.checked = !!P[key]; el.onchange = function () { P[key] = this.checked; save(); }; return; }
    el.value = P[key];
    el.onchange = function () {
      var v = type === 'num' ? Number(this.value) : this.value;
      if (type === 'num' && !isFinite(v)) return;
      P[key] = v; save();
      if (key === 'max') patch({ max_chars: Math.max(P.max, 100) });
      if (key.indexOf('img') === 0) paintImg();
    };
  }
  function paintImg() { label('agImgV', 'Показ: ' + P.imgSec + ' с, размер ' + P.imgSize + '%'); }
  bindPref('agRwOn', 'rwOn', 'bool'); bindPref('agRw', 'rw', 'str'); bindPref('agHlOn', 'hlOn', 'bool'); bindPref('agWho', 'who', 'bool');
  bindPref('agMax', 'max', 'num'); bindPref('agWake', 'wake', 'str'); bindPref('agReply', 'reply', 'bool');
  bindPref('agImgSec', 'imgSec', 'num'); bindPref('agImgSize', 'imgSize', 'num'); bindPref('agImgPos', 'imgPos', 'str');
  paintImg();

  // ---------- старт ----------
  api.onAgentStatus(onRust);
  api.onAgentLog(addLog);
  if (api.inApp) {
    api.agentGet().then(function (st) {
      onRust(st);
      if (P.auto && st && (st.state === 'stopped' || st.state === 'error')) api.agentStart().catch(function () {});
    }, function () {});
  } else {
    $('agMsg').textContent = 'Агент работает только в программе, а не в браузере.';
    $('agStart').disabled = true; $('agStop').disabled = true;
  }
  paint();

  // для тестов и отладки
  SA.agent = { parse: parse, norm: norm, run: run };
})();
