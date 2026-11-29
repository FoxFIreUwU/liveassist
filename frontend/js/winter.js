/* winter.js — виджеты «Аукцион» и «Колесо» (общие для окна программы и оверлея OBS) + рисование и физика колеса.
   Файл общий: никаких вызовов Tauri и сети. Данные приходят готовым объектом (его собирает interactive.js):
     { a: { st:'idle|run|pause|done', left, cur, lots:[{n,v,c}], last:{who,lot,amt}|null, win:{n,v,who}|null, top:[{who,amt}] },
       w: { segs:[{n,w}], pi, ty, fr, ang, om, spin, win, show, rev } }
   Оформление — на общем формате (wstyle.js/wfx.js): подложка bx*, эффекты fx*, цвета текста через themeMap.
   Текст ставится только через textContent. Колесо в оверлее крутится той же физикой (extrapolate по om), поэтому
   по сети уходит лишь «пуск», «подкрутка» и «итог». requestAnimationFrame работает только пока колесо вращается. */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW || !SAW.fx) throw new Error('winter.js: сначала подключите wstyle.js и wfx.js');
  var F = SAW.F, N = F.num, C = F.color, S = F.select, B = F.bool, T = F.text, SEC = F.section;
  var TP = Math.PI * 2;

  // ——— Общие списки настроек ————————————————————————————————————————————
  var FR = [[0.55, 0.9], [0.28, 0.5], [0.16, 0.3]];   // торможение: быстрое, плавное, очень долгое
  var MAXW = 46, MINW = 7;

  var WEIGHTS = [['300', 'Тонкий'], ['400', 'Обычный'], ['500', 'Средний'], ['600', 'Полужирный'], ['700', 'Жирный'], ['800', 'Очень жирный'], ['900', 'Чёрный']];
  var CASES = [['normal', 'Как написано'], ['upper', 'ЗАГЛАВНЫЕ'], ['lower', 'строчные']];
  var FONTS = [['sys', 'Системный'], ['inter', 'Inter'], ['segoe', 'Segoe UI'], ['arial', 'Arial'], ['verdana', 'Verdana'],
    ['georgia', 'Georgia'], ['mono', 'Consolas'], ['impact', 'Impact'], ['custom', 'Свой (впишите название ниже)']];
  var STACKS = {
    sys: 'system-ui,"Segoe UI",Roboto,Arial,sans-serif',
    inter: 'Inter,"Segoe UI",system-ui,sans-serif',
    segoe: '"Segoe UI",system-ui,sans-serif',
    arial: 'Arial,Helvetica,sans-serif',
    verdana: 'Verdana,Geneva,sans-serif',
    georgia: 'Georgia,"Times New Roman",serif',
    mono: 'Consolas,"Courier New",monospace',
    impact: 'Impact,"Arial Black",sans-serif'
  };
  var CASE = { normal: 'none', upper: 'uppercase', lower: 'lowercase' };
  var EASE = { out: 'cubic-bezier(.16,1,.3,1)', linear: 'linear', inout: 'ease-in-out', spring: 'cubic-bezier(.34,1.56,.64,1)' };
  var BOX_TITLES = { bxFill: 'Фон блока: заливка и градиент', bxBorder: 'Фон блока: рамка', bxCorners: 'Фон блока: углы',
    bxShadow: 'Фон блока: тень', bxInner: 'Фон блока: подсветка внутри', bxPad: 'Фон блока: отступы внутри', bxBlur: 'Фон блока: размытие' };

  function num(v, d) { v = Number(v); return isFinite(v) ? v : d; }
  function clampI(v, a, b, d) { v = Math.round(num(v, d)); return Math.max(a, Math.min(b, v)); }
  function pad2(n) { return n < 10 ? '0' + n : '' + n; }
  function tm(t) { t = Math.max(0, Math.floor(t)); var h = Math.floor(t / 3600), m = Math.floor(t % 3600 / 60), s = t % 60; return (h ? h + ':' + pad2(m) : pad2(m)) + ':' + pad2(s); }
  function nf(n) { try { return Number(n).toLocaleString('ru-RU'); } catch (e) { return String(n); } }
  function rgb(h) { var n = parseInt(String(h).slice(1), 16) || 0; return [n >> 16 & 255, n >> 8 & 255, n & 255]; }
  function sh(h, f) { var c = rgb(h); function m(v) { return Math.max(0, Math.min(255, Math.round(f < 0 ? v * (1 + f) : v + (255 - v) * f))); } return 'rgb(' + m(c[0]) + ',' + m(c[1]) + ',' + m(c[2]) + ')'; }
  function alpha(h, a) { var c = rgb(h); return 'rgba(' + c[0] + ',' + c[1] + ',' + c[2] + ',' + a + ')'; }
  function txc(h) { var c = rgb(h); return (c[0] * 299 + c[1] * 587 + c[2] * 114) / 1000 > 150 ? '#1a0a00' : '#fff'; }
  function colAt(pal, i, n) { var k = i % pal.length; if (i === n - 1 && n > 1 && k === 0 && pal.length > 2) k = pal.length >> 1; return pal[k]; }
  function shx(h, f) { var c = rgb(h); function m(v) { return Math.max(0, Math.min(255, Math.round(f < 0 ? v * (1 + f) : v + (255 - v) * f))); } return '#' + [m(c[0]), m(c[1]), m(c[2])].map(function (n) { return (n < 16 ? '0' : '') + n.toString(16); }).join(''); }

  // ——— Колесо: модель, физика ————————————————————————————————————————
  function total(segs) { var t = 0; segs.forEach(function (s) { t += s.w; }); return t; }
  function segAt(segs, ang) {
    var t = total(segs), pa = (((-Math.PI / 2 - ang) % TP) + TP) % TP, c = 0;
    for (var i = 0; i < segs.length; i++) { c += segs[i].w / t * TP; if (pa < c) return i; }
    return segs.length - 1;
  }
  function clean(segs) {
    return (Array.isArray(segs) ? segs : []).slice(0, 60).map(function (s) {
      return { n: String(s && s.n != null ? s.n : '').slice(0, 60), w: clampI(s && s.w, 1, 99, 1) };
    });
  }
  // шаг физики: возвращает true, пока колесо крутится
  function step(W, dt) {
    var f = FR[W.fr] || FR[1];
    W.om -= (f[0] * W.om + f[1]) * dt;
    W.ang += W.om * dt;
    if (W.om <= 0.15) { W.om = 0; W.ang %= TP; return false; }
    return true;
  }

  // ——— Колесо: цвета и настройки рисования ————————————————————————————————
  // Готовых палитр и «видов» у колеса нет: цвета берутся из акцента общего стиля (или из своих цветов в настройках виджета),
  // шрифт — из общего стиля. Всё остальное — обычные поля виджета (обод, блик, лампочки).
  function wheelCols(v) {
    var ac = hexOr(v.ac, '#ff7a1a');
    if (v.sm === 'custom') {
      var own = [v.sc1, v.sc2, v.sc3, v.sc4].filter(function (c) { return /^#[0-9a-f]{6}$/i.test(String(c)); });
      if (own.length) return own;
    }
    if (v.sm === 'two') return [ac, shx(ac, -.78)];
    return [ac, shx(ac, -.5), shx(ac, .35), shx(ac, -.25)];
  }
  function wheelCfg(v) {
    return { ac: hexOr(v.ac, '#ff7a1a'), cols: wheelCols(v), rimC: hexOr(v.rimC, '#1a1626'), rimW: clampI(v.rimW, 0, 60, 16),
      bulbs: v.bulbs !== false, gloss: v.gloss !== false, ts: clampI(v.sTs, 50, 160, 100) / 100, font: fontStack(v), fr: clampI(v.fr, 0, 2, 1) };
  }

  // ——— Колесо: рисование ————————————————————————————————————————————
  // st: { segs, cols, ac, rimC, rimW, bulbs, gloss, ts, font, ang, kick, ph, win, spin, max }  (настройки — из wheelCfg)
  function drawWheel(cv, st) {
    var x = cv.getContext('2d'), Sz = cv.width, Cx = Sz / 2, k = Sz / 920;
    var ac = st.ac || '#ff7a1a', rimC = st.rimC || '#1a1626', cols = st.cols && st.cols.length ? st.cols : [ac];
    var ff = st.font || 'Inter,"Segoe UI",sans-serif', ts = st.ts || 1;
    var segs = st.segs, n = segs.length, t = total(segs);
    var Ro = Cx - 30 * k, rimW = Math.max(0, num(st.rimW, 16)) * k, R = Ro - rimW, i, a, g;
    x.clearRect(0, 0, Sz, Sz);

    // тонкая орбита вокруг колеса
    x.save(); x.beginPath(); x.arc(Cx, Cx, Ro + 13 * k, 0, TP);
    x.lineWidth = 1.5 * k; x.strokeStyle = alpha(ac, 0.35); x.stroke(); x.restore();

    // основа и свечение акцентом (на максимальной скорости пульсирует)
    x.save(); x.shadowColor = alpha(ac, st.max ? 1 : 0.6); x.shadowBlur = (st.max ? 40 + 40 * Math.abs(Math.sin(st.ph * 3)) : 26) * k;
    x.beginPath(); x.arc(Cx, Cx, Ro, 0, TP); x.fillStyle = shx(rimC, -.35); x.fill(); x.restore();

    // обод
    if (rimW > 0) {
      g = x.createLinearGradient(0, 0, Sz, Sz); g.addColorStop(0, shx(rimC, .25)); g.addColorStop(.5, rimC); g.addColorStop(1, shx(rimC, .1));
      x.beginPath(); x.arc(Cx, Cx, Ro, 0, TP); x.fillStyle = g; x.fill();
    }
    x.lineWidth = 4 * k; x.strokeStyle = shx(ac, .15); x.beginPath(); x.arc(Cx, Cx, Ro, 0, TP); x.stroke();

    // лампочки обода
    if (st.bulbs && rimW >= 12 * k) {
      var cnt = 30, step0 = Math.floor(st.ph * (st.spin ? 5 : 1.6)), br = Math.min(7.5 * k, rimW * .2);
      for (i = 0; i < cnt; i++) {
        a = i / cnt * TP - Math.PI / 2;
        var lit = st.max ? Math.floor(st.ph * 3) % 2 === 0 : (i + step0) % 3 === 0;
        x.beginPath(); x.arc(Cx + Math.cos(a) * (Ro - rimW / 2), Cx + Math.sin(a) * (Ro - rimW / 2), br, 0, TP);
        x.save(); x.shadowColor = ac; x.shadowBlur = (lit ? 18 : 4) * k;
        x.fillStyle = lit ? '#fff' : shx(ac, -.72); x.fill(); x.restore();
      }
    }

    // сегменты
    if (!n) {
      x.beginPath(); x.arc(Cx, Cx, R, 0, TP); x.fillStyle = shx(rimC, -.2); x.fill();
      x.fillStyle = '#948fa3'; x.font = (34 * k) + 'px ' + ff; x.textAlign = 'center'; x.textBaseline = 'middle'; x.fillText('Добавьте сегменты', Cx, Cx);
    } else {
      a = st.ang; var pos = [];
      segs.forEach(function (s, i) {
        var d = s.w / t * TP, col = colAt(cols, i, n), fill;
        pos.push([a, d]);
        fill = x.createRadialGradient(Cx, Cx, R * .12, Cx, Cx, R);
        fill.addColorStop(0, shx(col, -.5)); fill.addColorStop(.55, shx(col, -.12)); fill.addColorStop(1, shx(col, .08));
        x.beginPath(); x.moveTo(Cx, Cx); x.arc(Cx, Cx, R, a, a + d); x.closePath(); x.fillStyle = fill; x.fill();
        x.lineWidth = 2 * k; x.strokeStyle = 'rgba(9,7,15,.55)'; x.stroke();
        // подпись: вдоль радиуса, шрифт подгоняется под сегмент
        x.save(); x.translate(Cx, Cx); x.rotate(a + d / 2);
        var avail = R * .68, fs = Math.max(16 * k, Math.min(44 * k, d * R * .34)) * ts, q = s.n;
        x.font = '700 ' + fs + 'px ' + ff; x.textAlign = 'right'; x.textBaseline = 'middle';
        if (x.measureText(q).width > avail) { fs = Math.max(15 * k, fs * avail / x.measureText(q).width); x.font = '700 ' + fs + 'px ' + ff; }
        if (x.measureText(q).width > avail) { while (q.length > 1 && x.measureText(q + '…').width > avail) q = q.slice(0, -1); q += '…'; }
        x.fillStyle = txc(col); x.shadowColor = 'rgba(0,0,0,.45)'; x.shadowBlur = 6 * k;
        x.fillText(q, R - 30 * k, 0); x.restore();
        a += d;
      });
      // стеклянный блик поверх секторов: верх светлее, низ глубже
      if (st.gloss) {
        x.save(); x.beginPath(); x.arc(Cx, Cx, R, 0, TP); x.clip();
        var gloss = x.createLinearGradient(0, Cx - R, 0, Cx + R);
        gloss.addColorStop(0, 'rgba(255,255,255,.16)'); gloss.addColorStop(.45, 'rgba(255,255,255,0)'); gloss.addColorStop(1, 'rgba(0,0,0,.14)');
        x.fillStyle = gloss; x.fillRect(Cx - R, Cx - R, R * 2, R * 2); x.restore();
      }
      if (st.win >= 0 && !st.spin && st.win < n) {
        pos.forEach(function (p, i) { if (i !== st.win) { x.beginPath(); x.moveTo(Cx, Cx); x.arc(Cx, Cx, R, p[0], p[0] + p[1]); x.closePath(); x.fillStyle = 'rgba(9,7,15,.66)'; x.fill(); } });
        var p = pos[st.win]; x.save(); x.shadowColor = '#fff'; x.shadowBlur = 30 * k * (0.7 + 0.3 * Math.sin(st.ph * 4)); x.strokeStyle = '#fff'; x.lineWidth = 5 * k;
        x.beginPath(); x.moveTo(Cx, Cx); x.arc(Cx, Cx, R - 3 * k, p[0], p[0] + p[1]); x.closePath(); x.stroke(); x.restore();
      }
      pos.forEach(function (p) {
        x.save(); x.translate(Cx, Cx); x.rotate(p[0]); x.beginPath(); x.arc(R - 10 * k, 0, 7 * k, 0, TP);
        var pg = x.createRadialGradient(R - 12 * k, -2 * k, 1, R - 10 * k, 0, 8 * k); pg.addColorStop(0, '#fff'); pg.addColorStop(1, shx(ac, -.2));
        x.fillStyle = pg; x.shadowColor = '#000'; x.shadowBlur = 5 * k; x.fill(); x.restore();
      });
    }

    // ступица: тёмный центр с акцентным кольцом и звездой
    var hr = 86 * k, hg = x.createRadialGradient(Cx - 10 * k, Cx - 10 * k, 4, Cx, Cx, hr);
    hg.addColorStop(0, shx(rimC, .35)); hg.addColorStop(1, shx(rimC, -.5));
    x.save(); x.beginPath(); x.arc(Cx, Cx, hr, 0, TP); x.fillStyle = hg; x.shadowColor = '#000'; x.shadowBlur = 20 * k; x.fill(); x.restore();
    x.lineWidth = 6 * k; x.strokeStyle = ac; x.beginPath(); x.arc(Cx, Cx, hr, 0, TP); x.stroke();
    x.save(); x.beginPath(); x.arc(Cx, Cx, hr * .74, 0, TP); x.lineWidth = 1.5 * k; x.strokeStyle = alpha(ac, .55); x.stroke(); x.restore();
    x.fillStyle = ac; x.font = '800 ' + Math.round(48 * k) + 'px ' + ff; x.textAlign = 'center'; x.textBaseline = 'middle'; x.fillText('★', Cx, Cx + 2 * k);

    // указатель сверху: капля, качается при щелчках
    x.save(); x.translate(Cx, 14 * k); x.rotate(-st.kick * .4); x.shadowColor = 'rgba(0,0,0,.7)'; x.shadowBlur = 14 * k;
    var pg2 = x.createLinearGradient(-26 * k, 0, 26 * k, 0); pg2.addColorStop(0, shx(ac, .4)); pg2.addColorStop(.5, '#fff'); pg2.addColorStop(1, ac);
    x.beginPath(); x.moveTo(0, 96 * k); x.bezierCurveTo(-8 * k, 70 * k, -30 * k, 40 * k, -30 * k, 22 * k); x.arc(0, 22 * k, 30 * k, Math.PI, 0); x.bezierCurveTo(30 * k, 40 * k, 8 * k, 70 * k, 0, 96 * k);
    x.fillStyle = pg2; x.fill(); x.shadowBlur = 0; x.lineWidth = 2.5 * k; x.strokeStyle = shx(ac, -.6); x.stroke();
    x.beginPath(); x.arc(0, 24 * k, 11 * k, 0, TP); x.fillStyle = shx(rimC, -.3); x.fill(); x.restore();
  }

  // ——— Общие куски схемы ————————————————————————————————————————————————
  function boxParts(d) {
    var box = SAW.blocks.box('bx', d), adv = { bxPad: 1, bxBlur: 1 };
    box.forEach(function (s) {
      s.lvl = adv[s.id] ? 'a' : 'g'; s.title = BOX_TITLES[s.id] || s.title;
      if (s.id !== 'bxFill') s.closed = true;
    });
    return { g: box.filter(function (s) { return s.lvl === 'g'; }), a: box.filter(function (s) { return s.lvl === 'a'; }) };
  }
  var FX = SAW.blocks.fx({});
  function animSection() {
    return SEC('g', 'anim', 'Появление и движение', [
      S('an', 'Как появляется', 'fade', [['up', 'Снизу'], ['down', 'Сверху'], ['left', 'Слева'], ['right', 'Справа'], ['scale', 'Увеличение'], ['fade', 'Плавно'], ['none', 'Без анимации']]),
      N('adur', 'Длительность появления', 400, 0, 2000, { unit: 'мс', step: 10 }),
      S('aease', 'Характер движения', 'out', [['out', 'Плавное замедление'], ['linear', 'Равномерно'], ['inout', 'Разгон и торможение'], ['spring', 'С отскоком']])
    ]);
  }
  function textAdvSection() {
    return SEC('a', 'text', 'Текст: интервалы, тень, обводка', [
      N('lh', 'Высота строки', 1.25, 0.9, 2.2, { step: 0.05 }),
      N('ls', 'Расстояние между буквами', 0, -3, 12, { unit: 'px', step: 0.1 }),
      B('tShOn', 'Тень текста', false),
      N('tShX', 'Тень: сдвиг по горизонтали', 0, -20, 20, { unit: 'px', when: function (v) { return !!v.tShOn; } }),
      N('tShY', 'Тень: сдвиг по вертикали', 1, -20, 20, { unit: 'px', when: function (v) { return !!v.tShOn; } }),
      N('tShBlur', 'Тень: размытие', 3, 0, 40, { unit: 'px', when: function (v) { return !!v.tShOn; } }),
      C('tShColor', 'Тень: цвет', '#000000', { when: function (v) { return !!v.tShOn; } }),
      N('tShOp', 'Тень: непрозрачность', 70, 0, 100, { unit: '%', when: function (v) { return !!v.tShOn; } }),
      N('otW', 'Обводка текста: толщина', 0, 0, 10, { unit: 'px', step: 0.5 }),
      C('otColor', 'Обводка текста: цвет', '#000000', { when: function (v) { return v.otW > 0; } })
    ]);
  }
  function textVars(v, px, vars) {
    vars['--lh'] = String(v.lh); vars['--ls'] = px(v.ls);
    vars['--tsh'] = v.tShOn ? px(v.tShX) + ' ' + px(v.tShY) + ' ' + px(v.tShBlur) + ' ' + SAW.rgba(v.tShColor, v.tShOp) : 'none';
    vars['--tsw'] = px(v.otW); vars['--tsc'] = v.otColor;
  }
  function boxVars(v, app, px, vars) {
    var bg = 'transparent';
    if (v.bxFillType === 'solid') bg = SAW.rgba(v.bxFill, v.bxFillOp);
    else if (v.bxFillType === 'gradient') bg = 'linear-gradient(' + v.bxAngle + 'deg,' + SAW.rgba(v.bxFill, v.bxFillOp) + ',' + SAW.rgba(v.bxFill2, v.bxFillOp) + ')';
    vars['--bg'] = bg;
    vars['--bd'] = v.bxBw > 0 ? px(v.bxBw) + ' ' + v.bxBs + ' ' + SAW.rgba(v.bxBc, v.bxBop) : 'none';
    vars['--rad'] = v.bxREach ? px(v.bxRtl) + ' ' + px(v.bxRtr) + ' ' + px(v.bxRbr) + ' ' + px(v.bxRbl) : px(v.bxR);
    var sh = [];
    if (v.bxShOn) sh.push(px(v.bxShX) + ' ' + px(v.bxShY) + ' ' + px(v.bxShBlur) + ' ' + px(v.bxShSpread) + ' ' + SAW.rgba(v.bxShColor, v.bxShOp));
    if (v.bxInOn) sh.push('inset 0 ' + px(v.bxInY) + ' ' + px(v.bxInBlur) + ' ' + px(v.bxInSpread) + ' ' + SAW.rgba(v.bxInColor, v.bxInOp));
    vars['--shadow'] = sh.length ? sh.join(',') : 'none';
    vars['--pad'] = px(v.bxPt) + ' ' + px(v.bxPr) + ' ' + px(v.bxPb) + ' ' + px(v.bxPl);
    vars['--blur'] = app && v.bxBlur > 0 ? 'blur(' + px(v.bxBlur) + ')' : 'none';
  }
  function animVars(v, px, vars) {
    var dist = px(18);
    var AIN = { up: 'translateY(' + dist + ')', down: 'translateY(calc(' + dist + ' * -1))', left: 'translateX(calc(' + dist + ' * -1))',
      right: 'translateX(' + dist + ')', scale: 'scale(.88)', fade: 'none', none: 'none' };
    vars['--ain'] = AIN[v.an];
    vars['--adur'] = (v.an === 'none' ? 0 : v.adur) + 'ms'; vars['--aease'] = EASE[v.aease];
  }
  function fontStack(v) {
    return v.ff === 'custom' && SAW.fontName(v.ffCustom) ? '"' + SAW.fontName(v.ffCustom) + '",' + STACKS.sys : (STACKS[v.ff] || STACKS.sys);
  }

  // ——— Стили страницы ————————————————————————————————————————————————
  var CSS = [
    '.siw{position:relative;width:100%;height:100%;box-sizing:border-box;display:flex;justify-content:center;align-items:stretch;font-family:var(--ff,Inter,"Segoe UI",system-ui,sans-serif);line-height:var(--lh,1.25);letter-spacing:var(--ls,0px);color:var(--lc,#fff);text-shadow:var(--tsh,none);-webkit-text-stroke:var(--tsw,0px) var(--tsc,#000);paint-order:stroke fill;overflow:visible}',
    '.siw *{box-sizing:border-box}',
    '.siw-card{position:relative;display:flex;flex-direction:column;background:var(--bg,transparent);border:var(--bd,none);border-radius:var(--rad,18px);box-shadow:var(--shadow,none);padding:var(--pad,16px);-webkit-backdrop-filter:var(--blur,none);backdrop-filter:var(--blur,none);overflow:visible;transition:opacity var(--adur,400ms) var(--aease,ease),transform var(--adur,400ms) var(--aease,ease)}',
    '.siw.off .siw-card{opacity:0;transform:var(--ain,translateY(18px));pointer-events:none;transition:opacity var(--adur,400ms) linear,transform var(--adur,400ms) var(--aease,ease)}',
    '.siw-hd{display:flex;align-items:center;justify-content:space-between;gap:.6em;min-width:0;flex:0 0 auto}',
    '.siw-ti{min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-weight:800}',
    '.siw-chip{flex:0 0 auto;border:1px solid currentColor;border-radius:99px;padding:.12em .6em;opacity:.9;white-space:nowrap}',

    // аукцион
    '.siw-au .siw-card{width:var(--cw,100%);max-width:var(--maxw,100%);min-width:0;height:100%;gap:var(--gap,8px)}',
    '.siw-au .siw-ti{font-size:var(--tfs,15px);font-weight:var(--tfw,800);color:var(--tc,#fff);text-transform:var(--tt,none)}',
    '.siw-au .siw-chip{font-size:var(--ffs,12px);font-weight:var(--ffw,600);color:var(--fc,#a5a0b5)}',
    '.siw-au .siw-tm{flex:0 0 auto;text-align:center;font-size:var(--tmfs,30px);font-weight:var(--tmfw,800);color:var(--tmc,#fff);font-variant-numeric:tabular-nums;line-height:1}',
    '.siw-au .siw-ls{position:relative;flex:1 1 0;min-height:0;overflow:hidden}',
    '.siw-au .siw-lst{position:relative;display:flex;flex-direction:column;gap:var(--lgap,8px);transition:transform .55s cubic-bezier(.2,.8,.2,1)}',
    '.siw-au .siw-lot{position:relative;flex:0 0 auto;padding:.42em .66em;border-radius:calc(var(--rad,18px) * .55);background:rgba(255,255,255,.06);overflow:hidden}',
    '.siw-au .siw-lot i{position:absolute;left:0;top:0;bottom:0;background:var(--fill,rgba(255,122,26,.5));transition:width .6s cubic-bezier(.2,.8,.2,1)}',
    '.siw-au .siw-lot.top{box-shadow:inset 0 0 0 1px var(--ac,#ff7a1a)}',
    '.siw-au .siw-lot>div{position:relative;display:flex;justify-content:space-between;gap:.8em;font-weight:700}',
    '.siw-au .siw-lot .nm{min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:var(--nws,nowrap);font-size:var(--lfs,16px);font-weight:var(--lfw,700);color:var(--lc,#fff);text-transform:var(--lt,none)}',
    '.siw-au .siw-lot .v{flex:0 0 auto;font-size:var(--vfs,16px);font-weight:var(--vfw,700);color:var(--vc,#e8ebf5);font-variant-numeric:tabular-nums;white-space:nowrap}',
    '.siw-au .siw-lot.bump{animation:siwb .7s}',
    '.siw-au .siw-win{flex:0 0 auto;text-align:center;padding:.6em;border-radius:calc(var(--rad,18px) * .6);background:rgba(var(--acr,255,122,26),.2);border:1px solid var(--ac,#ff7a1a);animation:siww 1.4s infinite alternate}',
    '.siw-au .siw-win b{display:block;font-size:1.35em}',
    '.siw-au .siw-ft{flex:0 0 auto;font-size:var(--ffs,12px);font-weight:var(--ffw,600);color:var(--fc,#a5a0b5);text-align:center;min-height:1.2em;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}',
    '@keyframes siwb{30%{transform:scale(1.04);box-shadow:0 0 22px rgba(var(--acr,255,122,26),.8)}}',
    '@keyframes siww{to{box-shadow:0 0 26px rgba(var(--acr,255,122,26),.7)}}',

    // колесо
    '.siw-whl .siw-card{width:100%;height:100%;gap:var(--gap,8px)}',
    '.siw-whl .siw-ti{font-size:var(--tfs,17px);font-weight:var(--tfw,800);color:var(--tc,#fff);text-transform:var(--tt,none)}',
    '.siw-wh{position:relative;flex:1 1 0;min-height:0;display:flex;align-items:center;justify-content:center;width:100%;overflow:visible}',
    '.siw-cv{position:relative;flex:0 0 auto;width:calc(100% * var(--k,1));height:calc(100% * var(--k,1));display:flex;align-items:center;justify-content:center}',
    '.siw-cv canvas{display:block;max-width:100%;max-height:100%;width:auto;height:auto;aspect-ratio:1}',
    '.siw-wn{flex:0 0 auto;display:flex;flex-direction:column;align-items:center;gap:.15em;min-height:0}',
    '.siw-wn[hidden]{display:none}',
    '.siw-wn-l{font-size:var(--lbfs,13px);font-weight:var(--lbfw,600);color:var(--lbc,#c9c9d6);text-transform:uppercase;letter-spacing:.06em}',
    '.siw-wn-n{max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;padding:.18em .8em;border-radius:99px;border:2px solid var(--ac,#ff7a1a);background:rgba(var(--acr,255,122,26),.18);box-shadow:0 0 24px rgba(var(--acr,255,122,26),.5);font-size:var(--wfs,34px);font-weight:var(--wfw,800);color:var(--wc,#fff);text-transform:var(--wt,none);animation:siwpop .5s cubic-bezier(.2,1.4,.4,1)}',
    '@keyframes siwpop{from{transform:scale(.5);opacity:0}}'
  ].join('\n');
  function ensureCss(doc) {
    SAW.fx.ensureCss(doc);
    if (doc.getElementById('siw-css')) return;
    var st = doc.createElement('style'); st.id = 'siw-css'; st.textContent = CSS; (doc.head || doc.documentElement).appendChild(st);
  }
  function el(tag, cls, txt) { var e = document.createElement(tag); if (cls) e.className = cls; if (txt != null) e.textContent = txt; return e; }
  function sizeHost(rootEl, o) {
    if (o && o.w && o.h) { rootEl.style.width = o.w + 'px'; rootEl.style.height = o.h + 'px'; rootEl.style.transform = 'scale(' + (o.k || 1) + ')'; rootEl.style.transformOrigin = '0 0'; }
  }
  function hexOr(v, d) { return /^#[0-9a-f]{6}$/i.test(String(v)) ? v : d; }

  // ——— Демо-данные ——————————————————————————————————————————————
  function demo() {
    return {
      a: { st: 'run', left: 187, cur: '₽', lots: [{ n: 'Dark Souls III', v: 1200, c: 9 }, { n: 'Hades II', v: 780, c: 6 }, { n: 'Celeste', v: 310, c: 3 }, { n: 'Hollow Knight', v: 150, c: 2 }],
        last: { who: 'mint_fox', lot: 'Hades II', amt: 120 }, win: null, top: [] },
      w: { segs: ['Dark Souls III', 'Hades II', 'Celeste', 'Hollow Knight', 'Outer Wilds', 'Cuphead'].map(function (n) { return { n: n, w: 1 }; }), fr: 1, ang: 0.4, om: 0, spin: false, win: -1, show: true, rev: 1 }
    };
  }

  // ——— Виджет «Аукцион» ————————————————————————————————————————————
  var aBox = boxParts({ fill: '#0b0b10', fillOp: 88, r: 18, pt: 16, pr: 18, pb: 16, pl: 18 });
  var aSchema = { sections: [
    SEC('g', 'look', 'Внешний вид', [
      N('scale', 'Масштаб всего виджета', 100, 50, 200, { unit: '%' }),
      T('title', 'Заголовок', 'Аукцион', { max: 30 }),
      C('ac', 'Цвет акцента', '#ff7a1a', { hint: 'Акцентом красится заполнение полос, верхний лот и подпись победителя.' }),
      S('ff', 'Шрифт', 'inter', FONTS),
      T('ffCustom', 'Название своего шрифта', '', { max: 60, when: function (v) { return v.ff === 'custom'; }, hint: 'Шрифт должен быть установлен на этом компьютере: OBS берёт его из Windows.' }),
      S('wMode', 'Ширина блока', 'full', [['fit', 'По содержимому (не шире слоя)'], ['full', 'Во всю ширину слоя']])
    ]),
    SEC('g', 'show', 'Что показывать', [
      B('showTimer', 'Таймер', true),
      B('showBars', 'Полосы у лотов', true),
      B('showLast', 'Последняя ставка', true),
      N('maxLots', 'Сколько лотов показывать', 5, 1, 12),
      S('vis', 'Когда показывать', 'always', [['always', 'Всегда'], ['active', 'Только пока идёт аукцион и после него']])
    ]),
    SEC('g', 'txt', 'Шрифт', [
      B('nWrap', 'Переносить длинные названия лотов', false, { hint: 'Выключено — название обрезается многоточием.' })
    ]),
    SEC('g', 'nm', 'Заголовок и статус', [
      N('tFs', 'Размер заголовка', 15, 8, 80, { unit: 'px' }),
      S('tFw', 'Толщина заголовка', '800', WEIGHTS),
      C('tColor', 'Цвет заголовка', '#ffffff'),
      S('tCase', 'Регистр заголовка', 'upper', CASES)
    ], { closed: true }),
    SEC('g', 'am', 'Лоты', [
      N('lFs', 'Размер названия лота', 16, 8, 80, { unit: 'px' }),
      S('lFw', 'Толщина названия лота', '700', WEIGHTS),
      C('lColor', 'Цвет названия лота', '#ffffff'),
      S('lCase', 'Регистр названия лота', 'normal', CASES),
      N('lotGap', 'Расстояние между лотами', 8, 0, 40, { unit: 'px' })
    ], { closed: true }),
    SEC('g', 'pc', 'Суммы', [
      N('vFs', 'Размер сумм', 16, 8, 80, { unit: 'px' }),
      S('vFw', 'Толщина сумм', '700', WEIGHTS),
      C('vColor', 'Цвет сумм', '#e8ebf5')
    ], { closed: true }),
    SEC('g', 'num', 'Таймер и последняя ставка', [
      N('tmFs', 'Размер таймера', 30, 10, 160, { unit: 'px' }),
      S('tmFw', 'Толщина таймера', '800', WEIGHTS),
      C('tmColor', 'Цвет таймера', '#ffffff'),
      N('ffs', 'Размер подписей', 12, 8, 40, { unit: 'px' }),
      S('ffw', 'Толщина подписей', '600', WEIGHTS),
      C('fc', 'Цвет подписей', '#a5a0b5')
    ], { closed: true }),
    SEC('g', 'fill', 'Полосы лотов', [
      S('fm', 'Чем закрашены', 'accent', [['accent', 'Цвет акцента'], ['fixed', 'Один цвет'], ['gradient', 'Градиент']]),
      C('fc1', 'Цвет (первый)', '#ff7a1a', { when: function (v) { return v.fm !== 'accent'; } }),
      C('fc2', 'Цвет (второй)', '#ffd23f', { when: function (v) { return v.fm === 'gradient'; } }),
      N('fOp', 'Непрозрачность', 45, 0, 100, { unit: '%' }),
      C('trC', 'Цвет подложки полосы', '#ffffff'),
      N('trOp', 'Непрозрачность подложки', 8, 0, 100, { unit: '%' })
    ], { closed: true }),
    SEC('g', 'beh', 'Прокрутка лотов', [
      N('cycle', 'Показывать следующий лот через', 4, 1, 30, { unit: 'сек',
        hint: 'Если лоты не помещаются в виджет, они плавно прокручиваются. Если помещается меньше двух лотов, они показываются по одному с этим интервалом.' })
    ], { grp: 'logic' }),
    animSection()
  ].concat(aBox.g).concat(FX).concat([textAdvSection()]).concat(aBox.a) };
  var aKeep = ['title', 'maxLots', 'vis', 'showTimer', 'showBars', 'showLast', 'cycle', 'scale', 'wMode'];
  var A_TEXT = { tcol: ['tColor', 'lColor', 'tmColor'], tcol2: ['vColor', 'fc'] };
  function aBase() { return { tColor: '#ffffff', lColor: '#ffffff', vColor: '#e8ebf5', fc: '#a5a0b5', tmColor: '#ffffff' }; }
  var aPresets = [
    { id: 'fox', name: 'Фокс: тёмная карточка', values: {
      ac: '#ff7a1a', ff: 'inter', bxFill: '#0b0b10', bxFillOp: 88, bxR: 18, bxPt: 16, bxPr: 18, bxPb: 16, bxPl: 18,
      bxInOn: true, bxInOp: 10, bxShOn: true, bxShY: 6, bxShBlur: 20, bxShOp: 35,
      tColor: '#ffffff', lColor: '#ffffff', vColor: '#e8ebf5', fc: '#a5a0b5', tmColor: '#ffffff' } },
    { id: 'neon', name: 'Неон', values: {
      ac: '#00e5ff', ff: 'inter', bxFill: '#05060f', bxFillOp: 80, bxR: 10, bxBw: 2, bxBc: '#00e5ff', bxBop: 90,
      bxShOn: true, bxShY: 0, bxShBlur: 28, bxShColor: '#00e5ff', bxShOp: 55, fxGlowOn: true, fxGlowColor: '#00e5ff', fxGlowSize: 16, fxGlowOp: 45,
      tColor: '#ffffff', lColor: '#c9fdff', vColor: '#00e5ff', fc: '#8ef8ff', tmColor: '#ffffff' } },
    { id: 'gold', name: 'Золото', values: {
      ac: '#f5c542', ff: 'segoe', bxFill: '#17110a', bxFillOp: 92, bxR: 6, bxBw: 1, bxBc: '#f5c542', bxBop: 65,
      bxShOn: true, bxShY: 6, bxShBlur: 18, bxShColor: '#f5c542', bxShOp: 30,
      tColor: '#ffe8a3', lColor: '#fff3c4', vColor: '#f5c542', fc: '#c9a34a', tmColor: '#ffe8a3' } }
  ].concat(SAW.fx.lookPresets('auction', A_TEXT, aBase()));

  function compileA(raw, opts) {
    var v = SAW.clean(aSchema, raw);
    var app = !!(opts && opts.mode === 'app'), k = v.scale / 100;
    function px(n) { return (Math.round(n * k * 100) / 100) + 'px'; }
    var vars = {};
    vars['--ff'] = fontStack(v);
    textVars(v, px, vars);
    vars['--tfs'] = px(v.tFs); vars['--tfw'] = v.tFw; vars['--tc'] = v.tColor; vars['--tt'] = CASE[v.tCase];
    vars['--tmfs'] = px(v.tmFs); vars['--tmfw'] = v.tmFw; vars['--tmc'] = v.tmColor;
    vars['--lfs'] = px(v.lFs); vars['--lfw'] = v.lFw; vars['--lc'] = v.lColor; vars['--lt'] = CASE[v.lCase];
    vars['--vfs'] = px(v.vFs); vars['--vfw'] = v.vFw; vars['--vc'] = v.vColor;
    vars['--ffs'] = px(v.ffs); vars['--ffw'] = v.ffw; vars['--fc'] = v.fc;
    vars['--lgap'] = px(v.lotGap); vars['--gap'] = px(8);
    vars['--nws'] = v.nWrap ? 'normal' : 'nowrap';
    vars['--cw'] = v.wMode === 'full' ? '100%' : 'auto';
    vars['--maxw'] = '100%';
    var ac = hexOr(v.ac, '#ff7a1a'); vars['--ac'] = ac; vars['--acr'] = rgb(ac).join(',');
    var c1 = v.fm === 'accent' ? ac : hexOr(v.fc1, '#ff7a1a'), c2 = v.fm === 'gradient' ? hexOr(v.fc2, '#ffd23f') : c1;
    vars['--fill'] = v.fm === 'gradient'
      ? 'linear-gradient(90deg,' + SAW.rgba(c1, v.fOp) + ',' + SAW.rgba(c2, v.fOp) + ')'
      : SAW.rgba(c1, v.fOp);
    vars['--trk'] = SAW.rgba(v.trC, v.trOp);
    boxVars(v, app, px, vars);
    animVars(v, px, vars);
    var classes = SAW.fx.merge(v, px, vars).concat(['siw-au']);
    return { values: v, vars: vars, classes: classes };
  }

  // Сколько целых элементов помещается в доступную высоту. Чистая функция — есть тест.
  function fitCount(height, heights, gap) {
    if (!(height > 0) || !heights || !heights.length) return 0;
    var used = 0, n = 0;
    for (var i = 0; i < heights.length; i++) {
      var add = heights[i] + (i && gap > 0 ? gap : 0);
      if (used + add > height + 0.5) break;
      used += add; n++;
    }
    return n;
  }

  function createAuction(host, values, opts) {
    opts = opts || {}; ensureCss(host.ownerDocument || document);
    var rootEl = el('div', 'siw'), data = null, recv = 0, tickT = 0, lotT = 0, prev = {}, dead = false, nodes = {}, c = null;
    host.appendChild(rootEl); sizeHost(rootEl, opts);

    function applyLook() {
      c = compileA(values, opts);
      Object.keys(c.vars).forEach(function (key) { rootEl.style.setProperty(key, c.vars[key]); });
      var off = rootEl.classList.contains('off');
      rootEl.className = 'siw ' + c.classes.join(' ') + (off ? ' off' : '');
    }
    function left() { var a = data; if (!a) return 0; return a.st === 'run' ? Math.max(0, a.left - (Date.now() - recv) / 1000) : a.left; }
    function paintTimer(tmEl) { if (!tmEl) return; var l = left(); tmEl.textContent = tm(l); tmEl.classList.toggle('low', data && data.st === 'run' && l <= 10); }
    function stopLot() { if (lotT) { clearTimeout(lotT); lotT = 0; } }
    function fitLots() {
      stopLot();
      var ls = nodes.ls, lst = nodes.lst, items = nodes.items;
      if (!ls || !lst || !items || !items.length) return;
      lst.style.transition = 'none'; lst.style.transform = '';
      items.forEach(function (it) { it.style.display = ''; });
      var heights = items.map(function (it) { return it.offsetHeight; });
      var lgap = typeof getComputedStyle === 'function' ? (parseFloat(getComputedStyle(lst).rowGap || '0') || 0) : 0;
      if (!(ls.clientHeight > 0)) return;
      var visible = fitCount(ls.clientHeight, heights, lgap);
      var totalN = items.length, cycle = Math.max(1, c.values.cycle | 0) * 1000;
      if (visible >= totalN || totalN < 2) return;
      if (visible >= 2) {
        // плавная прокрутка целыми лотами
        var pos = 0, maxPos = totalN - visible;
        function stepScroll() {
          if (dead) return;
          pos++;
          if (pos > maxPos) {
            pos = 0; lst.style.transition = 'none'; lst.style.transform = 'translateY(0)';
            void lst.offsetHeight; lst.style.transition = '';
          } else {
            lst.style.transition = ''; lst.style.transform = 'translateY(-' + items[pos].offsetTop + 'px)';
          }
          lotT = setTimeout(stepScroll, cycle);
        }
        lotT = setTimeout(stepScroll, cycle);
        return;
      }
      // слишком мало места: показываем по одному
      var idx = 0;
      items.forEach(function (it, i) { it.style.display = i === 0 ? '' : 'none'; });
      function stepOne() {
        if (dead) return;
        items[idx].style.display = 'none'; idx = (idx + 1) % totalN; items[idx].style.display = '';
        lotT = setTimeout(stepOne, cycle);
      }
      lotT = setTimeout(stepOne, cycle);
    }

    function paint() {
      if (dead) return;
      clearInterval(tickT); tickT = 0; stopLot();
      var a = data, v = c.values;
      var show = !!a && (v.vis === 'always' || a.st !== 'idle');
      rootEl.classList.toggle('off', !show);
      rootEl.textContent = '';
      if (!a) { nodes = {}; return; }
      var card = el('div', 'siw-card');
      SAW.fx.decorate(card, v);
      var hd = el('div', 'siw-hd');
      hd.appendChild(el('span', 'siw-ti', v.title));
      hd.appendChild(el('span', 'siw-chip', a.st === 'run' ? 'Идёт' : a.st === 'pause' ? 'Пауза' : a.st === 'done' ? 'Завершён' : 'Ожидание'));
      card.appendChild(hd);
      var tmEl = null;
      if (v.showTimer && a.st !== 'done') { tmEl = el('div', 'siw-tm'); card.appendChild(tmEl); paintTimer(tmEl); }
      if (a.st === 'done' && a.win) {
        var w = el('div', 'siw-win');
        w.appendChild(el('div', '', 'Победил лот'));
        w.appendChild(el('b', '', a.win.n));
        w.appendChild(el('div', '', nf(a.win.v) + ' ' + (a.cur || '₽') + (a.win.who ? ' · ' + a.win.who : '')));
        card.appendChild(w);
      }
      var ls = el('div', 'siw-ls'), lst = el('div', 'siw-lst'), items = [];
      var lots = (a.lots || []).map(function (l, i) { return { n: String(l.n), v: num(l.v, 0), i: i }; });
      var mx = Math.max.apply(null, lots.map(function (l) { return l.v; }).concat([1]));
      lots.sort(function (p, q) { return q.v - p.v || p.i - q.i; });
      lots.slice(0, v.maxLots).forEach(function (l, i) {
        var d = el('div', 'siw-lot' + (i === 0 && l.v > 0 ? ' top' : '') + (prev[l.n] != null && prev[l.n] < l.v ? ' bump' : ''));
        if (v.showBars) { var b = el('i'); b.style.width = Math.round(l.v / mx * 100) + '%'; d.appendChild(b); }
        var row = el('div');
        row.appendChild(el('span', 'nm', l.n));
        row.appendChild(el('span', 'v', nf(l.v) + ' ' + (a.cur || '₽')));
        d.appendChild(row); lst.appendChild(d); items.push(d);
      });
      lots.forEach(function (l) { prev[l.n] = l.v; });
      if (!lots.length) lst.appendChild(el('div', 'siw-ft', 'Лотов нет'));
      ls.appendChild(lst); card.appendChild(ls);
      if (v.showLast && a.last) card.appendChild(el('div', 'siw-ft', a.last.who + ' → ' + a.last.lot + ' +' + nf(a.last.amt)));
      rootEl.appendChild(card);
      nodes = { card: card, ls: ls, lst: lst, items: items };
      fitLots();
      if (tmEl && a.st === 'run') tickT = setInterval(function () { paintTimer(tmEl); }, 500);
    }

    var api = {
      setInter: function (s) { var a = s && s.a; data = a && typeof a === 'object' ? a : null; recv = Date.now(); paint(); },
      showSample: function () { this.setInter({ a: demo().a }); },
      update: function (v, o) {
        values = v; if (o) { opts = o; sizeHost(rootEl, o); }
        applyLook(); paint();
      },
      fit: fitLots,
      destroy: function () { dead = true; clearInterval(tickT); stopLot(); rootEl.remove(); },
      root: rootEl
    };
    applyLook(); paint();
    if (typeof document !== 'undefined' && document.fonts && document.fonts.ready) document.fonts.ready.then(function () { if (!dead) fitLots(); });
    return api;
  }

  // ——— Виджет «Колесо» ————————————————————————————————————————————
  // По умолчанию вокруг колеса нет карточки: фон, рамка и отступы выключены (включаются в «Фоне блока» или общим стилем).
  var wBox = boxParts({ fillType: 'none', fill: '#0b0b10', fillOp: 88, r: 22, pt: 0, pr: 0, pb: 0, pl: 0 });
  var wSchema = { sections: [
    SEC('g', 'look', 'Вид', [
      N('scale', 'Масштаб всего виджета', 100, 50, 200, { unit: '%' }),
      T('title', 'Заголовок', 'Колесо фортуны', { max: 30 }),
      B('showTitle', 'Показывать заголовок', false),
      B('showWin', 'Показывать победителя под колесом', true),
      T('winLabel', 'Надпись над победителем', 'Выпало', { max: 30 }),
      S('ff', 'Шрифт', 'inter', FONTS),
      T('ffCustom', 'Название своего шрифта', '', { max: 60, when: function (v) { return v.ff === 'custom'; }, hint: 'Шрифт должен быть установлен на этом компьютере: OBS берёт его из Windows.' })
    ]),
    SEC('g', 'fill', 'Акценты', [
      C('ac', 'Цвет акцента', '#ff7a1a', { hint: 'Цвет секторов (если не выбраны свои), указатель, ступица, свечение и рамка подписи победителя. Берётся из общего стиля.' })
    ]),
    SEC('g', 'elem', 'Колесо', [
      S('sm', 'Цвета секторов', 'accent', [['accent', 'Оттенки акцента'], ['two', 'Акцент и тёмный'], ['custom', 'Свои цвета']]),
      C('sc1', 'Свой цвет 1', '#ff7a1a', { when: function (v) { return v.sm === 'custom'; } }),
      C('sc2', 'Свой цвет 2', '#6d3ff0', { when: function (v) { return v.sm === 'custom'; } }),
      C('sc3', 'Свой цвет 3', '#ffb02e', { when: function (v) { return v.sm === 'custom'; }, hint: 'Цвета идут по кругу. Лишние можно не менять: повторятся первые.' }),
      C('sc4', 'Свой цвет 4', '#4b2fa8', { when: function (v) { return v.sm === 'custom'; } }),
      N('sTs', 'Размер подписей на секторах', 100, 50, 160, { unit: '%' }),
      B('gloss', 'Блик на секторах', true),
      N('rimW', 'Толщина обода', 16, 0, 60, { unit: 'px' }),
      C('rimC', 'Цвет обода и ступицы', '#1a1626'),
      B('bulbs', 'Лампочки на ободе', true, { when: function (v) { return v.rimW >= 12; } })
    ], { grp: 'elem' }),
    SEC('g', 'txt', 'Заголовок', [
      N('tFs', 'Размер заголовка', 17, 8, 80, { unit: 'px' }),
      S('tFw', 'Толщина заголовка', '800', WEIGHTS),
      C('tColor', 'Цвет заголовка', '#ffffff'),
      S('tCase', 'Регистр заголовка', 'normal', CASES)
    ], { closed: true }),
    SEC('g', 'name', 'Победитель', [
      N('wFs', 'Размер имени победителя', 34, 12, 120, { unit: 'px', when: function (v) { return v.showWin !== false; } }),
      S('wFw', 'Толщина имени', '800', WEIGHTS, { when: function (v) { return v.showWin !== false; } }),
      C('wColor', 'Цвет имени', '#ffffff', { when: function (v) { return v.showWin !== false; } }),
      S('wCase', 'Регистр имени', 'normal', CASES, { when: function (v) { return v.showWin !== false; } }),
      N('lbFs', 'Размер надписи над именем', 13, 8, 40, { unit: 'px', when: function (v) { return v.showWin !== false; } }),
      S('lbFw', 'Толщина надписи', '600', WEIGHTS, { when: function (v) { return v.showWin !== false; } }),
      C('lbColor', 'Цвет надписи', '#c9c9d6', { when: function (v) { return v.showWin !== false; } })
    ], { closed: true }),
    SEC('g', 'beh', 'Поведение', [
      S('vis', 'Показ в OBS', 'auto', [['auto', 'Появляется при запуске колеса, скрывается по таймеру'], ['always', 'Всегда на экране']]),
      S('fr', 'Торможение', '1', [['0', 'Быстрое'], ['1', 'Плавное'], ['2', 'Очень долгое']]),
      N('hideSec', 'Скрывать после итога через', 12, 0, 120, { unit: 'сек', hint: '0 — не скрывать. Пока колесо крутится, оно остаётся на экране.' })
    ], { grp: 'logic' }),
    animSection()
  ].concat(wBox.g).concat(FX).concat([textAdvSection()]).concat(wBox.a) };
  var wKeep = ['fr', 'vis', 'showWin', 'showTitle', 'title', 'winLabel', 'scale', 'hideSec'];
  var W_TEXT = { tcol: ['tColor', 'wColor'], tcol2: 'lbColor' };
  function wBase() { return { tColor: '#ffffff', wColor: '#ffffff', lbColor: '#c9c9d6' }; }
  // Своих «видов» у колеса нет: готовые стили — те же общие образы, что и у остальных виджетов.
  var wPresets = SAW.fx.lookPresets('wheel', W_TEXT, wBase());

  function compileW(raw, opts) {
    var v = SAW.clean(wSchema, raw);
    var app = !!(opts && opts.mode === 'app'), k = v.scale / 100;
    function px(n) { return (Math.round(n * k * 100) / 100) + 'px'; }
    var vars = {};
    vars['--ff'] = fontStack(v);
    textVars(v, px, vars);
    vars['--tfs'] = px(v.tFs); vars['--tfw'] = v.tFw; vars['--tc'] = v.tColor; vars['--tt'] = CASE[v.tCase];
    vars['--wfs'] = px(v.wFs); vars['--wfw'] = v.wFw; vars['--wc'] = v.wColor; vars['--wt'] = CASE[v.wCase];
    vars['--lbfs'] = px(v.lbFs); vars['--lbfw'] = v.lbFw; vars['--lbc'] = v.lbColor;
    vars['--k'] = String(k); vars['--gap'] = px(8);
    var ac = hexOr(v.ac, '#ff7a1a'); vars['--ac'] = ac; vars['--acr'] = rgb(ac).join(',');
    boxVars(v, app, px, vars);
    animVars(v, px, vars);
    var classes = SAW.fx.merge(v, px, vars).concat(['siw-whl']);
    return { values: v, vars: vars, classes: classes };
  }

  function createWheel(host, values, opts) {
    opts = opts || {}; ensureCss(host.ownerDocument || document);
    var rootEl = el('div', 'siw siw-whl off'); host.appendChild(rootEl); sizeHost(rootEl, opts);
    var c = null, W = { segs: [], cfg: null, fr: 1, ang: 0, om: 0, spin: false, win: -1, kick: 0, ph: 0, max: false };
    var rev = -1, show = false, raf = 0, last = 0, lastSeg = -1, dead = false;
    var cv = null, winEl = null, winName = null;

    function applyLook() {
      c = compileW(values, opts);
      Object.keys(c.vars).forEach(function (key) { rootEl.style.setProperty(key, c.vars[key]); });
      var off = rootEl.classList.contains('off');
      rootEl.className = 'siw ' + c.classes.join(' ') + (off ? ' off' : '');
      W.cfg = wheelCfg(c.values); W.fr = W.cfg.fr;
    }
    function vis() { rootEl.classList.toggle('off', !(c.values.vis === 'always' || show)); }
    function banner() {
      var on = c.values.showWin !== false && !W.spin && W.win >= 0 && W.segs[W.win];
      if (winEl) winEl.hidden = !on;
      if (on && winName) winName.textContent = W.segs[W.win].n;
    }
    function draw() {
      if (!cv) return;
      drawWheel(cv, Object.assign({}, W.cfg, { segs: W.segs, ang: W.ang, kick: W.kick, ph: W.ph, win: W.win, spin: W.spin, max: W.max }));
    }
    function build() {
      rootEl.textContent = '';
      var v = c.values;
      var card = el('div', 'siw-card'); SAW.fx.decorate(card, v);
      if (v.showTitle !== false) {
        var hd = el('div', 'siw-hd');
        hd.appendChild(el('span', 'siw-ti', v.title)); card.appendChild(hd);
      }
      var wh = el('div', 'siw-wh'), box = el('div', 'siw-cv');
      cv = document.createElement('canvas'); cv.width = cv.height = opts.preview ? 560 : 760;
      box.appendChild(cv); wh.appendChild(box); card.appendChild(wh);
      winEl = el('div', 'siw-wn');
      winEl.appendChild(el('div', 'siw-wn-l', v.winLabel));
      winName = el('div', 'siw-wn-n'); winEl.appendChild(winName);
      card.appendChild(winEl);
      rootEl.appendChild(card);
    }
    function loop(now) {
      raf = 0; if (dead) return;
      var dt = Math.min(.05, (now - (last || now)) / 1000); last = now; W.ph += dt * (W.spin ? 3 : 1);
      if (W.spin) {
        var alive = step(W, dt), k = segAt(W.segs, W.ang); if (k !== lastSeg) { lastSeg = k; W.kick = 1; }
        W.max = W.om >= MAXW * .9;
        if (!alive) { W.spin = false; W.max = false; W.win = W.segs.length ? segAt(W.segs, W.ang) : -1; banner(); }
      }
      W.kick *= Math.exp(-dt * 9); draw();
      if (W.spin || W.kick > .02 || (W.win >= 0 && show)) raf = requestAnimationFrame(loop); else last = 0;
    }
    function kick() { if (!raf && !dead) { last = 0; raf = requestAnimationFrame(loop); } }

    var api = {
      setInter: function (s) {
        var w = s && s.w; if (!w || typeof w !== 'object') return;
        var segs = clean(w.segs), fresh = w.rev !== rev;
        W.segs = segs;
        show = !!w.show;
        vis();
        if (fresh) {
          rev = w.rev; W.ang = num(w.ang, 0); W.om = Math.max(0, num(w.om, 0));
          W.spin = !!w.spin && W.om > .15; W.win = W.spin ? -1 : clampI(w.win, -1, segs.length - 1, -1);
          lastSeg = segAt(segs, W.ang);
        }
        banner(); draw(); if (W.spin || W.win >= 0) kick();
      },
      showSample: function () { this.setInter({ w: demo().w }); },
      update: function (v, o) {
        values = v; if (o) { opts = o; sizeHost(rootEl, o); }
        applyLook(); build(); vis(); banner(); draw();
        if (W.spin || W.win >= 0) kick();
      },
      fit: function () { },
      destroy: function () { dead = true; if (raf) cancelAnimationFrame(raf); rootEl.remove(); },
      root: rootEl
    };
    applyLook(); build(); vis(); banner(); draw();
    return api;
  }

  // ——— Регистрация ————————————————————————————————————————————————
  var auctionDef = SAW.register({ id: 'auction', kind: 'Аукцион', name: 'Аукцион', v: 1, schema: aSchema, presets: aPresets, keep: aKeep, themeMap: A_TEXT });
  var wheelDef = SAW.register({ id: 'wheel', kind: 'Колесо', name: 'Колесо', v: 1, schema: wSchema, presets: wPresets, keep: wKeep, themeMap: W_TEXT });
  // Старые настройки аукциона: bg/bgo/r — подложка, fs — размер текста лота.
  auctionDef.migrate = function (c) {
    var out = Object.assign({}, c || {});
    if (out.bg !== undefined) { if (out.bxFill === undefined) out.bxFill = out.bg; delete out.bg; }
    if (out.bgo !== undefined) { if (out.bxFillOp === undefined) out.bxFillOp = out.bgo; delete out.bgo; }
    if (out.r !== undefined) { if (out.bxR === undefined) out.bxR = out.r; delete out.r; }
    if (out.fs !== undefined) { if (out.lFs === undefined) out.lFs = out.fs; delete out.fs; }
    return out;
  };
  // Старые настройки колеса: fs — размер имени победителя, src — больше не нужен (стиль колеса всегда в виджете).
  wheelDef.migrate = function (c) {
    var out = Object.assign({}, c || {});
    if (out.fs !== undefined) { if (out.wFs === undefined) out.wFs = out.fs; delete out.fs; }
    delete out.src; delete out.pi; delete out.ty;   // палитры и «виды» колеса убраны: цвет теперь от акцента
    return out;
  };
  // В редакторе виджет всегда должен быть виден, иначе настроить вид нельзя.
  auctionDef.previewValues = function (v) { var o = Object.assign({}, v); o.vis = 'always'; return o; };
  wheelDef.previewValues = function (v) { var o = Object.assign({}, v); o.vis = 'always'; return o; };

  SAW.auction = { schema: aSchema, presets: aPresets, keep: aKeep, compile: compileA, create: createAuction, demo: function () { return demo(); }, css: CSS, fitCount: fitCount, themeMap: A_TEXT };
  SAW.wheel = { schema: wSchema, presets: wPresets, keep: wKeep, compile: compileW, cfg: wheelCfg, cfgOf: function (raw) { return wheelCfg(SAW.clean(wSchema, raw || {})); }, create: createWheel, demo: function () { return demo(); }, css: CSS, themeMap: W_TEXT };
  SAW.inter = { FR: FR, colAt: colAt, MAXW: MAXW, MINW: MINW, draw: drawWheel, step: step, segAt: segAt, total: total, clean: clean, tm: tm, nf: nf, sh: sh, demo: demo };
  if (typeof module !== 'undefined' && module.exports) module.exports = SAW.inter;
})(typeof window !== 'undefined' ? window : globalThis);
