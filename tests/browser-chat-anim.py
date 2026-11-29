"""Проверка анимаций появления сообщений чата в настоящем браузере (Chromium через Playwright).

Для КАЖДОГО эффекта появления: создаёт чат, присылает сообщение и проверяет по DOM, что
  • у нового блока включена именно эта анимация, а по окончании блок стоит ровно на месте (без остаточного transform/clip/filter);
  • пока блок появляется, соседние сообщения плавно «подъезжают» (translate), а при выключенной настройке — нет;
  • режим «По очереди» запускает отдельные анимации у значка, ника и текста;
  • исчезновение (4 способа) доходит до удаления блока;
  • на странице нет ошибок.
Кадры «в середине движения» сохраняются в tests/out/chat-anim.png.
Запуск: python3 tests/browser-chat-anim.py   (нужны python3 и playwright с Chromium; в обычной работе программы не участвует)"""
import pathlib, sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
JS = ROOT / "frontend" / "js"
OUT = ROOT / "tests" / "out"; OUT.mkdir(exist_ok=True)
EFFECTS = ["up", "down", "left", "right", "scale", "fade", "pop", "flip", "wipe", "skew", "drop", "stamp", "blur", "tilt"]
HTML = """<!doctype html><meta charset="utf-8"><body style="margin:0;background:linear-gradient(135deg,#232a3b,#0f131c);font-family:Segoe UI,Arial,sans-serif">
<div id="grid" style="display:grid;grid-template-columns:repeat(5,250px);gap:10px;padding:10px"></div></body>"""

def main():
    problems = []
    with sync_playwright() as p:
        b = p.chromium.launch(); pg = b.new_page(viewport={"width": 1320, "height": 900})
        errs = []
        pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.on("console", lambda m: errs.append(m.text) if m.type == "error" else None)
        pg.set_content(HTML)
        for f in ["wstyle.js", "wfx.js", "wlooks.js", "wchat.js"]:
            pg.add_script_tag(path=str(JS / f))
        pg.evaluate("""() => {
          window.mk = (cfg, id) => {
            const cell = document.createElement('div'); cell.id = id;
            cell.style.cssText = 'width:250px;height:230px;position:relative;outline:1px dashed #556';
            document.getElementById('grid').appendChild(cell);
            const w = SAW.chat.create(cell, Object.assign({ adur: 900, layout: 'bubbles', showMedia: true }, cfg), { mode: 'app', w: 250, h: 230, k: 1 });
            const m = (seq, a, t) => ({ seq, id: 'x' + seq, platform: 'twitch', kind: 'chat', author: a, color: '#ff6b9d', badges: [], parts: [{ text: t }], ts: seq, amount: null });
            w.push(m(1, 'mint_fox', 'Привет, чат!')); w.push(m(2, 'night_owl', 'Как дела на стриме?'));
            window['w_' + id] = { w, m };
            return cell;
          };
        }""")
        # 1. каждый эффект
        for e in EFFECTS:
            pg.evaluate("(e) => mk({ an: e }, 'c_' + e)", e)
        pg.wait_for_timeout(1200)   # первые два сообщения доигрались
        for e in EFFECTS:
            pg.evaluate("(e) => { const o = window['w_c_' + e]; o.w.push(o.m(3, 'new_user', 'Новое сообщение с эффектом ' + e)); }", e)
        pg.wait_for_timeout(250)    # движение идёт (длится 900 мс)
        res = {}
        for e in EFFECTS:
            res[e] = pg.evaluate("""(e) => {
              const cell = document.getElementById('c_' + e), n = cell.querySelector('.sachat-msg.is-new:last-child');
              const sib = cell.querySelector('.sachat-msg:first-child');
              return { name: getComputedStyle(n).animationName, count: cell.querySelectorAll('.sachat-msg').length,
                       sibAnim: sib.getAnimations().some(a => a.playState === 'running' && a.effect.getKeyframes().some(k => 'translate' in k)) };
            }""", e)
        pg.wait_for_timeout(80)
        pg.screenshot(path=str(OUT / "chat-anim.png"))
        for e, r in res.items():
            if r["name"] != "sachat-" + e: problems.append("%s: анимация %s" % (e, r["name"]))
            if r["count"] < 2: problems.append("%s: на экране %d блок(а)" % (e, r["count"]))
            if not r["sibAnim"]: problems.append("%s: соседи не подъезжают плавно" % e)
        pg.wait_for_timeout(1300)
        for e in EFFECTS:
            r = pg.evaluate("""(e) => { const n = document.querySelector('#c_' + e + ' .sachat-msg:last-child'), cs = getComputedStyle(n);
              return { t: cs.transform, clip: cs.clipPath, f: cs.filter, o: cs.opacity, tr: cs.translate }; }""", e)
            if r["t"] not in ("none", "matrix(1, 0, 0, 1, 0, 0)"): problems.append("%s: после анимации transform=%s" % (e, r["t"]))
            if r["clip"] not in ("none", "inset(-80px)") and "-80px" not in r["clip"]: problems.append("%s: остался clip-path %s" % (e, r["clip"]))
            if r["f"] != "none": problems.append("%s: остался filter %s" % (e, r["f"]))
            if r["o"] != "1": problems.append("%s: прозрачность %s" % (e, r["o"]))
        # 2. плавный сдвиг можно выключить
        pg.evaluate("mk({ an: 'up', aflow: false }, 'c_noflow')"); pg.wait_for_timeout(1200)
        pg.evaluate("() => { const o = window.w_c_noflow; o.w.push(o.m(3, 'u', 'ещё')); }"); pg.wait_for_timeout(120)
        if pg.evaluate("() => document.querySelector('#c_noflow .sachat-msg:first-child').getAnimations().some(a => a.playState === 'running')"):
            problems.append("aflow=false: сдвиг всё равно анимируется")
        # 3. «По очереди»
        pg.evaluate("mk({ an: 'up', ain: 'cascade' }, 'c_casc')"); pg.wait_for_timeout(60)
        r = pg.evaluate("""() => { const n = document.querySelector('#c_casc .sachat-msg:last-child');
          return ['.sachat-media', '.sachat-name', '.sachat-text'].map(s => getComputedStyle(n.querySelector(s)).animationName); }""")
        if r != ["sachat-cpop", "sachat-cname", "sachat-ctext"]: problems.append("cascade: %s" % r)
        # 4. способы исчезновения
        for t in ["fade", "shrink", "up", "slide"]:
            pg.evaluate("(t) => mk({ an: 'up', aoutT: t, life: 1, aout: 300 }, 'o_' + t)", t)
        pg.wait_for_timeout(1150)    # жизнь сообщения 1 с, затем 300 мс исчезновения
        mid = pg.evaluate("""() => ['fade','shrink','up','slide'].map(t => { const n = document.querySelector('#o_' + t + ' .sachat-msg.is-out'); return n ? getComputedStyle(n).transform : null; })""")
        for t, v in zip(["fade", "shrink", "up", "slide"], mid):
            if v is None: problems.append("исчезновение %s: блок не в состоянии is-out" % t)
            elif (t == "fade") != (v in ("none", "matrix(1, 0, 0, 1, 0, 0)")): problems.append("исчезновение %s: transform=%s" % (t, v))
        pg.wait_for_timeout(700)
        left = pg.evaluate("() => ['fade','shrink','up','slide'].map(t => document.querySelectorAll('#o_' + t + ' .sachat-msg').length)")
        if any(left): problems.append("исчезновение: блоки остались %s" % left)
        print("transform в момент исчезновения (fade, shrink, up, slide):", mid)
        if errs: problems.append("ошибки страницы: %s" % errs[:3])
        b.close()
    if problems:
        print("ПРОБЛЕМЫ:"); [print(" -", x) for x in problems]; sys.exit(1)
    print("OK: %d эффектов, сдвиг соседей, «по очереди», 4 способа исчезновения" % len(EFFECTS))

if __name__ == "__main__":
    main()
