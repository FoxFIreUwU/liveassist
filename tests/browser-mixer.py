"""Проверка микшера в настоящем браузере (Chromium через Playwright).

Открывает настоящую страницу frontend/index.html, подставляет вместо Rust «бэкенд» (window.__TAURI__) и
проверяет по DOM то, что видно глазами: список программ, ползунки и их отправку в Rust, «выключить звук»,
уровни звука, подпись «приглушено на N%», карточку «Защита от оглушения», выбор устройства, сообщение
«микшер недоступен», а также то, что микшер просит Rust измерять звук ТОЛЬКО когда он виден.
Скриншоты кладёт в tests/out/mixer-strict.png и mixer-soft.png.

Запуск (нужны python3 и playwright с Chromium):   python3 tests/browser-mixer.py
Что проверяет: только интерфейс. Настоящую работу со звуком Windows эта проверка не покрывает.
В обычной работе программы этот файл не участвует."""
import json
import pathlib
import sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "tests" / "out"
OUT.mkdir(exist_ok=True)

STUB = """
window.__calls = [];
window.__h = {};
window.__view = null;
window.__TAURI__ = {
  tauri: { invoke: (cmd, args) => {
    window.__calls.push([cmd, args || {}]);
    if (cmd === 'mixer_get') return Promise.resolve(window.__view);
    if (cmd.indexOf('mixer_') === 0) return Promise.resolve(null);
    return Promise.reject('stub:' + cmd);
  } },
  event: { listen: (n, cb) => { (window.__h[n] = window.__h[n] || []).push(cb); return Promise.resolve(() => {}); } },
  clipboard: { writeText: () => Promise.resolve() }
};
window.__emit = (n, payload) => (window.__h[n] || []).forEach(cb => cb({ payload }));
window.__mc = (cmd) => window.__calls.filter(c => c[0] === cmd);
"""

VIEW = {
    "rev": 1, "supported": True, "note": None,
    "device": {"selected": "", "activeName": "Наушники (Realtek)", "list": [
        {"id": "dev-a", "name": "Наушники (Realtek)", "isDefault": True},
        {"id": "dev-b", "name": "Динамики", "isDefault": False}]},
    "master": {"volume": 70, "muted": False},
    "apps": [
        {"key": "chrome", "name": "Google Chrome", "pid": 1204, "count": 2, "volume": 80, "muted": False},
        {"key": "discord", "name": "Discord", "pid": 5531, "count": 1, "volume": 65, "muted": False},
        {"key": "game", "name": "<b>Игра</b>", "pid": 9012, "count": 1, "volume": 90, "muted": False},
    ],
    "limiter": {"enabled": False, "threshold": 95, "maxCut": 50, "attack": 50, "release": 2000},
    "rules": {},
}

problems = []


def check(cond, text):
    if not cond:
        problems.append(text)
        print("  ✗", text)
    else:
        print("  ✓", text)


def emit_view(pg, **kw):
    v = json.loads(json.dumps(VIEW))
    v.update(kw)
    pg.evaluate("v => window.__emit('mixer-changed', v)", v)
    return v


def main():
    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1280, "height": 800})
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.on("console", lambda m: errors.append(m.text) if m.type == "error" and "ERR_FILE_NOT_FOUND" not in m.text else None)
        pg.add_init_script(STUB)
        pg.add_init_script("window.__view = %s;" % json.dumps(VIEW))
        pg.goto("file://%s/frontend/index.html" % ROOT)
        pg.wait_for_timeout(500)

        print("1) Обзор: блок «Микшер» виден — Rust просят измерять звук")
        watch = [c[1] for c in pg.evaluate("window.__mc('mixer_watch')")]
        check(watch and watch[0].get("on") is True, "mixer_watch(true) отправлен при открытии «Обзора» с блоком «Микшер»: %s" % watch)
        check(pg.evaluate("window.__mc('mixer_get').length") >= 1, "состояние запрошено у Rust (mixer_get)")
        rows2 = pg.locator("#mx2 .mr")
        check(rows2.count() == 3, "в блоке на «Обзоре» 3 программы (получено %d)" % rows2.count())
        check(pg.locator("#mx2 .pid:not(.lm)").count() == 0, "в блоке на «Обзоре» PID не показывается")

        print("2) Страница «Микшер»")
        pg.click('#nav a[data-p="mixer"]')
        pg.wait_for_timeout(100)
        rows = pg.locator("#mx .mr")
        check(rows.count() == 3, "на странице 3 программы")
        check("PID 1204 ×2" in pg.locator("#mx .pid").first.inner_text(), "PID и число сессий показаны: «%s»" % pg.locator("#mx .pid").first.inner_text())
        names = pg.locator("#mx .mr .mt > span").all_inner_texts()
        check([n.strip().split(" PID")[0] for n in names] == ["Google Chrome", "Discord", "<b>Игра</b>"], "порядок строк такой, как прислал Rust: %s" % [n.strip().split(" PID")[0] for n in names])
        check(pg.locator("#mx .mr b:not(.vl)").count() == 0, "имя «<b>Игра</b>» показано текстом, лишний тег не создан")
        check("<b>Игра</b>" in pg.locator("#mx").inner_text(), "текст с угловыми скобками виден буквально")
        check(pg.locator("#dev option").count() == 2, "устройства: 2 пункта (получено %d)" % pg.locator("#dev option").count())
        check("по умолчанию" in pg.locator("#dev option").first.inner_text(), "первый пункт — «…(по умолчанию)»")
        check(pg.input_value("#mv") == "70" and pg.inner_text("#mvl") == "70%", "общая громкость 70%")
        check(pg.locator("#mx .mr.m").count() == 0, "никто не выключен")

        print("3) Ползунок программы")
        pg.evaluate("window.__calls.length = 0")
        pg.evaluate("window.__row0 = document.querySelector('#mx .mr')")
        pg.evaluate("""() => { const s = document.querySelector('#mx .mr input.sl'); s.value = '30'; s.dispatchEvent(new Event('input', {bubbles: true})); }""")
        check(pg.locator("#mx .mr .vl").first.inner_text() == "30%", "подпись сразу показывает 30%")
        check(pg.locator("#mx2 .mr .vl").first.inner_text() == "30%", "блок на «Обзоре» обновился тоже")
        pg.evaluate("""() => { const s = document.querySelector('#mx .mr input.sl'); for (const v of ['32','35','40']) { s.value = v; s.dispatchEvent(new Event('input', {bubbles: true})); } s.dispatchEvent(new Event('change', {bubbles: true})); }""")
        calls = [c[1] for c in pg.evaluate("window.__mc('mixer_set_volume')")]
        check(len(calls) >= 2 and len(calls) <= 3, "частые движения не шлются каждое: отправок %d из 4 движений" % len(calls))
        check(calls and calls[0].get("volume") == 30 and calls[0].get("key") == "chrome", "первое значение ушло сразу: %s" % (calls[:1],))
        check(calls and calls[-1].get("volume") == 40, "последнее значение (40) обязательно доходит: %s" % (calls[-1:],))
        # «эхо» от Rust со старым значением не должно дёргать ползунок в руке
        emit_view(pg, rev=2)
        check(pg.input_value("#mx .mr input.sl") == "40", "эхо Rust со старым значением не сдвинуло ползунок, пока пользователь его держит")
        check(pg.evaluate("window.__row0 === document.querySelector('#mx .mr')"), "строка не пересоздавалась (ползунок не «вылетает» из руки)")
        pg.wait_for_timeout(800)
        v = json.loads(json.dumps(VIEW)); v["rev"] = 3; v["apps"][0]["volume"] = 55
        pg.evaluate("v => window.__emit('mixer-changed', v)", v)
        check(pg.input_value("#mx .mr input.sl") == "55", "после паузы значение от Rust применяется (55)")

        print("4) «Выключить звук»")
        pg.evaluate("window.__calls.length = 0")
        pg.locator("#mx .mr button[data-m]").first.click()
        mc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_mute')")]
        check(mc == [{"key": "chrome", "muted": True}], "mixer_set_mute(chrome, true): %s" % mc)
        check(pg.locator("#mx .mr.m").count() == 1 and pg.locator("#mx2 .mr.m").count() == 1, "строка затемнена в обеих витринах")
        pg.locator("#mx .mr button[data-m]").first.click()
        mc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_mute')")]
        check(mc[-1] == {"key": "chrome", "muted": False}, "повторный клик включает звук")

        print("5) Уровни звука и «приглушено»")
        pg.evaluate("""() => window.__emit('mixer-levels', [{k:'chrome',l:80,c:0},{k:'discord',l:40,c:35},{k:'game',l:0,c:2},{k:'ghost',l:50,c:0}])""")
        lv = pg.evaluate("""() => [...document.querySelectorAll('#mx .mr')].map(r => [r.querySelector('.mt span').textContent.trim().slice(0,7), r.querySelector('.lv i').style.getPropertyValue('--lv'), r.querySelector('.lm').hidden, r.querySelector('.lm').textContent])""")
        d = {x[0]: x for x in lv}
        check(d["Discord"][1] == "40" and d["Discord"][2] is False and d["Discord"][3] == "приглушено на 35%", "Discord: уровень 40, «приглушено на 35%%»: %s" % (d["Discord"],))
        check(d["Google "][1] == "80" and d["Google "][2] is True, "Chrome: уровень 80, подписи нет")
        check(any(x[2] is True and x[3] == "" for x in lv if x[0].startswith("<b>")), "2% — слишком мало, подпись не показывается")
        pg.evaluate("window.__emit('mixer-levels', 'мусор')")
        pg.evaluate("window.__emit('mixer-levels', [null, {k: 5}, {}])")

        print("6) Защита от оглушения")
        check(pg.is_visible("#lim"), "карточка видна")
        check(not pg.is_checked("#limOn"), "по умолчанию выключена")
        check(pg.inner_text("#limThv") == "95%" and pg.inner_text("#limCv") == "50%", "значения по умолчанию: порог 95%, снижение 50%")
        pg.evaluate("window.__calls.length = 0")
        pg.check("#limOn")
        lc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_limiter')")]
        check(lc == [{"enabled": True, "threshold": 95, "maxCut": 50, "attack": 50, "release": 2000}], "включение отправлено: %s" % lc)
        pg.evaluate("""() => { const s = document.getElementById('limTh'); for (const v of ['92','88','80']) { s.value = v; s.dispatchEvent(new Event('input', {bubbles: true})); } s.dispatchEvent(new Event('change', {bubbles: true})); }""")
        check(pg.inner_text("#limThv") == "80%", "подпись порога 80%")
        fill = pg.evaluate("getComputedStyle(document.getElementById('limTh')).getPropertyValue('--v')")
        check(fill.strip() == "60%", "заливка дорожки порога 60%% (50…100 → 80): %r" % fill)
        lc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_limiter')")]
        check(lc[-1] == {"enabled": True, "threshold": 80, "maxCut": 50, "attack": 50, "release": 2000}, "итоговый порог 80 дошёл до Rust: %s" % (lc[-1],))
        pg.evaluate("""() => { const s = document.getElementById('limCut'); s.value = '70'; s.dispatchEvent(new Event('input', {bubbles: true})); s.dispatchEvent(new Event('change', {bubbles: true})); }""")
        lc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_limiter')")]
        check(lc[-1] == {"enabled": True, "threshold": 80, "maxCut": 70, "attack": 50, "release": 2000}, "максимальное снижение 70 дошло до Rust: %s" % (lc[-1],))
        pg.wait_for_timeout(800)
        v = json.loads(json.dumps(VIEW)); v["rev"] = 10; v["limiter"] = {"enabled": False, "threshold": 60, "maxCut": 20, "attack": 50, "release": 2000}
        pg.evaluate("v => window.__emit('mixer-changed', v)", v)
        check(not pg.is_checked("#limOn") and pg.inner_text("#limThv") == "60%" and pg.inner_text("#limCv") == "20%", "настройки от Rust (например, после перезапуска) показываются в карточке")

        print("6б) Скорость ограничителя")
        check(pg.inner_text("#limAv") == "50 мс" and pg.inner_text("#limRv") == "2 с", "по умолчанию: снижение 50 мс, возврат 2 с")
        check(pg.input_value("#limPre") == "std", "готовая настройка «Стандарт» определена по значениям")
        pg.evaluate("window.__calls.length = 0")
        pg.select_option("#limPre", "soft")
        lc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_limiter')")]
        check(lc and lc[-1]["attack"] == 250 and lc[-1]["release"] == 4000, "«Мягко» отправляет 250 мс и 4000 мс: %s" % (lc[-1:],))
        check(pg.inner_text("#limAv") == "250 мс" and pg.inner_text("#limRv") == "4 с", "подписи ползунков обновились")
        pg.evaluate("""() => { const s = document.getElementById('limAt'); s.value = '120'; s.dispatchEvent(new Event('input', {bubbles: true})); s.dispatchEvent(new Event('change', {bubbles: true})); }""")
        check(pg.input_value("#limPre") == "custom", "после ручной правки пункт стал «Свои»")
        lc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_limiter')")]
        check(lc[-1]["attack"] == 120 and lc[-1]["release"] == 4000, "ручное значение дошло до Rust: %s" % (lc[-1],))
        pg.wait_for_timeout(800)

        print("6в) Личные настройки программы")
        check(pg.locator("#mx .mr .rp:not([hidden])").count() == 0, "панели настроек закрыты")
        check(pg.locator("#mx2 .mr .gb").count() == 0, "на «Обзоре» кнопки настроек нет")
        pg.locator("#mx .mr button[data-g]").nth(1).click()
        check(pg.locator("#mx .mr .rp:not([hidden])").count() == 1, "кнопка открыла панель одной программы")
        check(pg.locator("#mx .mr .rp:not([hidden]) .rpc[hidden]").count() == 1, "свои ползунки скрыты, пока режим «Как у всех»")
        pg.evaluate("window.__calls.length = 0")
        pg.select_option('#mx .mr .rp:not([hidden]) select', "custom")
        rc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_rule')")]
        check(rc == [{"key": "discord", "mode": "custom", "threshold": 95, "maxCut": 50}], "режим «Свои настройки» отправлен: %s" % rc)
        check(pg.locator("#mx .mr .rp:not([hidden]) .rpc:not([hidden])").count() == 1, "появились свои ползунки")
        pg.evaluate("""() => { const s = document.querySelector('#mx .mr .rp:not([hidden]) input[data-rt=th]'); s.value = '70'; s.dispatchEvent(new Event('input', {bubbles: true})); s.dispatchEvent(new Event('change', {bubbles: true})); }""")
        rc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_rule')")]
        check(rc[-1] == {"key": "discord", "mode": "custom", "threshold": 70, "maxCut": 50}, "свой порог 70 дошёл до Rust: %s" % (rc[-1],))
        pg.locator("#mx .mr .rp:not([hidden])").scroll_into_view_if_needed()
        pg.screenshot(path=str(OUT / "mixer-rules.png"))
        pg.select_option('#mx .mr .rp:not([hidden]) select', "ignore")
        rc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_rule')")]
        check(rc[-1]["mode"] == "ignore" and rc[-1]["key"] == "discord", "«Не считать источником» отправлено: %s" % (rc[-1],))
        check(pg.locator("#mx .mr.ig").count() == 1, "строка помечена как игнорируемая")
        pg.wait_for_timeout(800)
        v = json.loads(json.dumps(VIEW)); v["rev"] = 11; v["rules"] = {"chrome": {"mode": "off", "threshold": 95, "maxCut": 50}}
        pg.evaluate("v => window.__emit('mixer-changed', v)", v)
        check(pg.locator("#mx .mr .gb.set").count() == 1, "программа с личным режимом отмечена на кнопке")
        check(pg.locator("#mx .mr.ig").count() == 0, "правила от Rust заменили локальные")
        pg.locator("#mx .mr button[data-g]").nth(1).click()
        check(pg.locator("#mx .mr .rp:not([hidden])").count() == 0, "повторный клик закрыл панель")

        print("7) Устройство и общая громкость")
        pg.evaluate("window.__calls.length = 0")
        pg.select_option("#dev", "dev-b")
        dc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_device')")]
        check(dc == [{"id": "dev-b"}], "выбор устройства: %s" % dc)
        pg.select_option("#dev", "")
        dc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_device')")]
        check(dc[-1] == {"id": None}, "«по умолчанию» отправляется как null: %s" % (dc[-1],))
        pg.evaluate("""() => { const s = document.getElementById('mv'); s.value = '35'; s.dispatchEvent(new Event('input', {bubbles: true})); s.dispatchEvent(new Event('change', {bubbles: true})); }""")
        check(pg.inner_text("#mvl") == "35%", "подпись общей громкости 35%")
        mc = [c[1] for c in pg.evaluate("window.__mc('mixer_set_master')")]
        check(mc and mc[-1] == {"volume": 35}, "общая громкость отправлена: %s" % (mc[-1:],))

        print("8) Свёрнутый микшер не просит измерять звук")
        pg.evaluate("window.__calls.length = 0")
        pg.click('#nav a[data-p="stream"]')
        pg.wait_for_timeout(100)
        w = [c[1] for c in pg.evaluate("window.__mc('mixer_watch')")]
        check(w == [{"on": False}], "ушли на другую страницу → mixer_watch(false): %s" % w)
        pg.click('#nav a[data-p="mixer"]')
        pg.wait_for_timeout(100)
        w = [c[1] for c in pg.evaluate("window.__mc('mixer_watch')")]
        check(w[-1] == {"on": True} and len(w) == 2, "вернулись → mixer_watch(true), без лишних вызовов: %s" % w)

        print("9) Ничего не играет / микшер недоступен")
        emit_view(pg, rev=20, apps=[])
        check(pg.locator("#mx .mr").count() == 0, "строки убраны")
        check("ни одна программа" in pg.locator("#mx .mxe").inner_text(), "честное сообщение «ни одна программа не воспроизводит звук»")
        emit_view(pg, rev=21, supported=False, note="Микшер работает только в Windows.", apps=[], master=None)
        check("только в Windows" in pg.locator("#mx .mxe").inner_text(), "для не-Windows показано пояснение")
        check(pg.is_disabled("#limOn") and pg.is_disabled("#limTh") and pg.is_disabled("#dev") and pg.is_disabled("#mv"), "элементы управления отключены")
        check(pg.inner_text("#mvl") == "—", "общая громкость: «—»")
        emit_view(pg, rev=22)
        check(pg.locator("#mx .mr").count() == 3 and pg.is_enabled("#limOn"), "вернулся Windows — всё снова работает")
        emit_view(pg, rev=5)
        check(pg.locator("#mx .mr").count() == 3, "устаревшее состояние (меньший rev) отброшено")

        print("10) Заметка про устройство видна вместе со списком")
        emit_view(pg, rev=30, note="Выбранное устройство сейчас недоступно — показано устройство по умолчанию.")
        check(pg.is_visible("#mxNote") and "недоступно" in pg.inner_text("#mxNote"), "заметка показана над списком")
        emit_view(pg, rev=31)
        check(not pg.is_visible("#mxNote"), "заметка убрана, когда её нет")

        print("11) Нагрузка: 20 событий уровней подряд не пересоздают DOM")
        pg.evaluate("window.__row0 = document.querySelector('#mx .mr')")
        pg.evaluate("""() => { for (let i = 0; i < 20; i++) window.__emit('mixer-levels', [{k:'chrome',l:i*5,c:i}]); }""")
        check(pg.evaluate("window.__row0 === document.querySelector('#mx .mr')"), "строки остались теми же")

        print("12) Скриншоты")
        emit_view(pg, rev=40, limiter={"enabled": True, "threshold": 90, "maxCut": 50})
        pg.evaluate("""() => window.__emit('mixer-levels', [{k:'chrome',l:55,c:0},{k:'discord',l:72,c:0},{k:'game',l:96,c:35}])""")
        pg.wait_for_timeout(250)
        pg.screenshot(path=str(OUT / "mixer-strict.png"))
        pg.evaluate("document.documentElement.setAttribute('data-style', 'soft')")
        pg.wait_for_timeout(100)
        pg.screenshot(path=str(OUT / "mixer-soft.png"))
        sw = pg.evaluate("document.querySelector('main').scrollWidth > document.querySelector('main').clientWidth")
        check(not sw, "на 1280×800 нет горизонтальной прокрутки")
        pg.set_viewport_size({"width": 1000, "height": 640})
        pg.wait_for_timeout(100)
        sw = pg.evaluate("document.querySelector('main').scrollWidth > document.querySelector('main').clientWidth")
        check(not sw, "на 1000×640 нет горизонтальной прокрутки")
        pg.screenshot(path=str(OUT / "mixer-small.png"))

        check(not errors, "в консоли страницы нет новых ошибок: %s" % errors[:3])
        b.close()

    print()
    if problems:
        print("ПРОБЛЕМЫ (%d):" % len(problems))
        for t in problems:
            print(" -", t)
        sys.exit(1)
    print("Всё в порядке. Скриншоты: tests/out/mixer-strict.png, mixer-soft.png, mixer-small.png")


if __name__ == "__main__":
    main()
