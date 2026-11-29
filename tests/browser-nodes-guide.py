"""Проверка гайда по «Нодам», быстрых пресетов и вопроса лиса про стартовые пресеты.
Запуск: python3 tests/browser-nodes-guide.py [папка_для_скриншотов]"""
import importlib.util, pathlib, sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("bm", ROOT / "tests" / "browser-memecoins.py")
bm = importlib.util.module_from_spec(spec); spec.loader.exec_module(bm)
SHOTS = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else None


def main():
    bad, errors = [], []
    ck = lambda ok, t: ok or bad.append(t)
    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1400, "height": 900})
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.add_init_script(bm.FAKE)
        pg.add_init_script("try{localStorage.setItem('ffla-fox-intro','0.2.0')}catch(e){}")  # знакомство лиса уже показано
        pg.goto((ROOT / "frontend" / "index.html").as_uri())
        # быстрые значения в мемкоинах
        pg.click('a[data-p="memecoins"]'); pg.wait_for_selector("#mcList .mc-row")
        row = pg.locator("#mcList .mc-row:not(.locked):not(.gone)").first
        if row.count():
            row.locator(".mc-qb", has_text="100").click()
            ck(row.locator(".mc-amt input").input_value() == "100", "чип 100 не вписал значение")
        # вопрос лиса про пресеты
        pg.click('#nav .gh >> nth=-1') if False else None
        pg.evaluate("document.querySelectorAll('#nav .ng').forEach(g=>g.classList.add('open'))")
        n0 = pg.evaluate("document.querySelectorAll('#ptSc option').length")
        pg.click('a[data-p="points"]')
        pg.wait_for_selector("#foxSpeech .fox-say-b button", timeout=4000)
        ck("пресеты" in pg.inner_text("#foxSpeech").lower() or "Создать" in pg.inner_text("#foxSpeech"), "нет вопроса про пресеты")
        pg.click("#foxSpeech .fox-say-b button:has-text('Создать')")
        n1 = pg.evaluate("document.querySelectorAll('#ptSc option').length")
        ck(n1 == n0 + 6, "стартовые пресеты не созданы: %s -> %s" % (n0, n1))
        ck(pg.evaluate("localStorage.getItem('ffla-fox-presets')") == "1", "флаг не сохранён")
        if SHOTS: pg.screenshot(path=str(SHOTS / "nodes-presets.png"))
        # выпадающий пресет
        pg.select_option("#ptPre", "random")
        ck(pg.evaluate("document.querySelectorAll('#ptSc option').length") == n1 + 1, "пресет из списка не добавлен")
        ck(pg.locator("#ptSw span").inner_text() == "Выключен", "пресет должен быть выключен")
        # гайд
        pg.click("#foxSpeech .fox-say-b button:has-text('Пройти гайд')") if pg.locator("#foxSpeech .fox-say-b button:has-text('Пройти гайд')").count() else None
        if not pg.locator(".fox-spot.is-on").count():
            pg.click("#foxMascot"); pg.click("#foxSpeech button:has-text('Спросить')"); pg.click("#foxSpeech button:has-text('Пройти гайд')")
        steps = 0
        while steps < 20:
            pg.wait_for_timeout(450)
            if SHOTS and steps in (3, 4, 6): pg.screenshot(path=str(SHOTS / ("nodes-step%d.png" % steps)))
            btn = pg.locator("#foxSpeech .fox-say-b button.is-pri")
            if not btn.count(): break
            label = btn.inner_text(); btn.click(); steps += 1
            if label == "Готово": break
        ck(steps == 14, "шагов гайда %s, ожидалось 14" % steps)
        # объяснение ноды
        pg.keyboard.press("Escape"); pg.wait_for_timeout(300)
        pg.click("#foxMascot"); pg.click("#foxSpeech button:has-text('Спросить')"); pg.click("#foxSpeech button:has-text('Объяснить элемент')")
        pg.click('.pi[data-t="rand"]', force=True)
        pg.wait_for_timeout(2500); t = pg.text_content("#foxSpeech"); ck("шанс" in t, "объяснение ноды «Рандом» не показано: " + t[:120])
        b.close()
    ck(not errors, "ошибки страницы: %s" % errors)
    print("OK: гайд по нодам и пресеты работают" if not bad else "FAIL:\n" + "\n".join(bad)); sys.exit(1 if bad else 0)

main()
