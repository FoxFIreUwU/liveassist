"""Проверка новых виджетов в редакторе окна программы (Chromium через Playwright).

Открывает frontend/index.html как обычную страницу (без Tauri), ставит на сцену «Колесо» и «Аукцион»
и проверяет: в «Оверлее» → «Редактор» они рисуются настоящими виджетами, а в «Настройках виджетов»
есть их живой предпросмотр (у колеса — демо-сегменты, у аукциона — лоты).

Запуск: python tests/browser-widgets.py
В обычной работе программы этот файл не участвует — это только проверка при разработке."""
import json
import pathlib
import sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "tests" / "out"
OUT.mkdir(exist_ok=True)

SCENE = {"cur": 0, "ov": [{"name": "Тест", "res": {"w": 1920, "h": 1080}, "layers": [
    {"n": "Колесо", "k": "Колесо", "x": 36, "y": 4, "w": 28, "h": 42, "bw": 28, "bh": 42, "s": 100, "o": 100, "c": {}},
    {"n": "Аукцион", "k": "Аукцион", "x": 36, "y": 50, "w": 28, "h": 34, "bw": 28, "bh": 34, "s": 100, "o": 100, "c": {}}]}],
    "pr": [], "pal": [], "theme": {}}


def main():
    problems = []
    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1440, "height": 900})
        errs = []
        pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.add_init_script("localStorage.setItem('ffla1', %s)" % json.dumps(json.dumps(SCENE)))
        pg.add_init_script("localStorage.setItem('ffla-edtools', %s)" % json.dumps(json.dumps({"pv": True, "sn": False, "gr": False, "fq": True})))
        pg.goto((ROOT / "frontend" / "index.html").as_uri())
        pg.wait_for_timeout(500)
        pg.click('a[data-p="overlay"]')
        pg.wait_for_timeout(700)

        def q(js):
            return pg.evaluate(js)

        editor = q("""() => ({
            wheel: document.querySelectorAll('.lyr .siw-whl').length,
            wheelCanvas: !!document.querySelector('.lyr .siw-whl canvas'),
            wheelChip: (document.querySelector('.lyr .siw-whl .siw-chip') || {}).textContent,
            auction: document.querySelectorAll('.lyr .siw-au').length,
            lots: document.querySelectorAll('.lyr .siw-au .siw-lot').length,
            timer: (document.querySelector('.lyr .siw-au .siw-tm') || {}).textContent
        })""")
        if editor["wheel"] != 1 or not editor["wheelCanvas"]:
            problems.append("в «Оверлее» не нарисовано колесо: %s" % editor)
        if editor["auction"] != 1 or editor["lots"] < 2:
            problems.append("в «Оверлее» не нарисован аукцион: %s" % editor)
        if not editor["timer"]:
            problems.append("у аукциона в «Оверлее» нет таймера: %s" % editor)
        pg.screenshot(path=str(OUT / "widgets-editor.png"))

        # Настройки виджетов: живой предпросмотр выбранного виджета
        pg.click('#vw button[data-v="ws"]')
        pg.wait_for_timeout(300)
        pg.locator("#wvl .wli", has_text="Колесо").first.click()
        pg.wait_for_timeout(300)
        wheel_pv = q("""() => ({ n: document.querySelectorAll('#pvi .siw-whl').length,
            canvas: !!document.querySelector('#pvi .siw-whl canvas'),
            off: (document.querySelector('#pvi .siw-whl') || {classList:{contains:()=>true}}).classList.contains('off') })""")
        if wheel_pv["n"] != 1 or not wheel_pv["canvas"] or wheel_pv["off"]:
            problems.append("в настройках нет предпросмотра колеса: %s" % wheel_pv)
        pg.screenshot(path=str(OUT / "widgets-wheel-settings.png"))

        pg.locator("#wvl .wli", has_text="Аукцион").first.click()
        pg.wait_for_timeout(300)
        auction_pv = q("""() => ({ n: document.querySelectorAll('#pvi .siw-au').length,
            lots: document.querySelectorAll('#pvi .siw-au .siw-lot').length,
            off: (document.querySelector('#pvi .siw-au') || {classList:{contains:()=>true}}).classList.contains('off') })""")
        if auction_pv["n"] != 1 or auction_pv["lots"] < 2 or auction_pv["off"]:
            problems.append("в настройках нет предпросмотра аукциона: %s" % auction_pv)
        pg.screenshot(path=str(OUT / "widgets-auction-settings.png"))
        b.close()
    if errs:
        problems.append("ошибки страницы: %s" % errs[:3])
    if problems:
        print("НЕ ПРОШЛО:"); [print(" -", x) for x in problems]; sys.exit(1)
    print("Виджеты в редакторе и предпросмотре: все проверки пройдены")


main()
