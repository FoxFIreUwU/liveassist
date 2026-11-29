"""Проверка панели настроек виджета (вкладки-группы) в настоящем браузере (Chromium через Playwright).

Монтирует SAW.panel для «Цели донатов» и «Чата» и проверяет по DOM: вкладки («Основное», «Цвета», «Текст», «Фон блока»,
«Эффекты»…), переключение, поиск по всем вкладкам, сворачиваемые «Расширенные», счётчик изменённых полей на вкладке.
Скриншоты кладёт в tests/out/panel-*.png.

Запуск (нужны python3 и playwright с Chromium):   python3 tests/browser-panel.py
В обычной работе программы этот файл не участвует — это только проверка при разработке."""
import pathlib
import sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
JS = ROOT / "frontend" / "js"
CSS = ROOT / "frontend" / "css"
OUT = ROOT / "tests" / "out"
OUT.mkdir(exist_ok=True)

HTML = """<!doctype html><meta charset="utf-8"><body style="margin:0;background:#0d0a16;color:#e8e5f0;font:13px sans-serif">
<div id="host" style="width:330px;padding:12px"></div></body>"""


def main():
    problems = []

    def check(ok, text):
        if not ok:
            problems.append(text)

    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 380, "height": 1100})
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
        pg.set_content(HTML)
        pg.add_style_tag(path=str(CSS / "app.css"))
        for f in ["wstyle", "wfx", "wlooks", "wchat", "wplayer", "wgoal", "winter", "wtheme", "wpanel"]:
            pg.add_script_tag(path=str(JS / (f + ".js")))

        def mount(wid):
            pg.evaluate("""(wid) => {
              const host = document.getElementById('host'); host.textContent = '';
              const def = SAW.get(wid); window.VALS = {};
              window.PN = SAW.panel.mount(host, def, {
                get: () => window.VALS, set: (p) => Object.assign(window.VALS, p),
                del: (k) => k.forEach((x) => delete window.VALS[x]),
                preset: () => {}, replace: (c) => { window.VALS = c; } });
            }""", wid)

        def tabs():
            return pg.eval_on_selector_all(".wp-gt button", "els => els.map(e => e.firstChild.textContent)")

        def sections():
            return pg.eval_on_selector_all(".wp-sec:not(.wp-tr) > summary", "els => els.map(e => e.firstChild.textContent)")

        # ——— Цель донатов ———
        mount("goal")
        t = tabs()
        print("goal tabs:", t)
        check(t[:1] == ["Основное"], "первая вкладка должна быть «Основное»: %s" % t)
        for need in ["Цвета", "Текст", "Фон блока", "Эффекты", "Элементы", "Анимация", "Положение", "Поведение"]:
            check(need in t, "нет вкладки «%s»" % need)
        check("Общие" not in t and "Расширенные" not in t, "старые вкладки «Общие / Расширенные» остались")
        check(sections()[:2] == ["Внешний вид", "Что показывать"], "в «Основном» ожидались «Внешний вид», «Что показывать»: %s" % sections())
        pg.screenshot(path=str(OUT / "panel-goal-main.png"))

        pg.click(".wp-gt button:has-text('Эффекты')")
        s = sections()
        print("goal / Эффекты:", s)
        check(len(s) >= 10 and all(x.startswith("Эффект") for x in s), "во вкладке «Эффекты» должны быть только эффекты: %s" % s)
        check("Фон блока: рамка" not in s, "рамка фона попала в «Эффекты»")
        pg.screenshot(path=str(OUT / "panel-goal-fx.png"))

        pg.click(".wp-gt button:has-text('Фон блока')")
        s = sections()
        print("goal / Фон блока:", s)
        check(s[0] == "Фон блока: заливка и градиент", "первой во вкладке «Фон блока» ждали заливку: %s" % s)
        check("Расширенные" in s, "в «Фон блока» нет сворачиваемых «Расширенных» (отступы, размытие)")
        check(pg.locator(".wp-adv").first.evaluate("e => e.open") is False, "«Расширенные» должны быть свёрнуты")
        pg.click(".wp-adv > summary")
        check("Фон блока: отступы внутри" in sections(), "после раскрытия «Расширенных» нет «Фон блока: отступы внутри»")
        pg.screenshot(path=str(OUT / "panel-goal-bg.png"))

        pg.click(".wp-gt button:has-text('Положение')")
        s = sections()
        check(s == ["Положение и размеры"], "во вкладке «Положение» ждали один раздел без обёртки: %s" % s)
        check(pg.locator(".wp-adv").count() == 0, "во вкладке только «расширенное» — обёртка не нужна")

        # изменённое поле → счётчик на вкладке
        pg.evaluate("() => { window.VALS.fxGlowOn = true; window.PN.refresh(); }")
        badge = pg.locator(".wp-gt button:has-text('Эффекты') .wp-gn").inner_text()
        check(badge == "1", "счётчик на вкладке «Эффекты» должен быть 1, а он %r" % badge)

        # поиск идёт по всем вкладкам и подписывает вкладку
        SQ = "input.wp-qs"   # у галереи готовых стилей своё поле поиска
        pg.click(SQ)
        pg.keyboard.type("свечение")
        pg.wait_for_timeout(50)
        check(pg.evaluate("() => document.activeElement && document.activeElement.getAttribute('aria-label')") == "Найти настройку",
              "после ввода в поиск фокус остался не в поле поиска (печать прерывается)")
        check(pg.input_value(SQ) == "свечение", "в поле поиска набрано не всё: %r" % pg.input_value(SQ))
        tags = pg.eval_on_selector_all(".wp-sec .wp-tag", "els => els.map(e => e.textContent)")
        print("search tags:", tags)
        check(any("Эффекты" in x for x in tags), "в поиске у раздела не подписана вкладка: %s" % tags)
        check(pg.locator(".wp-gt button.on").count() == 0, "при поиске ни одна вкладка не должна быть выбрана")
        pg.screenshot(path=str(OUT / "panel-goal-search.png"))
        pg.fill(SQ, "")
        pg.wait_for_timeout(50)

        # ——— Чат ———
        mount("chat")
        t = tabs()
        print("chat tabs:", t)
        check("Цвета" not in t, "у чата нет цветовых разделов — вкладки «Цвета» быть не должно (пустые вкладки скрываются)")
        for need in ["Основное", "Текст", "Фон блока", "Эффекты", "Элементы", "Анимация", "Положение", "Поведение"]:
            check(need in t, "у чата нет вкладки «%s»" % need)
        pg.click(".wp-gt button:has-text('Элементы')")
        s = sections()
        print("chat / Элементы:", s)
        check("Значки ролей (модератор, VIP…)" in s, "значки ролей должны быть во вкладке «Элементы»")

        # ——— Аукцион и колесо: те же вкладки общего стиля и галерея образов ———
        for wid in ["auction", "wheel"]:
            mount(wid)
            t = tabs()
            print(wid, "tabs:", t)
            check(t[:1] == ["Основное"], wid + ": первая вкладка должна быть «Основное»: %s" % t)
            for need in ["Цвета", "Текст", "Фон блока", "Эффекты", "Анимация", "Поведение"]:
                check(need in t, wid + ": нет вкладки «%s»" % need)
            check(pg.locator(".wp-gal").count() > 0, wid + ": готовые образы должны быть галереей")
            pg.click(".wp-gt button:has-text('Фон блока')")
            s = sections()
            check(s[0] == "Фон блока: заливка и градиент", wid + ": во вкладке «Фон блока» ждали заливку: %s" % s)
            pg.click(".wp-gt button:has-text('Эффекты')")
            s = sections()
            check(len(s) >= 10 and all(x.startswith("Эффект") for x in s), wid + ": во вкладке «Эффекты» должны быть только эффекты: %s" % s)
            pg.screenshot(path=str(OUT / ("panel-" + wid + ".png")))
        mount("wheel")
        check(pg.locator(".wp-gt button:has-text('Элементы')").count() == 1, "у колеса должна быть вкладка «Элементы» (палитра и вид)")

        # ——— Общий стиль (панель темы) ———
        mount("theme")
        t = tabs()
        print("theme tabs:", t)
        check(t == ["Цвета", "Фон блока", "Эффекты"], "у общего стиля ждали вкладки Цвета / Фон блока / Эффекты: %s" % t)

        b.close()

    if errors:
        problems.append("ошибки в консоли: %s" % errors[:5])
    if problems:
        print("\nПРОБЛЕМЫ:")
        for x in problems:
            print(" -", x)
        sys.exit(1)
    print("\nOK: панель с вкладками-группами работает")


if __name__ == "__main__":
    main()
