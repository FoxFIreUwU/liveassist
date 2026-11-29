"""Проверка запуска сценариев со стороны окна и оверлея (Chromium через Playwright).

1) Редактор «Баллы» при подставной связи с Rust: берёт сценарии у Rust, переносит старые из localStorage ВЫКЛЮЧЕННЫМИ,
   отправляет каждое изменение (flows_save), кнопка «Тест выкупа» вызывает flows_test.
2) Страница оверлея: сообщение `fx` из сценария показывает картинку в нужном углу, звук играет с нужной громкостью,
   чужие адреса отбрасываются, «Скрыть оверлей» прячет показ; алерт из сценария живёт столько, сколько задано.
Запуск: python3 tests/browser-flows.py   (нужны python3, playwright с Chromium и Pillow)"""
import io, json, pathlib, sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
FE = ROOT / "frontend" / "js"
OV = ROOT / "src-tauri" / "overlay"
OUT = ROOT / "tests" / "out"; OUT.mkdir(exist_ok=True)
ASSETS = {n: (OV / n if (OV / n).exists() else FE / n) for n in
          ["overlay.js", "wstyle.js", "wfx.js", "wtheme.js", "wchat.js", "wplayer.js", "wgoal.js", "wclock.js", "wtext.js", "walert.js", "wmframe.js", "wmedia.js"]}


def png():
    from PIL import Image
    im = Image.new("RGB", (100, 50), (200, 60, 120)); b = io.BytesIO(); im.save(b, "PNG"); return b.getvalue()


def editor(b, problems):
    old = {"cur": 0, "sc": [{"name": "Старый", "on": True, "nodes": [
        {"id": "n1", "t": "trigger", "x": 0, "y": 0, "p": {"reward": "Привет"}},
        {"id": "n2", "t": "alert", "x": 200, "y": 0, "p": {"text": "{user}!", "sec": 5, "cd": 10}}],
        "links": [{"a": "n1", "k": 0, "b": "n2"}]}]}
    fake = """
      window.__calls = []; window.__rust = %s;
      window.__TAURI__ = { tauri: { invoke: function (cmd, args) {
        window.__calls.push({ cmd: cmd, args: args });
        if (cmd === 'flows_get') return Promise.resolve(window.__rust);
        if (cmd === 'flows_save') { window.__rust = args.data; return Promise.resolve(); }
        if (cmd === 'flows_test') return Promise.resolve();
        return Promise.reject('нет такой команды в проверке: ' + cmd);
      } } };
    """
    # а) в Rust пусто, в localStorage старые сценарии → переносятся выключенными
    pg = b.new_page(viewport={"width": 1400, "height": 850}); errs = []
    pg.on("pageerror", lambda e: errs.append(str(e)))
    pg.add_init_script(fake % "null")
    pg.add_init_script("localStorage.setItem('ffla-points1', %s)" % json.dumps(json.dumps(old)))
    pg.goto((ROOT / "frontend" / "index.html").as_uri()); pg.click('a[data-p="points"]'); pg.wait_for_selector(".nd"); pg.wait_for_timeout(900)
    calls = pg.evaluate("window.__calls")
    saves = [c for c in calls if c["cmd"] == "flows_save"]
    if not saves: problems.append("перенос: сценарии не отправлены в Rust: %s" % [c["cmd"] for c in calls])
    elif any(s["on"] for s in saves[-1]["args"]["data"]["sc"]): problems.append("перенос: старые сценарии не выключены")
    if "Выключен" not in pg.inner_text("#ptSw"): problems.append("перенос: переключатель не показывает «Выключен»")
    # б) тест выкупа
    btn = pg.locator("#ptTest")
    if btn.is_disabled(): problems.append("кнопка «Тест выкупа» отключена в приложении")
    else:
        btn.click(); pg.wait_for_timeout(500)
        t = [c for c in pg.evaluate("window.__calls") if c["cmd"] == "flows_test"]
        if len(t) != 1 or t[0]["args"] != {"index": 0}: problems.append("тест выкупа: ждали flows_test{index:0}, пришло %s" % t)
    # в) правка уходит в Rust
    before = len([c for c in pg.evaluate("window.__calls") if c["cmd"] == "flows_save"])
    pg.locator("#ptPal .pi", has_text="Пауза").first.click(); pg.wait_for_timeout(700)
    saves = [c for c in pg.evaluate("window.__calls") if c["cmd"] == "flows_save"]
    if len(saves) <= before: problems.append("правка не отправлена в Rust")
    elif not any(n["t"] == "pause" for n in saves[-1]["args"]["data"]["sc"][0]["nodes"]): problems.append("в отправленных данных нет новой ноды")
    # г) заглушка «Ответ в чат»
    soon = pg.eval_on_selector_all("#ptPal .pi.soon b", "e=>e.map(x=>x.textContent)")
    if "Ответ в чат" not in soon: problems.append("«Ответ в чат» не помечен как «скоро»: %s" % soon)
    pg.screenshot(path=str(OUT / "flows-editor.png"))
    # д) Rust уже хранит сценарии — они главнее localStorage, и ничего не перезаписывается лишним
    pg2 = b.new_page(viewport={"width": 1400, "height": 850}); pg2.on("pageerror", lambda e: errs.append(str(e)))
    rust = {"cur": 0, "sc": [{"name": "Из Rust", "on": True, "nodes": [{"id": "n1", "t": "trigger", "x": 0, "y": 0, "p": {"reward": "Х"}}], "links": []}]}
    pg2.add_init_script(fake % json.dumps(rust))
    pg2.add_init_script("localStorage.setItem('ffla-points1', %s)" % json.dumps(json.dumps(old)))
    pg2.goto((ROOT / "frontend" / "index.html").as_uri()); pg2.click('a[data-p="points"]'); pg2.wait_for_selector(".nd"); pg2.wait_for_timeout(900)
    if pg2.eval_on_selector("#ptSc", "e=>e.options[e.selectedIndex].textContent") != "Из Rust": problems.append("взяты не сценарии из Rust")
    if "Включён" not in pg2.inner_text("#ptSw"): problems.append("сценарий из Rust выключен без причины")
    if [c for c in pg2.evaluate("window.__calls") if c["cmd"] == "flows_save"]: problems.append("при открытии в Rust отправлено лишнее сохранение")
    if errs: problems.append("ошибки страницы: %s" % errs[:3])


def coins_node(b, problems):
    """Нода «Выдать мемкоины» в редакторе: палитра, настройки, пометка из Rust, предупреждения о несвязанных выходах."""
    note = "ПОМЕТКА-ИЗ-RUST: неофициальный способ"
    mc = {"rows": [], "rewardsLoaded": True, "signedIn": True, "connected": True, "status": {"state": "ok", "message": None, "detail": None},
          "note": note, "maxRules": 50, "coinsMax": 100000, "pending": 0}
    fake = """
      window.__calls = []; window.__rust = %s; window.__mc = %s;
      window.__TAURI__ = { tauri: { invoke: function (cmd, args) {
        window.__calls.push({ cmd: cmd, args: args });
        if (cmd === 'flows_get') return Promise.resolve(window.__rust);
        if (cmd === 'flows_save') { window.__rust = args.data; return Promise.resolve(); }
        if (cmd === 'memecoins_get') return Promise.resolve(window.__mc);
        return Promise.reject('нет такой команды в проверке: ' + cmd);
      } } };
    """
    bare = {"cur": 0, "sc": [
        {"name": "Без связей", "on": True, "nodes": [
            {"id": "n1", "t": "trigger", "x": 20, "y": 20, "p": {"reward": "Мем"}},
            {"id": "n2", "t": "coins", "x": 260, "y": 20, "p": {"coins": 70}}], "links": [{"a": "n1", "k": 0, "b": "n2"}]},
        {"name": "Со связями", "on": True, "nodes": [
            {"id": "n1", "t": "trigger", "x": 20, "y": 20, "p": {"reward": "Мем"}},
            {"id": "n2", "t": "coins", "x": 260, "y": 20, "p": {"coins": 70}},
            {"id": "n3", "t": "done", "x": 520, "y": 20, "p": {}},
            {"id": "n4", "t": "refund", "x": 520, "y": 120, "p": {}}],
         "links": [{"a": "n1", "k": 0, "b": "n2"}, {"a": "n2", "k": 0, "b": "n3"}, {"a": "n2", "k": 1, "b": "n4"}]}]}
    pg = b.new_page(viewport={"width": 1400, "height": 850}); errs = []
    pg.on("pageerror", lambda e: errs.append(str(e)))
    pg.add_init_script(fake % (json.dumps(bare), json.dumps(mc)))
    pg.goto((ROOT / "frontend" / "index.html").as_uri()); pg.click('a[data-p="points"]'); pg.wait_for_selector(".nd"); pg.wait_for_timeout(700)
    # а) в палитре есть нода, она не «скоро»
    pal = pg.locator("#ptPal .pi", has_text="Выдать мемкоины")
    if pal.count() != 1: problems.append("мемкоины: в палитре нет ноды «Выдать мемкоины»"); return
    if pg.eval_on_selector_all("#ptPal .pi.soon b", "e=>e.map(x=>x.textContent)").count("Выдать мемкоины"):
        problems.append("мемкоины: нода помечена как «скоро»")
    # б) нода на холсте: короткая строка, два выхода с нужными названиями
    nd = pg.locator(".nd", has_text="Выдать мемкоины").first
    txt = nd.inner_text()
    if "70 шт." not in txt: problems.append("мемкоины: на ноде нет числа монет: %r" % txt)
    outs = nd.locator(".pr.o").all_inner_texts()
    if [o.strip() for o in outs] != ["выдано", "не выдано"]: problems.append("мемкоины: выходы ноды %s, ждали «выдано», «не выдано»" % outs)
    # в) предупреждения у сценария без связей (инспектор сценария виден, пока ничего не выбрано)
    insp = pg.inner_text("#ptInsp")
    if "к выходу «выдано» ничего не подключено" not in insp or "к выходу «не выдано» ничего не подключено" not in insp:
        problems.append("мемкоины: нет предупреждений о несвязанных выходах: %r" % insp[:300])
    # г) инспектор ноды: поле, пометка из Rust, подсказка про закрытие выкупа
    nd.click(); pg.wait_for_timeout(200)
    insp = pg.inner_text("#ptInsp")
    for want in ["Сколько мемкоинов выдать", note, "«Выполнено»", "«Вернуть баллы»", "общей очередью"]:
        if want not in insp: problems.append("мемкоины: в инспекторе ноды нет %r" % want)
    # д) число приводится к границам и уходит в Rust
    num = pg.locator("#ptInsp input[type=number]")
    for typed, want in [("0", 1), ("999999999", 100000), ("250", 250)]:
        num.fill(typed); pg.wait_for_timeout(500)
        node = [n for n in pg.evaluate("window.__rust")["sc"][0]["nodes"] if n["t"] == "coins"][0]
        if node["p"]["coins"] != want: problems.append("мемкоины: ввели %s, в Rust ушло %s, ждали %s" % (typed, node["p"]["coins"], want))
    if "250 шт." not in nd.inner_text(): problems.append("мемкоины: строка на ноде не обновилась после правки")
    # е) новая нода из палитры: число по умолчанию 50, уходит в Rust
    pal.first.click(); pg.wait_for_timeout(700)
    ns = [n for n in pg.evaluate("window.__rust")["sc"][0]["nodes"] if n["t"] == "coins"]
    if len(ns) != 2 or ns[-1]["p"] != {"coins": 50}: problems.append("мемкоины: новая нода из палитры: %s" % ns)
    # ж) сценарий со всеми связями: предупреждений нет
    pg.select_option("#ptSc", index=1); pg.wait_for_selector(".nd"); pg.wait_for_timeout(300)
    pg.mouse.click(1000, 700); pg.wait_for_timeout(200)
    insp = pg.inner_text("#ptInsp")
    if "ничего не подключено" in insp: problems.append("мемкоины: предупреждение у сценария, где оба выхода подключены")
    pg.screenshot(path=str(OUT / "flows-coins.png"))
    if errs: problems.append("мемкоины: ошибки страницы: %s" % errs[:3])
    pg.close()


def overlay(b, problems):
    scene = {"slug": "osnovnoy", "w": 1280, "h": 720, "layers": [{"k": "Алерты Twitch", "x": 25, "y": 3, "w": 50, "h": 16, "o": 100, "c": {"dur": 9}}]}
    pg = b.new_page(viewport={"width": 1280, "height": 720}); errs = []
    pg.on("pageerror", lambda e: errs.append(str(e)))
    html = (OV / "overlay.html").read_text(encoding="utf-8")
    pg.route("**/overlay/**", lambda r: r.fulfill(status=200, content_type="text/html", body=html))
    for name, path in ASSETS.items():
        body = path.read_text(encoding="utf-8")
        pg.route("**/overlay-assets/" + name, lambda route, request=None, body=body: route.fulfill(status=200, content_type="text/javascript", body=body))
    pg.route("**/flow-media/m1", lambda r: r.fulfill(status=200, content_type="image/png", body=png()))
    pg.add_init_script("window.__au = []; window.Audio = function (src) { this.src = src; this.volume = 1; this.pause = function(){}; this.addEventListener = function(){}; this.play = function(){ window.__au.push({ src: src, vol: this.volume }); return Promise.resolve(); }; };")
    st = {}
    def on_ws(ws): st["ws"] = ws; ws.send(json.dumps({"t": "hello", "scene": scene, "messages": []}))
    pg.route_web_socket("**/ws/osnovnoy", on_ws)
    pg.goto("http://127.0.0.1:47800/overlay/osnovnoy"); pg.wait_for_timeout(700)
    send = lambda d: st["ws"].send(json.dumps(d))
    send({"t": "fx", "a": {"k": "media", "kind": "image", "src": "/flow-media/m1", "sec": 2, "size": 30, "vol": 80, "pos": "br", "run": 1}})
    pg.wait_for_timeout(700)
    r = pg.evaluate("""() => { const i = document.querySelector('img'); if (!i) return null; const f = i.parentElement.getBoundingClientRect();
        return { w: i.naturalWidth, f: [f.left, f.top, f.right, f.bottom], op: getComputedStyle(i.parentElement).opacity } }""")
    if not r: problems.append("оверлей: картинка из сценария не показана")
    else:
        if r["w"] != 100: problems.append("оверлей: картинка не загрузилась (%s)" % r)
        # 30%% кадра 1280x720 у правого нижнего угла с отступом 2%%
        f = r["f"]
        if not (abs(f[2] - 1280 * 0.98) < 3 and abs(f[3] - 720 * 0.98) < 3 and abs((f[2] - f[0]) - 384) < 3):
            problems.append("оверлей: рамка не в правом нижнем углу или не того размера: %s" % f)
        if float(r["op"]) < 0.9: problems.append("оверлей: показ не проявился (opacity %s)" % r["op"])
    pg.screenshot(path=str(OUT / "flows-overlay.png"))
    # центр
    send({"t": "fx", "a": {"k": "media", "kind": "gif", "src": "/flow-media/m1", "sec": 5, "size": 50, "vol": 0, "pos": "c", "run": 1}}); pg.wait_for_timeout(500)
    c = pg.evaluate("() => { const e = document.querySelectorAll('img'); const f = e[e.length-1].parentElement.getBoundingClientRect(); return [f.left, f.top, f.right, f.bottom]; }")
    if not (abs((c[0] + c[2]) / 2 - 640) < 3 and abs((c[1] + c[3]) / 2 - 360) < 3): problems.append("оверлей: «по центру» не по центру: %s" % c)
    # чужие адреса и мусор
    n0 = pg.evaluate("document.querySelectorAll('img').length")
    for bad in [{"k": "media", "kind": "image", "src": "http://evil.example/a.png"}, {"k": "media", "kind": "image", "src": "javascript:alert(1)"},
                {"k": "media", "kind": "image", "src": "/flow-media/../../etc"}, {"k": "media", "kind": "image", "src": "//evil.example/a.png"},
                {"k": "media", "kind": "svg", "src": "/flow-media/m1"}, {"k": "sound", "src": "file:///C:/a.mp3"}, {"k": "x"}, "строка", None]:
        send({"t": "fx", "a": bad})
    pg.wait_for_timeout(300)
    if pg.evaluate("document.querySelectorAll('img').length") != n0 or pg.evaluate("window.__au.length") != 0: problems.append("оверлей: принят чужой или неверный адрес")
    # звук
    send({"t": "fx", "a": {"k": "sound", "src": "/flow-media/m1", "vol": 35, "run": 1}}); pg.wait_for_timeout(300)
    au = pg.evaluate("window.__au")
    if len(au) != 1 or abs(au[0]["vol"] - 0.35) > 0.001: problems.append("оверлей: звук не сыгран с нужной громкостью: %s" % au)
    # первый показ (2 с) исчезает сам
    pg.wait_for_timeout(2200)
    if pg.evaluate("document.querySelectorAll('img').length") != n0 - 1 + 0 and pg.evaluate("document.querySelectorAll('img').length") > n0 - 1: problems.append("оверлей: показ не исчез по времени")
    # скрыть оверлей
    send({"t": "hidden", "v": True}); pg.wait_for_timeout(200)
    vis = pg.evaluate("getComputedStyle(document.querySelector('img').parentElement.parentElement).visibility")
    if vis != "hidden": problems.append("оверлей: «Скрыть оверлей» не прячет показ из сценария")
    send({"t": "hidden", "v": False})
    # ОБЩАЯ ОЧЕРЕДЬ: показы разных запусков идут по одному, показы одного запуска — вместе
    send({"t": "hidden", "v": True}); pg.wait_for_timeout(100); send({"t": "hidden", "v": False}); pg.wait_for_timeout(6500)   # прежние показы (до 5 с) закончились
    cnt = lambda: pg.evaluate("document.querySelectorAll('img').length")
    base = cnt()
    send({"t": "fx", "a": {"k": "media", "kind": "image", "src": "/flow-media/m1", "sec": 1, "size": 20, "vol": 0, "pos": "tl", "run": 10}})
    send({"t": "fx", "a": {"k": "media", "kind": "image", "src": "/flow-media/m1", "sec": 1, "size": 20, "vol": 0, "pos": "tr", "run": 11}})
    send({"t": "fx", "a": {"k": "media", "kind": "image", "src": "/flow-media/m1", "sec": 1, "size": 20, "vol": 0, "pos": "bl", "run": 10}})
    pg.wait_for_timeout(500)
    if cnt() - base != 2: problems.append("очередь: сразу должны идти 2 показа запуска 10 (а запуск 11 ждёт), на экране %d" % (cnt() - base))
    pg.wait_for_timeout(1800)
    if cnt() - base != 1: problems.append("очередь: после запуска 10 должен идти один показ запуска 11, на экране %d" % (cnt() - base))
    pg.wait_for_timeout(1800)
    if cnt() - base != 0: problems.append("очередь: после всех показов экран должен очиститься, на экране %d" % (cnt() - base))
    # звук другого запуска ждёт, пока идёт чужой показ
    n_au = pg.evaluate("window.__au.length")
    send({"t": "fx", "a": {"k": "media", "kind": "image", "src": "/flow-media/m1", "sec": 1, "size": 20, "vol": 0, "pos": "tl", "run": 20}})
    send({"t": "fx", "a": {"k": "sound", "src": "/flow-media/m1", "vol": 50, "run": 21}})
    pg.wait_for_timeout(500)
    if pg.evaluate("window.__au.length") != n_au: problems.append("очередь: звук другого запуска заиграл поверх чужого показа")
    pg.wait_for_timeout(1500)
    if pg.evaluate("window.__au.length") != n_au + 1: problems.append("очередь: звук не заиграл после показа")
    # «Скрыть оверлей» очищает очередь
    send({"t": "fx", "a": {"k": "media", "kind": "image", "src": "/flow-media/m1", "sec": 1, "size": 20, "vol": 0, "pos": "tl", "run": 30}})
    send({"t": "fx", "a": {"k": "media", "kind": "image", "src": "/flow-media/m1", "sec": 1, "size": 20, "vol": 0, "pos": "tr", "run": 31}})
    pg.wait_for_timeout(200); send({"t": "hidden", "v": True}); pg.wait_for_timeout(200); send({"t": "hidden", "v": False}); pg.wait_for_timeout(2500)
    if cnt() - base != 0: problems.append("очередь: после «Скрыть оверлей» в очереди остались показы (%d)" % (cnt() - base))
    # алерт из сценария живёт столько, сколько задано в ноде (виджет — 9 с, нода — 3 с)
    send({"t": "alert", "a": {"label": "", "title": "Фокс: Привет, здоровяк", "text": "", "note": "", "sec": 3}}); pg.wait_for_timeout(600)
    if "Фокс: Привет, здоровяк" not in pg.inner_text("body"): problems.append("оверлей: алерт из сценария не показан")
    pg.wait_for_timeout(3600)
    if "Фокс: Привет, здоровяк" in pg.inner_text("body"): problems.append("оверлей: алерт держится дольше времени из ноды (3 с)")
    if errs: problems.append("ошибки страницы оверлея: %s" % errs[:3])


def main():
    problems = []
    with sync_playwright() as p:
        b = p.chromium.launch()
        editor(b, problems)
        coins_node(b, problems)
        overlay(b, problems)
        b.close()
    if problems:
        print("НЕ ПРОШЛО:"); [print(" -", x) for x in problems]; sys.exit(1)
    print("Сценарии: редактор ↔ Rust и показы в оверлее — все проверки пройдены")


main()
