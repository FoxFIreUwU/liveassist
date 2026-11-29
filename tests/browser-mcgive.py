"""Проверка карточки «Выдать мемкоины вручную» на вкладке «Мемкоины» (Chromium через Playwright).

Вместо Rust подставляется маленький «бэкенд» (window.__TAURI__): свой список зрителей, свой ход выдачи и событие `memecoins-run`.
Проверяется то, что видно глазами и что уходит в Rust: карточка скрыта, пока MemeAlerts не подключён; «Загрузить зрителей»;
имена выводятся как текст; поиск по списку; «Выдать» у строки работает только со второго щелчка и не уходит при нуле монет;
группа (отметки, «Отметить всех найденных», подтверждение с суммой, сброс подтверждения при смене числа); ход и итог выдачи
по событию (кнопки заблокированы, пока идёт выдача; строки «не получили» и причина остановки); поиск зрителя по нику;
ошибка Rust показывается по-русски; в консоли нет ошибок.
Запуск: python3 tests/browser-mcgive.py   (нужны python3 и playwright с Chromium)
Это только проверка при разработке: в обычной работе программы файл не участвует.
Живой MemeAlerts и настоящий Rust здесь не участвуют: подставной бэкенд отвечает так, как мы ожидаем.
"""
import pathlib
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
NOTE = "Неофициальный способ, официального пока нет; MemeAlerts может изменить его без предупреждения."

FAKE = r"""
window.__calls = [];
window.__listeners = {};
var NOTE = 'Неофициальный способ, официального пока нет; MemeAlerts может изменить его без предупреждения.';
var connected = false, loaded = false, rev = 0, failGive = null;
var viewers = [];
var run = { running: false, total: 0, done: 0, granted: 0, coins: 0, failed: [], failedMore: 0, stopped: null };
var ALL = [
  { id: 'a1', name: 'Фокс' }, { id: 'a2', name: 'Лиса' }, { id: 'a3', name: 'Волк' },
  { id: 'a4', name: '<i>Хакер</i>' }
];
for (var i = 0; i < 260; i++) ALL.push({ id: 'z' + i, name: 'Зритель' + i });
function dto() {
  return { viewers: viewers, loaded: loaded, loading: false, loadedAt: loaded ? 1760000000000 : null, truncated: false,
    connected: connected, note: NOTE, coinsMax: 100000, batchMax: 500, run: run };
}
function conn() { rev++; var off = { state: 'off', message: null, detail: null };
  return { rev: rev, twitch: { channel: null, status: off }, youtube: { channel: null, mode: 'nokey', hasKey: false, keyHint: null, status: off },
    donations: { service: 'DonateX', hasToken: false, tokenHint: null, status: off },
    memealerts: { service: 'MemeAlerts', hasToken: connected, tokenHint: null, hasStreamerId: connected, streamerIdHint: null, note: NOTE, status: off, login: { state: 'idle', message: null, detail: null }, reauth: false },
    twitchAuth: { state: 'in', login: 'fox', userCode: null, expiresAt: null, message: null }, twitchPoints: { state: 'off', message: null } }; }
window.__TAURI__ = { tauri: { invoke: function (cmd, args) {
  window.__calls.push({ cmd: cmd, args: JSON.parse(JSON.stringify(args || {})) });
  if (cmd === 'connections_get') return Promise.resolve(conn());
  if (cmd === 'twitch_rewards_list') return Promise.resolve({ rewards: [], note: null });
  if (cmd === 'twitch_redemptions_recent') return Promise.resolve([]);
  if (cmd === 'draft_get') return Promise.resolve({ items: [], count: 0, creates: 0, updates: 0, deletes: 0, rewardsLoaded: true, note: null });
  if (cmd === 'template_list') return Promise.resolve({ templates: [] });
  if (cmd === 'flows_get') return Promise.resolve(null);
  if (cmd === 'flows_save') return Promise.resolve();
  if (cmd === 'memecoins_get') return Promise.resolve({ rows: [], rewardsLoaded: true, signedIn: true, connected: connected,
    status: { state: 'off', message: null, detail: null }, note: NOTE, maxRules: 50, coinsMax: 100000, pending: 0 });
  if (cmd === 'memecoins_viewers_get') return Promise.resolve(dto());
  if (cmd === 'memecoins_viewers_load') { viewers = ALL.slice(); loaded = true; return Promise.resolve(dto()); }
  if (cmd === 'memecoins_viewer_find') {
    if (args.nick === 'Нет') return Promise.reject('Зритель «Нет» не найден в MemeAlerts.');
    viewers = viewers.concat([{ id: 'n1', name: args.nick }]); loaded = true; return Promise.resolve(dto());
  }
  if (cmd === 'memecoins_give') {
    if (failGive) return Promise.reject(failGive);
    run = { running: true, total: args.ids.length, done: 0, granted: 0, coins: args.coins, failed: [], failedMore: 0, stopped: null };
    return Promise.resolve(dto());
  }
  return Promise.reject('нет такой команды в проверке: ' + cmd);
} }, event: { listen: function (name, cb) { (window.__listeners[name] = window.__listeners[name] || []).push(cb); return Promise.resolve(function () {}); } } };
window.__emit = function (name, payload) { (window.__listeners[name] || []).forEach(function (cb) { cb({ payload: payload }); }); };
window.__world = function (o) {
  if ('connected' in o) connected = o.connected;
  if ('failGive' in o) failGive = o.failGive;
  var p = conn(); (window.__listeners['connections-changed'] || []).forEach(function (cb) { cb({ payload: p }); });
};
window.__progress = function (r) { run = r; window.__emit('memecoins-run', r); };
"""


def main():
    bad = []

    def check(ok, text):
        if not ok:
            bad.append(text)

    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1400, "height": 1000})
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.add_init_script(FAKE)
        pg.goto((ROOT / "frontend" / "index.html").as_uri())

        def calls(name):
            return pg.evaluate("n => window.__calls.filter(c => c.cmd === n)", name)

        def msg():
            return pg.inner_text("#mcGMsg")

        def gbtn(label):
            return pg.locator("#mcGive button", has_text=label)

        def row(name):
            return pg.locator("#mcGList .row", has_text=name)

        pg.click('a[data-p="memecoins"]')
        pg.click("#mcTabG")   # «Вручную» — вторая вкладка страницы «Мемкоины»
        pg.wait_for_function("document.querySelector('#mcGMsg').innerText.indexOf('Загружаем…') < 0")

        # --- MemeAlerts не подключён: подсказка, управления нет
        check("не подключён" in msg(), "нет подсказки «MemeAlerts не подключён»: %r" % msg())
        check(pg.locator("#mcGCtl").is_hidden(), "управление видно, хотя MemeAlerts не подключён")
        check(pg.locator("#mcGList .row").count() == 0 and pg.locator("#mcGBtns button").count() == 0, "список или кнопки видны без подключения")

        # --- подключили: список не загружен, есть кнопка «Загрузить зрителей»
        pg.evaluate("window.__world({connected: true})")
        pg.wait_for_function("document.querySelector('#mcGMsg').innerText.indexOf('не загружен') >= 0")
        check(NOTE in pg.inner_text("#mcNote"), "нет пометки о неофициальном способе: %r" % pg.inner_text("#mcNote"))
        check(gbtn("Загрузить зрителей").count() == 1, "нет кнопки «Загрузить зрителей»")
        check(pg.locator("#mcGList .row").count() == 0, "строки есть до загрузки списка")

        # --- загрузка
        pg.evaluate("window.__calls.length = 0")
        gbtn("Загрузить зрителей").click()
        pg.wait_for_selector("#mcGList .row")
        check(len(calls("memecoins_viewers_load")) == 1, "загрузка не ушла в Rust")
        check("В списке зрителей: 264." in msg(), "нет числа зрителей: %r" % msg())
        n = pg.locator("#mcGList .row").count()
        check(n == 200, "ожидали 200 строк (предел показа), есть %d" % n)
        check("Показаны первые 200 из 264" in pg.inner_text("#mcGList"), "нет подсказки про предел показа")
        check(gbtn("Обновить список зрителей").count() == 1, "кнопка не стала «Обновить список зрителей»")

        # --- имена как текст
        pg.fill("#mcGCtl input[placeholder='Поиск по списку']", "хакер")
        check(pg.locator("#mcGList .row").count() == 1, "поиск «хакер» должен дать одну строку")
        check(pg.locator("#mcGList i").count() == 0, "имя вставилось как разметка")
        check("<i>Хакер</i>" in pg.inner_text("#mcGList"), "имя «<i>Хакер</i>» не показано как есть")

        # --- поиск по списку без учёта регистра
        pg.fill("#mcGCtl input[placeholder='Поиск по списку']", "ЛИС")
        check(pg.locator("#mcGList .row").count() == 1 and row("Лиса").count() == 1, "поиск «ЛИС» должен найти Лису")
        pg.fill("#mcGCtl input[placeholder='Поиск по списку']", "нет такого")
        check("никого нет" in pg.inner_text("#mcGList"), "нет сообщения «никого нет»")
        pg.fill("#mcGCtl input[placeholder='Поиск по списку']", "")

        # --- выдача одному: ноль монет не уходит, второй щелчок подтверждает
        amount = pg.locator("#mcGive input[type=number]")
        pg.evaluate("window.__calls.length = 0")
        row("Фокс").locator("button").click()
        check(len(calls("memecoins_give")) == 0, "выдача ушла без числа монет")
        amount.fill("25")
        row("Фокс").locator("button").click()
        check(len(calls("memecoins_give")) == 0, "выдача ушла с первого щелчка")
        check(row("Фокс").locator("button").inner_text() == "Точно выдать 25?", "нет подтверждения: %r" % row("Фокс").locator("button").inner_text())
        amount.fill("30")
        check(row("Фокс").locator("button").inner_text() == "Выдать", "смена числа не сбросила подтверждение")
        row("Фокс").locator("button").click()
        row("Фокс").locator("button").click()
        pg.wait_for_function("document.querySelector('#mcGRun').innerText.indexOf('Выдаём') >= 0")
        sent = calls("memecoins_give")
        check(len(sent) == 1 and sent[0]["args"] == {"ids": ["a1"], "coins": 30}, "в Rust ушло не то: %s" % sent)

        # --- пока идёт выдача, всё заблокировано
        check(pg.locator("#mcGList .row button").first.is_disabled(), "кнопка строки не заблокирована во время выдачи")
        check(gbtn("Загрузить").count() == 0 or gbtn("Обновить список зрителей").is_disabled(), "«Обновить» не заблокирована во время выдачи")
        check(pg.locator("#mcGList input[type=checkbox]").first.is_disabled(), "отметка не заблокирована во время выдачи")
        check("Выдаём: 0 из 1" in pg.inner_text("#mcGRun"), "нет хода выдачи: %r" % pg.inner_text("#mcGRun"))

        # --- ход по событию, итог
        pg.evaluate("window.__progress({running: false, total: 1, done: 1, granted: 1, coins: 30, failed: [], failedMore: 0, stopped: null})")
        pg.wait_for_function("document.querySelector('#mcGRun').innerText.indexOf('Готово') >= 0")
        check("по 30 мемкоинов получили 1 из 1" in pg.inner_text("#mcGRun"), "нет итога: %r" % pg.inner_text("#mcGRun"))
        check(not pg.locator("#mcGList .row button").first.is_disabled(), "кнопка строки осталась заблокированной после выдачи")

        # --- группа: отметить, подтвердить с суммой, сменить число, выдать
        pg.fill("#mcGCtl input[placeholder='Поиск по списку']", "")
        row("Лиса").locator("input[type=checkbox]").check()
        row("Волк").locator("input[type=checkbox]").check()
        check("Отмечено: 2." in msg(), "счётчик отметок: %r" % msg())
        amount.fill("10")
        check(gbtn("Выдать отмеченным (2)").count() == 1, "нет кнопки «Выдать отмеченным (2)»")
        pg.evaluate("window.__calls.length = 0")
        gbtn("Выдать отмеченным (2)").click()
        check(len(calls("memecoins_give")) == 0, "группа ушла с первого щелчка")
        check(gbtn("Точно выдать 2 зрителям по 10 (всего 20)?").count() == 1,
              "нет подтверждения с суммой: %r" % pg.inner_text("#mcGBtns"))
        amount.fill("11")
        check(gbtn("Выдать отмеченным (2)").count() == 1, "смена числа не сбросила подтверждение группы")
        gbtn("Выдать отмеченным (2)").click()
        gbtn("Точно выдать 2 зрителям по 11 (всего 22)?").click()
        pg.wait_for_function("document.querySelector('#mcGRun').innerText.indexOf('Выдаём') >= 0")
        sent = calls("memecoins_give")
        check(len(sent) == 1 and sorted(sent[0]["args"]["ids"]) == ["a2", "a3"] and sent[0]["args"]["coins"] == 11, "группа ушла неверно: %s" % sent)
        check(pg.locator("#mcGList input[type=checkbox]:checked").count() == 0, "отметки не сброшены после начала выдачи")

        # --- итог с неудачами и остановкой
        pg.evaluate("""window.__progress({running: false, total: 2, done: 2, granted: 0, coins: 11,
          failed: ['Лиса — не найден в MemeAlerts', 'Волк — MemeAlerts не принял токен.'], failedMore: 3, stopped: 'MemeAlerts не принял токен.'})""")
        pg.wait_for_function("document.querySelector('#mcGRun').innerText.indexOf('остановлена') >= 0")
        t = pg.inner_text("#mcGRun")
        check("Не получили: 2." in t and "Лиса — не найден" in t and "и ещё 3" in t and "Выдача остановлена: MemeAlerts не принял токен." in t,
              "итог с неудачами неполный: %r" % t)

        # --- «Отметить всех найденных» по поиску
        pg.fill("#mcGCtl input[placeholder='Поиск по списку']", "Зритель1")
        found = pg.locator("#mcGList .row").count()
        gbtn("Отметить всех найденных").click()
        check("Отмечено: " in msg() and pg.evaluate("document.querySelectorAll('#mcGList input:checked').length") == found,
              "«Отметить всех найденных» отметила не всех показанных")
        gbtn("Снять отметки").click()
        check("Отмечено: 0." in msg(), "«Снять отметки» не сработала: %r" % msg())
        pg.fill("#mcGCtl input[placeholder='Поиск по списку']", "")

        # --- поиск зрителя по нику
        pg.evaluate("window.__calls.length = 0")
        nick = pg.locator("#mcGCtl input[placeholder='Ник зрителя в MemeAlerts']")
        gbtn("Найти по нику").click()
        check(len(calls("memecoins_viewer_find")) == 0, "пустой ник ушёл в Rust")
        nick.fill("Новичок")
        gbtn("Найти по нику").click()
        pg.wait_for_function("document.querySelector('#mcGList').innerText.indexOf('Новичок') >= 0")
        check(calls("memecoins_viewer_find")[0]["args"] == {"nick": "Новичок"}, "в Rust ушёл не тот ник")
        check(row("Новичок").locator("input[type=checkbox]").is_checked(), "найденный зритель не отмечен")
        check(nick.input_value() == "", "поле ника не очистилось")
        # не найден: сообщение Rust по-русски
        pg.fill("#mcGCtl input[placeholder='Поиск по списку']", "")
        nick.fill("Нет")
        gbtn("Найти по нику").click()
        pg.wait_for_function("document.querySelector('#mcGMsg').innerText.indexOf('не найден в MemeAlerts') >= 0")
        check("«Нет» не найден" in msg(), "нет текста ошибки Rust: %r" % msg())

        # --- Rust отказал в выдаче (например, идёт другая выдача)
        pg.evaluate("window.__world({failGive: 'Выдача уже идёт. Дождитесь её конца.'})")
        pg.fill("#mcGCtl input[placeholder='Поиск по списку']", "Новичок")   # он в конце списка: без поиска вне первых 200 строк
        amount.fill("5")
        row("Новичок").locator("button").click()
        row("Новичок").locator("button").click()
        pg.wait_for_function("document.querySelector('#mcGMsg').innerText.indexOf('Выдача уже идёт') >= 0")
        check("Выдача уже идёт" in msg(), "ошибка выдачи не показана: %r" % msg())
        check(not pg.locator("#mcGList .row button").first.is_disabled(), "после ошибки кнопки остались заблокированными")

        # --- вышли из MemeAlerts: карточка прячется
        pg.evaluate("window.__world({connected: false, failGive: null})")
        pg.wait_for_function("document.querySelector('#mcGMsg').innerText.indexOf('не подключён') >= 0")
        check(pg.locator("#mcGCtl").is_hidden() and pg.locator("#mcGList .row").count() == 0, "после отключения список остался на экране")

        check(not errors, "ошибки в консоли страницы: %s" % errors)
        b.close()

    if bad:
        print("НЕ ПРОШЛО:")
        for t in bad:
            print(" -", t)
        raise SystemExit(1)
    print("Карточка «Выдать мемкоины вручную»: все проверки прошли.")


if __name__ == "__main__":
    main()
