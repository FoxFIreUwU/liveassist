"""Проверка содержимого сообщений чата в настоящем браузере (Chromium через Playwright).

Что проверяется (картинки подменяются: адреса с белого списка отдаёт сам тест, чужие — считаются):
  • каждый вид сообщения из tests/chat-samples/messages.json рисуется: события, ответ, метка «первое», /me, cheermote, гифка, стикер,
    ссылка, упоминание, гигантский эмоут, сообщение из одних эмодзи;
  • враждебные сообщения (hostile.json): чужие картинки не запрашиваются, разметка из текста не становится элементами страницы;
  • переключатели: источники эмоутов (запасной вместо выключенного), гифки, ссылки, ответ, метка «первое», события, крупные эмодзи;
  • «Анимация гифок»: оживлены только самые новые gifMax, остальные замирают в <canvas>; при выключенной — замирают все;
  • на странице нет ошибок.
Скриншот: tests/out/chat-content.png.   Запуск: python3 tests/browser-chat-content.py
"""
import json, pathlib, struct, sys, zlib
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
JS = ROOT / "frontend" / "js"
S = ROOT / "tests" / "chat-samples"
OUT = ROOT / "tests" / "out"; OUT.mkdir(exist_ok=True)


def png(w, h, rgb):
    raw = b"".join(b"\x00" + bytes(rgb) * w for _ in range(h))
    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


HTML = """<!doctype html><meta charset="utf-8"><body style="margin:0;background:#1b1f2a;font-family:Segoe UI,Arial,sans-serif">
<div id="a" style="position:absolute;left:10px;top:10px;width:560px;height:1000px"></div></body>"""

HOSTS = ["static-cdn.jtvnw.net", "cdn.7tv.app", "cdn.betterttv.net", "media0.giphy.com", "lh3.googleusercontent.com",
         "d3aqoihi2n8ty8.cloudfront.net", "yt3.ggpht.com"]


def main():
    problems = []
    def check(ok, msg):
        if not ok:
            problems.append(msg)
        print(("  ok   " if ok else "  FAIL ") + msg)

    messages = json.load(open(S / "messages.json", encoding="utf-8"))
    hostile = json.load(open(S / "hostile.json", encoding="utf-8"))
    evil_hits = []
    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 600, "height": 1030})
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.on("console", lambda m: errors.append(m.text) if m.type == "error" and "Failed to load resource" not in m.text else None)
        for h in HOSTS:
            pg.route("https://%s/**" % h, lambda r: r.fulfill(status=200, content_type="image/png", body=png(48, 48, (90, 160, 230))))
        pg.route("https://evil.example/**", lambda r: (evil_hits.append(r.request.url), r.abort()))
        pg.route("http://**", lambda r: (evil_hits.append(r.request.url), r.abort()))

        pg.set_content(HTML)
        for f in ["wstyle", "wfx", "wlooks", "wchat"]:
            pg.add_script_tag(path=str(JS / (f + ".js")))

        pg.evaluate("""([msgs, bad]) => {
          window.MSGS = msgs; window.BAD = bad; window.n = 0;
          window.mount = (vals, which, pre) => {
            const old = document.getElementById('a'); old.replaceChildren();
            window.CH = SAW.chat.create(old, SAW.clean(SAW.chat.schema, Object.assign({ layout: 'bubbles', max: 60, life: 0 }, vals || {})), { mode: 'obs', w: 560, h: 1000, k: 1 });
            (which || []).forEach((m) => { const c = JSON.parse(JSON.stringify(m)); c.seq = ++window.n; c.id = 'u' + window.n; CH.push(c); });
          };
        }""", [messages, hostile])

        def mount(vals, names, source="MSGS"):
            pg.evaluate("([v, names, src]) => mount(v, names.map((n) => window[src][n]))", [vals, names, source])
            pg.wait_for_timeout(350)

        q = lambda sel: pg.locator("#a " + sel).count()

        # ——— все виды (каждый образец отдельно: общий столбец не влезает на экран) ———
        names = list(messages.keys())
        drawn = 0
        for n in names:
            mount({"showSys": True, "bots": True, "paidOn": True}, [n])
            drawn += 1 if q(".sachat-msg") == 1 else 0
        check(drawn == len(names), "все %d образцов нарисованы: %d" % (len(names), drawn))

        def one(name, sel, what, extra=None):
            mount(dict({"paidOn": True}, **(extra or {})), [name])
            check(q(sel) >= 1, what)

        one("event_sub", ".sachat-ev .sachat-evt", "событие Twitch: карточка с названием")
        one("event_resub_with_text", ".sachat-ev + .sachat-text", "событие с текстом зрителя: карточка и текст")
        one("event_raid", ".sachat-ev", "рейд")
        one("event_announcement", ".sachat-ev", "объявление")
        one("member_new", ".sachat-ev", "новый участник YouTube")
        one("member_milestone", ".sachat-ev + .sachat-text", "веха участника с комментарием")
        one("member_gift", ".sachat-ev", "подарок членства")
        one("reply", ".sachat-reply", "строка «в ответ на…»")
        check("Anna" in pg.locator("#a .sachat-reply").inner_text(), "в ней имя автора исходного сообщения")
        one("first_and_highlight", ".sachat-flag", "метка «первое сообщение»")
        one("first_and_highlight", ".k-hl", "подсвеченное сообщение")
        one("action", ".sachat-text.act", "сообщение /me — курсивом")
        one("cheer", ".sachat-cheer img", "cheermote: картинка")
        check(pg.locator("#a .sachat-cheer-n").inner_text() == "100", "cheermote: число")
        one("gif", "img.sachat-gif", "гифка")
        one("sticker", "img.sachat-sticker", "стикер YouTube")
        one("mention_and_link", ".sachat-link", "ссылка выделена")
        one("mention_and_link", ".sachat-mention", "упоминание выделено")
        one("gigantified", "img.sachat-emote.big", "гигантский эмоут")
        one("emote_old_format", ".sachat-text.big-only", "один эмоут — крупнее")
        one("system", ".sachat-msg", "служебная строка", {"showSys": True})
        mount({}, ["emote_twitch"])
        check(q(".big-only") == 0, "эмоут с текстом рядом — обычного размера")
        pg.screenshot(path=str(OUT / "chat-content.png"))

        # ——— враждебное ———
        mount({"bots": True}, list(hostile.keys()), "BAD")
        check(len(evil_hits) == 0, "чужие и http-картинки не запрашиваются: %r" % evil_hits[:3])
        check(q("b:not(.sachat-name)") == 0 and "<b>Evil</b>" in pg.locator("#a").inner_text() and q("script") == 0 and q("img[src*='evil']") == 0 and q("[onerror]") == 0, "разметка из текста не стала элементами")
        check(q(".sachat-msg") >= 8, "враждебные сообщения показаны безопасным текстом: %d" % q(".sachat-msg"))

        # ——— переключатели ———
        mount({"showGifs": False}, ["gif"])
        check(q("img.sachat-gif") == 0 and "cool gif" in pg.locator("#a .sachat-text").inner_text(), "«Гифки из чата Twitch» выключены — остаётся подпись")
        mount({"links": "short"}, ["mention_and_link"])
        check("[ссылка]" in pg.locator("#a .sachat-text").inner_text(), "ссылки заменяются на «[ссылка]»")
        mount({"links": "hide"}, ["mention_and_link"])
        check("example.com" not in pg.locator("#a .sachat-text").inner_text(), "ссылки скрываются")
        mount({"showReply": False, "showFirst": False}, ["reply", "first_and_highlight"])
        check(q(".sachat-reply") == 0 and q(".sachat-flag") == 0, "«в ответ на…» и «первое сообщение» выключаются")
        mount({"showEvents": False}, ["event_sub", "plain"])
        check(q(".sachat-msg") == 1, "события выключаются, обычное сообщение остаётся")
        mount({"bigEmoji": False}, ["emote_old_format"])
        check(q(".big-only") == 0, "крупные эмодзи выключаются")
        mount({}, ["emote_7tv_with_alt"])
        check("cdn.7tv.app" in pg.locator("#a img.sachat-emote").get_attribute("src"), "эмоут 7TV по умолчанию")
        mount({"em7tv": False}, ["emote_7tv_with_alt"])
        check("betterttv" in pg.locator("#a img.sachat-emote").get_attribute("src"), "7TV выключен — берётся запасной BTTV")
        mount({"em7tv": False, "emBttv": False}, ["emote_7tv_with_alt"])
        check(q("img.sachat-emote") == 0 and "EZ" in pg.locator("#a .sachat-text").inner_text(), "оба источника выключены — слово остаётся текстом")
        mount({"showEmotes": False}, ["emote_twitch", "sticker", "cheer"])
        check(q("img") == 0, "«Смайлы картинками» выключено — картинок нет совсем")

        # ——— цвет суперчата ———
        mount({"paidOn": True}, ["superchat_tint"])
        style = pg.locator("#a .sachat-msg").get_attribute("style") or ""
        check("--pdline" in style, "цвет суперчата берётся из сообщения")
        mount({"paidOn": True, "paidTint": False}, ["superchat_tint"])
        style = pg.locator("#a .sachat-msg").get_attribute("style") or ""
        check("--pdline" not in style or "#00bfa5" not in style.lower(), "цвет суперчата YouTube можно выключить")

        # ——— анимация ———
        def gifs(n):
            return [messages["gif"]] * n
        pg.evaluate("""() => { window.G = MSGS.gif; }""")
        pg.evaluate("""() => mount({ gifAnim: true, gifMax: 2 }, [G, G, G, G, G])""")
        pg.wait_for_timeout(900)
        check(q("img[data-anim]") == 2 and q("canvas.sachat-gif") == 3, "gifMax=2: живых %d, замерших %d" % (q("img[data-anim]"), q("canvas.sachat-gif")))
        pg.evaluate("""() => mount({ gifAnim: false }, [G, G, G])""")
        pg.wait_for_timeout(900)
        check(q("img[data-anim]") == 0 and q("canvas.sachat-gif") == 3, "анимация выключена — замерли все")

        check(not errors, "на странице нет ошибок: %r" % errors[:3])
        b.close()
    if problems:
        print("\nПРОВАЛЕНО:", len(problems)); sys.exit(1)
    print("\nвсё в порядке")


main()
