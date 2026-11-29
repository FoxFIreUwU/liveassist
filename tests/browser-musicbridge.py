"""Проверка музыкального блока в «Обзоре», «Окне стримера» и вкладке «Музыка» вместе с настоящим кодом плеера (musicorder.js).
Rust и YouTube здесь заменены заглушками: заглушка Rust повторяет контракт songreq_* (очередь, отчёт плеера, команды),
заглушка YouTube-плеера хранит состояние и время. Rust-код и живой YouTube этот тест НЕ проверяет.
Запуск: python3 tests/browser-musicbridge.py"""
import pathlib
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
bad = []
def check(ok, what):
    print(("ok   " if ok else "FAIL ") + what)
    if not ok: bad.append(what)

STUB = r"""
(function () {
  var handlers = {}, st = { rules: {}, now: null, queue: [], log: [], playback: null }, nextId = 1, reports = [], controls = [];
  window.__reports = reports; window.__controls = controls; window.__ytCreated = 0; window.__players = [];
  function emit(n, p) { (handlers[n] || []).forEach(function (f) { f({ payload: JSON.parse(JSON.stringify(p)) }); }); }
  function snap() { return JSON.parse(JSON.stringify(st)); }
  function promote() { if (!st.now && st.queue.length) st.now = st.queue.shift(); st.playback = null; }
  function add(vid, who) { var t = { id: nextId++, kind: 'link', videoId: vid, title: 'Видео YouTube ' + vid, author: null, who: who || 'Стример', durSec: null }; st.queue.push(t); if (!st.now) promote(); emit('songreq-changed', snap()); }
  window.__order = add;
  window.__preload = function (vid, who) { add(vid, who); };
  var cmds = {
    songreq_get: function () { return snap(); },
    songreq_add: function (a) { var m = /youtu\.be\/([\w-]{11})/.exec(a.input); if (!m) throw 'Ссылка не распознана'; add(m[1], 'Стример'); return snap(); },
    songreq_skip: function () { st.now = null; promote(); emit('songreq-changed', snap()); return snap(); },
    songreq_remove: function (a) { if (st.now && st.now.id === a.id) { st.now = null; promote(); } else st.queue = st.queue.filter(function (t) { return t.id !== a.id; }); emit('songreq-changed', snap()); return snap(); },
    songreq_clear: function () { st.queue = []; emit('songreq-changed', snap()); return snap(); },
    songreq_check: function (a) { return { kind: 'link', title: a.input }; },
    songreq_video_info: function (a) { return { videoId: a.videoId, title: 'Трек ' + a.videoId, channel: 'Канал', thumbnail: '' }; },
    songreq_report: function (a) {
      reports.push(a);
      if (!st.now || st.now.id !== a.trackId) return null;
      var p = st.playback || { trackId: a.trackId, status: '', posMs: 0, durMs: 0, error: '' }, before = JSON.stringify([p.status, st.now.title, st.now.author, p.durMs]);
      p.trackId = a.trackId; p.status = a.status; p.posMs = a.posMs; if (a.durMs > 0) p.durMs = a.durMs; p.error = a.error || '';
      if (a.title) st.now.title = a.title; if (a.author) st.now.author = a.author; if (p.durMs > 0) st.now.durSec = Math.floor(p.durMs / 1000);
      st.playback = p;
      if (before !== JSON.stringify([p.status, st.now.title, st.now.author, p.durMs])) emit('songreq-changed', snap()); else emit('songreq-playback', p);
      return null;
    },
    songreq_control: function (a) {
      controls.push(a.action);
      if (a.action !== 'volume' && !st.now) throw 'Очередь пуста: играть нечего.';
      var act = a.action; if (act === 'toggle') act = st.playback && (st.playback.status === 'playing' || st.playback.status === 'buffering') ? 'pause' : 'play';
      emit('songreq-control', { action: act, value: a.value }); return null;
    }
  };
  window.__TAURI__ = {
    tauri: { invoke: function (c, a) { if (cmds[c]) { try { return Promise.resolve(cmds[c](a || {})); } catch (e) { return Promise.reject(e); } } return Promise.reject('нет заглушки: ' + c); } },
    event: { listen: function (n, cb) { (handlers[n] = handlers[n] || []).push(cb); return Promise.resolve(function () {}); } }
  };
  // заглушка YouTube IFrame Player: состояние и время хранит сама
  window.YT = { PlayerState: { ENDED: 0, PLAYING: 1, PAUSED: 2, BUFFERING: 3, CUED: 5 }, Player: function (id, o) {
    var self = this, base = 0, since = 0, state = -1, vid = o.videoId; window.__ytCreated++; window.__players.push(self); self.destroyed = false; self.volume = null;
    function now() { return base + (state === 1 ? (performance.now() - since) / 1000 : 0); }
    function set(n) { base = now(); since = performance.now(); state = n; o.events.onStateChange({ data: n }); }
    self.playVideo = function () { set(1); }; self.pauseVideo = function () { set(2); };
    self.getPlayerState = function () { return state; }; self.getCurrentTime = now; self.getDuration = function () { return 200; };
    self.getVideoData = function () { return { title: 'Трек ' + vid, author: 'Канал' }; };
    self.setVolume = function (v) { self.volume = v; }; self.destroy = function () { self.destroyed = true; };
    self.endNow = function () { base = 200; state = 0; o.events.onStateChange({ data: 0 }); };
    setTimeout(function () { o.events.onReady({ target: self }); }, 20);
  } };
})();
"""

def txt(pg, sel): return (pg.text_content(sel) or '').strip() if pg.locator(sel).count() else None
def jsclick(pg, sel): pg.evaluate('(s)=>document.querySelector(s).click()', sel)   # секция «Окно стримера» на странице скрыта: нажимаем программно
def wait_text(pg, sel, pred, ms=6000):
    try: pg.wait_for_function("([s,p])=>{var e=document.querySelector(s);return !!e&&new Function('t','return '+p)(e.textContent.trim())}", arg=[sel, pred], timeout=ms); return True
    except Exception: return False

with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 1280, "height": 800}); ctx.add_init_script(STUB)
    pg = ctx.new_page(); errs = []; pg.on("pageerror", lambda e: errs.append(str(e)))
    pg.goto((ROOT / "frontend" / "index.html").as_uri()); pg.wait_for_selector("#ovT", state="attached")

    # 7. пустая очередь
    check(txt(pg, "#ovT") == "Очередь пуста" and txt(pg, "#npt") == "Очередь пуста", "пустая очередь: «Обзор» и «Окно стримера» показывают пустое состояние")
    check(pg.locator("#ovPause").is_disabled(), "пустая очередь: пауза недоступна")
    pg.click("#ovSkip"); pg.click("#ovDel"); pg.click("#ovClear")
    check(pg.evaluate("window.__reports.length") == 0, "пустая очередь: пропуск/удаление/очистка ничего не ломают и не шлют лишнего")

    # 1-2. заказ и запуск первого трека
    pg.evaluate("window.__order('dQw4w9WgXcQ','viewer1')"); pg.evaluate("window.__order('9bZkp7q19f0','viewer2')")
    check(wait_text(pg, "#ovT", "t==='Трек dQw4w9WgXcQ'"), "первый трек запущен, показано настоящее название от плеера, а не заглушка «Видео YouTube …»")
    check("заказал viewer1" in txt(pg, "#ovS") and "Канал" in txt(pg, "#ovS"), "показаны канал и имя заказавшего")
    check(txt(pg, "#ovDur") == "03:20" and txt(pg, "#pt").endswith("/ 03:20"), "длительность настоящая (03:20) в «Обзоре» и в «Окне стримера»")
    check(txt(pg, "#ovQn") == "2 трека" and txt(pg, "#qn") == "2", "счётчик очереди настоящий")
    check(wait_text(pg, "#ovCur", "t!=='00:00'"), "прогресс идёт сам по событиям плеера")
    check(pg.evaluate("window.__ytCreated") == 1, "создан ровно один плеер")
    pg.wait_for_timeout(1300)
    w = pg.evaluate("document.querySelector('#ovBar').style.width"); check(w not in ("", "0%"), "полоса прогресса двигается (" + w + ")")

    # 3. пауза / продолжение, синхронно в двух блоках
    pg.click("#ovPause")
    check(wait_text(pg, "#ovPause", "true") and pg.wait_for_function("document.querySelector('#ovPause').classList.contains('on')&&document.querySelector('#stream [data-id=pause]').classList.contains('on')", timeout=4000) is not None, "пауза: обе кнопки («Обзор» и «Окно стримера») показывают паузу")
    c1 = txt(pg, "#ovCur"); pg.wait_for_timeout(2300); c2 = txt(pg, "#ovCur")
    check(c1 == c2, "на паузе время стоит (%s → %s)" % (c1, c2))
    jsclick(pg, "#stream [data-id=pause]")
    check(pg.wait_for_function("!document.querySelector('#ovPause').classList.contains('on')", timeout=4000) is not None, "возобновление из «Окна стримера» снимает паузу и в «Обзоре»")
    check(wait_text(pg, "#ovCur", "t!==" + repr(c2).replace("'", '"'), 4000), "после возобновления время снова идёт")

    # 4-5. пропуск и переход к следующему
    pg.click("#ovSkip")
    check(wait_text(pg, "#ovT", "t==='Трек 9bZkp7q19f0'"), "пропуск: запущен следующий трек из очереди")
    check("заказал viewer2" in txt(pg, "#ovS") and txt(pg, "#ovQn") == "1 трек", "после пропуска заказчик и счётчик обновились")
    check(pg.evaluate("window.__players[0].destroyed") is True and pg.evaluate("window.__ytCreated") == 2, "старый плеер уничтожен, новый создан")

    # 6. конец ролика → следующий; одиночный трек → пустая очередь
    pg.evaluate("window.__order('aaaaaaaaaaa','viewer3')")
    pg.evaluate("window.__players[1].endNow()")
    check(wait_text(pg, "#ovT", "t==='Трек aaaaaaaaaaa'"), "конец ролика сам переключает на следующий")
    jsclick(pg, "#stream [data-a=skip]")
    check(wait_text(pg, "#ovT", "t==='Очередь пуста'") and txt(pg, "#npt") == "Очередь пуста" and txt(pg, "#ovQn") == "0 треков", "пропуск единственного трека: очередь пуста, интерфейс очищен")
    check(pg.evaluate("window.__players[window.__players.length-1].destroyed") is True, "при пустой очереди плеер остановлен")

    # удаление текущего и очистка очереди
    pg.evaluate("window.__order('bbbbbbbbbbb','v4')"); pg.evaluate("window.__order('ccccccccccc','v5')")
    check(wait_text(pg, "#ovT", "t==='Трек bbbbbbbbbbb'"), "новый заказ после пустой очереди запускается")
    pg.click("#ovDel")
    check(wait_text(pg, "#ovT", "t==='Трек ccccccccccc'"), "«Удалить текущий» убирает трек и запускает следующий")
    pg.evaluate("window.__order('ddddddddddd','v6')"); pg.click("#ovClear")
    check(wait_text(pg, "#ovQn", "t==='1 трек'"), "«Очистить» убирает ожидающих, текущий остаётся")
    jsclick(pg, "#stream [data-id=delnow]")
    check(wait_text(pg, "#ovT", "t==='Очередь пуста'"), "удаление последнего трека из «Окна стримера» даёт пустую очередь")
    pg.evaluate("window.__order('eeeeeeeeeee','v7')"); wait_text(pg, "#ovT", "t==='Трек eeeeeeeeeee'")
    pg.evaluate("()=>{var r=document.querySelector('#pvol');r.value=40;r.dispatchEvent(new Event('input'))}")
    pg.wait_for_timeout(200)
    check(pg.evaluate("window.__players[window.__players.length-1].volume") == 40, "ползунок громкости доходит до настоящего плеера")
    check(pg.evaluate("window.__reports.length") > 5, "плеер регулярно сообщает состояние в Rust")
    pg.screenshot(path=str(ROOT / "tests" / "out" / "musicbridge.png")) if (ROOT / "tests" / "out").exists() else None

    # вынесенное окно стримера не создаёт второй плеер
    ctx2 = b.new_context(viewport={"width": 1000, "height": 700}); ctx2.add_init_script("window.__POP_STREAM=true;" + STUB + ";window.addEventListener('DOMContentLoaded',function(){});")
    pg2 = ctx2.new_page(); pg2.goto((ROOT / "frontend" / "index.html").as_uri()); pg2.wait_for_selector("#ovT", state="attached")
    pg2.evaluate("window.__preload('fffffffffff','viewer9')"); pg2.wait_for_timeout(1500)
    check(pg2.evaluate("window.__ytCreated") == 0, "вынесенное окно: второй плеер не создаётся (нет двойного звука)")
    check("Видео YouTube" in (txt(pg2, "#npt") or "") or "fffffffffff" in (txt(pg2, "#npt") or ""), "вынесенное окно показывает текущий трек из общего состояния")
    mine = [e for e in errs if "songreq" in e or "mq" in e.lower() or "ovT" in e]
    check(not mine, "нет ошибок JS, связанных с музыкой: " + str(mine[:2]))
    b.close()

print("\nИТОГО: %s" % ("всё прошло" if not bad else "ПРОВАЛЕНО: %d" % len(bad)))
raise SystemExit(1 if bad else 0)
