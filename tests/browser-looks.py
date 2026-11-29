"""Проверка библиотеки образов и новых эффектов в настоящем браузере (Chromium через Playwright).

Рисует КАЖДЫЙ образ тремя виджетами (чат, плеер, цель) на «живом» фоне, как на стриме, делает листы-скриншоты
tests/out/looks-N.png и проверяет по DOM то, что видно глазами:
  • у образов с жидкостью есть слой с волнами и пузырьками, волны действительно движутся, уровень цели растёт со сбором;
  • у образов со звёздами/голограммой/сканлайнами нужные слои есть;
  • жидкая форма меняет скругление со временем (восемь радиусов);
  • на странице нет ошибок.
Запуск: python3 tests/browser-looks.py   (нужны python3 и playwright с Chromium; в обычной работе программы не участвует)"""
import pathlib, sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
JS = ROOT / "frontend" / "js"
OUT = ROOT / "tests" / "out"; OUT.mkdir(exist_ok=True)
PER_SHEET = 12

HTML = """<!doctype html><meta charset="utf-8"><body style="margin:0;font-family:Segoe UI,Arial,sans-serif;
background:radial-gradient(circle at 20% 30%,#3d6b4f,transparent 40%),radial-gradient(circle at 80% 70%,#6b3d5a,transparent 45%),linear-gradient(135deg,#232a3b,#0f131c)">
<div id="grid" style="display:grid;grid-template-columns:repeat(3,400px);gap:12px;padding:12px"></div></body>"""

def main():
    problems = []
    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1260, "height": 1100})
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
        pg.set_content(HTML)
        for f in ["wstyle", "wfx", "wlooks", "wchat", "wplayer", "wgoal", "wtheme"]:
            pg.add_script_tag(path=str(JS / (f + ".js")))
        n = pg.evaluate("""() => {
          const grid = document.getElementById('grid'); window.CELLS = {};
          const now = Date.now();
          SAW.fx.LOOKS.forEach((l) => {
            const cell = document.createElement('div');
            cell.style.cssText = 'position:relative;height:330px;outline:1px dashed #556';
            const cap = document.createElement('div');
            cap.style.cssText = 'position:absolute;right:4px;top:-1px;font:11px sans-serif;color:#cde;z-index:5;background:#0008;padding:0 4px';
            cap.textContent = l.cat + ' / ' + l.id; cell.appendChild(cap);
            function host(top, h) { const e = document.createElement('div'); e.style.cssText = 'position:absolute;left:8px;right:8px;top:' + top + 'px;height:' + h + 'px'; cell.appendChild(e); return e; }
            const get = (W, id) => (W.presets.find((x) => x.id === 'fx-' + id) || {}).values;
            const cv = get(SAW.chat, l.id), pv = get(SAW.player, l.id), gv = get(SAW.goal, l.id);
            const R = {};
            if (cv) { const c = SAW.chat.create(host(14, 112), cv, { mode: 'obs' }); SAW.chat.demo(now).slice(0, 2).forEach((m) => c.push(m)); R.chat = c; }
            if (pv) { const c = SAW.player.create(host(134, 72), pv, { mode: 'obs' }); c.setState({ status: 'playing', title: 'Untouched', artist: 'The Veronicas', app: 'Spotify', cover: null, pos: 60000, dur: 240000 }); R.player = c; }
            if (gv) { const c = SAW.goal.create(host(216, 104), gv, { mode: 'obs' }); c.setGoal(SAW.goal.demo()); R.goal = c; }
            grid.appendChild(cell); window.CELLS[l.id] = cell;
          });
          return SAW.fx.LOOKS.length;
        }""")
        pg.wait_for_timeout(1800)

        # листы-скриншоты по PER_SHEET образов
        ids = pg.evaluate("SAW.fx.LOOKS.map(l => l.id)")
        for s in range(0, len(ids), PER_SHEET):
            first = pg.evaluate("(id) => { const r = window.CELLS[id].getBoundingClientRect(); return [r.top + scrollY]; }", ids[s])[0]
            last = pg.evaluate("(id) => { const r = window.CELLS[id].getBoundingClientRect(); return [r.bottom + scrollY]; }", ids[min(s + PER_SHEET, len(ids)) - 1])[0]
            pg.screenshot(path=str(OUT / ("looks-%d.png" % (s // PER_SHEET + 1))), full_page=True,
                          clip={"x": 0, "y": max(0, first - 8), "width": 1260, "height": last - first + 20})

        # 1. слои: что включено в образе, то есть в DOM
        want = pg.evaluate("""() => SAW.fx.LOOKS.map(l => ({ id: l.id, liq: !!l.values.fxLiqOn, st: !!l.values.fxStarsOn, ho: !!l.values.fxHoloOn, sc: !!l.values.fxScanOn,
          bub: l.values.fxLiqBub || 0, blob: !!l.values.fxBlobOn,
          has: (() => { const c = window.CELLS[l.id]; const q = (s) => c.querySelectorAll('.sapl' + 'ayer ' + s + ',.sag-card ' + s).length; return {
            liq: c.querySelectorAll('.sap-card .sawfx-lq').length, st: c.querySelectorAll('.sap-card .sawfx-st').length,
            ho: c.querySelectorAll('.sap-card .sawfx-ho').length, sc: c.querySelectorAll('.sap-card .sawfx-sc').length,
            bt: c.querySelectorAll('.sap-card .sawfx-bt').length, gl: c.querySelectorAll('.sag-card .sawfx-lq').length }; })() }))""")
        for w in want:
            h = w["has"]
            if w["liq"] and (h["liq"] != 1 or h["gl"] != 1): problems.append("%s: нет слоя жидкости у плеера/цели (%s)" % (w["id"], h))
            if w["liq"] and h["bt"] != w["bub"]: problems.append("%s: пузырьков %d вместо %d" % (w["id"], h["bt"], w["bub"]))
            if w["st"] and h["st"] != 2: problems.append("%s: нет слоя звёзд" % w["id"])
            if w["ho"] and h["ho"] != 1: problems.append("%s: нет слоя голограммы" % w["id"])
            if w["sc"] and h["sc"] != 1: problems.append("%s: нет слоя сканлайнов" % w["id"])
            if not (w["liq"] or w["st"] or w["ho"] or w["sc"]) and (h["liq"] or h["st"] or h["ho"] or h["sc"]): problems.append("%s: лишние слои" % w["id"])
        print("образов: %d, с жидкостью: %d" % (n, sum(1 for w in want if w["liq"])))

        # 2. волны движутся: transform слоя меняется со временем
        def wave_x():
            return pg.evaluate("() => getComputedStyle(window.CELLS.ocean.querySelector('.sap-card .sawfx-lq-w1')).transform")
        a = wave_x(); pg.wait_for_timeout(700); c = wave_x()
        if a == c: problems.append("волны стоят на месте: %s" % a)

        # 3. жидкая форма: радиусы блока меняются
        def rad():
            return pg.evaluate("() => getComputedStyle(window.CELLS.lava.querySelector('.sap-card')).borderTopLeftRadius + '|' + getComputedStyle(window.CELLS.lava.querySelector('.sap-card')).borderBottomRightRadius")
        a = rad(); pg.wait_for_timeout(1500); c = rad()
        if a == c: problems.append("жидкая форма не меняет радиусы: %s" % a)

        # 4. уровень жидкости у цели — доля сбора (12450 из 20000 = 62%)
        top = pg.evaluate("() => window.CELLS.ocean.querySelector('.sag-card').style.getPropertyValue('--fx-ll')")
        if top.strip() != "62.25%": problems.append("уровень у цели: %r вместо 62.25%%" % top)

        if errors: problems.append("ошибки страницы: %s" % errors[:5])
        b.close()
    if problems:
        print("ПРОБЛЕМЫ:"); [print(" -", x) for x in problems]; sys.exit(1)
    print("браузер: библиотека образов — всё в порядке; листы: tests/out/looks-*.png")

main()
