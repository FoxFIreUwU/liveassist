"""Проверка виджета «Цель донатов» в настоящем браузере (Chromium через Playwright).

Рисует все готовые стили на тёмном и светлом фоне, а также крайние случаи: цель достигнута, цели нет, сбор выше 100%,
пустая полоса, длинное название, свой шаблон суммы, полоски и метки. Проверяет по DOM то, что видно глазами: ширина
заполнения, тексты, сегменты, дуга кольца, «достигнута», скрытие по времени, вспышка при росте, а текст из чужих
данных не превращается в разметку. Скриншот кладёт в tests/out/goal.png.

Запуск (нужны python3 и playwright с Chromium):   python3 tests/browser-goal.py
В обычной работе программы этот файл не участвует — это только проверка при разработке."""
import pathlib
import sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
JS = ROOT / "frontend" / "js"
OUT = ROOT / "tests" / "out"
OUT.mkdir(exist_ok=True)

HTML = """<!doctype html><meta charset="utf-8"><body style="margin:0;background:#2b2f3a;font-family:sans-serif">
<div id="grid" style="display:grid;grid-template-columns:repeat(2,640px);gap:10px;padding:10px"></div>
</body>"""


def main():
    problems = []

    def check(ok, text):
        if not ok:
            problems.append(text)

    with sync_playwright() as p:
        b = p.chromium.launch()
        pg = b.new_page(viewport={"width": 1320, "height": 1900})
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
        pg.set_content(HTML)
        pg.add_script_tag(path=str(JS / "wstyle.js"))
        pg.add_script_tag(path=str(JS / "wfx.js"))
        pg.add_script_tag(path=str(JS / "wgoal.js"))

        pg.evaluate(
            """() => {
          const G = SAW.goal, grid = document.getElementById('grid');
          window.W = {}; window.H = {};
          function cell(id, label, vals, goal, bg, h) {
            const wrap = document.createElement('div');
            wrap.style.cssText = 'position:relative;width:640px;height:' + (h||150) + 'px;background:' + (bg||'transparent') + ';outline:1px dashed #667';
            const cap = document.createElement('div');
            cap.style.cssText = 'position:absolute;right:4px;top:2px;font:11px sans-serif;color:#9aa;z-index:2';
            cap.textContent = label; wrap.appendChild(cap);
            const host = document.createElement('div'); host.style.cssText = 'position:absolute;inset:0'; wrap.appendChild(host);
            grid.appendChild(wrap);
            const api = G.create(host, vals, {mode:'obs'}); api.setGoal(goal); window.W[id] = api; window.H[id] = host;
            return api;
          }
          const base = G.demo();
          G.presets.forEach((pr, i) => cell('p'+i, pr.name, pr.values, base, i%2 ? '#e8e2d4' : '#1b1d24', pr.values.kind === 'ring' ? 170 : 150));
          const dn = Object.assign({}, base, {currentAmount:20000, isCompleted:true});
          cell('done', 'достигнута (классика)', G.presets[0].values, dn, '#1b1d24');
          cell('done-ring', 'достигнута (кольцо)', G.presets[6].values, dn, '#1b1d24', 170);
          cell('done-seg', 'достигнута (сегменты)', G.presets[5].values, dn, '#1b1d24');
          cell('none-show', 'цели нет + показать надпись', {noGoal:'show'}, null, '#1b1d24');
          cell('none-hide', 'цели нет + скрыть (пусто)', {noGoal:'hide'}, null, '#1b1d24');
          cell('over', 'собрано 150% (процент выше 100)', G.presets[0].values, Object.assign({}, base, {currentAmount:30000, isCompleted:true}), '#1b1d24');
          cell('over2', 'то же, потолок 100%', Object.assign({}, G.presets[0].values, {overflow:false}), Object.assign({}, base, {currentAmount:30000, isCompleted:true}), '#1b1d24');
          cell('zero', 'пусто (0%)', G.presets[1].values, Object.assign({}, base, {currentAmount:0}), '#1b1d24');
          cell('zero-ring', 'пусто (кольцо)', G.presets[6].values, Object.assign({}, base, {currentAmount:0}), '#1b1d24', 170);
          cell('long', 'длинное название, обрезается', Object.assign({}, G.presets[0].values, {maxW:420}),
               Object.assign({}, base, {name:'Очень длинное название цели сбора, которое никак не помещается в эту карточку целиком'}), '#1b1d24');
          cell('wrap', 'то же, переносится', Object.assign({}, G.presets[0].values, {maxW:420, nWrap:true}),
               Object.assign({}, base, {name:'Очень длинное название цели сбора, которое никак не помещается в эту карточку целиком'}), '#1b1d24', 190);
          cell('tpl', 'свой шаблон + сокращение + метки', Object.assign({}, G.presets[0].values, {amtMode:'custom', tpl:'{cur} из {goal} · {pct} · осталось {left}', compact:true, tk:3}), base, '#1b1d24');
          cell('stack', 'столбиком по центру', Object.assign({}, G.presets[2].values, {tAlign:'center'}), base, '#1b1d24');
          cell('xss', 'чужой текст не становится разметкой', G.presets[0].values, {name:'<img src=x onerror=window.PWNED=1><b>X</b>', currentAmount:5, goalAmount:10}, '#1b1d24');
          cell('scale', 'масштаб 150%', Object.assign({}, G.presets[0].values, {scale:150}), base, '#1b1d24', 190);
          cell('segs-sm', 'сегменты: 5 шт., без процента', Object.assign({}, G.presets[5].values, {sgN:5, showPct:false}), base, '#1b1d24');
          cell('bare', 'только полоса (без текста)', Object.assign({}, G.presets[0].values, {showName:false, showAmt:false, showPct:false}), base, '#1b1d24');
          cell('noshape', 'без полосы: только текст', Object.assign({}, G.presets[0].values, {showBar:false}), base, '#1b1d24');
          cell('grad-ring-ccw', 'кольцо: против часовой, снизу, прямые концы', Object.assign({}, G.presets[6].values, {rDir:'ccw', rStart:'bottom', rCap:'flat'}), base, '#1b1d24', 170);
        }"""
        )
        pg.wait_for_timeout(1200)  # заполнение растёт CSS-переходом

        # ——— проверки по DOM ———
        r = pg.evaluate(
            """() => {
          const out = {};
          const q = (id, s) => W[id] && H[id].querySelector(s);
          const wd = (id, s) => { const e = q(id, s); return e ? e.getBoundingClientRect().width : -1; };
          // классика: ширина заполнения ≈ 62,25% подложки
          out.fillRatio = wd('p0', '.sag-fill') / wd('p0', '.sag-bar');
          out.p0 = { name: q('p0', '.sag-name').textContent, amt: q('p0', '.sag-amt').textContent, pct: q('p0', '.sag-pct').textContent,
                     off: H.p0.firstChild.classList.contains('off'), done: H.p0.firstChild.classList.contains('done') };
          // достигнута
          out.done = { cls: H.done.firstChild.className, doneVisible: getComputedStyle(q('done', '.sag-done')).display, text: q('done', '.sag-done').textContent,
                       fill: wd('done', '.sag-fill') / wd('done', '.sag-bar'), bg: getComputedStyle(q('done', '.sag-fill')).backgroundColor };
          out.doneNotShownWhenOpen = getComputedStyle(q('p0', '.sag-done')).display;
          // кольцо: дуга и значение в центре
          const arc = q('p6', '.sag-arc'), len = parseFloat(arc.style.strokeDasharray), circ = parseFloat(arc.style.strokeDasharray.split(' ')[1]);
          out.ring = { ratio: len / circ, pct: q('p6', '.sag-pct').textContent, centred: !!q('p6', '.sag-in .sag-pct'), arcOpacity: arc.style.opacity };
          out.ringZero = q('zero-ring', '.sag-arc').style.opacity;
          out.ringDoneStroke = getComputedStyle(q('done-ring', '.sag-arc')).stroke;
          // сегменты: 62% из 12 → 7 целых + часть
          const segs = [...H.p5.querySelectorAll('.sag-seg i')].map((i) => i.getBoundingClientRect().width / i.parentNode.getBoundingClientRect().width);
          out.segs = { n: segs.length, full: segs.filter((x) => x > 0.99).length, empty: segs.filter((x) => x < 0.01).length, partial: segs.filter((x) => x > 0.01 && x < 0.99).length };
          // цели нет
          out.noneShow = { text: q('none-show', '.sag-name').textContent, off: H['none-show'].firstChild.classList.contains('off') };
          out.noneHide = { off: H['none-hide'].firstChild.classList.contains('off'), opacity: getComputedStyle(q('none-hide', '.sag-card')).opacity };
          // выше 100%
          out.over = q('over', '.sag-pct').textContent; out.over2 = q('over2', '.sag-pct').textContent;
          out.overFill = wd('over', '.sag-fill') / wd('over', '.sag-bar');
          out.zeroFill = wd('zero', '.sag-fill');
          // длинное название: обрезано, не вылезает из карточки
          const nm = q('long', '.sag-name'), card = q('long', '.sag-card');
          out.longClipped = nm.scrollWidth > nm.clientWidth; out.longInside = nm.getBoundingClientRect().right <= card.getBoundingClientRect().right + 0.5;
          const nm2 = q('wrap', '.sag-name'); out.wrapHeight = nm2.getBoundingClientRect().height;
          out.tpl = q('tpl', '.sag-amt').textContent; out.ticks = H.tpl.querySelectorAll('.sag-tk').length;
          out.xss = { pwned: !!window.PWNED, imgs: H.xss.querySelectorAll('img').length, bolds: H.xss.querySelectorAll('b').length, text: q('xss', '.sag-name').textContent };
          out.bare = { name: !!q('bare', '.sag-name'), amt: !!q('bare', '.sag-amt'), pct: !!q('bare', '.sag-pct'), bar: !!q('bare', '.sag-bar') };
          out.noshape = { bar: !!q('noshape', '.sag-bar'), name: !!q('noshape', '.sag-name') };
          out.segsSm = { n: H['segs-sm'].querySelectorAll('.sag-seg').length, pct: !!q('segs-sm', '.sag-pct') };
          // ничего не выходит за карточку по высоте у каждого готового стиля (слой 150 / 170 px)
          out.overflowY = SAW.goal.presets.map((pr, i) => { const h = H['p'+i], c = h.querySelector('.sag-card').getBoundingClientRect(), hr = h.getBoundingClientRect(); return [pr.id, Math.round(c.height), Math.round(hr.height), c.height <= hr.height + 0.5]; });
          return out;
        }"""
        )
        check(abs(r["fillRatio"] - 0.6225) < 0.01, f"ширина заполнения не 62%: {r['fillRatio']}")
        check(r["p0"]["name"] == "Новый микрофон", f"название: {r['p0']}")
        check(r["p0"]["amt"].replace("\u00a0", " ") == "12 450 / 20 000 ₽", f"суммы: {r['p0']['amt']!r}")
        check(r["p0"]["pct"] == "62%", f"процент: {r['p0']['pct']}")
        check(not r["p0"]["off"] and not r["p0"]["done"], "обычная цель показана как «спрятана» или «достигнута»")
        check(r["done"]["doneVisible"] != "none" and r["done"]["text"] == "Цель достигнута!", f"надпись «достигнута»: {r['done']}")
        check(abs(r["done"]["fill"] - 1) < 0.01, f"достигнутая цель не заполнена: {r['done']['fill']}")
        check(r["done"]["bg"] == "rgb(34, 197, 94)", f"заполнение не перекрашено в цвет успеха: {r['done']['bg']}")
        check(r["doneNotShownWhenOpen"] == "none", "надпись «достигнута» видна у обычной цели")
        check(abs(r["ring"]["ratio"] - 0.6225) < 0.01 and r["ring"]["centred"] and r["ring"]["pct"] == "62%", f"кольцо: {r['ring']}")
        check(r["ringZero"] == "0", "пустое кольцо рисует точку")
        check("34, 197, 94" in r["ringDoneStroke"], f"дуга достигнутого кольца не перекрашена: {r['ringDoneStroke']}")
        check(r["segs"]["n"] == 12 and r["segs"]["full"] == 7 and r["segs"]["partial"] == 1 and r["segs"]["empty"] == 4, f"сегменты: {r['segs']}")
        check(r["noneShow"]["text"] == "Цель не задана" and not r["noneShow"]["off"], f"«цели нет» + показать: {r['noneShow']}")
        check(r["noneHide"]["off"] and r["noneHide"]["opacity"] == "0", f"«цели нет» + скрыть: {r['noneHide']}")
        check(r["over"] == "150%" and r["over2"] == "100%", f"выше 100%: {r['over']} / {r['over2']}")
        check(abs(r["overFill"] - 1) < 0.01, f"заполнение вышло за край: {r['overFill']}")
        check(r["zeroFill"] < 1, f"пустая полоса не пуста: {r['zeroFill']}")
        check(r["longClipped"] and r["longInside"], f"длинное название: {r['longClipped']} {r['longInside']}")
        check(r["wrapHeight"] > 30, f"перенос названия не сработал: {r['wrapHeight']}")
        check(r["tpl"].replace("\u00a0", " ") == "12,5к ₽ из 20к ₽ · 62% · осталось 7,6к ₽", f"шаблон: {r['tpl']!r}")
        check(r["ticks"] == 3, f"меток на полосе {r['ticks']}")
        check(not r["xss"]["pwned"] and r["xss"]["imgs"] == 0 and r["xss"]["bolds"] == 0, f"чужой текст стал разметкой: {r['xss']}")
        check("<" not in r["xss"]["text"], f"в тексте остались угловые скобки: {r['xss']['text']!r}")
        check(not r["bare"]["name"] and not r["bare"]["amt"] and not r["bare"]["pct"] and r["bare"]["bar"], f"«только полоса»: {r['bare']}")
        check(not r["noshape"]["bar"] and r["noshape"]["name"], f"«без полосы»: {r['noshape']}")
        check(r["segsSm"]["n"] == 5 and not r["segsSm"]["pct"], f"сегменты 5 шт.: {r['segsSm']}")
        for pid, ch, hh, ok in r["overflowY"]:
            check(ok, f"стиль «{pid}» выше слоя: карточка {ch} px, слой {hh} px")

        # ——— вспышка при росте, достижение цели, скрытие по времени, очистка ———
        r2 = pg.evaluate(
            """async () => {
          const out = {}, wait = (ms) => new Promise((r) => setTimeout(r, ms));
          const G = SAW.goal, host = document.createElement('div');
          host.style.cssText = 'position:absolute;left:0;top:1500px;width:640px;height:120px'; document.body.appendChild(host);
          const api = G.create(host, { onDone: 'celebrate', bump: true }, { mode: 'obs' });
          const root = api.root;
          api.setGoal({ name: 'A', currentAmount: 100, goalAmount: 1000 });
          await wait(80);
          out.firstBump = root.classList.contains('bump');
          api.setGoal({ name: 'A', currentAmount: 300, goalAmount: 1000 });
          out.bump = root.classList.contains('bump');
          api.setGoal({ name: 'A', currentAmount: 300, goalAmount: 1000 });
          api.setGoal({ name: 'A', currentAmount: 1000, goalAmount: 1000, isCompleted: true });
          out.cele = root.classList.contains('cele'); out.done = root.classList.contains('done');
          // повторное сообщение о той же цели не запускает праздник заново
          root.classList.remove('cele');
          api.setGoal({ name: 'A', currentAmount: 1000, goalAmount: 1000, isCompleted: true });
          out.celeAgain = root.classList.contains('cele');
          // цель удалили
          api.setGoal(null); await wait(50);
          out.afterClear = { off: root.classList.contains('off'), done: root.classList.contains('done') };
          // «скрыть через 1 секунду после достижения»
          api.update({ onDone: 'hide', doneSec: 1, noGoal: 'hide' }, { mode: 'obs' });
          api.setGoal({ name: 'B', currentAmount: 10, goalAmount: 10, isCompleted: true });
          await wait(150); out.hideEarly = root.classList.contains('off');
          await wait(1200); out.hideLate = root.classList.contains('off');
          // новая цель после этого снова видна
          api.setGoal({ name: 'C', currentAmount: 1, goalAmount: 10 }); await wait(60);
          out.newGoalShown = !root.classList.contains('off');
          // смена настроек на лету не теряет цель
          api.update({ kind: 'ring' }, { mode: 'obs' });
          out.ringAfterUpdate = !!host.querySelector('.sag-arc') && host.querySelector('.sag-name').textContent;
          api.destroy(); out.destroyed = !host.querySelector('.sagoal');
          // мусор вместо цели не ломает виджет
          const a2 = G.create(host, {}, { mode: 'obs' });
          [undefined, 5, 'x', [], { goalAmount: 'мусор' }, { goalAmount: 10, currentAmount: 'a' }].forEach((x) => a2.setGoal(x));
          out.junkOk = true; a2.destroy();
          return out;
        }"""
        )
        check(not r2["firstBump"], "вспышка при первом получении цели")
        check(r2["bump"], "нет вспышки при росте суммы")
        check(r2["cele"] and r2["done"], f"достижение цели: {r2['cele']} {r2['done']}")
        check(not r2["celeAgain"], "праздник запускается заново без причины")
        check(r2["afterClear"]["off"] and not r2["afterClear"]["done"], f"после удаления цели: {r2['afterClear']}")
        check(not r2["hideEarly"] and r2["hideLate"], f"скрытие через время: рано={r2['hideEarly']} позже={r2['hideLate']}")
        check(r2["newGoalShown"], "после новой цели виджет остался скрытым")
        check(r2["ringAfterUpdate"] == "C", f"смена вида потеряла цель: {r2['ringAfterUpdate']}")
        check(r2["destroyed"], "destroy не убрал виджет")

        pg.screenshot(path=str(OUT / "goal.png"), full_page=True, clip={"x": 0, "y": 0, "width": 1320, "height": 1480})
        # Узкий виджет: сумма «12 450 / 20 000 ₽» не должна вылезать за край карточки (раньше сжималась вместе с названием)
        for width, preset in [(150, 0), (120, 0), (200, 1), (260, 6)]:
            r = pg.evaluate("""([w, i]) => {
              const G = SAW.goal, host = document.createElement('div');
              host.style.cssText = 'position:absolute;left:0;top:0;width:' + w + 'px;height:80px';
              document.body.appendChild(host);
              const api = G.create(host, G.presets[i].values, {mode:'obs'});
              api.setGoal({name:'Новый сбор', currentAmount:12450, goalAmount:20000});
              const c = host.querySelector('.sag-card').getBoundingClientRect(), a = host.querySelector('.sag-amt');
              const ar = a.getBoundingClientRect(); host.remove();
              return { card: c.right, amt: ar.right, txt: a.textContent };
            }""", [width, preset])
            check(r["amt"] <= r["card"] + 1, f"сумма вылезла за карточку: ширина {width}, стиль {preset}: {r}")
            check("12" in r["txt"] and "20" in r["txt"], f"в тексте суммы потеряны цифры: {r}")
        check(not errors, f"ошибки в консоли: {errors}")
        b.close()

    if problems:
        print("ПРОБЛЕМЫ:")
        for t in problems:
            print(" -", t)
        sys.exit(1)
    print("Браузерная проверка цели пройдена. Скриншот: tests/out/goal.png")


if __name__ == "__main__":
    main()
