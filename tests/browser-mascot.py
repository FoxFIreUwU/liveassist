"""Проверка лиса-маскота во вкладке «Мемкоины» (Chromium через Playwright).

Что проверяется глазами и кликами:
  • клик по лису открывает в его пузыре маленький диалог с кнопками «Погладить» и «Спросить»;
  • «Погладить» меняет лицо на смущённое и пускает сердечки; «Спросить» открывает выбор «Пройти гайд» / «Объяснить элемент»;
  • гайд идёт в пузыре лиса, интерфейс затемнён, а «окошко» в затемнении лежит ровно на нужном элементе;
  • пока идёт гайд, кнопки страницы не нажимаются; Esc закрывает гайд;
  • в режиме «Объяснить элемент» при наведении появляется подпись, по нажатию лис объясняет, действие НЕ выполняется;
  • при уходе на другую вкладку диалог закрывается.
Запуск: python3 tests/browser-mascot.py [папка_для_скриншотов]   (нужны python3 и playwright с Chromium)
Rust и MemeAlerts подставные (тот же заглушечный бэкенд, что в tests/browser-memecoins.py).
"""
import importlib.util
import pathlib
import sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("bm", ROOT / "tests" / "browser-memecoins.py")
bm = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bm)
SHOTS = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else None


def main():
    bad = []

    def check(ok, text):
        if not ok:
            bad.append(text)

    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1400, "height": 900}, device_scale_factor=1)
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.add_init_script(bm.FAKE)
        pg.add_init_script("try{localStorage.setItem('ffla-fox-intro','0.2.0')}catch(e){}")  # знакомство лиса уже показано
        pg.goto((ROOT / "frontend" / "index.html").as_uri())
        pg.click('a[data-p="memecoins"]')
        pg.wait_for_selector("#mcList .mc-row")
        # заставка при запуске закрывает экран первые секунды
        pg.wait_for_function("(() => { const f = document.getElementById('liveassist-splash-frame'); return !f || f.classList.contains('is-done') || getComputedStyle(f).opacity === '0'; })()", timeout=15000)

        def shot(name):
            if SHOTS:
                SHOTS.mkdir(parents=True, exist_ok=True)
                pg.screenshot(path=str(SHOTS / (name + ".png")))

        def say_text():
            return pg.evaluate("document.querySelector('#foxSpeech .fox-say-t').textContent")

        def wait_typed():
            pg.wait_for_function("document.querySelector('#foxSpeech .fox-say-r').textContent === ''", timeout=8000)

        def face():
            return pg.evaluate("document.querySelector('#foxMascot img').getAttribute('src')")

        def spot_box():
            return pg.evaluate("""() => { const s = document.querySelector('.fox-spot'); if (!s || s.hidden) return null;
                const r = s.getBoundingClientRect(); return {l: r.left, t: r.top, w: r.width, h: r.height, on: s.classList.contains('is-on')}; }""")

        def box_of(sel):
            return pg.evaluate("""s => { const e = document.querySelector(s); const r = e.getBoundingClientRect(); return {l: r.left, t: r.top, w: r.width, h: r.height}; }""", sel)

        # --- 1. диалог при нажатии на лиса
        pg.wait_for_timeout(700)
        check(pg.evaluate("document.getElementById('foxMascotDock').classList.contains('is-open')"), "лис не показан на широком окне")
        pg.click("#foxMascot")
        pg.wait_for_selector("#foxSpeech .fox-say-b button")
        labels = pg.eval_on_selector_all("#foxSpeech .fox-say-b button", "e => e.map(x => x.textContent)")
        check(labels == ["Погладить", "Спросить"], "кнопки диалога: %s" % labels)
        wait_typed()
        shot("1-menu")
        check(pg.evaluate("document.querySelector('.fox-spot') === null || document.querySelector('.fox-spot').hidden"), "в обычном диалоге нет затемнения")

        # --- 2. погладить
        pg.click("#foxSpeech .fox-say-b button:has-text('Погладить')")
        check("fox-shy.png" in face(), "после «Погладить» нет смущённого лица: %s" % face())
        check(pg.locator(".fox-heart").count() >= 3, "нет сердечек")
        pg.wait_for_timeout(500)
        shot("2-pet")
        for _ in range(5):
            pg.click("#foxSpeech .fox-say-b button:has-text('Погладить')")
        pg.wait_for_timeout(300)
        check("краснею" in say_text() or "краснею" in pg.evaluate("document.querySelector('#foxSpeech .fox-say-t').textContent"), "на 6-м поглаживании нет «краснею»: %r" % say_text())
        for _ in range(6):
            pg.click("#foxSpeech .fox-say-b button:has-text('Погладить')")
        pg.wait_for_timeout(300)
        check("закружилась" in pg.evaluate("document.querySelector('#foxSpeech .fox-say-t').textContent"), "нет пасхалки на 12-м поглаживании")
        check(pg.locator(".fox-heart").count() >= 10, "в пасхалке мало сердечек")
        shot("2-easter")
        pg.wait_for_function("document.querySelectorAll('.fox-heart').length === 0", timeout=4000)

        # --- 3. спросить → гайд
        pg.click("#foxSpeech .fox-say-b button:has-text('Спросить')")
        labels = pg.eval_on_selector_all("#foxSpeech .fox-say-b button", "e => e.map(x => x.textContent)")
        check(labels == ["Пройти гайд", "Объяснить элемент", "Экскурсия по программе", "Назад"], "выбор в «Спросить»: %s" % labels)
        pg.click("#foxSpeech .fox-say-b button:has-text('Пройти гайд')")
        pg.wait_for_function("document.querySelector('.fox-spot.is-on')")
        pg.wait_for_timeout(600)
        wait_typed()
        check("MemeAlerts" in say_text(), "первый шаг гайда не про раздел: %r" % say_text())
        check(pg.evaluate("!document.querySelector('.fox-shield').hidden"), "щит не включён на время гайда")
        shot("3-guide-1")

        # блокировка страницы
        pg.evaluate("window.__calls.length = 0")
        pg.mouse.click(700, 500)
        check(pg.evaluate("window.__calls.length") == 0, "во время гайда клик дошёл до страницы")

        # шаг 2: «окошко» ровно на строке состояния
        pg.click("#foxSpeech .fox-say-b button:has-text('Дальше')")
        pg.wait_for_timeout(600)
        sb = spot_box(); tb = box_of("#mcState")
        check(sb and sb["on"] and abs(sb["l"] - (tb["l"] - 6)) < 3 and abs(sb["t"] - (tb["t"] - 6)) < 3 and abs(sb["w"] - (tb["w"] + 12)) < 4,
              "подсветка шага 2 не на #mcState: %s vs %s" % (sb, tb))
        check(pg.evaluate("document.querySelector('.fox-tag').textContent") == "Подключения", "подпись шага 2")
        check("Шаг 2 из" in pg.evaluate("document.querySelector('.fox-say-n').textContent"), "нет счётчика шагов")
        shot("3-guide-2")

        # идём до конца, на каждом шаге подсветка внутри окна
        total = pg.evaluate("parseInt(document.querySelector('.fox-say-n').textContent.split('из')[1])")
        for i in range(3, total + 1):
            pg.click("#foxSpeech .fox-say-b button.is-pri")
            pg.wait_for_timeout(450)
            sb = spot_box()
            check(sb is not None and sb["w"] > 0, "на шаге %d нет подсветки" % i)
            if i in (6, 8):
                shot("3-guide-%d" % i)
        # назад работает
        pg.click("#foxSpeech .fox-say-b button:has-text('Назад')")
        check("Шаг %d из" % (total - 1) in pg.evaluate("document.querySelector('.fox-say-n').textContent"), "«Назад» не вернул шаг")
        pg.click("#foxSpeech .fox-say-b button.is-pri")
        pg.click("#foxSpeech .fox-say-b button.is-pri")  # «Готово»
        pg.wait_for_timeout(500)
        check("Вот и всё" in say_text(), "нет финала гайда: %r" % say_text())
        check(pg.evaluate("document.querySelector('.fox-shield').hidden"), "щит остался после гайда")
        check(pg.evaluate("!document.querySelector('.fox-spot') || document.querySelector('.fox-spot').hidden || !document.querySelector('.fox-spot').classList.contains('is-on')"), "затемнение осталось после гайда")
        shot("3-guide-done")

        # --- 4. объяснить элемент
        pg.click("#foxSpeech .fox-say-b button:has-text('Объяснить элемент')")
        pg.wait_for_timeout(400)
        check(pg.evaluate("document.querySelector('.fox-shield').hidden"), "в режиме объяснения щит не должен мешать наведению")
        row_inp = "#mcList .mc-row:not(.locked):not(.gone) .mc-amt"
        pg.hover(row_inp)
        pg.wait_for_timeout(450)
        check("Количество мемкоинов" in pg.evaluate("document.querySelector('.fox-tag').textContent") and "нажми" in pg.evaluate("document.querySelector('.fox-tag').textContent"),
              "подпись при наведении: %r" % pg.evaluate("document.querySelector('.fox-tag').textContent"))
        sb = spot_box(); tb = box_of(row_inp)
        check(sb and abs(sb["l"] - (tb["l"] - 6)) < 3 and abs(sb["w"] - (tb["w"] + 12)) < 4, "подсветка при наведении не на поле: %s vs %s" % (sb, tb))
        shot("4-hover")
        pg.evaluate("window.__calls.length = 0")
        pg.click(row_inp)
        pg.wait_for_timeout(300)
        wait_typed()
        check("зритель за один выкуп" in say_text(), "объяснение поля: %r" % say_text())
        pg.wait_for_timeout(500)
        check(pg.evaluate("document.querySelector('.fox-tag').textContent") == "Количество мемкоинов", "после нажатия подпись должна быть без «нажми»: %r" % pg.evaluate("document.querySelector('.fox-tag').textContent"))
        check(pg.evaluate("!document.querySelector('.fox-spot').classList.contains('is-soft')"), "после нажатия затемнение должно стать полным")
        check(pg.evaluate("document.activeElement.tagName") != "INPUT", "поле получило фокус в режиме объяснения")
        shot("4-explained")
        # кнопка «Добавить»: объясняется, а не нажимается
        pg.click("#mcList .mc-row:not(.locked):not(.gone) .mc-ctl button")
        pg.wait_for_timeout(200)
        check(pg.evaluate("window.__calls.filter(c => c.cmd === 'memecoins_set').length") == 0, "кнопка «Добавить» сработала в режиме объяснения")
        check("Добавить" in say_text(), "объяснение кнопки: %r" % say_text())
        # вкладка «Вручную»: объясняется и не переключается
        pg.click("#mcTabG")
        pg.wait_for_timeout(200)
        check(pg.get_attribute("#mcTabR", "aria-selected") == "true", "вкладка переключилась в режиме объяснения")
        check("мемкоины напрямую" in say_text() or "напрямую" in say_text(), "объяснение вкладки: %r" % say_text())
        # Esc
        pg.keyboard.press("Escape")
        pg.wait_for_timeout(450)
        check(pg.evaluate("document.querySelector('#foxSpeech').hidden"), "Esc не закрыл диалог")
        check("fox-idle.png" in face(), "лицо не вернулось: %s" % face())
        # после выхода страница нажимается как обычно
        pg.click("#mcTabG")
        check(pg.get_attribute("#mcTabG", "aria-selected") == "true", "после выхода вкладки не переключаются")
        pg.click("#mcTabR")

        # --- 5. Esc во время гайда и уход на другую вкладку
        pg.click("#foxMascot")
        pg.click("#foxSpeech .fox-say-b button:has-text('Спросить')")
        pg.click("#foxSpeech .fox-say-b button:has-text('Пройти гайд')")
        pg.wait_for_timeout(400)
        pg.keyboard.press("Escape")
        pg.wait_for_timeout(450)
        check(pg.evaluate("document.querySelector('#foxSpeech').hidden && document.querySelector('.fox-shield').hidden"), "Esc не остановил гайд")
        pg.click("#foxMascot")
        check(not pg.evaluate("document.querySelector('#foxSpeech').hidden"), "диалог не открылся повторно")
        pg.click('a[data-p="settings"]')
        check(pg.evaluate("document.querySelector('#foxSpeech').hidden"), "диалог остался после ухода из «Мемкоинов»")
        # вне «Мемкоинов» лис просто реагирует
        pg.click("#foxMascot")
        check(pg.locator("#foxSpeech .fox-say-b button").count() == 0 or pg.evaluate("document.querySelector('#foxSpeech .fox-say-b').hidden"), "вне «Мемкоинов» появились кнопки диалога")

        # --- 6. узкое окно: лис и пузырь не закрывают подсвеченный блок ни на одном шаге
        pg.click('a[data-p="memecoins"]')
        pg.set_viewport_size({"width": 1100, "height": 700})
        pg.wait_for_timeout(200)
        pg.click("#foxMascot")
        pg.click("#foxSpeech .fox-say-b button:has-text('Спросить')")
        pg.click("#foxSpeech .fox-say-b button:has-text('Пройти гайд')")
        for i in range(1, total + 1):
            pg.wait_for_timeout(650)
            sb = spot_box()
            zone = pg.evaluate("""() => { const d = document.getElementById('foxMascotDock').getBoundingClientRect();
                const s = document.getElementById('foxSpeech').getBoundingClientRect();
                return {l: Math.min(d.left, s.left), r: Math.max(d.right, s.right), t: Math.min(d.top, s.top), b: Math.max(d.bottom, s.bottom)}; }""")
            overlap = sb and sb["w"] > 0 and not (sb["l"] + sb["w"] < zone["l"] or sb["l"] > zone["r"] or sb["t"] + sb["h"] < zone["t"] or sb["t"] > zone["b"])
            check(not overlap, "шаг %d: лис или пузырь закрывают подсвеченный блок: %s %s" % (i, sb, zone))
            if i in (1, 8):
                shot("5-narrow-step%d" % i)
            if i < total:
                pg.click("#foxSpeech .fox-say-b button.is-pri")
        pg.keyboard.press("Escape")

        check(not errors, "ошибки JS: %s" % errors)
        b.close()

    if bad:
        print("ПРОВАЛ:")
        for t in bad:
            if t:
                print(" -", t)
        sys.exit(1)
    print("OK: лис-маскот во вкладке «Мемкоины» работает")


if __name__ == "__main__":
    main()
