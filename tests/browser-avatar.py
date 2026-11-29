"""Проверка «аватарки на фоне карточки чата» в настоящем браузере (Chromium через Playwright).

Что проверяется (сеть подменяется: адреса https://avatars.test/… отвечает сам тест):
  • настройка выключена — слоя аватарки нет вообще; режим «Общая панель» — тоже нет;
  • картинка загрузилась — слой в состоянии is-ok; нет адреса — is-ph (заглушка); 404 и обрыв сети — is-bad (заглушка);
  • у заглушки есть градиент и буква ника, у разных ников оттенки разные, у одного — всегда одинаковый;
  • «битый» адрес не запрашивается повторно для следующих сообщений;
  • чужие адреса (http://, javascript:, с кавычкой, слишком длинные) отбрасываются;
  • аватарка пришла позже (следующим сообщением или setAvatar) — прежняя заглушка заменяется картинкой;
  • выключение настройки через update() убирает слои; на странице нет ошибок.
Скриншот: tests/out/avatar.png.   Запуск: python3 tests/browser-avatar.py
"""
import pathlib, struct, sys, zlib
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
JS = ROOT / "frontend" / "js"
OUT = ROOT / "tests" / "out"; OUT.mkdir(exist_ok=True)


def png(w, h, rgb):
    raw = b"".join(b"\x00" + bytes(rgb) * w for _ in range(h))
    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


HTML = """<!doctype html><meta charset="utf-8"><body style="margin:0;background:#1b1f2a;font-family:Segoe UI,Arial,sans-serif">
<div id="a" style="position:absolute;left:10px;top:10px;width:520px;height:640px"></div>
<div id="b" style="position:absolute;left:560px;top:10px;width:520px;height:320px"></div>
<div id="c" style="position:absolute;left:560px;top:340px;width:520px;height:320px"></div></body>"""


def main():
    problems = []
    def check(ok, msg):
        if not ok:
            problems.append(msg)
        print(("  ok   " if ok else "  FAIL ") + msg)

    hits = {}
    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1100, "height": 670})
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.on("console", lambda m: errors.append(m.text) if m.type == "error" and "Failed to load resource" not in m.text else None)

        def route(r):
            u = r.request.url
            hits[u] = hits.get(u, 0) + 1
            if u.endswith("/ok1.png"): r.fulfill(status=200, content_type="image/png", body=png(64, 64, (60, 140, 220)))
            elif u.endswith("/ok2.png"): r.fulfill(status=200, content_type="image/png", body=png(64, 64, (220, 90, 140)))
            elif u.endswith("/late.png"): r.fulfill(status=200, content_type="image/png", body=png(64, 64, (90, 200, 120)))
            elif u.endswith("/gone.png"): r.fulfill(status=404, body="no")
            elif u.endswith("/broken.png"): r.abort()
            else: r.fulfill(status=404, body="no")
        pg.route("https://avatars.test/**", route)

        pg.set_content(HTML)
        for f in ["wstyle", "wfx", "wlooks", "wchat", "wtheme"]:
            pg.add_script_tag(path=str(JS / (f + ".js")))

        # ——— чистые функции ———
        r = pg.evaluate("""() => {
          const C = SAW.chat, bad = [
            'http://avatars.test/a.png', 'javascript:alert(1)', 'https://avatars.test/a b.png', 'https://avatars.test/a"b.png',
            "https://avatars.test/a'b.png", 'https://avatars.test/' + 'x'.repeat(420), '', 5, null, 'demo:0'];
          return {
            rej: bad.map((u) => C.avClean({ avatar: u })),
            okurl: C.avClean({ avatar: 'https://yt3.ggpht.com/a=s64-c-k' }),
            demoFlag: C.avClean({ demo: true, avatar: 'demo:2' }),
            h1: C.hueOf('twitchfox'), h2: C.hueOf('twitchfox'), h3: C.hueOf('youtubecat')
          };
        }""")
        check(all(x is None for x in r["rej"]), "чужие адреса и мусор отбрасываются: %r" % (r["rej"],))
        check(r["okurl"] == "https://yt3.ggpht.com/a=s64-c-k", "обычный https-адрес принимается")
        check(r["demoFlag"] == "demo:2", "образцы demo: работают только у демо-сообщений")
        check(r["h1"] == r["h2"] and r["h1"] != r["h3"], "оттенок заглушки стабилен для ника и различается между никами")

        # ——— выключено ———
        pg.evaluate("""() => {
          window.now = Date.now();
          window.mk = (seq, author, avatar, extra) => Object.assign({ seq, id: 'm' + seq, platform: seq % 2 ? 'twitch' : 'youtube', kind: 'message', author,
            color: null, badges: [], parts: [{ text: 'Сообщение номер ' + seq + ' — проверка фона из аватарки' }], ts: now + seq, amount: null, avatar }, extra || {});
          const host = document.getElementById('a');
          window.CH = SAW.chat.create(host, SAW.clean(SAW.chat.schema, { layout: 'bubbles', showMedia: true, mSize: 46, bxFillOp: 70, bxR: 18, gap: 10 }), { mode: 'obs', w: 520, h: 640, k: 1 });
          CH.push(mk(1, 'Нету_аватарки', null));
        }""")
        check(pg.locator("#a .sachat-av").count() == 0, "настройка выключена — слоя аватарки нет")

        # ——— включено ———
        def vals(extra):
            import json
            base = {"layout": "bubbles", "showMedia": True, "mSize": 46, "bxFillOp": 70, "bxR": 18, "gap": 10, "bgAvOn": True}
            base.update(extra)
            return json.dumps(base)
        pg.evaluate("""(v) => {
          CH.update(SAW.clean(SAW.chat.schema, JSON.parse(v)), { mode: 'obs', w: 520, h: 640, k: 1 });
          CH.push(mk(2, 'Лиса', 'https://avatars.test/ok1.png'));
          CH.push(mk(3, 'Кот', 'https://avatars.test/gone.png'));
          CH.push(mk(4, 'Сеть', 'https://avatars.test/broken.png'));
          CH.push(mk(5, 'Кот', 'https://avatars.test/gone.png'));        // тот же «битый» адрес: второй запрос не нужен
          CH.push(mk(6, 'Вирус', 'javascript:alert(1)'));
          CH.push(mk(7, 'Поздняя', null, { platform: 'twitch' }));                                  // сначала без аватарки
        }""", vals({}))
        pg.wait_for_timeout(700)
        st = pg.evaluate("""() => Array.from(document.querySelectorAll('#a .sachat-msg')).map((n) => ({
          who: n.querySelector('.sachat-name').textContent,
          cls: (n.querySelector('.sachat-av') || { className: 'NONE' }).className.replace('sachat-av', '').trim(),
          img: !!n.querySelector('.sachat-av-img'),
          ltr: (n.querySelector('.sachat-av-ph .ltr') || {}).textContent || '',
          bg: n.querySelector('.sachat-av-ph') ? getComputedStyle(n.querySelector('.sachat-av-ph')).backgroundImage.slice(0, 16) : '' }));""")
        by = {}
        for x in st: by.setdefault(x["who"], []).append(x)
        check(by["Лиса"][0]["cls"] == "is-ok", "картинка загрузилась → is-ok (%s)" % by["Лиса"][0]["cls"])
        check(all(x["cls"] == "is-bad" for x in by["Кот"]), "404 → is-bad у обоих сообщений")
        check(by["Сеть"][0]["cls"] == "is-bad", "обрыв сети → is-bad")
        check(by["Вирус"][0]["cls"] == "is-ph", "небезопасный адрес → заглушка без запроса")
        check(by["Поздняя"][0]["cls"] == "is-ph", "нет адреса → is-ph")
        check(by["Поздняя"][0]["ltr"] == "П" and by["Поздняя"][0]["bg"].startswith("linear-gradient"), "у заглушки градиент и буква ника")
        check(hits.get("https://avatars.test/gone.png", 0) == 1, "«битый» адрес запрошен один раз (запросов: %s)" % hits.get("https://avatars.test/gone.png"))
        check(not any(u.startswith("http://") or "javascript" in u for u in hits), "небезопасные адреса не запрашивались")

        # аватарка пришла позже — прежняя заглушка заменяется
        pg.evaluate("() => CH.push(mk(8, 'Поздняя', 'https://avatars.test/late.png', { platform: 'twitch' }))")
        pg.wait_for_timeout(500)
        late = pg.evaluate("""() => Array.from(document.querySelectorAll('#a .sachat-msg')).filter((n) => n.querySelector('.sachat-name').textContent === 'Поздняя')
          .map((n) => n.querySelector('.sachat-av').className)""")
        check(len(late) == 2 and all("is-ok" in c for c in late), "аватарка пришла позже — старая заглушка заменена: %r" % (late,))
        pg.evaluate("() => CH.setAvatar('twitch', 'Нету_аватарки', 'https://avatars.test/ok2.png')")
        pg.evaluate("() => CH.push(mk(9, 'Нету_аватарки', null))")
        pg.wait_for_timeout(400)
        nu = pg.evaluate("""() => Array.from(document.querySelectorAll('#a .sachat-msg')).filter((n) => n.querySelector('.sachat-name').textContent === 'Нету_аватарки')
          .map((n) => n.querySelector('.sachat-av').className)""")
        check(len(nu) >= 1 and all("is-ok" in c for c in nu), "setAvatar подставляет картинку и в новые сообщения: %r" % (nu,))

        # другие режимы
        pg.evaluate("""(v) => { const h = document.getElementById('b');
          window.C2 = SAW.chat.create(h, SAW.clean(SAW.chat.schema, JSON.parse(v)), { mode: 'obs', w: 520, h: 320, k: 1 });
          C2.setMessages(SAW.chat.demo(now).filter((m) => [1, 5, 6].indexOf(m.seq) >= 0)); }""", vals({"bgAvMode": "fade", "bgAvBlur": 0, "bgAvDim": 35}))
        pg.evaluate("""(v) => { const h = document.getElementById('c');
          window.C3 = SAW.chat.create(h, SAW.clean(SAW.chat.schema, JSON.parse(v)), { mode: 'obs', w: 520, h: 320, k: 1 });
          C3.setMessages(SAW.chat.demo(now).filter((m) => [1, 5, 6].indexOf(m.seq) >= 0)); }""", vals({"layout": "panel"}))
        pg.wait_for_timeout(700)
        check(pg.locator("#b .sachat-av").count() == 3, "режим «справа с переходом»: слой у каждого блока")
        check(pg.locator("#b .sachat.av-fade").count() == 1, "класс режима поставлен")
        check(pg.locator("#c .sachat-av").count() == 0, "«Общая панель»: слоёв аватарки нет")
        demo_cls = pg.evaluate("() => Array.from(document.querySelectorAll('#b .sachat-av')).map((n) => n.className.replace('sachat-av', '').trim())")
        check(sorted(demo_cls) == ["is-bad", "is-ok", "is-ph"], "в предпросмотре видны все три вида: %r" % (demo_cls,))

        pg.screenshot(path=str(OUT / "avatar.png"))

        # выключение через update
        pg.evaluate("(v) => CH.update(SAW.clean(SAW.chat.schema, JSON.parse(v)), { mode: 'obs', w: 520, h: 640, k: 1 })", vals({"bgAvOn": False}))
        check(pg.locator("#a .sachat-av").count() == 0, "выключение через update убирает слои")
        check(not errors, "на странице нет ошибок: %r" % (errors[:3],))
        b.close()

    if problems:
        print("\nПРОВАЛЕНО: %d" % len(problems)); sys.exit(1)
    print("\nВсё прошло. Скриншот: tests/out/avatar.png")


main()
