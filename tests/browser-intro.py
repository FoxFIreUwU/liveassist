"""Проверка знакомства лиса при первом запуске и экскурсии по программе.
Запуск: python3 tests/browser-intro.py [папка_для_скриншотов]"""
import importlib.util, pathlib, sys
from playwright.sync_api import sync_playwright
ROOT = pathlib.Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("bm", ROOT / "tests" / "browser-memecoins.py")
bm = importlib.util.module_from_spec(spec); spec.loader.exec_module(bm)
SHOTS = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else None
def main():
    bad = []
    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1400, "height": 900})
        errs = []; pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.add_init_script(bm.FAKE)
        pg.goto((ROOT / "frontend" / "index.html").as_uri())
        pg.wait_for_function("(() => { const f = document.getElementById('liveassist-splash-frame'); return !f || f.classList.contains('is-done') || getComputedStyle(f).opacity === '0'; })()", timeout=15000)
        def shot(n):
            if SHOTS: SHOTS.mkdir(parents=True, exist_ok=True); pg.screenshot(path=str(SHOTS / (n + ".png")))
        def say(): return pg.evaluate("document.querySelector('#foxSpeech .fox-say-t').textContent")
        def typed(): pg.wait_for_function("document.querySelector('#foxSpeech .fox-say-r').textContent === ''", timeout=8000)
        def btn(t): pg.click("#foxSpeech .fox-say-b button:has-text('%s')" % t)
        pg.wait_for_selector("#foxSpeech:not([hidden])", timeout=8000); typed()
        if "Я Лис" not in say(): bad.append("нет приветствия: " + say())
        shot("i1")
        if not pg.evaluate("(() => { const s = document.querySelector('.fox-spot'); return !!s && s.classList.contains('is-on') && !document.querySelector('.fox-shield').hidden && +getComputedStyle(document.getElementById('foxMascotDock')).zIndex > 1001; })()"): bad.append("во время знакомства нет затемнения")
        btn("Дальше"); typed()
        if "кнопкой справа внизу" not in say() or "вниз" not in say(): bad.append("нет подсказки про вызов/скрытие")
        btn("Дальше"); typed()
        if "экскурсию" not in say(): bad.append("нет предложения экскурсии")
        shot("i3"); btn("Показать программу")
        seen = []
        for _ in range(12):
            pg.wait_for_function("document.querySelector('#foxSpeech .fox-say-n').textContent.startsWith('Шаг')", timeout=8000)
            seen.append(pg.evaluate("document.querySelector('section.page.on').id"))
            for _ in range(40):
                t = pg.evaluate("document.querySelector('#foxSpeech .fox-say-b button:last-child')?.textContent")
                if t in ("Дальше", "Готово"):
                    pg.click("#foxSpeech .fox-say-b button:last-child"); pg.wait_for_timeout(150)
                    if t == "Готово": break
                else: break
            pg.wait_for_timeout(300)
            if "Раздел готов" in pg.evaluate("document.querySelector('#foxSpeech .fox-say-t').textContent"):
                btn("Дальше")
            else: break
        print("страницы экскурсии:", seen); shot("i_end")
        if len(seen) < 3: bad.append("экскурсия прошла слишком мало страниц")
        if pg.evaluate("document.getElementById('statTest').checked"): bad.append("тест статистики остался включённым")
        pg.reload(); pg.wait_for_timeout(2500)
        if pg.evaluate("!document.querySelector('#foxSpeech') || document.querySelector('#foxSpeech').textContent.includes('Я Лис')"): bad.append("знакомство повторилось")
        pg.click('a[data-p="settings"]')
        pg.evaluate("document.getElementById('devTg').click()")
        pg.click('#foxIntroReset'); pg.wait_for_timeout(1500); typed()
        if "Я Лис" not in say(): bad.append("кнопка разработчика не вернула приветствие")
        # спрятали лиса на середине знакомства -> после вызова продолжает с того же места
        pg.keyboard.press("Escape"); pg.wait_for_timeout(500)
        pg.click('#foxIntroReset'); pg.wait_for_timeout(1500); typed(); btn("Дальше"); typed()
        box = pg.locator('#foxMascot').bounding_box()
        pg.mouse.move(box['x'] + box['width']/2, box['y'] + box['height']/2); pg.mouse.down()
        pg.mouse.move(box['x'] + box['width']/2, box['y'] + box['height']/2 + 120, steps=8); pg.mouse.up()
        pg.wait_for_selector('#foxCall:not([hidden])', timeout=4000); pg.click('#foxCall'); pg.wait_for_timeout(1000); typed()
        if "кнопкой справа внизу" not in say(): bad.append("после возврата знакомство не продолжилось: " + say())
        if errs: bad.append("ошибки JS: %s" % errs[:3])
        b.close()
    print("ВСЁ ОК" if not bad else "\n".join("× " + x for x in bad))
main()
