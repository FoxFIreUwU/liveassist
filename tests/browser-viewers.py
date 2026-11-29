"""Проверка виджета «Счётчик зрителей» в настоящем браузере (Chromium через Playwright).

Рисует все готовые стили на тёмном и светлом фоне во всех четырёх режимах («Сумма», «Только Twitch»,
«Только YouTube», «Сумма и по отдельности») и отдельно — без эфира (прочерк, ноль, спрятать). Проверяет по DOM:
цифры и подпись, разделение тысяч, части в режиме «по отдельности», прочерк без эфира, прятание, вспышку при
росте, что чужой текст не превращается в разметку. Скриншот кладёт в tests/out/viewers.png.

Запуск (нужны python3 и playwright с Chromium):   python3 tests/browser-viewers.py
В обычной работе программы этот файл не участвует — это только проверка при разработке."""
import pathlib
import sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
JS = ROOT / "frontend" / "js"
OUT = ROOT / "tests" / "out"
OUT.mkdir(exist_ok=True)

HTML = """<!doctype html><meta charset="utf-8"><body style="margin:0;background:#2b2f3a;font-family:sans-serif">
<div id="grid" style="display:grid;grid-template-columns:repeat(2,420px);gap:10px;padding:10px"></div>
</body>"""


def main():
    problems = []

    def check(ok, text):
        if not ok:
            problems.append(text)

    with sync_playwright() as p:
        browser = p.chromium.launch()
        page = browser.new_page(viewport={"width": 900, "height": 900})
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.set_content(HTML)
        for name in ["wstyle.js", "wfx.js", "wtheme.js", "wviewers.js"]:
            page.add_script_tag(path=str(JS / name))
        check(page.evaluate("typeof SAW.viewers.create") == "function", "SAW.viewers.create не найден")

        # 1. все готовые стили, четыре режима, на тёмном и светлом фоне
        page.evaluate("""() => {
          const grid = document.getElementById('grid');
          window.apis = [];
          const modes = ['sum', 'tw', 'yt', 'split'];
          [false, true].forEach((light) => {
            SAW.viewers.presets.forEach((pr) => {
              modes.forEach((m) => {
                const host = document.createElement('div');
                host.style.cssText = 'position:relative;width:420px;height:120px;background:' + (light ? '#f4f4f8' : '#15161c');
                grid.appendChild(host);
                const values = SAW.clean(SAW.viewers.schema, Object.assign({}, pr.values, { src: m, label: 'Зрителей сейчас' }));
                const api = SAW.viewers.create(host, values, { mode: 'app' });
                api.setViewers({ tw: 128, yt: 46 });
                window.apis.push({ host, api, m, pr: pr.id, light });
              });
            });
          });
        }""")

        rows = page.evaluate("""() => window.apis.map((x) => ({
            m: x.m, pr: x.pr, light: x.light,
            num: x.host.querySelector('.sav-num').textContent,
            parts: [...x.host.querySelectorAll('.sav-parts span')].map((s) => s.textContent),
            lbl: x.host.querySelector('.sav-lbl').textContent,
            hidden: x.host.querySelector('.savw').classList.contains('off')
        }))""")
        for r in rows:
            expect = {"sum": "174", "tw": "128", "yt": "46", "split": "174"}[r["m"]]
            check(r["num"] == expect, f"{r['pr']}/{r['m']}: число {r['num']!r}, ждали {expect!r}")
            check(r["lbl"] == "Зрителей сейчас", f"{r['pr']}/{r['m']}: подпись {r['lbl']!r}")
            if r["m"] == "split":
                check(len(r["parts"]) == 2, f"{r['pr']}/split: частей {len(r['parts'])}, ждали 2")
                check(r["parts"] == ["Twitch 128", "YouTube 46"], f"{r['pr']}/split: части {r['parts']}")
            else:
                check(r["parts"] == [], f"{r['pr']}/{r['m']}: части должны быть пустыми")
            check(not r["hidden"], f"{r['pr']}/{r['m']}: виджет не должен быть спрятан")

        # 2. Twitch идёт, YouTube нет; тысячи разделяются
        page.evaluate("""() => {
          const host = document.createElement('div'); host.style.cssText = 'position:relative;width:420px;height:120px';
          document.getElementById('grid').appendChild(host);
          window.tw = SAW.viewers.create(host, SAW.clean(SAW.viewers.schema, { src: 'split' }), { mode: 'app' });
          window.tw.setViewers({ tw: 1234567, yt: null });
        }""")
        twnum = page.evaluate("() => window.tw.root.querySelector('.sav-num').textContent")
        check(twnum == "1 234 567", f"тысячи: {twnum!r}")
        twparts = page.evaluate("() => [...window.tw.root.querySelectorAll('.sav-parts span')].map(s => s.textContent)")
        check(twparts == ["Twitch 1 234 567", "YouTube —"], f"нет эфира на YouTube: части {twparts}")

        # 3. нет эфира вообще: прочерк / ноль / спрятать
        for nodata, want_text, want_off in [("dash", "—", False), ("zero", "0", False), ("hide", "", True)]:
            text, off = page.evaluate("""(nd) => {
              const host = document.createElement('div'); host.style.cssText = 'position:relative;width:420px;height:120px';
              document.getElementById('grid').appendChild(host);
              const api = SAW.viewers.create(host, SAW.clean(SAW.viewers.schema, { nodata: nd }), { mode: 'app' });
              api.setViewers(null);
              return [api.root.querySelector('.sav-num').textContent, api.root.classList.contains('off')];
            }""", nodata)
            check(text == want_text, f"нет эфира ({nodata}): текст {text!r}, ждали {want_text!r}")
            check(off == want_off, f"нет эфира ({nodata}): спрятан {off}, ждали {want_off}")

        # 4. вспышка при росте числа и её отсутствие при падении
        flash = page.evaluate("""() => {
          const host = document.createElement('div'); host.style.cssText = 'position:relative;width:420px;height:120px';
          document.getElementById('grid').appendChild(host);
          const api = SAW.viewers.create(host, SAW.clean(SAW.viewers.schema, { bump: true }), { mode: 'app' });
          api.setViewers({ tw: 10, yt: 0 });
          api.setViewers({ tw: 20, yt: 0 });
          const up = api.root.querySelector('.sav-num').classList.contains('bump');
          api.setViewers({ tw: 5, yt: 0 });
          const down = api.root.querySelector('.sav-num').classList.contains('bump');
          return [up, down];
        }""")
        check(flash[0] is True, "при росте числа вспышки нет")
        check(flash[1] is False, "при падении числа вспышка не должна запускаться")

        # 5. подпись — только текст (чужая разметка не попадает в страницу)
        evil = page.evaluate("""() => {
          const host = document.createElement('div'); document.getElementById('grid').appendChild(host);
          const api = SAW.viewers.create(host, SAW.clean(SAW.viewers.schema, { label: '<img src=x onerror="window.pwned=1">' }), { mode: 'app' });
          api.setViewers({ tw: 1, yt: 1 });
          return [api.root.querySelector('.sav-lbl').textContent, api.root.querySelector('img') !== null, !!window.pwned];
        }""")
        check(len(evil[0]) > 0, "подпись пустая")
        check(evil[1] is False and evil[2] is False, "подпись не должна создавать элементы страницы")

        # 6. изменение настроек без пересоздания
        upd = page.evaluate("""() => {
          const host = document.createElement('div'); host.style.cssText = 'position:relative;width:420px;height:120px';
          document.getElementById('grid').appendChild(host);
          const api = SAW.viewers.create(host, SAW.clean(SAW.viewers.schema, {}), { mode: 'app' });
          api.setViewers({ tw: 7, yt: 3 });
          api.update(SAW.clean(SAW.viewers.schema, { src: 'yt', label: 'Только YouTube' }));
          return [api.root.querySelector('.sav-num').textContent, api.root.querySelector('.sav-lbl').textContent];
        }""")
        check(upd == ["3", "Только YouTube"], f"update: {upd}")

        check(not errors, f"ошибки в консоли страницы: {errors}")
        page.set_viewport_size({"width": 900, "height": 1100})
        page.screenshot(path=str(OUT / "viewers.png"), full_page=True)
        browser.close()

    if problems:
        print("ПРОВЕРКА НЕ ПРОЙДЕНА:")
        for t in problems:
            print(" -", t)
        sys.exit(1)
    print("Счётчик зрителей: все проверки в браузере пройдены. Скриншот:", OUT / "viewers.png")


if __name__ == "__main__":
    main()
