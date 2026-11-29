"""Проверка карточки «MemeAlerts» в «Подключениях» (Chromium через Playwright).

Вместо Rust подставляется маленький «бэкенд» (window.__TAURI__). Проверяется то, что видно глазами: пометка о неофициальном
способе, кнопки входа («Войти через MemeAlerts» и запасной ручной ввод), форма с двумя полями, токен и ID не остаются в окне после отправки (поля очищаются, показывается только маска),
пустое поле = «оставить сохранённое», ошибка Rust показывается по-русски, «Отключить» убирает сохранённое, «Подключено N из 7».
Вход через сайт: окно показывает ход входа (ожидание, «нужен ID», «вставьте вручную» с инструкцией, «Войти заново» при отклонённом токене),
в Rust уходят только команды без токена и ID. Само окно входа и скрипт в нём здесь не участвуют (их проверяет tests/ma-login.test.js).
Запуск: python3 tests/browser-memealerts.py   (нужны python3 и playwright с Chromium)
Это только проверка при разработке: в обычной работе программы файл не участвует.
Живой MemeAlerts не проверяется: подставной бэкенд отвечает так, как мы ожидаем.
"""
import pathlib
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
NOTE = "Неофициальный способ, официального пока нет; MemeAlerts может изменить его без предупреждения."

FAKE = r"""
window.__calls = [];
window.__fail = null;       // текст отказа для memealerts_connect
window.__listeners = {};
var NOTE = 'Неофициальный способ, официального пока нет; MemeAlerts может изменить его без предупреждения.';
var rev = 0, saved = { token: null, id: null }, status = { state: 'off', message: null, detail: null };
var IDLE = { state: 'idle', message: null, detail: null }, login = IDLE, reauth = false;
function mask(s) { return s ? '••••' + s.slice(-4) : null; }
function ma() { return { service: 'MemeAlerts', hasToken: !!saved.token, tokenHint: mask(saved.token), hasStreamerId: !!saved.id,
  streamerIdHint: mask(saved.id), note: NOTE, status: status, login: login, reauth: reauth }; }
function conn() { rev++; var off = { state: 'off', message: null, detail: null };
  return { rev: rev, twitch: { channel: null, status: off }, youtube: { channel: null, mode: 'nokey', hasKey: false, keyHint: null, status: off },
    donations: { service: 'DonateX', hasToken: false, tokenHint: null, status: off }, memealerts: ma(),
    twitchAuth: { state: 'out', login: null, userCode: null, expiresAt: null, message: null }, twitchPoints: { state: 'off', message: null } }; }
window.__TAURI__ = { tauri: { invoke: function (cmd, args) {
  window.__calls.push({ cmd: cmd, args: JSON.parse(JSON.stringify(args || {})) });
  if (cmd === 'connections_get') return Promise.resolve(conn());
  if (cmd === 'twitch_rewards_list') return Promise.resolve({ rewards: [], note: null });
  if (cmd === 'twitch_redemptions_recent') return Promise.resolve([]);
  if (cmd === 'draft_get') return Promise.resolve({ items: [], count: 0, creates: 0, updates: 0, deletes: 0, rewardsLoaded: false, note: null });
  if (cmd === 'template_list') return Promise.resolve({ templates: [] });
  if (cmd === 'memealerts_connect') {
    if (window.__fail) return Promise.reject(window.__fail);
    if (args.token) saved.token = args.token;
    if (args.streamerId) saved.id = args.streamerId;
    status = { state: 'ok', message: null, detail: 'токен принят; ID стримера не проверялся' };
    login = IDLE; reauth = false;
    return Promise.resolve(conn());
  }
  if (cmd === 'memealerts_login_start') { login = { state: 'waiting', message: 'Окно входа открыто. Войдите в MemeAlerts как обычно: токен программа заберёт сама.', detail: null }; return Promise.resolve(conn()); }
  if (cmd === 'memealerts_login_cancel') { login = IDLE; return Promise.resolve(conn()); }
  if (cmd === 'memealerts_disconnect') { saved = { token: null, id: null }; status = { state: 'off', message: null, detail: null }; return Promise.resolve(conn()); }
  if (cmd === 'memealerts_status') return Promise.resolve(ma());
  return Promise.reject('нет такой команды в проверке: ' + cmd);
} }, event: { listen: function (name, cb) { (window.__listeners[name] = window.__listeners[name] || []).push(cb); return Promise.resolve(function () {}); } } };
// имитация события «connections-changed» от Rust с новым статусом MemeAlerts
window.__emit = function (st) { status = st; var p = conn(); (window.__listeners['connections-changed'] || []).forEach(function (cb) { cb({ payload: p }); }); };
// то же, но можно поменять ещё ход входа, флаг «Войти заново» и сохранённые значения
window.__set = function (o) {
  if (o.status) status = o.status;
  if ('login' in o) login = o.login;
  if ('reauth' in o) reauth = o.reauth;
  if (o.saved) saved = o.saved;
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
        pg.click('a[data-p="conn"]')
        pg.wait_for_selector("#cMa")

        def calls(name):
            return [c for c in pg.evaluate("window.__calls") if c["cmd"] == name]

        def btn(label):
            return pg.locator("#maBtns button", has_text=label)

        # --- начальное состояние
        pg.wait_for_function("document.querySelector('#maBtns button')")
        check(NOTE in pg.inner_text("#maNote"), "нет пометки о неофициальном способе: %r" % pg.inner_text("#maNote"))
        check("MemeAlerts" in pg.inner_text("#cMa h2"), "нет названия карточки")
        check(pg.is_hidden("#maForm"), "форма открыта до нажатия «Ввести вручную»")
        check(btn("Войти через MemeAlerts").count() == 1, "нет кнопки «Войти через MemeAlerts»")
        check(btn("Ввести вручную").count() == 1, "нет запасной кнопки «Ввести вручную»")
        check(btn("Подключить").count() == 0, "кнопка «Подключить» видна до открытия формы")
        check(pg.is_hidden("#maLogin") and pg.is_hidden("#maHelp"), "ход входа или инструкция видны, хотя вход не идёт")
        check("из 7" in pg.inner_text("#connCount"), "счётчик не «из 7»: %r" % pg.inner_text("#connCount"))
        check(pg.get_attribute("#maTok", "type") == "text" and "text-security" in (pg.get_attribute("#maTok", "style") or ""),
              "поле токена не скрывает символы")

        # --- форма и подключение (запасной способ)
        btn("Ввести вручную").click()
        check(pg.is_visible("#maForm"), "форма не открылась")
        pg.fill("#maTok", "SECRET-TOKEN-1234")
        pg.fill("#maId", "streamer-id-5678")
        btn("Подключить").click()
        pg.wait_for_function("document.querySelector('#maDot').classList.contains('ok')")
        sent = calls("memealerts_connect")
        check(len(sent) == 1 and sent[0]["args"] == {"token": "SECRET-TOKEN-1234", "streamerId": "streamer-id-5678"},
              "в Rust ушло не то: %r" % sent)
        check(pg.is_hidden("#maForm"), "форма осталась открытой после подключения")
        check(pg.input_value("#maTok") == "" and pg.input_value("#maId") == "", "токен или ID остались в полях")
        page_text = pg.inner_text("#cMa") + (pg.get_attribute("#maTok", "placeholder") or "") + (pg.get_attribute("#maId", "placeholder") or "")
        check("SECRET-TOKEN-1234" not in page_text and "streamer-id-5678" not in page_text, "токен или ID показаны целиком")
        check("••••1234" in pg.get_attribute("#maTok", "placeholder"), "в подсказке нет маски токена")
        check("••••5678" in pg.get_attribute("#maId", "placeholder"), "в подсказке нет маски ID")
        check("токен принят" in pg.inner_text("#maMsg"), "статус не показан: %r" % pg.inner_text("#maMsg"))
        check(NOTE in pg.inner_text("#maNote"), "пометка пропала после подключения")
        check("Подключено 1 из 7" in pg.inner_text("#connCount"), "счётчик: %r" % pg.inner_text("#connCount"))
        check(btn("Отключить").count() == 1 and btn("Подключить").count() == 0, "после подключения должны быть «Отключить», без «Подключить»")

        # --- Rust сообщил об ошибке: «Изменить» открывает форму; пустое поле = оставить сохранённое (в Rust уходит null)
        pg.evaluate("window.__emit({ state: 'error', message: 'MemeAlerts не принял токен.', detail: null })")
        pg.wait_for_function("document.querySelector('#maDot').classList.contains('off')")
        check("MemeAlerts не принял токен." in pg.inner_text("#maMsg"), "текст ошибки не показан: %r" % pg.inner_text("#maMsg"))
        pg.evaluate("window.__calls.length = 0")
        btn("Изменить").click()
        pg.fill("#maId", "new-id-0000")
        btn("Подключить").click()
        pg.wait_for_function("document.querySelector('#maDot').classList.contains('ok')")
        sent = calls("memealerts_connect")
        check(len(sent) == 1 and sent[0]["args"] == {"token": None, "streamerId": "new-id-0000"},
              "пустой токен должен уходить как null: %r" % sent)
        check("••••1234" in pg.get_attribute("#maTok", "placeholder"), "сохранённый токен пропал после смены ID")

        # --- идёт проверка: кнопок «Отключить» нет
        pg.evaluate("window.__emit({ state: 'checking', message: null, detail: null })")
        pg.wait_for_function("document.querySelector('#maBtns').children.length === 0")
        pg.evaluate("window.__emit({ state: 'ok', message: null, detail: 'токен принят; ID стримера не проверялся' })")
        pg.wait_for_function("document.querySelector('#maBtns').children.length > 0")

        # --- отключить
        btn("Отключить").click()
        pg.wait_for_function("!document.querySelector('#maDot').classList.contains('ok')")
        check(len(calls("memealerts_disconnect")) == 1, "«Отключить» не дошло до Rust")
        check(btn("Войти через MemeAlerts").count() == 1, "после отключения нет «Войти через MemeAlerts»")
        check("Подключено 0 из 7" in pg.inner_text("#connCount"), "счётчик после отключения: %r" % pg.inner_text("#connCount"))

        # --- ошибка от Rust показывается по-русски, форма остаётся открытой
        pg.evaluate("window.__fail = 'Токен выглядит неверно: в нём не должно быть пробелов, переносов строк и русских букв.'")
        btn("Ввести вручную").click()
        pg.fill("#maTok", "плохой токен")
        pg.fill("#maId", "abc")
        btn("Подключить").click()
        pg.wait_for_function("document.querySelector('#toast') && document.querySelector('#toast').innerText.indexOf('Токен выглядит неверно') >= 0")
        check(pg.is_visible("#maForm"), "после ошибки форма закрылась")

        # ============ «Войти через MemeAlerts» ============
        pg.evaluate("window.__fail = null")
        btn("Отмена").click()                      # закрыли форму после ошибки
        pg.wait_for_function("document.querySelector('#maForm').hidden")

        # --- нажали «Войти через MemeAlerts»: в Rust уходит команда БЕЗ данных, окно показывает ожидание
        pg.evaluate("window.__calls.length = 0")
        btn("Войти через MemeAlerts").click()
        pg.wait_for_function("!document.querySelector('#maLogin').hidden")
        st = calls("memealerts_login_start")
        check(len(st) == 1 and st[0]["args"] == {}, "вход должен запускаться командой без данных: %r" % st)
        check("Окно входа открыто" in pg.inner_text("#maLogin"), "нет текста ожидания: %r" % pg.inner_text("#maLogin"))
        check(btn("Отмена").count() == 1 and btn("Вставить вручную").count() == 1, "во время входа нет «Отмена» / «Вставить вручную»")
        check(btn("Войти через MemeAlerts").count() == 0, "во время входа можно нажать «Войти» второй раз")

        # --- «Вставить вручную» во время входа: окно входа закрывается (cancel), форма открывается
        btn("Вставить вручную").click()
        pg.wait_for_function("!document.querySelector('#maForm').hidden")
        check(len(calls("memealerts_login_cancel")) == 1, "«Вставить вручную» не закрыло окно входа")
        check(pg.is_hidden("#maLogin"), "после закрытия окна входа остался текст ожидания")
        btn("Отмена").click()
        pg.wait_for_function("document.querySelector('#maForm').hidden")

        # --- автоматически не вышло: сообщение + инструкция, форма ручного ввода открыта сама
        pg.evaluate("""window.__set({ login: { state: 'manual', message: 'Не удалось получить токен автоматически. Вставьте вручную',
          detail: 'Окно входа закрыто, а токен так и не найден.' } })""")
        pg.wait_for_function("!document.querySelector('#maLogin').hidden")
        check("Не удалось получить токен автоматически. Вставьте вручную" in pg.inner_text("#maLogin"), "нет сообщения: %r" % pg.inner_text("#maLogin"))
        check("так и не найден" in pg.inner_text("#maLogin"), "нет причины: %r" % pg.inner_text("#maLogin"))
        check(pg.is_visible("#maForm"), "форма ручного ввода не открылась сама")
        check(pg.is_hidden("#maHelp"), "инструкция показана до нажатия «Где это взять?»")
        btn("Где это взять?").click()
        pg.wait_for_function("!document.querySelector('#maHelp').hidden")
        help_text = pg.inner_text("#maHelp")
        for word in ["F12", "Network", "current", "Authorization", "Response", "id"]:
            check(word in help_text, "в инструкции нет слова %r" % word)
        btn("Где это взять?").click()
        pg.wait_for_function("document.querySelector('#maHelp').hidden")
        # ручной ввод после неудачи работает и сбрасывает сообщение
        pg.fill("#maTok", "MANUAL-TOKEN-0001")
        pg.fill("#maId", "manual-id-0002")
        btn("Подключить").click()
        pg.wait_for_function("document.querySelector('#maLogin').hidden")
        check(pg.is_hidden("#maForm"), "форма осталась после подключения")
        btn("Отключить").click()
        pg.wait_for_function("!document.querySelector('#maDot').classList.contains('ok')")

        # --- токен получен, ID не нашёлся: токен сохранён, просим вписать ID (токен заново не просим)
        pg.evaluate("""window.__set({ saved: { token: 'AUTOTOKEN-7777', id: null },
          status: { state: 'error', message: 'Токен сохранён. Впишите ID стримера и нажмите «Подключить».', detail: null },
          login: { state: 'needId', message: 'Токен получен и сохранён. ID стримера найти не удалось: впишите его вручную.', detail: null } })""")
        pg.wait_for_function("!document.querySelector('#maLogin').hidden")
        check("впишите его вручную" in pg.inner_text("#maLogin"), "нет просьбы вписать ID: %r" % pg.inner_text("#maLogin"))
        check(pg.is_visible("#maForm"), "форма для ID не открылась")
        check("••••7777" in pg.get_attribute("#maTok", "placeholder"), "нет маски сохранённого токена")
        check("AUTOTOKEN-7777" not in pg.inner_text("#cMa"), "токен показан целиком")
        pg.evaluate("window.__calls.length = 0")
        pg.fill("#maId", "typed-id-4321")
        btn("Подключить").click()
        pg.wait_for_function("document.querySelector('#maDot').classList.contains('ok')")
        sent = calls("memealerts_connect")
        check(len(sent) == 1 and sent[0]["args"] == {"token": None, "streamerId": "typed-id-4321"},
              "при вводе только ID токен должен уходить как null: %r" % sent)
        check(pg.is_hidden("#maLogin") and pg.is_hidden("#maForm"), "после ввода ID остались сообщение или форма")

        # --- токен не приняли (401/403): «Войти заново»; другая ошибка (сеть) — без «Войти заново»
        pg.evaluate("""window.__set({ status: { state: 'error', message: 'MemeAlerts не принял токен. Возьмите новый токен в аккаунте MemeAlerts и подключитесь заново.', detail: null }, reauth: true })""")
        pg.wait_for_function("document.querySelector('#maDot').classList.contains('off')")
        check(btn("Войти заново").count() == 1 and btn("Изменить").count() == 1 and btn("Отключить").count() == 1,
              "при отклонённом токене нужны «Войти заново», «Изменить», «Отключить»")
        pg.evaluate("window.__calls.length = 0")
        btn("Войти заново").click()
        pg.wait_for_function("!document.querySelector('#maLogin').hidden")
        check(len(calls("memealerts_login_start")) == 1, "«Войти заново» не запустило вход")
        btn("Отмена").click()
        pg.wait_for_function("document.querySelector('#maLogin').hidden")
        pg.evaluate("""window.__set({ status: { state: 'error', message: 'Нет связи с MemeAlerts.', detail: null }, reauth: false })""")
        pg.wait_for_function("document.querySelector('#maMsg').innerText.indexOf('Нет связи') >= 0")
        check(btn("Войти заново").count() == 0, "«Войти заново» показано при сетевой ошибке")
        check(btn("Изменить").count() == 1, "при сетевой ошибке нет «Изменить»")
        pg.evaluate("window.__set({ status: { state: 'ok', message: null, detail: 'токен принят; ID стримера не проверялся' } })")
        btn("Отключить").click()
        pg.wait_for_function("!document.querySelector('#maDot').classList.contains('ok')")

        # --- только одна главная кнопка на странице (правило markMain)
        pri = pg.eval_on_selector_all("#conn .card:not(#cRw) button.pri", "e=>e.length")
        check(pri <= 1, "на странице несколько главных кнопок: %d" % pri)

        # --- в разметку ничего не вставляется
        check(pg.locator("#cMa i:not(.dot)").count() == 0, "в карточке появились лишние теги")
        check(not errors, "ошибки страницы: %s" % errors)
        b.close()

    if bad:
        print("НЕ ПРОШЛО:")
        for t in bad:
            print(" -", t)
        raise SystemExit(1)
    print("Карточка MemeAlerts: все проверки прошли.")


if __name__ == "__main__":
    main()
