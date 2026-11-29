"""Проверка вкладки «VR-виджет» в настоящем браузере (Chromium через Playwright): Rust подменён заглушкой, которая ведёт себя
как vrwidget.rs (состояния, события vr-status / vr-log). Проверяется: вкладка открывается; кнопки включены и выключены по состоянию;
«Запустить» → «Работает»; «Крашнуть процесс» → «Остановлен»; упавший процесс показывает причину; настройки уходят в Rust;
текст из журнала не превращается в HTML. Скриншот: tests/out/vr-tab.png.
Запуск:   python3 tests/browser-vr.py     Не проверяется: настоящий процесс Python, SteamVR, Tauri."""
import functools, http.server, pathlib, sys, threading
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "tests" / "out"
OUT.mkdir(exist_ok=True)

STUB = """
window.__h = {}; window.__calls = [];
var S = {state:'stopped',pid:null,startedMs:null,message:'',installing:false,scriptFound:true,log:[],
  settings:{python:'',place:'saved',gpu:true,demo:false,autostart:false,autoRestart:true,debug:false}};
function emit(n,p){(window.__h[n]||[]).forEach(function(cb){cb({payload:p})})}
window.__emit = emit; window.__S = S;
window.__TAURI__ = {
  tauri: { invoke: function (cmd, a) {
    window.__calls.push([cmd, a]);
    if (cmd==='vr_get') return Promise.resolve(JSON.parse(JSON.stringify(S)));
    if (cmd==='vr_start'){S.state='running';S.pid=4242;S.startedMs=Date.now();S.message='Работает.';emit('vr-status',JSON.parse(JSON.stringify(S)));return Promise.resolve();}
    if (cmd==='vr_kill'){S.state='stopped';S.pid=null;S.message='Процесс завершён принудительно.';emit('vr-status',JSON.parse(JSON.stringify(S)));return Promise.resolve();}
    if (cmd==='vr_settings_set'){S.settings=a.settings;return Promise.resolve(JSON.parse(JSON.stringify(S)));}
    if (cmd==='vr_check') return Promise.resolve({python:'3.12.1',missing:['openvr'],optionalMissing:['glfw']});
    return Promise.reject('stub:' + cmd);
  } },
  event: { listen: function (n, cb) { (window.__h[n] = window.__h[n] || []).push(cb); return Promise.resolve(function () {}); } },
  clipboard: { writeText: function () { return Promise.resolve(); } }
};
"""

class _Q(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(_Q, directory=str(ROOT)))
threading.Thread(target=srv.serve_forever, daemon=True).start()
URL = "http://127.0.0.1:%d/frontend/index.html" % srv.server_address[1]

bad = []
def check(c, t):
    print("  ✓" if c else "  ✗", t)
    if not c: bad.append(t)

with sync_playwright() as p:
    b = p.chromium.launch(); pg = b.new_page(viewport={"width": 1280, "height": 900})
    errs = []; pg.on("pageerror", lambda e: errs.append(str(e)))
    pg.add_init_script("try{localStorage.setItem('liveassist.showSplash','false')}catch(e){}"); pg.add_init_script(STUB); pg.goto(URL); pg.wait_for_timeout(700)
    pg.click('#nav a[data-p="vr"]'); pg.wait_for_timeout(300)
    check(pg.is_visible("#vr"), "вкладка открывается")
    check("openvr" in pg.inner_text("#vrEnv"), "проверка показывает, чего не хватает (openvr)")
    check(pg.is_enabled("#vrStart") and pg.is_disabled("#vrStop") and pg.is_disabled("#vrKill"), "в покое включён только «Запустить»")
    pg.click("#vrStart"); pg.wait_for_timeout(200)
    check(pg.inner_text("#vrState") == "Работает", "после запуска — «Работает»")
    check(pg.is_disabled("#vrStart") and pg.is_enabled("#vrStop") and pg.is_enabled("#vrKill"), "в работе включены «Остановить» и «Крашнуть»")
    check("4242" in pg.inner_text("#vrInfo"), "виден номер процесса")
    pg.evaluate("window.__emit('vr-log','<img src=x onerror=window.__xss=1> строка')"); pg.wait_for_timeout(100)
    check(pg.evaluate("!window.__xss") and pg.query_selector("#vrLog img") is None, "текст журнала не становится HTML")
    pg.screenshot(path=str(OUT / "vr-tab.png"))
    pg.click("#vrKill"); pg.wait_for_timeout(200)
    check(pg.inner_text("#vrState") == "Остановлен" and pg.is_enabled("#vrStart"), "«Крашнуть процесс» → остановлен, можно запустить снова")
    pg.evaluate("window.__S.state='crashed';window.__S.message='Процесс виджета упал (код 1).';window.__emit('vr-status',window.__S)"); pg.wait_for_timeout(100)
    check(pg.get_attribute("#vrPill", "data-s") == "crashed" and "упал" in pg.inner_text("#vrMsg") and pg.is_enabled("#vrStart"), "упавший процесс: причина видна, «Запустить» доступен")
    pg.check("#vrDemo"); pg.select_option("#vrPlace", "head"); pg.wait_for_timeout(100)
    last = pg.evaluate("window.__calls.filter(c=>c[0]==='vr_settings_set').pop()[1].settings")
    check(last["demo"] is True and last["place"] == "head", "настройки уходят в Rust")
    check(not errs, "ошибок JS нет " + str(errs))
    b.close()
print("\nПРОБЛЕМЫ:" if bad else "\nВсё в порядке."); sys.exit(1 if bad else 0)
