"""Проверка тем интерфейса в настоящем браузере (Chromium через Playwright).

Открывает настоящую страницу frontend/index.html через локальный http-сервер (вместо Rust — заглушка window.__TAURI__) и проверяет по DOM и по
вычисленным стилям: тёмная тема по умолчанию ничего не переопределяет; выбор темы меняет цвета на лету и сохраняется
в localStorage ('ffla-theme'); после перезапуска тема стоит ещё ДО появления <body> (окно не мигает); неверные значения
в теме не применяются; «мягкий» цвет текста считается от темы; светлая тема включает color-scheme: light;
выбор подхватывает вынесенное окно (popout.html) через событие storage; в theme.js нет таймеров и сети.
Скриншоты кладёт в tests/out/theme-<id>.png.

Запуск (нужны python3 и playwright с Chromium):   python3 tests/browser-theme.py
Не проверяется: запуск внутри Tauri, настоящий вход в Twitch, наведение мыши на подсказки.
В обычной работе программы этот файл не участвует."""
import functools
import http.server
import pathlib
import re
import sys
import threading
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "tests" / "out"
OUT.mkdir(exist_ok=True)

STUB = """
window.__h = {};
window.__TAURI__ = {
  tauri: { invoke: (cmd, args) => Promise.reject('stub:' + cmd) },
  event: { listen: (n, cb) => { (window.__h[n] = window.__h[n] || []).push(cb); return Promise.resolve(() => {}); } },
  clipboard: { writeText: () => Promise.resolve() }
};
window.__emit = (n, payload) => (window.__h[n] || []).forEach(cb => cb({ payload }));
"""
# Запоминает, был ли уже <body>, в тот момент, когда на <html> впервые появился data-theme (то есть до первой отрисовки)
EARLY = """
window.__early = null;
// (скрипт запускается до появления <html>, поэтому наблюдаем за document)
new MutationObserver(function () {
  if (window.__early === null && document.documentElement && document.documentElement.hasAttribute('data-theme')) window.__early = !document.body;
}).observe(document, { attributes: true, subtree: true });
"""


# Страницы отдаёт маленький локальный сервер, а не file://: при file:// Chromium (проверено на style.js, который
# этим тестом не затронут) иногда теряет запись в localStorage при перезагрузке и не доставляет событие storage
# между окнами (около трети случаев). Через http такого нет. В программе страницы грузятся не с file://, а с локального адреса Tauri.
class _Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a):
        pass


_srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(_Quiet, directory=str(ROOT)))
threading.Thread(target=_srv.serve_forever, daemon=True).start()
BASE = "http://127.0.0.1:%d/frontend/" % _srv.server_address[1]
INDEX = BASE + "index.html"
POPOUT = BASE + "popout.html"

problems = []


def check(cond, text):
    if not cond:
        problems.append(text)
        print("  ✗", text)
    else:
        print("  ✓", text)


def var(pg, name):
    return pg.evaluate("n => getComputedStyle(document.documentElement).getPropertyValue(n).trim()", name)


def attr(pg, name):
    return pg.evaluate("n => document.documentElement.getAttribute(n)", name)


def inline_len(pg):
    return pg.evaluate("document.documentElement.style.length")


def stored(pg, key="ffla-theme"):
    return pg.evaluate("k => localStorage.getItem(k)", key)


def pick(pg, tid):
    pg.select_option("#themeSel", tid)
    pg.wait_for_timeout(60)


def new_page(ctx, url=INDEX, init=""):
    pg = ctx.new_page()
    pg.errs = []
    pg.on("pageerror", lambda e: pg.errs.append(str(e)))
    # «Failed to load resource» — нет файла шрифта fonts/Inter-Variable.woff2 (в папке fonts только README); так и в исходном проекте
    pg.on("console", lambda m: pg.errs.append(m.text) if m.type == "error" and "Failed to load resource" not in m.text else None)
    pg.add_init_script("try{localStorage.setItem('ffla-motion','off')}catch(e){}" + init)
    pg.add_init_script(STUB)
    pg.add_init_script(EARLY)
    pg.goto(url)
    pg.wait_for_timeout(300)
    return pg


def mix(a, b, t):
    x = [int(a[i:i + 2], 16) for i in (1, 3, 5)]
    y = [int(b[i:i + 2], 16) for i in (1, 3, 5)]
    return "#" + "".join("%02x" % round(x[i] + (y[i] - x[i]) * t) for i in range(3))


def main():
    with sync_playwright() as p:
        b = p.chromium.launch()

        print("1. Тёмная тема по умолчанию")
        ctx = b.new_context(viewport={"width": 1280, "height": 800})
        pg = new_page(ctx)
        check(attr(pg, "data-theme") == "dark", "на <html> стоит data-theme=\"dark\"")
        check(inline_len(pg) == 0, "тёмная тема ничего не переопределяет (в style у <html> пусто)")
        check(var(pg, "--bg") == "#09070f" and var(pg, "--ac") == "#ff7a1a", "цвета берутся из app.css (--bg #09070f, --ac #ff7a1a)")
        check(var(pg, "--tx-main") == "#f5f3f9" and var(pg, "--tx") == "#f5f3f9", "в «Строгом» текст #f5f3f9")
        check(var(pg, "--cs") == "dark", "color-scheme: dark")
        names = pg.evaluate("[...document.querySelectorAll('#themeSel option')].map(o=>o.value)")
        check(names == ["dark", "light", "contrast", "violet", "emerald", "ocean"], "в списке 6 встроенных тем: %s" % names)
        check(pg.evaluate("document.getElementById('themeSel').value") == "dark", "в списке выбрана «Тёмная»")
        check(stored(pg) is None, "пока ничего не выбрано — в localStorage ничего не пишется")

        print("2. «Мягкий» стиль у тёмной темы остаётся как был")
        pg.click('#styleSw button[data-s="soft"]')
        check(var(pg, "--tx-main") == "#e8e5f0" and var(pg, "--tx-soft") == "#a29db2", "#e8e5f0 и #a29db2, как в app.css")
        check(inline_len(pg) == 0, "и по-прежнему ничего не переопределено")
        pg.click('#styleSw button[data-s="strict"]')

        print("3. Выбор темы на лету")
        pick(pg, "light")
        check(attr(pg, "data-theme") == "light" and stored(pg) == "light", "светлая: data-theme и localStorage['ffla-theme']")
        check(var(pg, "--bg") == "#f4f2f8" and var(pg, "--panel") == "#ffffff", "светлая: фон и панели поменялись")
        check(pg.evaluate("getComputedStyle(document.body).backgroundColor") == "rgb(244, 242, 248)", "фон страницы стал светлым")
        check(pg.evaluate("getComputedStyle(document.documentElement).colorScheme") == "light", "color-scheme: light (списки и поля не тёмные)")
        check(var(pg, "--ac-rgb") == "194,80,10" and var(pg, "--bad-rgb") == "197,58,51" and var(pg, "--am-rgb") == "109,63,214",
              "--ac-rgb, --bad-rgb, --am-rgb посчитаны из цветов темы")
        check(var(pg, "--ov-rgb") == "0,0,0", "подсветки поверх фона чёрные (--ov-rgb 0,0,0)")
        check(var(pg, "--line") == "rgba(0,0,0,0.12)", "тонкие линии считаются от --ov-rgb (чёрные, а не белые)")
        check(var(pg, "--tx") == "#1c1830", "--tx берёт значение от --tx-main темы")
        pg.screenshot(path=str(OUT / "theme-light.png"))
        pick(pg, "contrast")
        check(var(pg, "--bg") == "#000000" and var(pg, "--cs") == "dark" and var(pg, "--ac") == "#ffd400", "высокий контраст: чёрный фон, жёлтый акцент, scheme dark")
        pg.screenshot(path=str(OUT / "theme-contrast.png"))
        for tid in ("violet", "emerald", "ocean"):
            pick(pg, tid)
            check(attr(pg, "data-theme") == tid and var(pg, "--ac-rgb") != "255,122,26", "тема «%s» применилась (акцент другой)" % tid)
            pg.screenshot(path=str(OUT / ("theme-%s.png" % tid)))
        pick(pg, "dark")
        check(inline_len(pg) == 0 and var(pg, "--cs") == "dark" and var(pg, "--bg") == "#09070f", "возврат на тёмную убирает все переопределения")
        check(stored(pg) == "dark", "и запоминает выбор")

        print("4. «Мягкий» текст считается от темы")
        pick(pg, "light")
        pg.click('#styleSw button[data-s="soft"]')
        want = mix("#1c1830", "#f4f2f8", 0.055)
        check(var(pg, "--tx-main") == want and var(pg, "--tx") == want, "светлая + Мягкий: текст %s (чуть светлее основного)" % want)
        pg.click('#styleSw button[data-s="strict"]')
        check(var(pg, "--tx-main") == "#1c1830", "светлая + Строгий: опять #1c1830")
        pick(pg, "dark")
        check(var(pg, "--tx-main") == "#f5f3f9", "тёмная + Строгий: #f5f3f9")
        check(not pg.errs, "ошибок в консоли нет: %s" % pg.errs[:3])
        pg.close()

        print("5. Перезапуск: тема на месте и окно не мигает")
        ctx2 = b.new_context(viewport={"width": 1280, "height": 800})
        pg = new_page(ctx2)
        pick(pg, "contrast")
        pg.reload()
        pg.wait_for_timeout(300)
        check(attr(pg, "data-theme") == "contrast" and var(pg, "--bg") == "#000000", "после перезагрузки стоит «Высокий контраст»")
        check(pg.evaluate("window.__early") is True, "тема поставлена до появления <body> (до первой отрисовки)")
        check(pg.evaluate("document.getElementById('themeSel').value") == "contrast", "в списке выбрана та же тема")
        pg.close()

        print("6. Мусор в localStorage")
        ctx3 = b.new_context(viewport={"width": 1280, "height": 800})
        pg = new_page(ctx3, init="try{localStorage.setItem('ffla-theme','нет-такой')}catch(e){}")
        check(attr(pg, "data-theme") == "dark" and inline_len(pg) == 0, "неизвестный id → тёмная, ничего не переопределено")
        pg.close()

        print("7. Неверные значения в теме")
        pg = new_page(ctx3)
        res = pg.evaluate("""() => {
          const T = window.SA.themes;
          const r = {};
          r.badId = T.register({ id: 'bad id!', name: 'x', vars: {} });
          r.dark = T.register({ id: 'dark', name: 'Подмена', vars: { '--bg': '#ff0000' } });
          r.ok = T.register({ id: 'evil', name: 'Проверка', scheme: 'weird', vars: {
            '--bg': 'red', '--ac': '#12345', '--panel': 'url(http://x/y.png)', '--tx': '#ff0000', '--line': '#00ff00',
            'color': '#00ff00', '--warn': 'expression(1)', '--mu': '#abcdef' } });
          window.SA.setTheme('evil');
          const cs = k => getComputedStyle(document.documentElement).getPropertyValue(k).trim();
          r.bg = cs('--bg'); r.ac = cs('--ac'); r.panel = cs('--panel'); r.mu = cs('--mu'); r.warn = cs('--warn');
          r.txInline = document.documentElement.style.getPropertyValue('--tx');
          r.lineInline = document.documentElement.style.getPropertyValue('--line');
          r.colorInline = document.documentElement.style.getPropertyValue('color');
          r.scheme = cs('--cs');
          r.names = T.list().map(t => t.name);
          return r;
        }""")
        check(res["badId"] is False, "тема с неверным id не регистрируется")
        check(res["dark"] is False, "тёмную по умолчанию подменить нельзя")
        check(res["ok"] is True, "тема с частично неверными значениями регистрируется")
        check(res["bg"] == "#09070f" and res["ac"] == "#ff7a1a" and res["panel"] == "#131020" and res["warn"] == "#e5b94a",
              "значения не #RRGGBB не применяются, берутся из тёмной")
        check(res["mu"] == "#abcdef", "верное значение из той же темы применилось")
        check(res["txInline"] == "" and res["lineInline"] == "" and res["colorInline"] == "", "переменные и свойства вне белого списка (--tx, --line, color) игнорируются")
        check(res["scheme"] == "dark", "неизвестная схема → dark")
        check("Подмена" not in res["names"], "подменённая «Тёмная» не появилась в списке")
        pg.evaluate("window.SA.themes.unregister('evil')")
        check(attr(pg, "data-theme") == "dark" and inline_len(pg) == 0, "удаление выбранной темы возвращает тёмную")
        pg.close()

        print("8. Свёрнутая панель: значок переключает темы по кругу")
        pg = new_page(b.new_context(viewport={"width": 1280, "height": 800}))
        pg.click("#navTg")
        check(pg.is_visible("#themeIco") and not pg.is_visible("#themeSel"), "в свёрнутой панели виден значок, список скрыт")
        pg.click("#themeIco")
        check(attr(pg, "data-theme") == "light", "щелчок по значку: тёмная → светлая")
        tip = pg.get_attribute("#themeIco", "data-tip")
        check("Светлая" in tip and "Высокий контраст" in tip, "подсказка значка называет текущую и следующую темы: %s" % tip)
        for _ in range(5):
            pg.click("#themeIco")
        check(attr(pg, "data-theme") == "dark", "после шести щелчков круг замкнулся на тёмной")
        pg.click("#navTg")
        check(pg.evaluate("document.getElementById('themeSel').value") == "dark", "в развёрнутой панели список показывает ту же тему")
        pg.close()

        print("9. Вынесенное окно подхватывает выбор (событие storage)")
        ctx4 = b.new_context(viewport={"width": 1280, "height": 800})
        main_pg = new_page(ctx4)
        pop = new_page(ctx4, url=POPOUT)
        check(attr(pop, "data-theme") == "dark", "вынесенное окно стартует с тёмной")
        pick(main_pg, "violet")
        pop.wait_for_timeout(200)
        check(attr(pop, "data-theme") == "violet" and var(pop, "--ac") == "#a78bfa", "выбрали в главном окне — во вынесенном сменилось само")
        pick(main_pg, "dark")
        pop.wait_for_timeout(200)
        check(attr(pop, "data-theme") == "dark" and inline_len(pop) == 0, "и обратно на тёмную")
        check(not main_pg.errs, "в главном окне нет ошибок: %s" % main_pg.errs[:3])
        pop.close()
        main_pg.close()

        print("10. В theme.js нет таймеров, сети и Tauri")
        src = (ROOT / "frontend" / "js" / "theme.js").read_text(encoding="utf-8")
        code = re.sub(r"/\*.*?\*/", "", src, flags=re.S)
        code = re.sub(r"//[^\n]*", "", code)
        bad = [w for w in ("setInterval", "setTimeout", "requestAnimationFrame", "fetch(", "XMLHttpRequest", "__TAURI__", "WebSocket", "eval(", "innerHTML") if w in code]
        check(not bad, "запрещённых вызовов нет: %s" % bad)
        for page in ("index.html", "popout.html"):
            html = (ROOT / "frontend" / page).read_text(encoding="utf-8")
            check(html.index("js/style.js") < html.index("js/theme.js") < html.index("</head>"), "%s: theme.js подключён в <head> сразу после style.js" % page)

        b.close()

    print()
    if problems:
        print("ПРОБЛЕМЫ (%d):" % len(problems))
        for t in problems:
            print(" -", t)
        sys.exit(1)
    print("Всё в порядке. Скриншоты: tests/out/theme-*.png")


if __name__ == "__main__":
    main()
