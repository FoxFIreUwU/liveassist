"""Проверка нижней строки состояния: «Подключения 4/4» и список проблем (Chromium через Playwright).

Подставляем маленький «бэкенд» (window.__TAURI__) и шлём connections-changed, как это делает Rust.
Проверяем: все четыре подключения ok; одна ошибка; несколько проблем списком; проверка; сбой загрузки.
Запуск: python tests/browser-status.py   (нужны python3 и playwright с Chromium)
Это только проверка при разработке: в обычной работе программы файл не участвует."""
import pathlib
import sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent

FAKE = r"""
window.__calls = [];
window.__listeners = {};
var STATES = { twitch: 'ok', youtube: 'ok', donations: 'ok', memealerts: 'ok' };
var rev = 0;
function st(s) { return { state: s, message: s === 'error' ? 'Не удалось подключиться.' : null, detail: s === 'ok' ? 'подключено' : null }; }
function conn() {
  rev++;
  return { rev: rev,
    twitch: { channel: 'mint_fox', status: st(STATES.twitch) },
    youtube: { channel: 'fox', mode: 'nokey', hasKey: false, keyHint: null, status: st(STATES.youtube) },
    donations: { service: 'DonateX', hasToken: true, tokenHint: '••••1234', status: st(STATES.donations) },
    memealerts: { service: 'MemeAlerts', hasToken: true, tokenHint: '••••5678', hasStreamerId: true, streamerIdHint: '••••9999',
      note: 'Неофициальный способ', status: st(STATES.memealerts), login: { state: 'idle', message: null, detail: null }, reauth: false },
    twitchAuth: { state: 'in', login: 'fox', userCode: null, expiresAt: null, message: null },
    twitchPoints: { state: 'off', message: null }, twitchFollows: { state: 'off', message: null } };
}
window.__TAURI__ = { tauri: { invoke: function (cmd, args) {
  window.__calls.push(cmd);
  if (cmd === 'connections_get') return window.__failGet ? Promise.reject('нет связи') : Promise.resolve(conn());
  if (cmd === 'get_server_info') return Promise.resolve({ status: 'ok', address: '127.0.0.1:47800', message: null, portChanged: false });
  return Promise.reject('нет такой команды в проверке: ' + cmd);
} }, event: { listen: function (name, cb) { (window.__listeners[name] = window.__listeners[name] || []).push(cb); return Promise.resolve(function () {}); } } };
window.__set = function (o) {
  Object.keys(o).forEach(function (k) { STATES[k] = o[k]; });
  var p = conn();
  (window.__listeners['connections-changed'] || []).forEach(function (cb) { cb({ payload: p }); });
};
"""


def main():
    bad = []

    def check(ok, text):
        if not ok:
            bad.append(text)

    def status(pg):
        return pg.evaluate("""() => {
          const el = document.getElementById('stConn');
          return { text: (el || {}).textContent.trim(), dot: ((el || {}).querySelector ? el.querySelector('.dot').className : ''),
                   title: (el || {}).title || '', aria: (el || {}).getAttribute ? el.getAttribute('aria-label') : '' };
        }""")

    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1400, "height": 900})
        errs = []
        pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.add_init_script(FAKE)
        pg.goto((ROOT / "frontend" / "index.html").as_uri())
        pg.wait_for_function("document.getElementById('stConn')")
        pg.wait_for_function("document.getElementById('stConn').textContent.indexOf('Подключения 4/4') >= 0")
        s = status(pg)
        check(s["text"] == "Подключения 4/4", "все ok: %r" % s["text"])
        check("dot ok" in s["dot"], "все ok: точка %r" % s["dot"])

        pg.evaluate("window.__set({ twitch: 'error' })")
        pg.wait_for_function("document.getElementById('stConn').textContent.indexOf('Twitch: ошибка') >= 0")
        s = status(pg)
        check(s["text"] == "Twitch: ошибка", "одна ошибка: %r" % s["text"])
        check("dot off" in s["dot"], "одна ошибка: точка %r" % s["dot"])
        check(s["title"] == s["text"] and s["aria"] == s["text"], "подсказка/aria не совпадают: %r" % s)

        pg.evaluate("window.__set({ twitch: 'error', youtube: 'off' })")
        pg.wait_for_function("document.getElementById('stConn').textContent.indexOf('YouTube: не подключено') >= 0")
        s = status(pg)
        check(s["text"] == "Twitch: ошибка, YouTube: не подключено", "две проблемы: %r" % s["text"])

        pg.evaluate("window.__set({ twitch: 'off', youtube: 'off', donations: 'off', memealerts: 'off' })")
        pg.wait_for_function("document.getElementById('stConn').textContent.indexOf('MemeAlerts: не подключено') >= 0")
        s = status(pg)
        check(s["text"] == "Twitch: не подключено, YouTube: не подключено, Донаты: не подключено, MemeAlerts: не подключено",
              "все off: %r" % s["text"])

        pg.evaluate("window.__set({ twitch: 'ok', youtube: 'checking', donations: 'ok', memealerts: 'ok' })")
        pg.wait_for_function("document.getElementById('stConn').textContent.indexOf('проверка') >= 0")
        s = status(pg)
        check(s["text"] == "Подключения: проверка…", "проверка: %r" % s["text"])
        check(s["dot"] == "dot", "проверка: точка %r" % s["dot"])

        # Сбой connections_get: состояние не пришло → «Подключения: ошибка», а не вечная «проверка».
        pg2 = b.new_page(viewport={"width": 1400, "height": 900})
        errs2 = []
        pg2.on("pageerror", lambda e: errs2.append(str(e)))
        pg2.add_init_script("window.__failGet = true")
        pg2.add_init_script(FAKE)
        pg2.goto((ROOT / "frontend" / "index.html").as_uri())
        pg2.wait_for_function("document.getElementById('stConn').textContent.indexOf('Подключения: ошибка') >= 0")
        s2 = status(pg2)
        check("dot off" in s2["dot"], "сбой загрузки: точка %r" % s2["dot"])
        b.close()

    if errs: bad.append("ошибки страницы: %s" % errs[:3])
    if bad:
        print("ПРОБЛЕМЫ:"); [print(" -", x) for x in bad]; sys.exit(1)
    print("Проверка строки состояния пройдена.")


main()
