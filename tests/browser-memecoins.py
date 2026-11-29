"""Проверка вкладки «Мемкоины» (Chromium через Playwright).

Вместо Rust подставляется маленький «бэкенд» (window.__TAURI__) со своей таблицей. Проверяется то, что видно глазами:
пометка о неофициальном способе, строки наград (чужая награда без поля, удалённая — с «Убрать», текст награды выводится как текст),
сохранение числа монет (в Rust уходит именно награда и число), отказ при 0, «Убрать» только после второго щелчка,
ошибка Rust показывается по-русски, подсказка «MemeAlerts не подключён» и кнопка перехода в «Подключения»,
а также пометка в редакторе сценариев: нода «Выкуп награды» с названием награды из таблицы предупреждает, что сценарий не сработает.
Запуск: python3 tests/browser-memecoins.py   (нужны python3 и playwright с Chromium)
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
window.__failSet = null;
var NOTE = 'Неофициальный способ, официального пока нет; MemeAlerts может изменить его без предупреждения.';
var signedIn = true, connected = false, listLoaded = true, rev = 0;
var rewards = [
  { id: 'rw-1', title: 'Мем 50', cost: 300, enabled: true, manageable: true },
  { id: 'rw-2', title: 'Чужая', cost: 100, enabled: true, manageable: false },
  { id: 'rw-3', title: '<i>тег</i>', cost: 10, enabled: false, manageable: true }
];
var table = { 'rw-9': 7 };   // награда, которой уже нет на канале
function dto() {
  var rows = rewards.map(function (r) {
    return { rewardId: r.id, title: r.title, cost: r.cost, enabled: r.enabled, manageable: r.manageable, present: true, coins: table[r.id] != null ? table[r.id] : null };
  });
  Object.keys(table).forEach(function (id) {
    if (!rewards.some(function (r) { return r.id === id; })) rows.push({ rewardId: id, title: '', cost: null, enabled: false, manageable: false, present: false, coins: table[id] });
  });
  return { rows: listLoaded ? rows : [], rewardsLoaded: listLoaded, signedIn: signedIn, connected: connected,
    status: connected ? { state: 'ok', message: null, detail: 'токен принят; ID стримера не проверялся' } : { state: 'off', message: null, detail: null },
    note: NOTE, maxRules: 50, coinsMax: 100000, pending: 0 };
}
function conn() { rev++; var off = { state: 'off', message: null, detail: null };
  return { rev: rev, twitch: { channel: null, status: off }, youtube: { channel: null, mode: 'nokey', hasKey: false, keyHint: null, status: off },
    donations: { service: 'DonateX', hasToken: false, tokenHint: null, status: off },
    memealerts: { service: 'MemeAlerts', hasToken: false, tokenHint: null, hasStreamerId: false, streamerIdHint: null, note: NOTE, status: off, login: { state: 'idle', message: null, detail: null }, reauth: false },
    twitchAuth: { state: signedIn ? 'in' : 'out', login: signedIn ? 'fox' : null, userCode: null, expiresAt: null, message: null }, twitchPoints: { state: 'off', message: null } }; }
window.__TAURI__ = { tauri: { invoke: function (cmd, args) {
  window.__calls.push({ cmd: cmd, args: JSON.parse(JSON.stringify(args || {})) });
  if (cmd === 'connections_get') return Promise.resolve(conn());
  if (cmd === 'twitch_rewards_list') { listLoaded = true; return Promise.resolve({ rewards: rewards.map(function (r) { return Object.assign({ action: null }, r); }), note: null }); }
  if (cmd === 'twitch_redemptions_recent') return Promise.resolve([]);
  if (cmd === 'draft_get') return Promise.resolve({ items: [], count: 0, creates: 0, updates: 0, deletes: 0, rewardsLoaded: true, note: null });
  if (cmd === 'template_list') return Promise.resolve({ templates: [] });
  if (cmd === 'flows_get') return Promise.resolve(null);
  if (cmd === 'flows_save') return Promise.resolve();
  if (cmd === 'memecoins_get') return Promise.resolve(dto());
  if (cmd === 'memecoins_set') {
    if (window.__failSet) return Promise.reject(window.__failSet);
    table[args.rewardId] = args.coins; return Promise.resolve(dto());
  }
  if (cmd === 'memecoins_remove') { delete table[args.rewardId]; return Promise.resolve(dto()); }
  if (cmd === 'memecoins_viewers_get') return Promise.resolve({ viewers: [], loaded: false, loading: false, loadedAt: null, truncated: false, connected: connected, note: NOTE, coinsMax: 100000, batchMax: 500, run: { running: false, total: 0, done: 0, granted: 0, coins: 0, failed: [], failedMore: 0, stopped: null } });
  return Promise.reject('нет такой команды в проверке: ' + cmd);
} }, event: { listen: function (name, cb) { (window.__listeners[name] = window.__listeners[name] || []).push(cb); return Promise.resolve(function () {}); } } };
window.__world = function (o) {
  if ('signedIn' in o) signedIn = o.signedIn;
  if ('connected' in o) connected = o.connected;
  if ('listLoaded' in o) listLoaded = o.listLoaded;
  var p = conn(); (window.__listeners['connections-changed'] || []).forEach(function (cb) { cb({ payload: p }); });
};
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

        def btn(label, scope="#memecoins"):
            return pg.locator(scope + " button", has_text=label)

        # --- вкладка есть в меню рядом с «Баллы»
        names = pg.eval_on_selector_all("#nav > a", "e => e.map(x => x.textContent.trim())")
        check("Баллы" in names and "Мемкоины" in names and names.index("Мемкоины") == names.index("Баллы") + 1,
              "«Мемкоины» должна стоять сразу после «Баллы»: %s" % names)

        pg.click('a[data-p="memecoins"]')
        pg.wait_for_selector("#mcList .row")

        check(pg.inner_text("#mcNote") == NOTE, "пометка о неофициальном способе: %r" % pg.inner_text("#mcNote"))
        check("не запускает сценарии" in pg.text_content("#mcHow"), "нет пояснения про сценарии")
        check(pg.locator("#mcList .row").count() == 4, "ожидали 4 строки (3 награды и удалённая), есть %d" % pg.locator("#mcList .row").count())
        check("не подключён" in pg.inner_text("#mcMsg"), "нет предупреждения «MemeAlerts не подключён»: %r" % pg.inner_text("#mcMsg"))

        # --- текст награды выводится как текст
        check(pg.locator("#mcList i").count() == 0, "название награды вставилось как разметка")
        check("<i>тег</i>" in pg.inner_text("#mcList"), "название «<i>тег</i>» не показано как есть")

        # --- чужая награда: без поля и кнопки
        foreign = pg.locator("#mcList .row", has_text="Чужая")
        check(foreign.locator("input").count() == 0 and foreign.locator("button").count() == 0, "у чужой награды есть поле или кнопка")
        check("не сможет закрыть выкуп" in pg.text_content("#mcList .mc-lock"), "у чужих наград нет объяснения")

        # --- удалённая награда
        gone = pg.locator("#mcList .row", has_text="Награды больше нет")
        check(gone.count() == 1 and gone.locator("input").count() == 0 and gone.locator("button", has_text="Убрать").count() == 1,
              "строка удалённой награды устроена неверно")
        check("выдаёт 7" in gone.inner_text(), "у удалённой награды не видно числа монет")

        # --- строка «Мем 50»: сохранить
        row = pg.locator("#mcList .row", has_text="Мем 50")
        inp = row.locator("input")
        check(inp.count() == 1 and inp.input_value() == "", "у «Мем 50» нет пустого поля")
        pg.evaluate("window.__calls.length = 0")
        inp.fill("0")
        row.locator("button", has_text="Добавить").click()
        check(len(calls("memecoins_set")) == 0, "ноль монет ушёл в Rust")
        inp.fill("50")
        row.locator("button", has_text="Добавить").click()
        pg.wait_for_function("document.querySelector('#mcList').innerText.indexOf('выдаёт 50 мемкоинов') >= 0")
        sent = calls("memecoins_set")
        check(len(sent) == 1 and sent[0]["args"] == {"rewardId": "rw-1", "coins": 50}, "в Rust ушло не то: %s" % sent)
        first = pg.locator("#mcList .row").first.inner_text()
        check("Мем 50" in first, "награда с монетами должна идти первой: %r" % first)

        # --- склонение
        row = pg.locator("#mcList .row", has_text="Мем 50")
        row.locator("input").fill("1"); row.locator("button", has_text="Сохранить").click()
        pg.wait_for_function("document.querySelector('#mcList').innerText.indexOf('выдаёт 1 мемкоин') >= 0")
        row = pg.locator("#mcList .row", has_text="Мем 50")
        row.locator("input").fill("3"); row.locator("button", has_text="Сохранить").click()
        pg.wait_for_function("document.querySelector('#mcList').innerText.indexOf('выдаёт 3 мемкоина') >= 0")

        # --- ошибка Rust по-русски, число не теряется
        pg.evaluate("window.__failSet = 'Таблица полна.'")
        row = pg.locator("#mcList .row", has_text="Мем 50")
        row.locator("input").fill("77"); row.locator("button", has_text="Сохранить").click()
        pg.wait_for_function("document.querySelector('#mcMsg').innerText.indexOf('Таблица полна.') >= 0")
        check(pg.locator("#mcList .row", has_text="Мем 50").locator("input").input_value() == "77", "введённое число пропало после ошибки")
        pg.evaluate("window.__failSet = null")

        # --- «Убрать» только со второго щелчка
        pg.evaluate("window.__calls.length = 0")
        row = pg.locator("#mcList .row", has_text="Мем 50")
        row.locator("button", has_text="Убрать").click()
        check(len(calls("memecoins_remove")) == 0, "награду убрали с первого щелчка")
        pg.locator("#mcList .row", has_text="Мем 50").locator("button", has_text="Точно убрать?").click()
        pg.wait_for_function("document.querySelector('#mcList').innerText.indexOf('выдаёт 3') < 0")
        rem = calls("memecoins_remove")
        check(len(rem) == 1 and rem[0]["args"] == {"rewardId": "rw-1"}, "убрали не ту награду: %s" % rem)

        # --- переход в «Подключения»
        btn("Открыть «Подключения»").click()
        check(pg.evaluate("document.getElementById('conn').classList.contains('on')"), "кнопка не открыла «Подключения»")
        pg.click('a[data-p="memecoins"]')

        # --- подключено: предупреждения нет, кнопки перехода нет
        pg.evaluate("window.__world({ connected: true })")
        pg.click('a[data-p="memecoins"]')
        pg.wait_for_function("document.querySelector('#mcMsg').innerText.indexOf('MemeAlerts подключён') >= 0")
        check(btn("Открыть «Подключения»").count() == 0, "кнопка перехода осталась при подключённом MemeAlerts")
        check("не подключён" not in pg.inner_text("#mcMsg"), "предупреждение осталось при подключённом MemeAlerts")

        # --- пометка в редакторе сценариев
        pg.locator("#mcList .row", has_text="Мем 50").locator("input").fill("100")
        pg.locator("#mcList .row", has_text="Мем 50").locator("button", has_text="Добавить").click()
        pg.wait_for_function("document.querySelector('#mcList').innerText.indexOf('выдаёт 100') >= 0")
        pg.click('a[data-p="points"]')
        pg.wait_for_selector("#ptPal .pi")
        pg.locator(".nd", has_text="Выкуп награды").first.click()
        reward = pg.locator("#ptInsp input[type=text]").first
        reward.fill("мем 50"); reward.blur()
        check("выдаёт мемкоины" in pg.inner_text("#ptInsp"), "в инспекторе нет предупреждения для награды из таблицы: %r" % pg.inner_text("#ptInsp"))
        check("выдаёт мемкоины" in pg.locator(".nd.sel .tx").inner_text(), "на ноде нет пометки: %r" % pg.locator(".nd.sel .tx").inner_text())
        reward.fill("Другая награда"); reward.blur()
        check("выдаёт мемкоины" not in pg.inner_text("#ptInsp"), "предупреждение осталось у обычной награды")
        check("выдаёт мемкоины" not in pg.locator(".nd.sel .tx").inner_text(), "пометка осталась на ноде обычной награды")
        reward.fill(""); reward.blur()
        check("КРОМЕ" in pg.inner_text("#ptInsp"), "у пустого названия нет пояснения про исключение")

        # --- убрали награду из таблицы: пометка исчезает сама
        pg.click('a[data-p="memecoins"]')
        pg.locator("#mcList .row", has_text="Мем 50").locator("button", has_text="Убрать").click()
        pg.locator("#mcList .row", has_text="Мем 50").locator("button", has_text="Точно убрать?").click()
        pg.wait_for_function("document.querySelector('#mcList').innerText.indexOf('выдаёт 100') < 0")
        pg.click('a[data-p="points"]')
        check("КРОМЕ" not in pg.inner_text("#ptInsp"), "пояснение про исключение осталось, хотя таблица без мемкоин-наград")

        # --- вышли из Twitch: наград нет, таблица на диске (в подставном бэкенде) не тронута
        pg.click('a[data-p="memecoins"]')
        pg.evaluate("window.__world({ signedIn: false })")
        pg.wait_for_function("document.querySelector('#mcMsg').innerText.indexOf('Войдите в Twitch') >= 0")
        check(pg.locator("#mcList .row").count() == 0, "после выхода из Twitch остались строки")

        check(not errors, "ошибки страницы: %s" % errors)
        b.close()

    if bad:
        print("НЕ ПРОШЛО:")
        for t in bad:
            print(" -", t)
        raise SystemExit(1)
    print("Вкладка «Мемкоины»: все проверки прошли.")


if __name__ == "__main__":
    main()
