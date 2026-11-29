"""Проверка нод «Медиа в оверлее» и «Звук» в разделе «Баллы» (Chromium через Playwright).

Открывает frontend/index.html, добавляет ноды из палитры, меняет поля в инспекторе и смотрит на то, что видно глазами:
краткая строка на ноде, предупреждения о файле, список проблем сценария, сохранение и очистку чужих данных при загрузке.
Запуск (нужны python3 и playwright с Chromium):   python3 tests/browser-points.py
В обычной работе программы этот файл не участвует — это только проверка при разработке."""
import json
import pathlib
import sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "tests" / "out"
OUT.mkdir(exist_ok=True)


def main():
    bad = []

    def check(ok, text):
        if not ok:
            bad.append(text)

    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1400, "height": 850})
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.goto((ROOT / "frontend" / "index.html").as_uri())
        pg.click('a[data-p="points"]')
        pg.wait_for_selector("#ptPal .pi")

        names = pg.eval_on_selector_all("#ptPal .pi b", "e=>e.map(x=>x.textContent)")
        check("Медиа в оверлее" in names and "Звук" in names, "в палитре нет новых нод: %s" % names)

        def add(title):
            pg.locator("#ptPal .pi", has_text=title).first.click()

        def inspector_text():
            return pg.inner_text("#ptInsp")

        # --- Звук
        add("Звук")
        check("Файл или ссылка" in inspector_text(), "у «Звука» нет поля файла")
        check("Не указан файл" in inspector_text(), "пустой файл не предупреждает")
        src = pg.locator('#ptInsp input[type=text]').first
        src.fill('"C:\\Звуки\\fyr.mp3"')
        src.blur()
        check(src.input_value() == "C:\\Звуки\\fyr.mp3", "кавычки из пути не убраны: %r" % src.input_value())
        check("Не указан файл" not in inspector_text() and "не подходит" not in inspector_text(), "верный путь всё ещё ругается")
        check(pg.locator(".nd.sel .tx").inner_text() == "fyr.mp3 · 80%", "строка на ноде: %r" % pg.locator(".nd.sel .tx").inner_text())
        src.fill("C:\\Звуки\\fyr.exe"); src.blur()
        check("не подходит" in inspector_text(), "формат .exe принят")
        src.fill("http://example.com/a.mp3"); src.blur()
        check("нужен путь" in inspector_text().lower(), "http:// (без s) принят")
        src.fill("https://example.com/fyr.mp3?x=1"); src.blur()
        check("не подходит" not in inspector_text() and "нужен путь" not in inspector_text().lower(), "ссылка https с параметрами отвергнута")
        vol = pg.locator('#ptInsp input[type=number]').first
        vol.fill("250"); vol.blur()
        check(vol.input_value() == "100", "громкость не ограничена 100: %r" % vol.input_value())

        # --- Медиа
        add("Медиа в оверлее")
        labels = pg.eval_on_selector_all("#ptInsp label.fl", "e=>e.map(x=>x.firstChild.textContent)")
        check("Громкость видео, %" not in labels, "у картинки показана громкость видео")
        pg.locator("#ptInsp select").first.select_option("video")
        labels = pg.eval_on_selector_all("#ptInsp label.fl", "e=>e.map(x=>x.firstChild.textContent)")
        check("Громкость видео, %" in labels, "у видео нет громкости: %s" % labels)
        src = pg.locator('#ptInsp input[type=text]').first
        src.fill("C:\\Видео\\cat.mp4"); src.blur()
        check(pg.locator(".nd.sel .tx").inner_text() == "видео · cat.mp4", "строка медиа: %r" % pg.locator(".nd.sel .tx").inner_text())
        pg.locator("#ptInsp select").first.select_option("gif")
        check("не подходит" in inspector_text(), "после смены на GIF файл .mp4 не подсвечен")

        # --- Сценарий: список проблем и сохранение
        pg.mouse.click(1000, 700)  # пустое место холста снимает выделение
        pg.keyboard.press("Escape")
        txt = inspector_text()
        check("«Звук»" in txt or "«Медиа в оверлее»" in txt, "в проблемах сценария нет новых нод: %s" % txt[:300])
        pg.wait_for_timeout(500)
        saved = json.loads(pg.evaluate("localStorage.getItem('ffla-points1')"))
        types = [n["t"] for n in saved["sc"][saved["cur"]]["nodes"]]
        check("sound" in types and "media" in types, "ноды не сохранились: %s" % types)
        pg.screenshot(path=str(OUT / "points.png"))

        # --- Чужие данные при загрузке: мусор приводится к допустимому
        evil = {"cur": 0, "sc": [{"name": "x", "nodes": [
            {"id": "n1", "t": "trigger", "x": 0, "y": 0, "p": {"reward": ""}},
            {"id": "n2", "t": "media", "x": 200, "y": 0, "p": {"kind": "<b>", "src": "javascript:alert(1)\n\x00", "sec": 9999, "pos": "zz", "size": -5, "vol": "громко", "cd": 99999}},
            {"id": "n3", "t": "sound", "x": 400, "y": 0, "p": {"src": 5, "vol": 1e9, "wait": "maybe"}}],
            "links": [{"a": "n1", "k": 0, "b": "n2"}, {"a": "n2", "k": 0, "b": "n3"}]}]}
        # новая страница: данные кладём ДО запуска скриптов (при перезагрузке старая страница перезаписала бы их своими)
        pg2 = b.new_page(viewport={"width": 1400, "height": 850})
        pg2.on("pageerror", lambda e: errors.append(str(e)))
        pg2.add_init_script("localStorage.setItem('ffla-points1', %s)" % json.dumps(json.dumps(evil)))
        pg2.goto((ROOT / "frontend" / "index.html").as_uri())
        pg2.click('a[data-p="points"]')
        pg2.wait_for_selector(".nd")
        pg = pg2
        n2 = pg.locator('.nd', has_text="Медиа в оверлее")
        check(n2.count() == 1, "нода из чужих данных не нарисована")
        n2.click()
        txt = inspector_text()
        check("нужен путь" in txt.lower(), "javascript: принят как путь: %s" % txt[:200])
        vals = pg.eval_on_selector_all('#ptInsp input[type=number]', "e=>e.map(x=>x.value)")
        check(vals == ["120", "10", "3600"], "числа не приведены к допустимым (ждали секунды 120, размер 10, перезарядку 3600): %s" % vals)
        check("Громкость видео" not in txt, "у картинки (kind=<b> → image) показана громкость видео")
        check(pg.evaluate("document.querySelectorAll('.nd b, .nd script').length") == 0, "в ноде появилась разметка")

        check(not errors, "ошибки страницы: %s" % errors)
        b.close()

    if bad:
        print("НЕ ПРОШЛО:")
        for t in bad:
            print(" -", t)
        sys.exit(1)
    print("Ноды «Медиа в оверлее» и «Звук»: все проверки пройдены")


if __name__ == "__main__":
    main()
