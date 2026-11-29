"""Проверка карточки «Награды за баллы канала»: черновик → подтверждение → отправка (Chromium через Playwright).

Вместо Rust подставляется маленький «бэкенд» (window.__TAURI__) со своим черновиком. Проверяется то, что видно глазами:
правки копятся в черновике и НЕ уходят на Twitch, панель «Изменений: N», окно подтверждения со списком и галочками,
снятая галочка не отправляется, ошибка одного пункта не ломает остальные (он остаётся в черновике), устаревший пункт
нельзя отметить, во время отправки кнопки не работают, чужие награды нельзя менять, текст награды выводится как текст.
Запуск: python3 tests/browser-rewards.py   (нужны python3 и playwright с Chromium)
Это только проверка при разработке: в обычной работе программы файл не участвует."""
import json
import pathlib
import sys
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent

FAKE = r"""
window.__calls = [];
window.__hold = false;      // true — draft_apply «зависает», пока тест не вызовет __finish()
window.__failKinds = [];    // виды пунктов, которые «Twitch не принял»
var rewards = [
  { id: 'rw-1', title: 'Мем 50', cost: 300, enabled: true, manageable: true, action: null },
  { id: 'rw-2', title: 'Чужая', cost: 100, enabled: true, manageable: false, action: null },
  { id: 'rw-3', title: 'Старая', cost: 200, enabled: true, manageable: true, action: null },
  { id: 'rw-4', title: '<i>тег</i>', cost: 10, enabled: true, manageable: true, action: null }
];
var draft = { items: [], next: 1 };
function find(id) { for (var i = 0; i < rewards.length; i++) if (rewards[i].id === id) return rewards[i]; return null; }
function dto(note) {
  var c = { create: 0, update: 0, delete: 0 };
  draft.items.forEach(function (i) { c[i.kind]++; });
  return { items: draft.items.map(function (i) { return { id: i.id, kind: i.kind, rewardId: i.rewardId || null, lines: i.lines, stale: i.stale || null }; }),
    count: draft.items.length, creates: c.create, updates: c.update, deletes: c.delete, rewardsLoaded: true, note: note || null };
}
function reply() { return { rewards: rewards.map(function (r) { return Object.assign({}, r); }), note: null }; }
function add(req) {
  if (req.kind === 'create') {
    draft.items.push({ id: draft.next++, kind: 'create', title: req.title, cost: req.cost, lines: ['Создать награду «' + req.title + '» за ' + req.cost + ' баллов'] });
  } else {
    var r = find(req.rewardId);
    if (!r) return Promise.reject('Такой награды нет в списке канала. Обновите список наград.');
    if (!r.manageable) return Promise.reject('Эта награда создана не в StreamAssist, поэтому Twitch не разрешает программе её менять или удалять.');
    draft.items = draft.items.filter(function (i) { return i.rewardId !== req.rewardId; });
    if (req.kind === 'delete') {
      draft.items.push({ id: draft.next++, kind: 'delete', rewardId: r.id, lines: ['Удалить награду «' + r.title + '»'] });
    } else {
      var lines = [];
      if (req.title !== undefined && req.title !== null) lines.push('Название: «' + r.title + '» → «' + req.title + '»');
      if (req.cost !== undefined && req.cost !== null) lines.push('Цена «' + r.title + '»: ' + r.cost + ' → ' + req.cost);
      if (req.enabled !== undefined && req.enabled !== null) lines.push('«' + r.title + '»: ' + (req.enabled ? 'включить' : 'выключить'));
      draft.items.push({ id: draft.next++, kind: 'update', rewardId: r.id, cost: req.cost, lines: lines });
    }
  }
  return Promise.resolve(dto());
}
function apply(ids) {
  var order = { delete: 0, update: 1, create: 2 };
  var picked = draft.items.filter(function (i) { return ids.indexOf(i.id) >= 0; })
    .sort(function (a, b) { return order[a.kind] - order[b.kind] || a.id - b.id; });
  var results = [];
  picked.forEach(function (i) {
    if (window.__failKinds.indexOf(i.kind) >= 0) {
      results.push({ id: i.id, ok: false, lines: i.lines, text: 'Twitch не принял изменение. Проверьте название и цену.' });
      return;
    }
    window.__applied.push(i.id);
    draft.items = draft.items.filter(function (x) { return x.id !== i.id; });
    if (i.kind === 'delete') rewards = rewards.filter(function (r) { return r.id !== i.rewardId; });
    if (i.kind === 'update' && i.cost) find(i.rewardId).cost = i.cost;
    if (i.kind === 'create') rewards.push({ id: 'new-' + i.id, title: i.title, cost: i.cost, enabled: true, manageable: true, action: null });
    results.push({ id: i.id, ok: true, lines: i.lines, text: 'Готово.' });
  });
  var sent = results.filter(function (r) { return r.ok; }).length;
  return { results: results, sent: sent, failed: results.length - sent, draft: dto(), rewards: reply() };
}
window.__applied = [];
window.__tplFail = null;    // текст отказа для template_use (имитация «такое название уже есть»)
var tpls = [{ id: 'builtin-memcoins', name: 'Мемкоины', builtin: true, items: [
  { title: 'Мемкоины 50', cost: 0, coins: 50 }, { title: 'Мемкоины 100', cost: 0, coins: 100 }, { title: 'Мемкоины 500', cost: 0, coins: 500 }] }];
var tplNext = 1;
function tplReply() { return { templates: JSON.parse(JSON.stringify(tpls)) }; }
window.__TAURI__ = { tauri: { invoke: function (cmd, args) {
  window.__calls.push({ cmd: cmd, args: args });
  if (cmd === 'connections_get') return Promise.resolve({ rev: 0,
    twitch: { channel: null, status: { state: 'off' } }, youtube: { channel: null, mode: 'nokey', hasKey: false, keyHint: null, status: { state: 'off' } },
    donations: { service: 'DonateX', hasToken: false, tokenHint: null, status: { state: 'off' } },
    twitchAuth: { state: 'in', login: 'fox', userCode: null, expiresAt: null, message: null }, twitchPoints: { state: 'off', message: null } });
  if (cmd === 'twitch_rewards_list') return Promise.resolve(reply());
  if (cmd === 'twitch_redemptions_recent') return Promise.resolve([]);
  if (cmd === 'draft_get') return Promise.resolve(dto());
  if (cmd === 'draft_add') return add(args.request);
  if (cmd === 'draft_remove') { draft.items = draft.items.filter(function (i) { return i.id !== args.id; }); return Promise.resolve(dto()); }
  if (cmd === 'draft_clear') { draft.items = []; return Promise.resolve(dto()); }
  if (cmd === 'draft_apply') {
    if (window.__hold) return new Promise(function (res) { window.__finish = function () { res(apply(args.ids)); }; });
    return Promise.resolve(apply(args.ids));
  }
  if (cmd === 'template_list') return Promise.resolve(tplReply());
  if (cmd === 'template_save') {
    tpls.push({ id: 'u' + (tplNext++), name: args.name, builtin: false, items: args.items.map(function (i) { return { title: i.title, cost: i.cost, coins: i.coins }; }) });
    return Promise.resolve(tplReply());
  }
  if (cmd === 'template_delete') {
    if (args.id === 'builtin-memcoins') return Promise.reject('Встроенную группу удалить нельзя.');
    tpls = tpls.filter(function (t) { return t.id !== args.id; });
    return Promise.resolve(tplReply());
  }
  if (cmd === 'template_use') {
    if (window.__tplFail) return Promise.reject(window.__tplFail);
    var t = tpls.filter(function (x) { return x.id === args.id; })[0];
    t.items.forEach(function (it, i) {
      draft.items.push({ id: draft.next++, kind: 'create', title: it.title, cost: args.costs[i], lines: ['Создать награду «' + it.title + '» за ' + args.costs[i] + ' баллов'] });
    });
    var d = dto('Группа «' + t.name + '» добавлена в черновик: на Twitch пока ничего не отправлено.');
    return Promise.resolve(d);
  }
  return Promise.reject('нет такой команды в проверке: ' + cmd);
} }, event: { listen: function () { return Promise.resolve(function () {}); } } };
window.__markStale = function (rewardId) {
  draft.items.forEach(function (i) { if (i.rewardId === rewardId) i.stale = 'Награду изменили на сайте Twitch после того, как правка попала в черновик. Проверьте пункт.'; });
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
        pg.wait_for_selector("#rwList .row")

        def rows():
            return pg.eval_on_selector_all("#rwList > *", "e=>e.map(x=>x.innerText)")

        def cmds():
            return [c["cmd"] for c in pg.evaluate("window.__calls")]

        def row(title):
            return pg.locator("#rwList .row", has_text=title).first

        def panel():
            return pg.inner_text("#rwDraft") if pg.is_visible("#rwDraft") else ""

        check(len(rows()) == 4, "ожидали 4 строки наград: %s" % rows())
        check(pg.is_hidden("#rwDraft"), "пустой черновик не должен показывать панель")
        check(row("Чужая").locator("button", has_text="Изменить").count() == 0, "у чужой награды есть кнопка «Изменить»")
        check(row("Чужая").locator("button", has_text="Удалить").count() == 0, "у чужой награды есть кнопка «Удалить»")
        check(row("Мем 50").locator("button", has_text="Изменить").count() == 1, "у своей награды нет «Изменить»")
        check(pg.locator("#rwList i").count() == 0, "название награды вставилось как разметка (должен быть только текст)")

        # --- изменить цену: попадает в черновик, на Twitch не уходит
        row("Мем 50").locator("button", has_text="Изменить").click()
        cost = pg.locator('#rwList input[type=number]')
        cost.fill("400")
        pg.locator("#rwList button", has_text="В черновик").click()
        pg.wait_for_function("document.querySelector('#rwDraft') && !document.querySelector('#rwDraft').hidden")
        check("Изменений: 1" in panel(), "панель: %r" % panel())
        check("Цена «Мем 50»: 300 → 400" in panel(), "в панели нет строки про цену: %r" % panel())
        check("изменено, в черновике" in row("Мем 50").inner_text(), "у изменённой строки нет отметки: %r" % row("Мем 50").inner_text())
        check("draft_apply" not in cmds(), "правка ушла на отправку без подтверждения")
        check("twitch_reward_create" not in cmds(), "награда создавалась в обход черновика")

        # --- ничего не изменено: в черновик не добавляется
        row("Мем 50").locator("button", has_text="Изменить").click()
        n_before = cmds().count("draft_add")
        pg.locator("#rwList button", has_text="В черновик").click()
        check(cmds().count("draft_add") == n_before, "правка без изменений ушла в черновик")
        pg.locator("#rwList button", has_text="Отмена").click()

        # --- удалить
        row("Старая").locator("button", has_text="Удалить").click()
        pg.wait_for_function("document.querySelector('#rwDraft').innerText.indexOf('Изменений: 2') >= 0")
        check("будет удалена" in row("Старая").inner_text(), "нет отметки «будет удалена»")
        check(row("Старая").locator("button", has_text="Не удалять").count() == 1, "нет кнопки «Не удалять»")

        # --- создать
        pg.locator("#rwBtns button", has_text="Создать награду").click()
        pg.fill("#rwTitle", "Новая")
        pg.fill("#rwCost", "150")
        pg.locator("#rwBtns button", has_text="В черновик").click()
        pg.wait_for_function("document.querySelector('#rwDraft').innerText.indexOf('Изменений: 3') >= 0")
        check("новая, в черновике" in pg.inner_text("#rwList"), "новая награда не показана как «в черновике»")
        check("draft_apply" not in cmds(), "после трёх правок на Twitch что-то ушло")

        # --- окно подтверждения: список и галочки
        pg.locator("#rwDraft button", has_text="Отправить на Twitch").click()
        pg.wait_for_selector("#rwConfirm.on")
        boxes = pg.locator("#rwcBody input[type=checkbox]")
        check(boxes.count() == 3, "в окне подтверждения не 3 галочки: %d" % boxes.count())
        check(all(boxes.nth(i).is_checked() for i in range(3)), "не все галочки стоят по умолчанию")
        text = pg.inner_text("#rwcBody")
        check("Удалить награду «Старая»" in text and "Создать награду «Новая»" in text and "Цена «Мем 50»: 300 → 400" in text,
              "в окне нет списка изменений: %r" % text)
        # снимаем «Удалить Старую»
        pg.locator("#rwcBody label", has_text="Удалить награду «Старая»").locator("input").uncheck()
        check("Отправить выбранные (2)" in pg.inner_text("#rwcBody"), "счётчик не обновился: %r" % pg.inner_text("#rwcBody"))

        # --- во время отправки кнопки не работают
        pg.evaluate("window.__hold = true")
        pg.locator("#rwcBody button", has_text="Отправить выбранные").click()
        pg.wait_for_function("document.querySelector('#rwcBody').innerText.indexOf('Отправляем') >= 0")
        check(pg.locator("#rwcBody button").count() == 0, "во время отправки в окне остались кнопки")
        check(pg.locator("#rwDraft button", has_text="Отправить на Twitch").is_disabled(), "на панели можно нажать «Отправить» второй раз")
        applies = [c for c in pg.evaluate("window.__calls") if c["cmd"] == "draft_apply"]
        check(len(applies) == 1, "draft_apply вызван %d раз" % len(applies))
        sent_ids = applies[0]["args"]["ids"] if applies else []
        check(len(sent_ids) == 2 and 2 not in sent_ids, "снятая галочка попала в отправку: %s" % sent_ids)
        pg.evaluate("window.__hold = false; window.__finish()")
        pg.wait_for_function("document.querySelector('#rwcBody').innerText.indexOf('Отправлено: 2') >= 0")
        check("✓" in pg.inner_text("#rwcBody") and "✕" not in pg.inner_text("#rwcBody"), "итог без галочек успеха")
        check(pg.evaluate("window.__applied.length") == 2, "ушло не два пункта")
        pg.locator("#rwcBody button", has_text="Закрыть").click()
        check("Изменений: 1" in panel() and "Удалить награду «Старая»" in panel(), "неотправленный пункт пропал из черновика: %r" % panel())
        check("400 баллов" in pg.inner_text("#rwList"), "цена в списке не обновилась после отправки")
        check("Новая" in pg.inner_text("#rwList") and "новая, в черновике" not in pg.inner_text("#rwList"), "созданная награда не стала обычной строкой")

        # --- ошибка одного пункта не ломает остальные
        row("Мем 50").locator("button", has_text="Изменить").click()
        pg.locator('#rwList input[type=number]').fill("500")
        pg.locator("#rwList button", has_text="В черновик").click()
        pg.wait_for_function("document.querySelector('#rwDraft').innerText.indexOf('Изменений: 2') >= 0")
        pg.evaluate("window.__failKinds = ['update']")
        pg.locator("#rwDraft button", has_text="Отправить на Twitch").click()
        pg.wait_for_selector("#rwConfirm.on")
        pg.locator("#rwcBody button", has_text="Отправить выбранные (2)").click()
        pg.wait_for_function("document.querySelector('#rwcBody').innerText.indexOf('Не вышло: 1') >= 0")
        t = pg.inner_text("#rwcBody")
        check("✓" in t and "✕" in t, "итог не показывает и успех, и ошибку: %r" % t)
        check("Twitch не принял изменение" in t, "нет понятного текста ошибки")
        pg.locator("#rwcBody button", has_text="Закрыть").click()
        check("Изменений: 1" in panel() and "Цена «Мем 50»: 400 → 500" in panel(), "неудавшийся пункт не остался в черновике: %r" % panel())
        check("Старая" not in pg.inner_text("#rwList"), "удаление, которое прошло, не отразилось в списке")

        # --- устаревший пункт: галочка недоступна
        pg.evaluate("window.__markStale('rw-1')")
        pg.locator("#rwBtns button", has_text="Обновить список").click()
        pg.wait_for_function("document.querySelector('#rwDraft').innerText.indexOf('Устарело') >= 0")
        pg.locator("#rwDraft button", has_text="Отправить на Twitch").click()
        pg.wait_for_selector("#rwConfirm.on")
        box = pg.locator("#rwcBody input[type=checkbox]").first
        check(box.is_disabled() and not box.is_checked(), "у устаревшего пункта галочка доступна или стоит")
        check(pg.locator("#rwcBody button", has_text="Отправить выбранные (0)").is_disabled(), "можно отправить ноль пунктов")
        pg.locator("#rwcBody button", has_text="Отмена").click()
        pg.wait_for_function("!document.querySelector('#rwConfirm').classList.contains('on')")

        # --- «Отменить» очищает весь черновик
        pg.locator("#rwDraft button", has_text="Отменить").click()
        pg.wait_for_function("document.querySelector('#rwDraft').hidden")
        check("draft_clear" in cmds(), "«Отменить» не вызвал draft_clear")


        # --- группы наград: открыть окно, цены вводит стример
        pg.locator("#rwBtns button", has_text="Группы наград").click()
        pg.wait_for_selector("#rwGroups.on")
        pg.wait_for_function("document.querySelector('#rwgBody').innerText.indexOf('Мемкоины') >= 0")
        gt = pg.inner_text("#rwgBody")
        check("встроенная группа" in gt and "Мемкоины 50" in gt and "50 мемкоинов" in gt and "Мемкоины 500" in gt, "в окне групп нет встроенной группы: %r" % gt)
        check(pg.locator("#rwgBody button", has_text="Удалить группу").count() == 0, "у встроенной группы есть «Удалить»")
        prices = pg.locator("#rwgBody input[type=number]")
        check(prices.count() == 3, "ожидали 3 поля цен: %d" % prices.count())
        use = pg.locator("#rwgBody button", has_text="Создать группу")
        check(use.is_disabled(), "кнопка «Создать группу» доступна без цен")
        prices.nth(0).fill("100"); prices.nth(1).fill("200")
        check(use.is_disabled(), "кнопка доступна, когда цена введена не у всех наград")
        prices.nth(2).fill("0")
        check(use.is_disabled(), "кнопка доступна при цене 0")
        prices.nth(2).fill("900")
        check(not use.is_disabled(), "кнопка недоступна при всех ценах")
        # отказ бэкенда (например, такое название уже есть): ничего не добавилось, текст виден в окне
        pg.evaluate("window.__tplFail = 'Группа не добавлена. Награда «Мемкоины 100»: уже есть на канале.'")
        use.click()
        pg.wait_for_function("document.querySelector('#rwgBody').innerText.indexOf('Группа не добавлена') >= 0")
        check(pg.is_hidden("#rwDraft"), "после отказа в черновике что-то появилось")
        check(pg.locator("#rwgBody input[type=number]").nth(1).input_value() == "200", "после отказа введённые цены пропали")
        # успех: все три награды сразу в черновике, на Twitch ничего не ушло
        pg.evaluate("window.__tplFail = null")
        pg.locator("#rwgBody button", has_text="Создать группу").click()
        pg.wait_for_function("document.querySelector('#rwDraft') && document.querySelector('#rwDraft').innerText.indexOf('Изменений: 3') >= 0")
        uses = [c for c in pg.evaluate("window.__calls") if c["cmd"] == "template_use"]
        check(len(uses) == 2 and uses[-1]["args"]["costs"] == [100, 200, 900] and uses[-1]["args"]["id"] == "builtin-memcoins", "template_use вызван неверно: %s" % uses)
        pg.wait_for_function("!document.querySelector('#rwGroups').classList.contains('on')")
        check("создать: 3" in panel(), "панель не показывает «создать: 3»: %r" % panel())
        check("Создать награду «Мемкоины 500» за 900 баллов" in panel(), "в панели нет строки группы: %r" % panel())
        check(cmds().count("draft_apply") == 2, "после создания группы на Twitch что-то ушло без подтверждения")
        pg.locator("#rwDraft button", has_text="Отменить").click()
        pg.wait_for_function("document.querySelector('#rwDraft').hidden")

        # --- своя группа: проверка полей, сохранение, удаление в два щелчка
        pg.locator("#rwBtns button", has_text="Группы наград").click()
        pg.wait_for_selector("#rwGroups.on")
        pg.locator("#rwgBody button", has_text="Новая группа").click()
        n_save = len([c for c in pg.evaluate("window.__calls") if c["cmd"] == "template_save"])
        pg.fill('#rwgBody input[aria-label="Название группы"]', "Мои <b>награды</b>")
        pg.fill('#rwgBody input[aria-label="Название награды 1"]', "Привет")
        pg.locator("#rwgBody button", has_text="Сохранить группу").click()
        check("цену в баллах" in pg.inner_text("#rwgBody"), "нет подсказки про цену: %r" % pg.inner_text("#rwgBody"))
        check(len([c for c in pg.evaluate("window.__calls") if c["cmd"] == "template_save"]) == n_save, "группа без цены ушла в Rust")
        pg.fill('#rwgBody input[aria-label="Цена награды 1"]', "50")
        pg.fill('#rwgBody input[aria-label="Число мемкоинов награды 1"]', "7")
        pg.locator("#rwgBody button", has_text="+ строка").click()
        check(pg.locator('#rwgBody input[aria-label="Название награды 3"]').count() == 1, "«+ строка» не добавила строку")
        check(pg.input_value('#rwgBody input[aria-label="Название награды 1"]') == "Привет", "«+ строка» стёрла введённое")
        pg.locator("#rwgBody button", has_text="Сохранить группу").click()
        pg.wait_for_function("document.querySelector('#rwgBody').innerText.indexOf('своя группа') >= 0")
        gt = pg.inner_text("#rwgBody")
        check("Мои <b>награды</b>" in gt and "7 мемкоинов" in gt, "своя группа показана неверно (текст должен быть текстом): %r" % gt)
        check(pg.locator("#rwgBody b b").count() == 0, "название группы вставилось как разметка")
        saved = [c for c in pg.evaluate("window.__calls") if c["cmd"] == "template_save"][-1]["args"]
        check(saved["items"] == [{"title": "Привет", "cost": 50, "coins": 7}], "в Rust ушло не то: %s" % saved)
        dl = pg.locator("#rwgBody button", has_text="Удалить группу")
        check(dl.count() == 1, "у своей группы нет «Удалить группу»")
        dl.click()
        check("Точно удалить группу?" in pg.inner_text("#rwgBody"), "нет второго щелчка для удаления")
        check("template_delete" not in cmds(), "группа удалена с первого щелчка")
        pg.locator("#rwgBody button", has_text="Точно удалить группу?").click()
        pg.wait_for_function("document.querySelector('#rwgBody').innerText.indexOf('своя группа') < 0")
        check("template_delete" in cmds(), "удаление не дошло до Rust")
        pg.locator("#rwgBody button", has_text="Закрыть").click()
        pg.wait_for_function("!document.querySelector('#rwGroups').classList.contains('on')")

        # --- чужую награду бэкенд не примет, окно покажет его текст
        ok = pg.evaluate("""() => window.SA.api.draftAdd({ kind: 'delete', rewardId: 'rw-2' }).then(() => 'принял', e => e.message)""")
        check("создана не в StreamAssist" in ok, "чужая награда: %r" % ok)

        pg.screenshot(path=str(ROOT / "tests" / "out" / "rewards.png")) if (ROOT / "tests" / "out").exists() else None
        check(not errors, "ошибки страницы: %s" % errors)
        b.close()

    if bad:
        print("ПРОВАЛ:")
        for x in bad:
            print(" -", x)
        sys.exit(1)
    print("Награды: черновик, подтверждение и отправка — всё в порядке.")


if __name__ == "__main__":
    main()
