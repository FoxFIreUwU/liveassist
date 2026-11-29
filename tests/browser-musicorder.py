"""Проверка вкладки «Заказ музыки» в режиме браузерного предпросмотра.
В настоящем приложении поиск, очередь и плеер работают через Rust/Tauri; здесь проверяем,
что макет не выдаёт тестовые треки за реальные данные и честно сообщает об отсутствии backend.
Запуск: python3 tests/browser-musicorder.py
"""
import pathlib, sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "tests" / "out"; OUT.mkdir(exist_ok=True)
bad = []
def check(ok, what):
    print(("ok   " if ok else "FAIL ") + what)
    if not ok: bad.append(what)

with sync_playwright() as p:
    b = p.chromium.launch(); pg = b.new_page(viewport={"width": 1280, "height": 800})
    errs = []; pg.on("pageerror", lambda e: errs.append(str(e)))
    pg.goto((ROOT / "frontend" / "index.html").as_uri())
    pg.click('.rail a[data-p="music"]'); pg.wait_for_selector("#music.on")
    check(pg.inner_text("#moStatusTitle") == "Откройте Live Assist", "браузерный режим честно сообщает, что нужен backend")
    check(pg.locator("#moList .mo-row").count() == 0, "нет фальшивых демонстрационных треков")
    check(pg.locator("#moNow .mo-player-empty").is_visible(), "пустой плеер не притворяется воспроизводящим")
    check(pg.locator("#moAdd").is_disabled() and pg.locator("#moChk").is_disabled(), "действия недоступны без Rust/Tauri")
    check(pg.locator("#moIn").is_disabled(), "поле заказа недоступно без backend")
    for st in ("strict", "soft"):
        pg.evaluate("s=>{document.documentElement.setAttribute('data-style',s)}", st)
        for (w, h) in ((1280, 800), (1000, 640), (600, 900)):
            pg.set_viewport_size({"width": w, "height": h}); pg.wait_for_timeout(100)
            ov = pg.evaluate("()=>{var m=document.querySelector('main'),pg=document.getElementById('music');return Math.max(m.scrollWidth-m.clientWidth,pg.scrollWidth-pg.clientWidth)}")
            check(ov <= 1, f"нет горизонтальной прокрутки: {st} {w}x{h} (лишних {ov}px)")
    pg.set_viewport_size({"width": 1280, "height": 800})
    pg.evaluate("document.documentElement.setAttribute('data-style','soft')"); pg.screenshot(path=str(OUT / "music-soft.png"))
    pg.evaluate("document.documentElement.setAttribute('data-style','strict')"); pg.screenshot(path=str(OUT / "music-strict.png"))
    check(not errs, "ошибок JS в консоли нет: " + "; ".join(errs))
    b.close()
print("\nИТОГ:", "всё прошло" if not bad else f"провалено {len(bad)}")
sys.exit(1 if bad else 0)
