/* wtheme.js — «ОБЩИЙ СТИЛЬ» ВИДЖЕТОВ (SAW.theme).
   Один набор настроек оформления на все виджеты: цвет акцента, цвет текста, шрифт, фон блока (заливка, рамка, углы, тень…)
   и эффекты (wfx.js). Работает и в окне программы, и в оверлее OBS (нет Tauri, сети, обращений к окну).

   Как это работает:
     • Общий стиль хранится одним плоским объектом { ключ: значение } — это ТОЛЬКО то, что стример задал сам.
       Ключ, которого нет, ничего не меняет: у виджета остаётся то, что задано в самом виджете.
     • Ключи общего стиля называются так же, как в виджетах (bx*, fx*, ac, ff, ffCustom). Исключение — «цвет текста» (tcol):
       у каждого виджета он свой (def.themeMap, например chat: textColor, player: tColor, goal: nColor).
     • Итог для виджета = значения общего стиля, поверх них — настройки самого виджета (то, что стример поменял в виджете
       вручную). Поэтому «подправить каждый виджет как надо» работает само: сказал виджету своё — оно главнее общего.
     • Виджет можно отвязать от общего стиля целиком (слой l.th === false). */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW || !SAW.fx) throw new Error('wtheme.js: сначала подключите wstyle.js и wfx.js');
  var F = SAW.F, C = F.color, S = F.select, T = F.text, SEC = F.section;

  var FONTS = [['sys', 'Системный'], ['inter', 'Inter'], ['segoe', 'Segoe UI'], ['arial', 'Arial'], ['verdana', 'Verdana'],
    ['georgia', 'Georgia'], ['mono', 'Consolas'], ['impact', 'Impact'], ['custom', 'Свой (впишите название ниже)']];

  // ——— Схема общего стиля —————————————————————————————————————————————————————
  var box = SAW.blocks.box('bx', { fill: '#0b0b10', fillOp: 85, r: 16, pt: 8, pr: 14, pb: 8, pl: 14 });
  var BOX_TITLES = { bxFill: 'Фон блока: заливка и градиент', bxBorder: 'Фон блока: рамка', bxCorners: 'Фон блока: углы',
    bxShadow: 'Фон блока: тень', bxInner: 'Фон блока: подсветка внутри', bxPad: 'Фон блока: отступы внутри', bxBlur: 'Фон блока: размытие' };
  box.forEach(function (s) {
    s.title = BOX_TITLES[s.id] || s.title;
    s.lvl = s.id === 'bxPad' || s.id === 'bxBlur' ? 'a' : 'g';
    s.closed = s.id !== 'bxFill';
  });

  var SCHEMA = { sections: [
    SEC('g', 'thCol', 'Цвета и шрифт', [
      C('ac', 'Цвет акцента', '#ff7a1a'),
      C('tcol', 'Цвет основного текста', '#ffffff', { hint: 'У чата это текст сообщения, у плеера — название трека, у цели — название цели и процент.' }),
      C('tcol2', 'Цвет второго текста', '#c9c9d6', { hint: 'У чата это ник (одного цвета для всех), у плеера — исполнитель, у цели — собранная сумма.' }),
      S('ff', 'Шрифт', 'sys', FONTS),
      T('ffCustom', 'Название своего шрифта', '', { max: 60, when: function (v) { return v.ff === 'custom'; },
        hint: 'Шрифт должен быть установлен на этом компьютере: OBS берёт его из системы.' })
    ])
  ].concat(box).concat(SAW.fx.sections({ goo: true, follow: true, layerNote: 'Слои не рисуются у чата в режиме «Общая панель». Слияние капель — только у чата.' })) };

  // «Образы» — готовые общие стили (те же, из которых сделаны новые готовые стили виджетов)
  var PRESETS = SAW.fx.LOOKS.map(function (l) { return { id: l.id, name: l.name, cat: l.cat || 'calm', desc: l.desc || '', values: l.values }; });

  var def = SAW.register({ id: 'theme', name: 'Общий стиль', v: 1, schema: SCHEMA, presets: PRESETS, keep: [], explicit: true,
    presetTitle: 'Готовые образы', presetHint: 'Заменит весь общий стиль. Настройки, которые вы поменяли в самих виджетах, останутся.' });

  // ——— Работа со значениями ———————————————————————————————————————————————————
  function clean(raw) { return SAW.pick(SCHEMA, raw); }

  var fieldCache = {};
  function fieldSet(wd) {
    if (!fieldCache[wd.id] || fieldCache[wd.id].schema !== wd.schema) {
      var set = {};
      SAW.allFields(wd.schema).forEach(function (f) { set[f.key] = 1; });
      fieldCache[wd.id] = { schema: wd.schema, set: set };
    }
    return fieldCache[wd.id].set;
  }
  // Что общий стиль даёт этому виджету: { ключ виджета: значение }. follow === false — ничего.
  function base(wd, theme, follow) {
    var out = {};
    if (!wd || follow === false || !theme || typeof theme !== 'object') return out;
    var set = fieldSet(wd), map = wd.themeMap || {};
    Object.keys(theme).forEach(function (tk) {
      if (theme[tk] === undefined || theme[tk] === null) return;
      // ключ виджета может быть списком (у цели «основной текст» — это и название, и процент)
      [].concat(map[tk] !== undefined ? map[tk] : tk).forEach(function (wk) { if (wk && set[wk]) out[wk] = theme[tk]; });
    });
    // у виджета может быть текст, лежащий на цвете акцента (у цели — процент в полосе): его цвет считается по контрасту
    if (wd.themeOnAccent && set[wd.themeOnAccent] && typeof theme.ac === 'string') out[wd.themeOnAccent] = SAW.fx.onColor(theme.ac);
    return out;
  }
  // Итоговые (ещё не очищенные) значения виджета: общий стиль, поверх — свои настройки виджета.
  function resolve(wd, theme, own, follow) {
    var out = base(wd, theme, follow);
    if (own && typeof own === 'object') Object.keys(own).forEach(function (k) { out[k] = own[k]; });
    return out;
  }
  // Что нужно убрать из настроек виджета, чтобы он снова выглядел «как общий стиль»: ключи, которые общий стиль задаёт.
  function overridden(wd, theme, own) {
    var b = base(wd, theme, true);
    return Object.keys(b).filter(function (k) { return own && own[k] !== undefined; });
  }

  SAW.theme = { def: def, schema: SCHEMA, presets: PRESETS, clean: clean, base: base, resolve: resolve, overridden: overridden };
  if (typeof module !== 'undefined' && module.exports) module.exports = SAW.theme;
})(typeof window !== 'undefined' ? window : globalThis);
