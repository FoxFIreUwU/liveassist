"""Проверка страницы оверлея для OBS в настоящем браузере: «Чат» и «Плеер» в одной сцене.
Вместо программы подставляется поддельный сервер: страница, скрипты и WebSocket отдаются теми же
файлами и теми же сообщениями, что и настоящий сервер (src-tauri/src/server). Запуск: python3 tests/browser-overlay.py"""
import json, pathlib, sys, base64, io, re
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
FE = ROOT / "frontend" / "js"
OV = ROOT / "src-tauri" / "overlay"
OUT = ROOT / "tests" / "out"; OUT.mkdir(exist_ok=True)
ASSETS = {"overlay.js": OV / "overlay.js", "wstyle.js": FE / "wstyle.js", "wfx.js": FE / "wfx.js", "wtheme.js": FE / "wtheme.js", "wchat.js": FE / "wchat.js", "wplayer.js": FE / "wplayer.js", "wgoal.js": FE / "wgoal.js", "winter.js": FE / "winter.js", "wclock.js": FE / "wclock.js", "wtext.js": FE / "wtext.js"}

def png_cover():
    from PIL import Image
    im = Image.new("RGB", (200, 200)); px = im.load()
    for x in range(200):
        for y in range(200): px[x, y] = (230 - y // 2, 90 + x // 3, 160)
    b = io.BytesIO(); im.save(b, "PNG")
    return "data:image/png;base64," + base64.b64encode(b.getvalue()).decode()

def main():
    problems = []
    scene = {"slug": "osnovnoy", "w": 1280, "h": 720, "layers": [
        {"k": "Чат", "x": 2, "y": 5, "w": 30, "h": 55, "o": 100, "c": {}},
        {"k": "Плеер", "x": 2, "y": 80, "w": 40, "h": 14, "o": 100, "c": {"bxFill": "#0a1a4a", "showVis": True}},
        {"k": "Цель донатов", "x": 50, "y": 60, "w": 45, "h": 14, "o": 100, "c": {}},
        {"k": "Часы", "x": 70, "y": 5, "w": 20, "h": 10, "o": 100, "c": {"sec": True, "h24": True}},
        {"k": "Свой текст", "x": 60, "y": 80, "w": 35, "h": 8, "o": 100, "c": {"txt": "Привет, чат!"}},
        {"k": "Колесо", "x": 50, "y": 4, "w": 28, "h": 38, "o": 100, "c": {}},
        {"k": "Аукцион", "x": 50, "y": 46, "w": 28, "h": 30, "o": 100, "c": {}},
        {"k": "Донаты", "x": 60, "y": 5, "w": 20, "h": 20, "o": 100, "c": {}}]}
    msgs = [{"seq": 1, "id": "a", "platform": "twitch", "kind": "chat", "author": "mint_fox", "color": "#ff6b9d", "badges": [], "parts": [{"text": "Привет!"}], "ts": 1, "amount": None}]
    cover = png_cover()
    track = {"status": "playing", "title": "Untouched", "artist": "The Veronicas", "album": "", "app": "Spotify", "cover": cover, "pos": 30000, "dur": 200000}
    inter = {"a": {"st": "run", "left": 187, "cur": "₽",
                   "lots": [{"n": "Dark Souls III", "v": 1200, "c": 9}, {"n": "Hades II", "v": 780, "c": 6}, {"n": "Celeste", "v": 310, "c": 3}],
                   "last": {"who": "mint_fox", "lot": "Hades II", "amt": 120}, "win": None, "top": []},
             "w": {"segs": [{"n": "Dark Souls III", "w": 1}, {"n": "Hades II", "w": 1}, {"n": "Celeste", "w": 1}],
                   "pi": 0, "ty": 0, "fr": 1, "ang": 0.4, "om": 0, "spin": False, "win": 2, "show": True, "rev": 1}}
    with sync_playwright() as p:
        b = p.chromium.launch(); pg = b.new_page(viewport={"width": 1280, "height": 720})
        errs = []
        pg.on("pageerror", lambda e: errs.append(str(e)))
        html = (OV / "overlay.html").read_text(encoding="utf-8")
        pg.route("**/overlay/**", lambda r: r.fulfill(status=200, content_type="text/html", body=html))
        def serve(path):
            body = path.read_text(encoding="utf-8")
            return lambda route, request=None: route.fulfill(status=200, content_type="text/javascript", body=body)
        for name, path in ASSETS.items():
            pg.route("**/overlay-assets/" + name, serve(path))
        state = {"ws": None}
        def on_ws(ws):
            state["ws"] = ws
            ws.send(json.dumps({"t": "hello", "scene": scene, "messages": msgs}))
            ws.send(json.dumps({"t": "music", "s": track}))
            ws.send(json.dumps({"t": "goal", "g": {"name": "Новый микрофон", "currentAmount": 12450, "goalAmount": 20000, "isCompleted": False}}))
            ws.send(json.dumps({"t": "inter", "s": inter}))
        pg.route_web_socket("**/ws/osnovnoy", on_ws)
        pg.goto("http://127.0.0.1:47800/overlay/osnovnoy"); pg.wait_for_timeout(900)
        q = pg.evaluate
        r = q("""() => ({ chat: document.querySelectorAll('.sachat-msg').length, players: document.querySelectorAll('.saplayer').length,
              title: (document.querySelector('.sap-title')||{}).textContent, artist: (document.querySelector('.sap-artist')||{}).textContent,
              cover: !!document.querySelector('.sap-cover img'), layers: document.querySelectorAll('.layer').length,
              off: document.querySelector('.saplayer').classList.contains('off'),
              vis: getComputedStyle(document.querySelector('.sap-vis i')).animationPlayState })""")
        if r["chat"] != 1 or r["players"] != 1: problems.append("виджеты: %s" % r)
        if r["layers"] != 7: problems.append("«Донаты» не должны рисоваться, слоёв: %s" % r["layers"])
        if r["title"] != "Untouched" or r["artist"] != "The Veronicas" or not r["cover"]: problems.append("плеер не показал трек: %s" % r)
        if r["off"]: problems.append("плеер спрятан, хотя трек играет")
        if r["vis"] != "running": problems.append("столбики не двигаются: %s" % r["vis"])
        g = q("""() => ({ n: document.querySelectorAll('.sagoal').length, name: (document.querySelector('.sag-name')||{}).textContent,
              pct: (document.querySelector('.sag-pct')||{}).textContent, off: document.querySelector('.sagoal').classList.contains('off') })""")
        if g["n"] != 1 or g["name"] != "Новый микрофон" or g["pct"] != "62%" or g["off"]: problems.append("цель не показана: %s" % g)
        clock = q("""() => ({ n: document.querySelectorAll('.sawc').length, t: (document.querySelector('.sawc-time')||{}).textContent })""")
        if clock["n"] != 1 or not re.match(r"^\d{2}:\d{2}:\d{2}$", clock["t"] or ""): problems.append("часы не показаны: %s" % clock)
        txt = q("""() => ({ n: document.querySelectorAll('.sawt').length, t: (document.querySelector('.sawt-txt')||{}).textContent,
              kids: document.querySelectorAll('.sawt-txt *').length })""")
        if txt["n"] != 1 or txt["t"] != "Привет, чат!" or txt["kids"] != 0: problems.append("свой текст не показан: %s" % txt)
        wheel = q("""() => ({ n: document.querySelectorAll('.siw-whl').length, off: (document.querySelector('.siw-whl')||{classList:{contains:()=>true}}).classList.contains('off'),
              canvas: !!document.querySelector('.siw-whl canvas'), win: (document.querySelector('.siw-wn-n')||{}).textContent,
              hidden: (document.querySelector('.siw-wn')||{}).hidden })""")
        if wheel["n"] != 1 or wheel["off"] or not wheel["canvas"]: problems.append("колесо не показано: %s" % wheel)
        if wheel["win"] != "Celeste" or wheel["hidden"]: problems.append("победитель колеса не показан: %s" % wheel)
        auction = q("""() => ({ n: document.querySelectorAll('.siw-au').length, off: (document.querySelector('.siw-au')||{classList:{contains:()=>true}}).classList.contains('off'),
              lots: document.querySelectorAll('.siw-au .siw-lot').length, timer: (document.querySelector('.siw-au .siw-tm')||{}).textContent })""")
        if auction["n"] != 1 or auction["off"] or auction["lots"] < 2: problems.append("аукцион не показан: %s" % auction)
        if not re.match(r"^\d{2}:\d{2}$", auction["timer"] or ""): problems.append("таймер аукциона не показан: %s" % auction)
        pg.screenshot(path=str(OUT / "overlay.png"))
        # рост суммы доходит до страницы; «цели нет» скрывает виджет; мусор не ломает
        state["ws"].send(json.dumps({"t": "goal", "g": {"name": "Новый микрофон", "currentAmount": 20000, "goalAmount": 20000, "isCompleted": True}})); pg.wait_for_timeout(300)
        if not q("document.querySelector('.sagoal').classList.contains('done')"): problems.append("достижение цели не дошло до страницы")
        state["ws"].send(json.dumps({"t": "goal", "g": None})); pg.wait_for_timeout(300)
        if not q("document.querySelector('.sagoal').classList.contains('off')"): problems.append("без цели виджет должен прятаться")
        state["ws"].send(json.dumps({"t": "goal", "g": "мусор"})); pg.wait_for_timeout(100)
        state["ws"].send(json.dumps({"t": "goal", "g": {"name": "<img src=x onerror=window.PWNED=1>", "currentAmount": 1, "goalAmount": 2}})); pg.wait_for_timeout(300)
        if q("!!window.PWNED || document.querySelectorAll('.sagoal img').length"): problems.append("чужая разметка из цели попала на страницу")
        # живые столбики: уровни от сервера двигают столбики, null возвращает анимацию
        state["ws"].send(json.dumps({"t": "lv", "b": [0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0, 128, 128, 128, 128]})); pg.wait_for_timeout(300)
        lv = q("""() => ({ live: document.querySelector('.saplayer').classList.contains('live'), v: [...document.querySelectorAll('.sap-vis i')].map(b => b.style.getPropertyValue('--lv')) })""")
        if not lv["live"] or len(lv["v"]) < 2 or lv["v"][0] == lv["v"][1]: problems.append("уровни не дошли до столбиков: %s" % lv)
        state["ws"].send(json.dumps({"t": "lv", "b": None})); pg.wait_for_timeout(200)
        if q("document.querySelector('.saplayer').classList.contains('live')"): problems.append("null не вернул анимацию")
        state["ws"].send(json.dumps({"t": "lv", "b": "мусор"})); pg.wait_for_timeout(100)
        state["ws"].send(json.dumps({"t": "lv", "b": [255] * 16})); pg.wait_for_timeout(200)
        if not q("document.querySelector('.saplayer').classList.contains('live')"): problems.append("уровни после мусора не приняты")
        state["ws"].send(json.dumps({"t": "lv", "b": None})); pg.wait_for_timeout(100)
        # пауза → столбики замирают; новый трек → текст меняется
        state["ws"].send(json.dumps({"t": "music", "s": dict(track, status="paused")})); pg.wait_for_timeout(300)
        if q("getComputedStyle(document.querySelector('.sap-vis i')).animationPlayState") != "paused": problems.append("на паузе столбики не замерли")
        state["ws"].send(json.dumps({"t": "music", "s": dict(track, title="Другой трек", artist="Другой", cover=None)})); pg.wait_for_timeout(300)
        if q("document.querySelector('.sap-title').textContent") != "Другой трек": problems.append("смена трека не дошла")
        # ничего не играет → по умолчанию виджет прячется
        state["ws"].send(json.dumps({"t": "music", "s": {"status": "none"}})); pg.wait_for_timeout(300)
        if not q("document.querySelector('.saplayer').classList.contains('off')"): problems.append("при тишине виджет должен прятаться")
        # «Скрыть оверлей»
        state["ws"].send(json.dumps({"t": "hidden", "v": True})); pg.wait_for_timeout(100)
        if q("getComputedStyle(document.getElementById('stage')).visibility") != "hidden": problems.append("«Скрыть оверлей» не сработал")
        # враждебное состояние: разметка и чужая обложка
        state["ws"].send(json.dumps({"t": "hidden", "v": False}))
        state["ws"].send(json.dumps({"t": "music", "s": {"status": "playing", "title": "<img src=x onerror=window.PWNED=1>", "artist": "x", "cover": "https://evil.example/x.png", "pos": 0, "dur": 0}})); pg.wait_for_timeout(300)
        if q("!!window.PWNED || document.querySelectorAll('.saplayer img').length"): problems.append("чужая разметка или обложка попала на страницу")
        b.close()
    if errs: problems.append("ошибки страницы: %s" % errs[:3])
    if problems:
        print("ПРОБЛЕМЫ:"); [print(" -", x) for x in problems]; sys.exit(1)
    print("Проверка оверлея пройдена. Скриншот: tests/out/overlay.png")
main()
