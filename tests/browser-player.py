"""Проверка виджета «Плеер» в настоящем браузере (Chromium через Playwright).

Рисует все готовые стили на тёмном и светлом фоне, длинное название, паузу, «ничего не играет»,
режим «только при смене трека» и проверяет по DOM то, что видно глазами:
столбики двигаются / замирают, бегущая строка включается только когда надо, обложка попадает в блок,
полоса прогресса растёт. Скриншот кладёт в tests/out/player.png.

Запуск (нужны python3 и playwright с Chromium):   python3 tests/browser-player.py
В обычной работе программы этот файл не участвует — это только проверка при разработке."""
import json
import pathlib
import sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
JS = ROOT / "frontend" / "js"
OUT = ROOT / "tests" / "out"
OUT.mkdir(exist_ok=True)

HTML = """<!doctype html><meta charset="utf-8"><body style="margin:0;background:#2b2f3a;font-family:sans-serif">
<div id="grid" style="display:grid;grid-template-columns:repeat(2,640px);gap:10px;padding:10px"></div>
</body>"""


def main():
    problems = []
    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1320, "height": 1500})
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
        pg.set_content(HTML)
        pg.add_script_tag(path=str(JS / "wstyle.js"))
        pg.add_script_tag(path=str(JS / "wfx.js"))
        pg.add_script_tag(path=str(JS / "wplayer.js"))

        pg.evaluate(
            """() => {
          // настоящая картинка-обложка (PNG из canvas), чтобы проверить <img>
          const cv = document.createElement('canvas'); cv.width = cv.height = 120;
          const g = cv.getContext('2d'); const gr = g.createLinearGradient(0,0,120,120);
          gr.addColorStop(0,'#f59e0b'); gr.addColorStop(1,'#db2777'); g.fillStyle = gr; g.fillRect(0,0,120,120);
          g.fillStyle = '#fff'; g.beginPath(); g.arc(60,60,26,0,7); g.fill();
          window.COVER = cv.toDataURL('image/png');
          const P = SAW.player, grid = document.getElementById('grid');
          window.W = {};
          function cell(id, label, vals, state, bg, h) {
            const wrap = document.createElement('div');
            wrap.style.cssText = 'position:relative;width:640px;height:' + (h||110) + 'px;background:' + (bg||'transparent') + ';outline:1px dashed #667';
            const cap = document.createElement('div');
            cap.style.cssText = 'position:absolute;right:4px;top:2px;font:11px sans-serif;color:#9aa;z-index:2';
            cap.textContent = label; wrap.appendChild(cap);
            const host = document.createElement('div'); host.style.cssText = 'position:absolute;inset:0'; wrap.appendChild(host);
            grid.appendChild(wrap);
            const api = P.create(host, vals, {mode:'obs'}); api.setState(state); window.W[id] = api;
            return api;
          }
          const base = {status:'playing', title:'Untouched', artist:'The Veronicas', app:'Spotify', cover: COVER, pos:62000, dur:243000};
          P.presets.forEach((pr, i) => cell('p'+i, pr.name, pr.values, base, i%2 ? '#e8e2d4' : '#1b1d24'));
          cell('long', 'длинное название → бегущая строка', Object.assign({}, P.presets[1].values, {maxW: 360}),
               Object.assign({}, base, {title:'A Very Long Track Title That Cannot Possibly Fit Into This Capsule At All', artist:'Some Artist With A Long Name Too'}), '#1b1d24');
          cell('long2', 'то же, бегущая строка выключена', Object.assign({}, P.presets[1].values, {maxW: 360, marquee:false}),
               Object.assign({}, base, {title:'A Very Long Track Title That Cannot Possibly Fit Into This Capsule At All'}), '#1b1d24');
          cell('paused', 'пауза + «приглушить»', Object.assign({}, P.presets[0].values, {pause:'dim'}), Object.assign({}, base, {status:'paused'}), '#1b1d24');
          cell('idle', 'ничего не играет + показать надпись', Object.assign({}, P.presets[1].values, {idle:'show'}), {status:'none'}, '#1b1d24');
          cell('hidden', 'ничего не играет + скрыть (пусто)', Object.assign({}, P.presets[1].values, {idle:'hide'}), {status:'none'}, '#1b1d24');
          cell('nocover', 'без обложки (нота)', P.presets[1].values, Object.assign({}, base, {cover:null}), '#1b1d24');
          cell('inline', 'в одну строку + значок-буква', Object.assign({}, P.presets[0].values, {lines:'inline', showApp:true, iKind:'letter', iSide:'left'}), base, '#1b1d24');
          cell('dots', 'точки + вращение обложки', Object.assign({}, P.presets[1].values, {vStyle:'dots', showVis:true, vSide:'right', cSpin:true}), base, '#1b1d24');
          cell('popup', 'только при смене трека (2 сек)', Object.assign({}, P.presets[1].values, {popup:true, popSec:2}), base, '#1b1d24');
        }"""
        )
        pg.wait_for_timeout(900)

        def q(js):
            return pg.evaluate(js)

        # 1. все виджеты нарисовались и без ошибок страницы
        n = q("document.querySelectorAll('.saplayer').length")
        if n < 14:
            problems.append("нарисовано виджетов: %s, ожидали 14" % n)

        # 2. текст и обложка в блоке
        card = q("""() => { const r = document.querySelector('#grid > div:nth-child(2)');
          return { title: r.querySelector('.sap-title').textContent, artist: (r.querySelector('.sap-artist')||{}).textContent,
                   img: !!r.querySelector('.sap-cover img'), srcOk: (r.querySelector('.sap-cover img')||{}).src.startsWith('data:image/png'),
                   w: r.querySelector('.sap-card').getBoundingClientRect().width } }""")
        if card["title"] != "Untouched" or card["artist"] != "The Veronicas" or not card["img"] or not card["srcOk"]:
            problems.append("текст/обложка в карточке: %s" % json.dumps(card, ensure_ascii=False))
        if not (150 < card["w"] < 600):
            problems.append("ширина блока 'по содержимому' странная: %s" % card["w"])

        # 3. бегущая строка: включена только у длинного названия и только если разрешена
        mq = q("""() => ({ long: !!document.querySelector('#grid > div:nth-child(6) .sap-line.mq'),
                            off: !!document.querySelector('#grid > div:nth-child(7) .sap-line.mq'),
                            short: !!document.querySelector('#grid > div:nth-child(2) .sap-line.mq') })""")
        if not mq["long"]:
            problems.append("длинное название не получило бегущую строку")
        if mq["off"] or mq["short"]:
            problems.append("бегущая строка включилась зря: %s" % mq)

        # 4. столбики: двигаются при игре, на паузе замирают
        anim = q("""() => { const run = s => getComputedStyle(document.querySelector(s + ' .sap-vis i')).animationPlayState;
          return { play: run('#grid > div:nth-child(1)'), paused: run('#grid > div:nth-child(8)') } }""")
        if anim["play"] != "running":
            problems.append("столбики не двигаются при игре: %s" % anim)
        if anim["paused"] != "paused":
            problems.append("столбики не замерли на паузе: %s" % anim)

        # 5. пауза «приглушить» → прозрачность ниже; «скрыть» без треков → карточка невидима
        op = q("""() => ({ dim: +getComputedStyle(document.querySelector('#grid > div:nth-child(8) .sap-card')).opacity,
                            idle: document.querySelector('#grid > div:nth-child(9) .sap-title').textContent,
                            hiddenOff: document.querySelector('#grid > div:nth-child(10) .saplayer').classList.contains('off'),
                            normal: +getComputedStyle(document.querySelector('#grid > div:nth-child(2) .sap-card')).opacity })""")
        if not (0.4 < op["dim"] < 0.7) or op["normal"] < 0.99:
            problems.append("прозрачность: %s" % op)
        if op["idle"] != "Ничего не играет":
            problems.append("надпись при тишине: %s" % op["idle"])
        if not op["hiddenOff"]:
            problems.append("при тишине и «скрыть» виджет должен быть спрятан")

        # 6. полоса прогресса растёт (карточка с прогрессом = стиль № 3)
        w1 = q("document.querySelector('#grid > div:nth-child(3) .sap-prog i').getBoundingClientRect().width")
        pg.wait_for_timeout(1500)
        w2 = q("document.querySelector('#grid > div:nth-child(3) .sap-prog i').getBoundingClientRect().width")
        full = q("document.querySelector('#grid > div:nth-child(3) .sap-prog').getBoundingClientRect().width")
        if not (w2 > w1 > 0) or abs(w1 / full - 62 / 243) > 0.03:
            problems.append("прогресс: было %.1f, стало %.1f из %.1f (ждали ~25%% и рост)" % (w1, w2, full))

        # 7. время тикает
        t1 = q("document.querySelector('#grid > div:nth-child(3) .sap-times span').textContent")
        pg.wait_for_timeout(2200)
        t2 = q("document.querySelector('#grid > div:nth-child(3) .sap-times span').textContent")
        if t1 == t2:
            problems.append("время не меняется: %s → %s" % (t1, t2))

        # 8. режим «только при смене трека»: сначала виден, через ~2 с прячется
        shown = q("!document.querySelector('#grid > div:nth-child(14) .saplayer').classList.contains('off')")
        pg.wait_for_timeout(2300)
        gone = q("document.querySelector('#grid > div:nth-child(14) .saplayer').classList.contains('off')")
        if gone is not True:
            problems.append("виджет «при смене трека» не спрятался (виден сначала: %s)" % shown)

        pg.screenshot(path=str(OUT / "player.png"), full_page=True)   # до проверок с подменой данных

        # 8б. живые столбики: уровни звука двигают высоту; без уровней, на паузе и при мусоре — обычная анимация
        live = pg.evaluate("""() => {
          const grid = document.getElementById('grid'), wrap = document.createElement('div');
          wrap.style.cssText = 'position:relative;width:640px;height:110px'; const host = document.createElement('div'); host.style.cssText = 'position:absolute;inset:0';
          wrap.appendChild(host); grid.appendChild(wrap);
          const P = SAW.player, api = P.create(host, Object.assign({}, P.presets[0].values, {vCount: 4, vReact: 'live', vAuto: false}), {mode:'obs'});
          window.LIVE = api;
          api.setState({status:'playing', title:'T', artist:'A', pos:0, dur:0});
          const bars = () => [...host.querySelectorAll('.sap-vis i')];
          const lv = () => bars().map(b => +b.style.getPropertyValue('--lv'));
          const out = {};
          out.before = host.querySelector('.saplayer').classList.contains('live');
          api.setLevels([0, 0, 0, 0, 1, 1, 1, 1, 0, 0, 0, 0, 0.5, 0.5, 0.5, 0.5].map(x => x * 255));
          out.on = host.querySelector('.saplayer').classList.contains('live'); out.lv = lv();
          out.anim = getComputedStyle(bars()[0]).animationName;
          api.setLevels([255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); out.lv2 = lv();
          api.setLevels('мусор'); out.junk = host.querySelector('.saplayer').classList.contains('live');
          api.setLevels(Array(16).fill(200)); api.setState({status:'paused', title:'T', artist:'A', pos:0, dur:0});
          out.paused = host.querySelector('.saplayer').classList.contains('live');
          api.setState({status:'playing', title:'T', artist:'A', pos:0, dur:0}); out.back = host.querySelector('.saplayer').classList.contains('live');
          api.setLevels(null); out.nulled = host.querySelector('.saplayer').classList.contains('live');
          api.update(Object.assign({}, P.presets[0].values, {vCount: 4, vReact: 'anim', vAuto: false})); api.setLevels(Array(16).fill(200));
          out.animMode = host.querySelector('.saplayer').classList.contains('live'); out.wants = api.wantsLevels();
          api.update(Object.assign({}, P.presets[0].values, {vCount: 4, vReact: 'live', vAuto: false})); out.wants2 = api.wantsLevels();
          out.stillLive = host.querySelector('.saplayer').classList.contains('live');
          return out;
        }""")
        auto = pg.evaluate("""() => {
          const mk = (vals) => { const grid = document.getElementById('grid'), w = document.createElement('div'); w.style.cssText = 'position:relative;width:640px;height:110px';
            const h = document.createElement('div'); h.style.cssText = 'position:absolute;inset:0'; w.appendChild(h); grid.appendChild(w);
            const P = SAW.player, a = P.create(h, Object.assign({}, P.presets[0].values, {vCount: 4, vReact: 'live', vMin: 5}, vals), {mode:'obs'});
            a.setState({status:'playing', title:'T', artist:'A', pos:0, dur:0}); return {a, h}; };
          const lv = (h) => [...h.querySelectorAll('.sap-vis i')].map(b => +b.style.getPropertyValue('--lv'));
          const quiet = Array(16).fill(0.2 * 255);
          const off = mk({vAuto: false}), on = mk({vAuto: true, vTarget: 50});
          off.a.setLevels(quiet); on.a.setLevels(quiet);
          const r = { off: lv(off.h)[0], on: lv(on.h)[0] };
          on.a.setLevels(null); on.a.setLevels(Array(16).fill(0.8 * 255)); r.loud = lv(on.h)[0];
          const sil = mk({vAuto: true, vTarget: 50}); sil.a.setLevels(Array(16).fill(0.01 * 255)); r.silent = lv(sil.h)[0];
          return r;
        }""")
        if not (auto["on"] > auto["off"] * 2): problems.append("автоподстройка не подтянула тихий звук: %s" % auto)
        if not (0.4 < auto["loud"] < 0.7): problems.append("громкий звук после сброса должен ложиться около середины: %s" % auto)
        if not (auto["silent"] < 0.2): problems.append("тишина не должна усиливаться: %s" % auto)
        if live["before"]: problems.append("«live» без уровней")
        if not live["on"]: problems.append("уровни не включили живой режим")
        if live["lv"] != [0.22, 1, 0.22, 0.5] and [round(x, 2) for x in live["lv"]] != [0.22, 1, 0.22, 0.61]:
            problems.append("высоты столбиков по уровням: %s" % live["lv"])
        if live["anim"] != "none": problems.append("в живом режиме CSS-анимация должна быть выключена: %s" % live["anim"])
        if live["lv2"][0] != 1 or live["lv2"][1] != 0.22: problems.append("высоты не обновились: %s" % live["lv2"])
        if live["junk"] is not False: problems.append("мусорные уровни не вернули анимацию")
        if live["paused"]: problems.append("на паузе живой режим должен выключаться")
        if live["back"]: problems.append("после возврата к игре уровни надо прислать заново")
        if live["nulled"]: problems.append("null не выключил живой режим")
        if live["animMode"] or live["wants"]: problems.append("в режиме «Просто анимация» уровни не нужны: %s" % live)
        if not live["wants2"]: problems.append("в живом режиме виджет просит звук")

        # 9. смена трека обновляет текст
        pg.evaluate("window.W.p1.setState({status:'paused', title:'Другой трек', artist:'Другой артист', cover: COVER, pos:1000, dur:2000})")
        pg.wait_for_timeout(100)
        sw = q("""() => ({ t: document.querySelector('#grid > div:nth-child(2) .sap-title').textContent,
           a: document.querySelector('#grid > div:nth-child(2) .sap-artist').textContent })""")
        if sw["t"] != "Другой трек" or sw["a"] != "Другой артист":
            problems.append("смена трека не обновила текст: %s" % sw)

        # 10. чужая разметка в тексте остаётся текстом
        pg.evaluate("window.W.p1.setState({status:'playing', title:'<img src=x onerror=window.PWNED=1>', artist:'<b>x</b>', pos:0, dur:0})")
        pg.wait_for_timeout(200)
        xss = q("({ pwned: !!window.PWNED, imgs: document.querySelectorAll('#grid > div:nth-child(2) .sap-text img').length, text: document.querySelector('#grid > div:nth-child(2) .sap-title').textContent })")
        if xss["pwned"] or xss["imgs"]:
            problems.append("разметка из названия исполнилась: %s" % xss)

        # 11. слой с чужой обложкой не принимается
        pg.evaluate("window.W.p1.setState({status:'playing', title:'t', artist:'a', cover:'https://evil.example/x.png', pos:0, dur:0})")
        pg.wait_for_timeout(100)
        ext = q("document.querySelectorAll('#grid > div:nth-child(2) .sap-cover img').length")
        if ext:
            problems.append("обложка с внешнего адреса попала в страницу")

        b.close()
        if errors:
            problems.append("ошибки в консоли страницы: %s" % errors[:5])

    if problems:
        print("ПРОБЛЕМЫ:")
        for x in problems:
            print(" -", x)
        sys.exit(1)
    print("Браузерная проверка плеера пройдена. Скриншот: tests/out/player.png")


if __name__ == "__main__":
    main()
