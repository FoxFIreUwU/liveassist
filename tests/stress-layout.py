"""Тест «интерфейс не плавает» и раскладки «Окна стримера» (этапы 1–2).
Проверяет: блоки «Чат» и «Микшер» не растут от наполнения (в широком и узком окне); «Окно стримера» умещается в экран
1366x768 / 1600x900 / 1920x1040 без прокрутки страницы (компактный вид блоков); перетаскиваемые границы (мышью и стрелками,
нижние пределы, «Отменить»); докинг блока в каждую из 5 зон и по краю окна, вкладки; «Блоки», «Сбросить», вынос в окно (заглушка);
узкое окно ≤1000 px; страница «Микшер» и вынесенное окно чата не раздувают окно программы, длинное слово без пробелов не даёт
горизонтальной прокрутки, буфер в памяти ограничен. Выход 1, если что-то не так.  Запуск: python3 tests/stress-layout.py"""
import json, pathlib, sys
from playwright.sync_api import sync_playwright
ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "tests" / "out"; OUT.mkdir(exist_ok=True)
STUB = """
window.__h = {};
window.__calls = [];
window.__view = null;
window.__TAURI__ = {
  tauri: { invoke: (cmd, args) => {
    window.__calls.push([cmd, args]);
    if (cmd === 'dash_layout_save') return Promise.resolve(args.layout);
    if (cmd === 'window_pop_out') return Promise.resolve(null);
    if (cmd === 'window_pop_close') { setTimeout(() => window.__emit('pop-closed', args.id), 0); return Promise.resolve(null); }
    if (cmd === 'mixer_get') return Promise.resolve(window.__view);
    if (cmd === 'chat_snapshot') return Promise.resolve(window.__snap || []);
    if (cmd.indexOf('mixer_') === 0) return Promise.resolve(null);
    return Promise.reject('stub:' + cmd);
  } },
  event: { listen: (n, cb) => { (window.__h[n] = window.__h[n] || []).push(cb); return Promise.resolve(() => {}); } },
  clipboard: { writeText: () => Promise.resolve() }
};
window.__emit = (n, payload) => (window.__h[n] || []).forEach(cb => cb({ payload }));
"""
def view(n):
    return {"rev": 1, "supported": True, "note": None,
      "device": {"selected": "", "activeName": "Наушники", "list": [{"id": "a", "name": "Наушники", "isDefault": True}]},
      "master": {"volume": 70, "muted": False},
      "apps": [{"key": "app%d" % i, "name": "Программа с очень длинным названием номер %d" % i, "pid": 1000 + i, "count": 1, "volume": 50, "muted": False} for i in range(n)],
      "limiter": {"enabled": False, "threshold": 95, "maxCut": 50, "attack": 50, "release": 2000}, "rules": {}}
def msg(i, long=False):
    text = ("очень длинное сообщение без пробелов " + "ы" * 300) if long else "привет, это сообщение номер %d" % i
    return {"seq": i, "id": "m%d" % i, "ts": 1000 + i, "platform": "twitch" if i % 2 else "youtube", "kind": "chat",
            "author": "Зритель%d" % i, "color": "#ff7a1a", "badges": [], "parts": [{"text": text}]}
M = """() => { const q = s => { const e = document.querySelector(s); return e ? Math.round(e.getBoundingClientRect().height) : null; };
  return { page: document.documentElement.scrollHeight, dash: q('.dash'), chat: q('.mod[data-id="chat"]'), feed: q('#ch'),
           mixer: q('.mod[data-id="mixer"]'), mx2: q('#mx2'), feedKids: (document.querySelector('#ch')||{children:[]}).children.length,
           mxKids: document.querySelectorAll('#mx2 .mr').length, mixpage: q('#mx'), main: q('main') || q('.main') }; }"""
problems = []
def check(c, t):
    print("  ✓" if c else "  ✗", t)
    if not c: problems.append(t)

def fill(pg, apps=40, msgs=500):
    pg.evaluate("v => window.__emit('mixer-changed', v)", view(apps))
    for i in range(1, msgs + 1):
        pg.evaluate("m => window.__emit('chat-message', m)", msg(i, long=(i % 7 == 0)))
    pg.wait_for_timeout(400)

# раскладка «Окна стримера», какую сохранил бы пользователь (плеер слева, алерты и аукцион справа, блок «Ссылки для сцен» убран)
USER_LAYOUT = """
const __old = window.__TAURI__.tauri.invoke;
window.__TAURI__.tauri.invoke = (cmd, args) => cmd === 'dash_layout_get'
  ? Promise.resolve({saved: true, layout: {order: ['stats','player','alerts','auction','chat','events','mixer','systems','scenes'],
      span: {stats:6,player:3,alerts:3,auction:3,chat:3,events:3,mixer:3,systems:3,scenes:3}, hidden: ['scenes']}})
  : __old(cmd, args);
"""

def open_main(b, w, h, extra=None):
    pg = b.new_page(viewport={"width": w, "height": h})
    pg.on("pageerror", lambda e: problems.append("JS-ошибка: %s" % e))
    pg.add_init_script(STUB); pg.add_init_script("window.__view = %s;" % json.dumps(view(3)))
    if extra: pg.add_init_script(extra)
    pg.goto("file://%s/frontend/index.html" % ROOT); pg.wait_for_timeout(400)
    return pg

# ——— «Окно стримера»: умещается в экран, компактный вид, границы, докинг, вкладки ———
# каждая панель (.lleaf) не меньше своего нижнего предела (--mw / --mh, их считает layout.js из таблицы DMIN)
FIT = """() => { const p = document.querySelector('#stream'), d = document.querySelector('#dash'), eb = document.querySelector('#eb');
  const leaves = [...d.querySelectorAll('.lleaf')].map(l => { const r = l.getBoundingClientRect(), cs = getComputedStyle(l);
    const m = l.querySelector('.mod:not([hidden])') || l.querySelector('.modph');
    return { id: m ? m.dataset.id : '?', w: Math.round(r.width), h: Math.round(r.height), mw: parseFloat(cs.minWidth), mh: parseFloat(cs.minHeight) }; });
  return { scroll: p.scrollHeight, client: p.clientHeight, sx: p.scrollWidth - p.clientWidth, leaves: leaves,
           viol: leaves.filter(l => l.w < l.mw - 1 || l.h < l.mh - 1).map(l => l.id),
           bar: (eb && !eb.hidden) ? eb.offsetHeight + 16 : 0, vis: leaves.length }; }"""
SHOW = """(() => { const f = n => n.t === 'l' ? (n.tabs.length > 1 ? 'l(' + n.tabs.join('+') + ')' : n.tabs[0]) : (n.d === 'col' ? 'c[' : 'r[') + n.c.map(f).join(',') + ']'; const t = SA.layout.getTree(); return t ? f(t) : ''; })()"""
USER_TREE = "c[stats,r[player,c[alerts,auction]],r[chat,events],r[mixer,systems]]"
SIZES = lambda r: {l["id"]: (l["w"], l["h"]) for l in r["leaves"]}

def open_stream(b, w, h, layout=USER_LAYOUT):
    pg = open_main(b, w, h, layout)
    pg.click('#nav a[data-p="stream"]'); pg.wait_for_timeout(400)
    return pg

def box(pg, sel):
    r = pg.evaluate("s => { const e = document.querySelector(s); if (!e) return null; const r = e.getBoundingClientRect(); return {x: r.left, y: r.top, w: r.width, h: r.height}; }", sel)
    return r

ZONE_AT = {"left": (0.08, 0.5), "right": (0.92, 0.5), "top": (0.5, 0.08), "bottom": (0.5, 0.92), "center": (0.5, 0.5)}
def grab_point(pg, bid):
    """Где «взять» блок: за заголовок, а если блок стоит вкладкой — за её ярлык"""
    r = box(pg, '.mod[data-id="%s"]:not([hidden]) > .mh h2' % bid) or box(pg, '.ltab[data-id="%s"]' % bid) or box(pg, '.modph[data-id="%s"] h2' % bid)
    return (r["x"] + 8, r["y"] + r["h"] / 2)

def drag_block(pg, src, tgt, zone, release=True):
    """Тянет блок src мышью на блок tgt в зону zone. Возвращает (зона, подпись) подсветки, которую видел пользователь."""
    sx, sy = grab_point(pg, src)
    t = box(pg, '.mod[data-id="%s"]:not([hidden])' % tgt) or box(pg, '.modph[data-id="%s"]' % tgt)
    tl = pg.evaluate("s => { const l = document.querySelector(s).closest('.lleaf'); const r = l.getBoundingClientRect(); return {x: r.left, y: r.top, w: r.width, h: r.height}; }",
                     '.mod[data-id="%s"]' % tgt)
    u, v = ZONE_AT[zone]
    pg.mouse.move(sx, sy); pg.mouse.down()
    pg.mouse.move(sx + 20, sy + 20, steps=3)
    pg.mouse.move(tl["x"] + tl["w"] * u, tl["y"] + tl["h"] * v, steps=8)
    seen = pg.evaluate("(() => { const e = document.querySelector('.ldrop'); return e && !e.hidden ? [e.dataset.zone, e.textContent] : null; })()")
    if release: pg.mouse.up(); pg.wait_for_timeout(120)
    return seen

def fit_at(b, w, h, name):
    pg = open_stream(b, w, h)
    r = pg.evaluate(FIT)
    check(r["scroll"] <= r["client"] + 1, "%dx%d: страница не прокручивается (%s из %s px)" % (w, h, r["scroll"], r["client"]))
    check(r["sx"] <= 0, "%dx%d: нет горизонтальной прокрутки" % (w, h))
    check(not r["viol"] and r["vis"] == 8, "%dx%d: все 8 блоков на месте, ни один не меньше своего предела (%s)" % (w, h, r["viol"]))
    fill(pg, apps=40, msgs=500); z = pg.evaluate(FIT)
    check(SIZES(z) == SIZES(r) and z["scroll"] <= z["client"] + 1, "%dx%d: 40 программ и 500 сообщений ничего не двигают" % (w, h))
    pg.screenshot(path=str(OUT / ("fit-%s.png" % name)))
    return pg, r

def compact_checks(b):
    print("Компактный вид: пользовательская раскладка умещается без прокрутки страницы")
    for w, h in ((1366, 768), (1600, 900), (1920, 1040)):
        pg, r = fit_at(b, w, h, "%dx%d" % (w, h)); pg.close()
    pg = open_stream(b, 1366, 768)
    q = pg.evaluate("""() => { const vis = s => { const e = document.querySelector(s); return !!e && e.offsetParent !== null && getComputedStyle(e).display !== 'none'; };
      const tops = (s) => [...document.querySelectorAll(s)].map(e => Math.round(e.getBoundingClientRect().top));
      const same = a => a.length > 1 && a.every(v => v === a[0]);
      return { cover: vis('.mod[data-id="player"] .cover'), nxt: vis('#nxt'), pbtn: vis('.mod[data-id="player"] .rbtns'), pvol: vis('#pvol'),
               st: tops('.mod[data-id="stats"] .st > div'), al: tops('.mod[data-id="alerts"] .qb'), au: tops('.mod[data-id="auction"] .qb'),
               small: vis('.mod[data-id="alerts"] .qb small'), npt: vis('#npt'), nps: vis('#nps'), pt: vis('#pt') }; }""")
    st1 = len(set(q["st"])) == 1
    check(st1, "счётчики в одну строку (верхи: %s)" % q["st"])
    check(not q["cover"] and not q["nxt"], "плеер без обложки и без очереди (обложка видна: %s, очередь видна: %s)" % (q["cover"], q["nxt"]))
    check(q["pbtn"] and q["pvol"] and q["npt"] and q["nps"] and q["pt"], "в плеере остались название, исполнитель, время, кнопки и громкость")
    check(len(set(q["al"])) == 1 and len(set(q["au"])) == 1, "кнопки алертов и аукциона в один ряд (%s и %s)" % (q["al"], q["au"]))
    check(not q["small"], "у кнопок алертов в тесном блоке убрана вторая строка-подпись")
    pg.close()
    pg = open_stream(b, 1920, 1040)
    q = pg.evaluate("""() => { const vis = s => { const e = document.querySelector(s); return !!e && e.offsetParent !== null && getComputedStyle(e).display !== 'none'; };
      return { cover: vis('.mod[data-id="player"] .cover'), small: vis('.mod[data-id="alerts"] .qb small') }; }""")
    check(q["cover"], "в просторном окне обложка плеера на месте")
    r = pg.evaluate(FIT)
    pg.set_viewport_size({"width": 1920, "height": 700}); pg.wait_for_timeout(400)
    low = pg.evaluate(FIT)
    check(low["scroll"] > low["client"] and not low["viol"], "в очень низком окне блоки остаются не меньше пределов, а прокручивается страница (%s из %s px)" % (low["scroll"], low["client"]))
    pg.set_viewport_size({"width": 1920, "height": 1040}); pg.wait_for_timeout(400)
    back = pg.evaluate(FIT)
    check(back["scroll"] <= back["client"] + 1 and SIZES(back) == SIZES(r), "при возврате размера окна всё как было")
    pg.close()
    print("  раскладка из девяти блоков (по умолчанию)")
    pg = open_stream(b, 1920, 1040, None)
    r = pg.evaluate(FIT)
    check(r["vis"] == 9 and r["scroll"] <= r["client"] + 1 and not r["viol"], "1920x1040: все 9 блоков умещаются без прокрутки (%s из %s px)" % (r["scroll"], r["client"]))
    pg.close()
    pg = open_stream(b, 1366, 768, None)
    r = pg.evaluate(FIT)
    check(r["vis"] == 9 and not r["viol"], "1366x768: 9 блоков не меньше своих пределов (прокрутка страницы допустима: %s из %s px)" % (r["scroll"], r["client"]))
    pg.close()

def resize_checks(b):
    print("Двигаемые границы")
    pg = open_stream(b, 1600, 900)
    check(pg.evaluate(SHOW) == USER_TREE, "дерево из старой раскладки: %s" % pg.evaluate(SHOW))
    check(pg.evaluate("document.querySelectorAll('.lgut').length") > 0 and pg.evaluate("[...document.querySelectorAll('.lgut')].every(g => g.tabIndex === -1)"),
          "вне режима правки границы есть, но не берутся (tabindex -1)")
    rest = SIZES(pg.evaluate(FIT))   # размеры в покое (в режиме правки внизу появляется панель и блоки чуть ниже)
    pg.click('#de'); pg.wait_for_timeout(200)
    before = SIZES(pg.evaluate(FIT))
    g = box(pg, '.lsplit.lr > .lgut')
    pg.mouse.move(g["x"] + 7, g["y"] + g["h"] / 2); pg.mouse.down(); pg.mouse.move(g["x"] + 107, g["y"] + g["h"] / 2, steps=6)
    mid = SIZES(pg.evaluate(FIT))
    check(abs(mid["player"][0] - before["player"][0] - 100) <= 2 and abs(mid["alerts"][0] - before["alerts"][0] + 100) <= 2,
          "граница плеер | алерты идёт за мышью (плеер %s→%s, алерты %s→%s px)" % (before["player"][0], mid["player"][0], before["alerts"][0], mid["alerts"][0]))
    pg.mouse.up(); pg.wait_for_timeout(100)
    after = pg.evaluate(FIT); sz = SIZES(after)
    check(sz["player"] == mid["player"] and sz["chat"] == before["chat"], "после отпускания размеры остаются, чужие панели не сдвинулись")
    check(sz["stats"][1] == before["stats"][1] and sz["alerts"][1] == before["alerts"][1], "высота при этом не меняется")
    # до упора вправо: плеер растёт, алерты упираются в нижний предел и не схлопываются
    g = box(pg, '.lsplit.lr > .lgut')
    pg.mouse.move(g["x"] + 7, g["y"] + g["h"] / 2); pg.mouse.down(); pg.mouse.move(g["x"] + 3000, g["y"] + g["h"] / 2, steps=6); pg.mouse.up(); pg.wait_for_timeout(100)
    far = pg.evaluate(FIT); fz = SIZES(far)
    mw = [l["mw"] for l in far["leaves"] if l["id"] == "alerts"][0]
    check(abs(fz["alerts"][0] - mw) <= 1 and not far["viol"], "до упора вправо: алерты остановились на нижнем пределе %s px (сейчас %s)" % (mw, fz["alerts"][0]))
    g = box(pg, '.lsplit.lr > .lgut')
    pg.mouse.move(g["x"] + 7, g["y"] + g["h"] / 2); pg.mouse.down(); pg.mouse.move(g["x"] - 3000, g["y"] + g["h"] / 2, steps=6); pg.mouse.up(); pg.wait_for_timeout(100)
    far = pg.evaluate(FIT); fz = SIZES(far)
    mw = [l["mw"] for l in far["leaves"] if l["id"] == "player"][0]
    check(abs(fz["player"][0] - mw) <= 1 and not far["viol"], "до упора влево: плеер остановился на нижнем пределе %s px (сейчас %s)" % (mw, fz["player"][0]))
    # горизонтальная граница между рядом «Чат | События» и рядом «Микшер | Системы»
    gs = pg.evaluate("[...document.querySelectorAll('#dash > .lsplit > .lgut')].map(g => { const r = g.getBoundingClientRect(); return {x: r.left, y: r.top, w: r.width, h: r.height}; })")
    g = gs[2]; h0 = SIZES(pg.evaluate(FIT))
    pg.mouse.move(g["x"] + 50, g["y"] + 7); pg.mouse.down(); pg.mouse.move(g["x"] + 50, g["y"] + 7 + 30, steps=5); pg.mouse.up(); pg.wait_for_timeout(100)
    h1 = SIZES(pg.evaluate(FIT))
    check(abs(h1["chat"][1] - h0["chat"][1] - 30) <= 2 and abs(h1["mixer"][1] - h0["mixer"][1] + 30) <= 2,
          "граница тянется вниз (чат %s→%s, микшер %s→%s px)" % (h0["chat"][1], h1["chat"][1], h0["mixer"][1], h1["mixer"][1]))
    g = pg.evaluate("(() => { const r = [...document.querySelectorAll('#dash > .lsplit > .lgut')][2].getBoundingClientRect(); return {x: r.left, y: r.top}; })()")
    pg.mouse.move(g["x"] + 50, g["y"] + 7); pg.mouse.down(); pg.mouse.move(g["x"] + 50, g["y"] - 3000, steps=5); pg.mouse.up(); pg.wait_for_timeout(100)
    h2 = pg.evaluate(FIT)
    mh = [l["mh"] for l in h2["leaves"] if l["id"] == "chat"][0]
    check(abs(SIZES(h2)["chat"][1] - mh) <= 1 and not h2["viol"], "до упора вверх: чат не схлопывается в ноль, остановился на %s px" % mh)
    # ряд, уже стоящий на нижнем пределе («Плеер | Алерты + Аукцион»), граница под «Счётчиками» не отдаёт
    g = pg.evaluate("(() => { const r = [...document.querySelectorAll('#dash > .lsplit > .lgut')][0].getBoundingClientRect(); return {x: r.left, y: r.top}; })()")
    s0 = SIZES(pg.evaluate(FIT))
    pg.mouse.move(g["x"] + 50, g["y"] + 7); pg.mouse.down(); pg.mouse.move(g["x"] + 50, g["y"] + 300, steps=5); pg.mouse.up(); pg.wait_for_timeout(100)
    s1 = pg.evaluate(FIT)
    check(SIZES(s1)["alerts"][1] >= 94 and SIZES(s1)["auction"][1] >= 84 and not s1["viol"], "граница под «Счётчиками» не сжимает нижний ряд меньше его предела")
    # с клавиатуры
    w0 = SIZES(pg.evaluate(FIT))["chat"][0]
    pg.focus('.lsplit.lr > .lgut:nth-of-type(1)') if False else None
    pg.evaluate("[...document.querySelectorAll('.lsplit.lr > .lgut')][1].focus()")
    pg.keyboard.press("ArrowRight"); pg.keyboard.press("ArrowRight")
    w1 = SIZES(pg.evaluate(FIT))["chat"][0]
    check(abs(w1 - w0 - 40) <= 2, "стрелки двигают границу (чат %s→%s px, два нажатия по 20)" % (w0, w1))
    pg.screenshot(path=str(OUT / "layout-resized.png"))
    pg.click('#ec'); pg.wait_for_timeout(200)
    c = pg.evaluate(FIT)
    check(SIZES(c) == rest, "«Отменить»: размеры вернулись как были (%s → %s)" % (rest, SIZES(c)))
    pg.close()

def snap_checks(b):
    print("Прилипание границ к линиям других границ (как направляющие в Photoshop)")
    pg = open_stream(b, 1400, 800)
    pg.evaluate("""() => { SA.layout.setTree({t:'s', d:'col', z:[0.5,0.5], c:[
      {t:'s', d:'row', z:[0.40,0.60], c:[{t:'l', tabs:['chat'], a:'chat'}, {t:'l', tabs:['events'], a:'events'}]},
      {t:'s', d:'row', z:[0.55,0.45], c:[{t:'l', tabs:['mixer'], a:'mixer'}, {t:'l', tabs:['systems'], a:'systems'}]}]}); }""")
    pg.click('#de'); pg.wait_for_timeout(200)
    GX = "(i) => { const g = [...document.querySelectorAll('.lsplit.lr > .lgut')][i].getBoundingClientRect(); return [g.left + g.width / 2, g.top + g.height / 2]; }"
    GUIDE = "(() => { const e = document.querySelector('.lguide'); if (!e || e.hidden) return null; const r = e.getBoundingClientRect(); return [r.left, r.height]; })()"
    a = pg.evaluate(GX, 0); o = pg.evaluate(GX, 1)
    pg.mouse.move(a[0], a[1]); pg.mouse.down(); pg.mouse.move(o[0] - 5, a[1], steps=8)
    now = pg.evaluate(GX, 0)[0]; gd = pg.evaluate(GUIDE)
    check(abs(now - o[0]) <= 1, "граница в 5 px от чужой линии прилипает к ней (%.1f → %.1f)" % (now, o[0]))
    check(gd is not None and abs(gd[0] - o[0]) <= 1.5, "направляющая показана на этой линии: %s" % (gd,))
    gh = pg.evaluate("document.querySelector('.lsplit.lr > .lgut').getBoundingClientRect().height")
    check(gd is not None and gd[1] > gh * 1.5, "направляющая тянется через оба ряда (высота %s, граница %s px)" % (gd and round(gd[1]), round(gh)))
    pg.mouse.move(o[0] + 20, a[1], steps=6); now = pg.evaluate(GX, 0)[0]
    check(abs(now - (o[0] + 20)) <= 1 and pg.evaluate(GUIDE) is None, "дальше порога (8 px) граница отлипает, направляющая гаснет (%.1f)" % now)
    pg.mouse.up()
    check(pg.evaluate(GUIDE) is None, "после отпускания направляющей нет")
    a = pg.evaluate(GX, 0); o = pg.evaluate(GX, 1); pg.keyboard.down("Alt")
    pg.mouse.move(a[0], a[1]); pg.mouse.down(); pg.mouse.move(o[0] - 4, a[1], steps=8)
    now = pg.evaluate(GX, 0)[0]
    check(abs(now - (o[0] - 4)) <= 1 and pg.evaluate(GUIDE) is None, "с зажатым Alt прилипания нет (%.1f, чужая линия %.1f)" % (now, o[0]))
    pg.mouse.up(); pg.keyboard.up("Alt")
    # границы внутри двигающихся панелей целями не служат (они сдвигаются вместе): внешняя граница не липнет к внутренней
    pg.evaluate("""() => { SA.layout.setTree({t:'s', d:'row', z:[0.5,0.5], c:[
      {t:'s', d:'row', z:[0.5,0.5], c:[{t:'l', tabs:['chat'], a:'chat'}, {t:'l', tabs:['events'], a:'events'}]},
      {t:'l', tabs:['mixer'], a:'mixer'}]}); }""")
    pg.wait_for_timeout(100)
    gs = pg.evaluate("[...document.querySelectorAll('.lsplit.lr > .lgut')].map(g => { const r = g.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })")
    outer = max(gs, key=lambda g: g[0])
    pg.mouse.move(*outer); pg.mouse.down()
    seen = False
    for k in range(1, 40):
        pg.mouse.move(outer[0] - k * 5, outer[1])
        if pg.evaluate(GUIDE) is not None: seen = True
    check(not seen, "внутренняя граница двигается вместе с панелью и целью не служит: направляющей нет")
    pg.mouse.up(); pg.close()

def dock_checks(b):
    print("Докинг: блок «Состояние систем» бросаем на «Чат» в каждую из пяти зон")
    expect = {
        "left":   ("left",   "c[stats,r[player,c[alerts,auction]],r[systems,chat,events],mixer]"),
        "right":  ("right",  "c[stats,r[player,c[alerts,auction]],r[chat,systems,events],mixer]"),
        "top":    ("top",    "c[stats,r[player,c[alerts,auction]],r[c[systems,chat],events],mixer]"),
        "bottom": ("bottom", "c[stats,r[player,c[alerts,auction]],r[c[chat,systems],events],mixer]"),
        "center": ("center", "c[stats,r[player,c[alerts,auction]],r[l(chat+systems),events],mixer]"),
    }
    for zone, (zn, tree) in expect.items():
        pg = open_stream(b, 1920, 1040)
        pg.click('#de'); pg.wait_for_timeout(200)
        seen = drag_block(pg, "systems", "chat", zone)
        got = pg.evaluate(SHOW)
        check(seen and seen[0] == zn, "зона «%s»: во время перетаскивания подсвечено «%s» (%s)" % (zone, zn, seen))
        check(got == tree, "зона «%s»: дерево стало %s" % (zone, got))
        r = pg.evaluate(FIT)
        check(not r["viol"] and r["sx"] <= 0, "зона «%s»: блоки не меньше пределов, нет боковой прокрутки" % zone)
        ids = pg.evaluate("[...document.querySelectorAll('#dash .lleaf .mod')].map(e => e.dataset.id).sort().join()")
        check(ids == "alerts,auction,chat,events,mixer,player,stats,systems", "зона «%s»: все блоки целы, ни один не пропал и не удвоился" % zone)
        if zone in ("left", "top"): pg.screenshot(path=str(OUT / ("dock-%s.png" % zone)))
        pg.close()
    print("Докинг: Escape отменяет, бросок мимо ничего не меняет, блок на самого себя нельзя, по краю окна")
    pg = open_stream(b, 1920, 1040)
    pg.click('#de'); pg.wait_for_timeout(200)
    drag_block(pg, "systems", "chat", "left", release=False); pg.keyboard.press("Escape"); pg.mouse.up(); pg.wait_for_timeout(100)
    check(pg.evaluate(SHOW) == USER_TREE and pg.evaluate("!document.querySelector('.ldrop') || document.querySelector('.ldrop').hidden"), "Escape: блок остался на месте, подсветка исчезла")
    sx, sy = grab_point(pg, "systems"); pg.mouse.move(sx, sy); pg.mouse.down(); pg.mouse.move(sx + 30, sy + 30, steps=3)
    pg.mouse.move(5, 5, steps=4); pg.mouse.up(); pg.wait_for_timeout(100)
    check(pg.evaluate(SHOW) == USER_TREE, "бросок мимо блоков (за пределами окна): ничего не изменилось")
    seen = drag_block(pg, "systems", "systems", "left")
    check(seen is None and pg.evaluate(SHOW) == USER_TREE, "блок на самого себя бросить нельзя: подсветки нет, дерево прежнее")
    d = box(pg, '#dash'); sx, sy = grab_point(pg, "chat")
    pg.mouse.move(sx, sy); pg.mouse.down(); pg.mouse.move(sx + 30, sy + 30, steps=3); pg.mouse.move(d["x"] + d["w"] - 5, d["y"] + d["h"] / 2, steps=8)
    seen = pg.evaluate("(() => { const e = document.querySelector('.ldrop'); return e && !e.hidden ? [e.dataset.zone, e.textContent] : null; })()")
    pg.mouse.up(); pg.wait_for_timeout(120)
    t = pg.evaluate(SHOW)
    check(seen and seen[0] == "right" and t.startswith("r[") and t.endswith(",chat]"), "по правому краю окна: chat стал панелью во всю высоту (%s, %s)" % (seen, t))
    r = pg.evaluate(FIT)
    check(not r["viol"] and r["sx"] <= 0, "после броска к краю окна пределы целы")
    pg.close()
    print("Без режима правки перетаскивание не работает")
    pg = open_stream(b, 1920, 1040)
    drag_block(pg, "systems", "chat", "left")
    check(pg.evaluate(SHOW) == USER_TREE, "вне режима «Изменить раскладку» блок не переносится")
    pg.close()

def tab_checks(b):
    print("Вкладки")
    pg = open_stream(b, 1920, 1040)
    pg.click('#de'); pg.wait_for_timeout(200)
    drag_block(pg, "systems", "chat", "center")
    tabs = pg.evaluate("[...document.querySelectorAll('.ltab')].map(e => e.dataset.id + (e.classList.contains('on') ? '*' : ''))")
    check(tabs == ["chat", "systems*"], "в панели две вкладки, открыта «Состояние систем»: %s" % tabs)
    st = pg.evaluate("""() => { const h = id => document.querySelector('.mod[data-id="' + id + '"]').hidden;
      const vis = id => { const e = document.querySelector('.mod[data-id="' + id + '"]'); return e.offsetParent !== null && e.getBoundingClientRect().height > 50; };
      return { chatHidden: h('chat'), sysHidden: h('systems'), sysVis: vis('systems'), chatVis: vis('chat'), hdr: getComputedStyle(document.querySelector('.mod[data-id="systems"] > .mh')).display }; }""")
    check(st["chatHidden"] and not st["sysHidden"] and st["sysVis"] and not st["chatVis"], "виден только открытый блок, второй спрятан атрибутом hidden")
    check(st["hdr"] == "none", "в панели с вкладками заголовок блока не дублирует ярлык")
    r = pg.evaluate(FIT)
    check(not r["viol"], "панель с вкладками не меньше предела (полоса вкладок учтена)")
    pg.screenshot(path=str(OUT / "tabs.png"))
    pg.click('.ltab[data-id="chat"]'); pg.wait_for_timeout(150)
    check(pg.evaluate("document.querySelector('.mod[data-id=\"systems\"]').hidden && !document.querySelector('.mod[data-id=\"chat\"]').hidden"), "щелчок по ярлыку «Чат» открывает чат")
    check(pg.evaluate("!!document.querySelector('#ch') && !!document.querySelector('#ci') && document.querySelector('#ch').closest('.mod').dataset.id === 'chat'"), "внутри блока чата всё на месте (#ch, #ci)")
    # вкладку тянут за ярлык и ставят рядом: из панели с вкладками уходит одна
    drag_block(pg, "systems", "events", "bottom")
    check(pg.evaluate(SHOW) == "c[stats,r[player,c[alerts,auction]],r[chat,c[events,systems]],mixer]", "вкладку «Состояние систем» вытащили и поставили под «События»: %s" % pg.evaluate(SHOW))
    check(pg.evaluate("document.querySelectorAll('.ltabs').length") == 0, "в панели остался один блок: полоса вкладок исчезла")
    # «Убрать» у блока во вкладках
    drag_block(pg, "mixer", "chat", "center")
    pg.click('.ltr button[data-rm]'); pg.wait_for_timeout(150)
    check(pg.evaluate(SHOW) == "c[stats,r[player,c[alerts,auction]],r[chat,c[events,systems]]]" and pg.evaluate("DS.hidden.join()") == "scenes,mixer",
          "«×» в полосе вкладок убирает открытый блок (микшер): %s, убраны: %s" % (pg.evaluate(SHOW), pg.evaluate("DS.hidden.join()")))
    pg.close()

def edit_checks(b):
    print("«Блоки», «Применить», «Отменить», «Сбросить», вынос в окно")
    pg = open_stream(b, 1600, 900)
    r0 = pg.evaluate(FIT)
    pg.click('#db'); pg.wait_for_timeout(150)
    pg.click('#bml button[data-b="scenes"]'); pg.wait_for_timeout(200)
    t = pg.evaluate(SHOW)
    check(t.endswith(",scenes]") or t.startswith("c[") and "scenes" in t, "кнопка «Блоки»: блок «Ссылки для сцен» вернулся в окно (%s)" % t)
    r1 = pg.evaluate(FIT)
    check(r1["vis"] == 9 and not r1["viol"], "после возврата блока все 9 на месте и не меньше пределов (прокрутка страницы: %s из %s px)" % (r1["scroll"], r1["client"]))
    saves = pg.evaluate("window.__calls.filter(c => c[0] === 'dash_layout_save').length")
    check(saves == 1, "«Блоки» вне режима правки сохраняют раскладку сразу, одним вызовом (вызовов: %s)" % saves)
    pg.click('#bml button[data-b="scenes"]'); pg.wait_for_timeout(150)
    check(pg.evaluate(SHOW) == USER_TREE, "блок убрали ещё раз: дерево как раньше")
    pg.keyboard.press("Escape"); pg.click('#bm .box button >> nth=-1') if False else None
    pg.evaluate("document.querySelector('#bm').classList.remove('on')")
    pg.click('#de'); pg.wait_for_timeout(150)
    pg.click('.mod[data-id="events"] button[data-rm]'); pg.wait_for_timeout(150)
    check(pg.evaluate(SHOW) == "c[stats,r[player,c[alerts,auction]],chat,r[mixer,systems]]", "«×» убрал «События»: чат занял всю строку (%s)" % pg.evaluate(SHOW))
    check(not pg.evaluate(FIT)["viol"], "блоки не меньше пределов")
    pg.click('#ec'); pg.wait_for_timeout(200)
    c = pg.evaluate(FIT)
    check(pg.evaluate(SHOW) == USER_TREE and pg.evaluate("DS.hidden.join()") == "scenes" and c["bar"] == 0 and c["scroll"] <= c["client"] + 1,
          "«Отменить»: дерево, список убранных блоков и размеры вернулись, панель закрыта (%s)" % pg.evaluate(SHOW))
    check(SIZES(c) == SIZES(r0), "«Отменить»: размеры панелей те же, что до правки")
    pg.click('#de'); pg.wait_for_timeout(150)
    drag_block(pg, "systems", "chat", "left")
    pg.click('#ea'); pg.wait_for_timeout(300)
    check(pg.evaluate("document.querySelector('#eb').hidden") and pg.evaluate(SHOW) != USER_TREE, "«Применить»: режим правки закрыт, раскладка осталась")
    saved_args = pg.evaluate("window.__calls.filter(c => c[0] === 'dash_layout_save').map(c => c[1].layout)")
    toast = pg.evaluate("document.querySelector('#toast') ? document.querySelector('#toast').textContent : ''")
    check(len(saved_args) >= 1 and saved_args[-1].get("tree") and "до закрытия" not in toast and "сохранена" in toast,
          "«Применить» отправляет Rust дерево вместе со старыми полями и говорит «сохранена» (сообщение: %s)" % toast)
    check(json.dumps(saved_args[-1]["tree"], sort_keys=True) == json.dumps(pg.evaluate("SA.layout.getTree()"), sort_keys=True), "отправлено именно то дерево, что на экране")
    pg.click('#de'); pg.click('#dr'); pg.wait_for_timeout(200)
    check(pg.evaluate(SHOW).startswith("c[stats,r[player,c[alerts,chat]]") and pg.evaluate("DS.hidden.length") == 0, "«Сбросить»: раскладка по умолчанию, все 9 блоков (%s)" % pg.evaluate(SHOW))
    pg.click('#ec'); pg.wait_for_timeout(150)
    pg.close()
    print("  вынос блока в окно (заглушка): заглушка «Вернуть сюда» стоит на месте блока")
    pg = open_stream(b, 1600, 900)
    before = SIZES(pg.evaluate(FIT))
    pg.click('.mod[data-id="chat"] button[data-po]'); pg.wait_for_timeout(250)
    ph = pg.evaluate("(() => { const p = document.querySelector('.modph'); return p ? [p.textContent, p.dataset.id, p.closest('.lleaf') !== null, document.querySelector('.mod[data-id=\"chat\"]').hidden] : null; })()")
    check(ph and "Открыт в отдельном окне" in ph[0] and ph[1] == "chat" and ph[2] and ph[3], "на месте чата заглушка «Открыт в отдельном окне», сам блок спрятан")
    check(SIZES(pg.evaluate(FIT)).get("chat") == before["chat"], "панель заглушки того же размера, что была у чата")
    pg.click('#de'); pg.wait_for_timeout(150)
    drag_block(pg, "chat", "mixer", "top")
    check(pg.evaluate("document.querySelector('.modph') !== null") and pg.evaluate(SHOW) == "c[stats,r[player,c[alerts,auction]],events,r[c[chat,mixer],systems]]".replace("events,", "events,"),
          "заглушку можно перетащить как обычный блок (%s)" % pg.evaluate(SHOW))
    pg.click('#ec'); pg.wait_for_timeout(150)
    pg.click('.modph button'); pg.wait_for_timeout(250)
    check(pg.evaluate("document.querySelector('.modph') === null && !document.querySelector('.mod[data-id=\"chat\"]').hidden"), "«Вернуть сюда»: чат снова на месте")
    check(SIZES(pg.evaluate(FIT)) == before, "размеры панелей после возврата те же")
    pg.close()

def saved_layout(tree=None, hidden=("scenes",), extra=""):
    """Скрипт, который подсовывает «сохранённую в Rust» раскладку (как при перезапуске программы)"""
    lay = {"order": ["stats","player","alerts","auction","chat","events","mixer","systems","scenes"],
           "span": {"stats":6,"player":3,"alerts":3,"auction":3,"chat":3,"events":3,"mixer":3,"systems":3,"scenes":3}, "hidden": list(hidden)}
    if tree is not None: lay["tree"] = tree
    lay.update(json.loads(extra) if extra else {})
    return ("const __old = window.__TAURI__.tauri.invoke;\n"
            "window.__TAURI__.tauri.invoke = (cmd, args) => cmd === 'dash_layout_get' ? Promise.resolve({saved: true, layout: %s}) : __old(cmd, args);" % json.dumps(lay))

L = lambda *t: {"t": "l", "tabs": list(t), "a": t[0]}
S = lambda d, c, z: {"t": "s", "d": d, "c": c, "z": z}

def persist_checks(b):
    print("Этап 3: сохранённое дерево, неполное и испорченное дерево, пресеты")
    tree = S("row", [S("col", [L("stats"), {"t": "l", "tabs": ["chat", "events"], "a": "events"}], [0.3, 0.7]), S("col", [L("player"), L("alerts"), L("auction"), L("mixer"), L("systems")], [0.2] * 5)], [0.6, 0.4])
    pg = open_stream(b, 1600, 900, saved_layout(tree))
    got = pg.evaluate(SHOW)
    check(got == "r[c[stats,l(chat+events)],c[player,alerts,auction,mixer,systems]]", "сохранённое дерево вернулось после «перезапуска»: %s" % got)
    check(pg.evaluate("document.querySelector('.ltab.on').dataset.id") == "events", "открытая вкладка запомнилась")
    z = pg.evaluate("SA.layout.getTree().z")
    check(abs(z[0] - 0.6) < 1e-9, "доли запомнились (%s)" % z)
    check(pg.evaluate("DS.hidden.join()") == "scenes", "убранный блок остался убранным")
    r = pg.evaluate(FIT); check(not r["viol"] and r["vis"] == 7, "7 панелей на экране, ни одна не меньше предела")
    pg.close()
    # в дереве не хватает видимого блока (mixer) — он добавляется сам и не пропадает
    t2 = S("col", [L("stats"), L("chat"), L("events")], [0.2, 0.4, 0.4])
    pg = open_stream(b, 1600, 900, saved_layout(t2, hidden=("scenes", "systems")))
    ids = pg.evaluate("SA.layout.ids().sort().join()")
    check(ids == "alerts,auction,chat,events,mixer,player,stats", "недостающие блоки добавились, убранные не вернулись: %s" % ids)
    pg.close()
    # испорченное дерево — раскладка строится из старых полей
    pg = open_stream(b, 1600, 900, saved_layout({"t": "zzz", "c": 5}))
    check(pg.evaluate(SHOW) == USER_TREE, "негодное дерево заменено деревом из order/span/hidden")
    pg.close()
    pg = open_stream(b, 1600, 900, saved_layout(L("chat"), hidden=("chat",)))
    check(pg.evaluate(SHOW) == "c[stats,r[player,c[alerts,auction]],r[events,mixer],r[systems,scenes]]", "убранный блок не появляется из сохранённого дерева; негодное дерево заменено старыми полями (%s)" % pg.evaluate(SHOW))
    pg.close()
    # пресеты
    pg = open_stream(b, 1366, 768)
    check(pg.evaluate("document.querySelectorAll('#eb [data-pr]').length") == 2 and pg.evaluate("document.querySelector('#eb').hidden"), "кнопки пресетов лежат в панели правки, вне правки её нет")
    pg.click('#de'); pg.wait_for_timeout(150)
    pg.click('#eb [data-pr="chat"]'); pg.wait_for_timeout(200)
    check(pg.evaluate(SHOW) == "chat" and pg.evaluate("DS.hidden.length") == 8, "«Только чат»: один чат на всё окно (%s, убрано блоков: %s)" % (pg.evaluate(SHOW), pg.evaluate("DS.hidden.length")))
    r = pg.evaluate(FIT); check(r["vis"] == 1 and not r["viol"] and r["scroll"] <= r["client"] + 1 and r["sx"] <= 0, "«Только чат» умещается в 1366x768")
    pg.screenshot(path=str(OUT / "preset-chat.png"))
    pg.click('#eb [data-pr="stream"]'); pg.wait_for_timeout(200)
    check(pg.evaluate(SHOW) == USER_TREE and pg.evaluate("DS.hidden.join()") == "scenes", "«Стрим»: раскладка из этапа 1 (%s)" % pg.evaluate(SHOW))
    pg.click('#eb [data-pr="chat"]'); pg.click('#ec'); pg.wait_for_timeout(200)
    check(pg.evaluate(SHOW) == USER_TREE and pg.evaluate("DS.hidden.join()") == "scenes", "«Отменить» после пресета возвращает прежнюю раскладку")
    pg.click('#de'); pg.click('#eb [data-pr="chat"]'); pg.click('#ea'); pg.wait_for_timeout(250)
    sv = pg.evaluate("window.__calls.filter(c => c[0] === 'dash_layout_save').map(c => c[1].layout)")
    check(len(sv) == 1 and sv[0]["tree"] == {"t": "l", "tabs": ["chat"], "a": "chat"} and len(sv[0]["hidden"]) == 8, "«Применить» после пресета сохраняет дерево из одного чата")
    pg.click('#db'); pg.wait_for_timeout(100)
    pg.click('#bml button[data-b="events"]'); pg.wait_for_timeout(200)
    check(pg.evaluate(SHOW) in ("r[chat,events]", "c[chat,events]") and pg.evaluate("DS.hidden.indexOf('events')") == -1, "из «Только чат» блок возвращается кнопкой «Блоки» (%s)" % pg.evaluate(SHOW))
    sv = pg.evaluate("window.__calls.filter(c => c[0] === 'dash_layout_save').length")
    check(sv == 2, "«Блоки» сохраняют раскладку сразу")
    pg.close()

def narrow_checks(b):
    print("Узкое окно ≤1000 px работает по-старому")
    pg = open_stream(b, 900, 700)
    n = pg.evaluate("""() => { const d = document.querySelector('#dash'), ls = [...d.querySelectorAll('.lleaf')].map(l => { const r = l.getBoundingClientRect(); return [r.left, r.width, r.height]; });
      return { n: ls.length, oneCol: ls.every(l => Math.abs(l[0] - ls[0][0]) < 1 && Math.abs(l[1] - ls[0][1]) < 1), mh: getComputedStyle(d.querySelector('.lleaf')).minHeight,
               feed: Math.round(document.querySelector('#ch').getBoundingClientRect().height), gut: [...d.querySelectorAll('.lgut')].every(g => getComputedStyle(g).display === 'none'),
               page: d.getBoundingClientRect().height > innerHeight, sx: document.querySelector('#stream').scrollWidth - document.querySelector('#stream').clientWidth,
               cq: getComputedStyle(document.querySelector('.lbody')).containerType }; }""")
    check(n["n"] == 8 and n["oneCol"], "все панели в одной колонке (%s штук)" % n["n"])
    check(n["mh"] in ("0px", "auto", "normal") and n["gut"] and n["cq"] == "normal", "нижних пределов, границ и контейнерных правил в узком окне нет")
    check(n["feed"] == 210, "лента чата 210 px, как раньше (сейчас %s)" % n["feed"])
    check(n["page"] and n["sx"] <= 0, "страница прокручивается вниз, вбок — нет")
    pg.click('#de'); pg.wait_for_timeout(150)
    drag_block(pg, "systems", "chat", "left")
    check(not pg.evaluate("document.querySelector('.ldrop') && !document.querySelector('.ldrop').hidden"), "после броска подсветки не осталось")
    pg.close()
    pg = open_stream(b, 1100, 700)
    r = pg.evaluate(FIT)
    check(r["sx"] <= 0 and not r["viol"], "1100x700: боковой прокрутки нет, пределы целы")
    pg.close()

def main():
    with sync_playwright() as p:
        b = p.chromium.launch()
        for w, h in ((1280, 800), (900, 700)):
            print("Окно стримера, %dx%d" % (w, h))
            pg = open_main(b, w, h)
            pg.click('#nav a[data-p="stream"]'); pg.wait_for_timeout(300)
            a = pg.evaluate(M)
            fill(pg, apps=8, msgs=60); mid = pg.evaluate(M)   # «уже довольно много»
            fill(pg, apps=40, msgs=500); z = pg.evaluate(M)   # «очень много»
            print("   до:", a); print("   после:", z)
            check(z["feed"] == a["feed"] and z["chat"] == a["chat"], "лента и блок чата не выросли (%s→%s и %s→%s px)" % (a["feed"], z["feed"], a["chat"], z["chat"]))
            check(z["mx2"] <= 320, "список микшера не выше 320 px (сейчас %s px при 40 программах)" % z["mx2"])
            check(abs(z["dash"] - mid["dash"]) <= 2 and abs(z["mixer"] - mid["mixer"]) <= 2, "при 40 программах и 500 сообщениях раскладка такая же, как при 8 и 60 (%s и %s px)" % (z["dash"], mid["dash"]))
            check(z["page"] == a["page"] and z["main"] == a["main"], "окно программы не изменилось (страница %s, рабочая область %s)" % (z["page"], z["main"]))
            check(z["feedKids"] <= 50, "в ленте не больше 50 строк (%s)" % z["feedKids"])
            sw = pg.evaluate("(() => { const f = document.querySelector('#ch'); return [f.scrollWidth, f.clientWidth]; })()")
            check(sw[0] <= sw[1], "в ленте нет горизонтальной прокрутки (%s из %s)" % (sw[0], sw[1]))
            pg.screenshot(path=str(OUT / ("stress-stream-%d.png" % w)))
            pg.close()
        compact_checks(b)
        resize_checks(b)
        snap_checks(b)
        dock_checks(b)
        tab_checks(b)
        edit_checks(b)
        persist_checks(b)
        narrow_checks(b)
        print("Страница «Микшер», 40 программ")
        pg = open_main(b, 1280, 800)
        pg.click('#nav a[data-p="mixer"]'); pg.wait_for_timeout(200)
        a = pg.evaluate(M)
        pg.evaluate("v => window.__emit('mixer-changed', v)", view(40)); pg.wait_for_timeout(300)
        z = pg.evaluate(M)
        check(z["page"] == a["page"] and z["main"] == a["main"], "окно программы не растёт; список прокручивается внутри рабочей области (%s→%s)" % (a["page"], z["page"]))
        pg.close()
        print("Вынесенное окно чата 420x520")
        pg = b.new_page(viewport={"width": 420, "height": 520})
        pg.on("pageerror", lambda e: problems.append("JS-ошибка: %s" % e))
        pg.add_init_script(STUB)
        pg.goto("file://%s/frontend/popout.html?b=chat" % ROOT); pg.wait_for_timeout(500)
        for i in range(1, 501): pg.evaluate("m => window.__emit('chat-message', m)", msg(i, long=(i % 7 == 0)))
        pg.wait_for_timeout(300)
        r = pg.evaluate("({page: document.documentElement.scrollHeight, win: innerHeight, kids: document.querySelector('#ch').children.length})")
        check(r["page"] <= r["win"], "окно не растёт: высота страницы %s при окне %s" % (r["page"], r["win"]))
        check(r["kids"] <= 50, "строк в ленте не больше 50 (%s)" % r["kids"])
        pg.screenshot(path=str(OUT / "stress-popout.png"))
        b.close()
    print("\nИТОГ:", "всё в порядке" if not problems else "ПРОБЛЕМЫ: %d" % len(problems))
    for t in problems: print(" -", t)
    sys.exit(1 if problems else 0)
main()
