"""Скриншоты всех страниц и состояний интерфейса (без Rust: вместо него заглушка window.__TAURI__).
Нужны, чтобы сравнивать вид «до» и «после» правок цветов и проверять темы.
Запуск:  python3 tests/shots-theme.py <папка-проекта> <папка-для-картинок> [тема] [стиль ...]
Пример:  python3 tests/shots-theme.py . /tmp/after            (тёмная тема, строгий и мягкий)
Таймеры и анимации выключены, текущее время подменено, поэтому два запуска дают одинаковые картинки."""
import json, pathlib, sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(sys.argv[1]).resolve()
OUT = pathlib.Path(sys.argv[2]).resolve(); OUT.mkdir(parents=True, exist_ok=True)
THEME = sys.argv[3] if len(sys.argv) > 3 else None
STYLES = sys.argv[4:] or ["strict", "soft"]

STUB = """
window.__h = {};
window.__TAURI__ = {
  tauri: { invoke: (cmd, args) => {
    if (cmd === 'mixer_get') return Promise.resolve(window.__view);
    if (cmd === 'chat_snapshot') return Promise.resolve([]);
    if (cmd.indexOf('mixer_') === 0) return Promise.resolve(null);
    return Promise.reject('stub:' + cmd);
  } },
  event: { listen: (n, cb) => { (window.__h[n] = window.__h[n] || []).push(cb); return Promise.resolve(() => {}); } },
  clipboard: { writeText: () => Promise.resolve() }
};
window.__emit = (n, payload) => (window.__h[n] || []).forEach(cb => cb({ payload }));
// фиксированное «случайное»: чтобы индикаторы и колесо не менялись между запусками
(function(){ var s = 12345; Math.random = function(){ s = (s * 16807) % 2147483647; return (s - 1) / 2147483646; }; })();
"""
VIEW = {"rev": 1, "supported": True, "note": None,
  "device": {"selected": "", "activeName": "Наушники", "list": [{"id": "a", "name": "Наушники", "isDefault": True}]},
  "master": {"volume": 70, "muted": False},
  "apps": [{"key": "app%d" % i, "name": ["Chrome", "Discord", "Spotify", "OBS Studio"][i], "pid": 1000 + i, "count": 1, "volume": 30 + i * 20, "muted": i == 2} for i in range(4)],
  "limiter": {"enabled": True, "threshold": 95, "maxCut": 50, "attack": 50, "release": 2000}, "rules": {}}
MSGS = [{"seq": i, "id": "m%d" % i, "ts": 1000 + i, "platform": "twitch" if i % 2 else "youtube", "kind": "chat",
         "author": "Зритель%d" % i, "color": "#ff7a1a", "badges": [], "parts": [{"text": "привет, это сообщение номер %d" % i}]} for i in range(1, 9)]
FREEZE = "*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important}"

def open_page(b, style, w=1280, h=800, extra=""):
    ctx = b.new_context(viewport={"width": w, "height": h}, reduced_motion="reduce")
    pg = ctx.new_page()
    errs = []
    pg.on("pageerror", lambda e: errs.append(str(e)))
    init = "try{localStorage.setItem('ffla-style','%s');localStorage.setItem('ffla-motion','off');%s}catch(e){}" % (style, extra)
    pg.add_init_script(init); pg.add_init_script(STUB)
    pg.add_init_script("window.__view = %s;" % json.dumps(VIEW))
    pg.goto("file://%s/frontend/index.html" % ROOT); pg.wait_for_timeout(500)
    pg.add_style_tag(content=FREEZE)
    pg.evaluate("v => window.__emit('mixer-changed', v)", VIEW)
    for m in MSGS: pg.evaluate("m => window.__emit('chat-message', m)", m)
    # время эфира и т.п. бегут по таймеру: прячем цифры, остальное остаётся
    pg.add_style_tag(content="#lt{color:transparent!important}")
    pg.wait_for_timeout(250)
    return pg, errs

def shot(pg, name):
    pg.wait_for_timeout(150)
    pg.screenshot(path=str(OUT / (name + ".png")))

def main():
    extra = ""
    if THEME:  # место для этапа 3: выбор темы до загрузки страницы
        extra = "localStorage.setItem('ffla-theme','%s');" % THEME
    bad = 0
    with sync_playwright() as p:
        b = p.chromium.launch()
        for st in STYLES:
            for page in ["home", "stream", "overlay", "mixer", "music", "auction", "wheel", "points", "bot", "conn"]:
                pg, errs = open_page(b, st, extra=extra)
                pg.click('#nav a[data-p="%s"]' % page); pg.wait_for_timeout(300)
                shot(pg, "%s-%s" % (st, page))
                if errs: bad += 1; print("JS-ошибки на", page, errs)
                pg.context.close()
            # особые состояния
            pg, _ = open_page(b, st, extra=extra)
            pg.click('#nav a[data-p="stream"]'); pg.click('#db'); pg.wait_for_timeout(200); shot(pg, "%s-state-blocks" % st)
            pg.keyboard.press("Escape"); pg.context.close()
            pg, _ = open_page(b, st, extra=extra)
            pg.click('#nav a[data-p="stream"]'); pg.click('#de'); pg.wait_for_timeout(200); shot(pg, "%s-state-edit-layout" % st); pg.context.close()
            pg, _ = open_page(b, st, extra=extra)
            pg.click('#nav a[data-p="overlay"]'); pg.click('#pb'); pg.wait_for_timeout(200); shot(pg, "%s-state-presets" % st); pg.context.close()
            pg, _ = open_page(b, st, extra=extra)
            pg.click('#nav a[data-p="overlay"]'); pg.click('#addw'); pg.wait_for_timeout(200); shot(pg, "%s-state-catalog" % st); pg.context.close()
            pg, _ = open_page(b, st, extra=extra)
            pg.click('#nav a[data-p="overlay"]'); pg.click('#vw button[data-v="ws"]'); pg.wait_for_timeout(300); shot(pg, "%s-state-widget-settings" % st); pg.context.close()
            pg, _ = open_page(b, st, extra=extra)
            pg.click('#navTg'); pg.wait_for_timeout(200); pg.hover('#nav a[data-p="mixer"]'); pg.wait_for_timeout(250); shot(pg, "%s-state-rail-mini" % st); pg.context.close()
            pg, _ = open_page(b, st, 1000, 640)
            pg.click('#nav a[data-p="stream"]'); pg.wait_for_timeout(200); shot(pg, "%s-state-small-1000x640" % st); pg.context.close()
        b.close()
    print("готово, картинок:", len(list(OUT.glob("*.png"))), "; страниц с JS-ошибками:", bad)
    sys.exit(1 if bad else 0)
main()
