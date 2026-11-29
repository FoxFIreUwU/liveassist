/* wfx.js — ОБЩИЕ ЭФФЕКТЫ ВИДЖЕТОВ (SAW.fx).
   Один набор эффектов для всех виджетов на общем формате: подключается к «Чату», «Плееру» и «Цели донатов»
   одинаково, поэтому в предпросмотре и в OBS они выглядят одинаково. Как и wstyle.js, этот файл работает
   и в окне программы, и в оверлее: здесь нет ни Tauri, ни сети, ни обращений к окну программы.

   Что умеет (всё выключено по умолчанию — старые сцены не меняются):
     • жидкая форма  — все 8 радиусов блока плавно «перетекают» сами по себе (капля вместо прямоугольника);
     • жидкость      — внутри блока налита жидкость: волны, покачивание, пузырьки; уровень можно привязать к цели;
     • слияние капель — соседние сообщения чата сливаются в одну форму (SVG-фильтр, только «Чат»);
     • аврора        — цветные пятна медленно плывут внутри блока;
     • свечение      — мягкий ореол вокруг блока, можно с пульсацией;
     • бегущая рамка — цветная дуга бежит по краю блока;
     • блик          — световая полоса время от времени пробегает по блоку;
     • зерно         — тонкая плёнка шума поверх фона;
     • звёзды        — мерцающее звёздное небо;  • голограмма — переливающаяся радужная фольга;  • сканлайны — строки ЭЛТ-монитора.

   Как подключается виджет (см. docs/WIDGET_FORMAT.md, раздел «Эффекты»):
     1. схема:  SAW.blocks.fx({ goo: true|false })  — готовые разделы настроек;
     2. compile: var fxClasses = SAW.fx.merge(v, px, vars)  — дописывает CSS-переменные (в том числе в --shadow и --rad);
     3. страница: SAW.fx.ensureCss(document), а блоку (карточке) — SAW.fx.decorate(блок, v)  — слои аврора/блик/зерно/рамка.

   Правила: никакого backdrop-filter, никаких опросов по таймеру; анимации — CSS
   (transform и opacity; у свечения и жидкой формы — зарегистрированные CSS-переменные). Слияние капель — самый
   тяжёлый эффект (SVG-фильтр поверх списка), поэтому по умолчанию выключено. */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW) throw new Error('wfx.js: сначала подключите wstyle.js');
  var F = SAW.F, N = F.num, C = F.color, B = F.bool, SEC = F.section;

  // ——— Схема: разделы настроек ————————————————————————————————————————————
  // opts.lvl — вкладка (по умолчанию «Общие»), opts.goo — добавить «Слияние капель» (нужно только чату).
  function sections(opts) {
    opts = opts || {};
    var lvl = opts.lvl || 'g';
    function when(key) { return function (v) { return !!v[key]; }; }
    var note = opts.layerNote ? ' ' + opts.layerNote : '';
    function sec(id, title, fields, hint, layer) { return SEC(lvl, id, title, fields, { closed: true, hint: (hint || '') + (layer ? note : '') }); }
    var out = [];
    out.push(sec('fxBlob', 'Эффект: жидкая форма', [
      B('fxBlobOn', 'Включить', false),
      N('fxBlobMin', 'Наименьшее скругление угла', 10, 0, 120, { unit: 'px', when: when('fxBlobOn') }),
      N('fxBlobMax', 'Наибольшее скругление угла', 38, 0, 160, { unit: 'px', when: when('fxBlobOn') }),
      N('fxBlobSpeed', 'Скорость: секунд на цикл', 8, 2, 40, { unit: 'с', step: 0.5, when: when('fxBlobOn') })
    ], 'Каждый угол блока плавно меняет скругление сам по себе, поэтому форма «дышит» как капля. Замещает обычные скругления из «Фона блока».'));
    if (opts.goo) {
      out.push(sec('fxGoo', 'Эффект: слияние капель', [
        B('fxGooOn', 'Включить', false),
        N('fxGooBlur', 'Размытие (насколько тянутся перемычки)', 9, 2, 30, { unit: 'px', when: when('fxGooOn') }),
        N('fxGooMerge', 'Сила слияния', 70, 0, 100, { unit: '%', when: when('fxGooOn') })
      ], 'Соседние сообщения сливаются в одну форму, как капли. Лучше всего с видом «Отдельные блоки» и небольшим расстоянием между сообщениями. ' +
        'Рамка, подсветка внутри и «аврора/блик/зерно/бегущая рамка» у слитых блоков не рисуются (тень и свечение — общие на всю форму). Заметно нагружает OBS — включайте, если нужно.'));
    }
    out.push(sec('fxLiq', 'Эффект: жидкость', [
      B('fxLiqOn', 'Включить', false),
      N('fxLiqLevel', 'Уровень жидкости', 50, 0, 100, { unit: '%', when: when('fxLiqOn') }),
      C('fxLiqC1', 'Цвет у поверхности', '#38bdf8', { when: when('fxLiqOn') }),
      C('fxLiqC2', 'Цвет у дна', '#1d4ed8', { when: when('fxLiqOn') }),
      N('fxLiqOp', 'Яркость', 65, 5, 100, { unit: '%', when: when('fxLiqOn') }),
      N('fxLiqWave', 'Высота волн', 10, 0, 40, { unit: 'px', when: when('fxLiqOn') }),
      N('fxLiqSpeed', 'Скорость волн: секунд на цикл', 7, 2, 30, { unit: 'с', when: when('fxLiqOn') }),
      N('fxLiqSlosh', 'Покачивание (наклон поверхности)', 3, 0, 14, { unit: '°', step: 0.5, when: when('fxLiqOn') }),
      N('fxLiqBub', 'Пузырьки', 5, 0, 14, { when: when('fxLiqOn') })
    ].concat(opts.follow ? [B('fxLiqFollow', 'Уровень = прогресс цели', false, { when: when('fxLiqOn'),
      hint: 'Жидкость поднимается по мере сбора: пустая цель — пустой блок, собрано 100% — полный.' })] : []),
      'Внутри блока налита жидкость: две волны плывут навстречу, поверхность покачивается, со дна поднимаются пузырьки. Лучше всего с жидкой формой.', true));
    out.push(sec('fxHolo', 'Эффект: голограмма', [
      B('fxHoloOn', 'Включить', false),
      N('fxHoloOp', 'Яркость', 28, 2, 100, { unit: '%', when: when('fxHoloOn') }),
      N('fxHoloSpeed', 'Скорость: секунд на проход', 12, 3, 60, { unit: 'с', when: when('fxHoloOn') })
    ], 'Переливающаяся радужная фольга, как на голографических карточках.', true));
    out.push(sec('fxStars', 'Эффект: звёзды', [
      B('fxStarsOn', 'Включить', false),
      C('fxStarsC', 'Цвет', '#ffffff', { when: when('fxStarsOn') }),
      N('fxStarsOp', 'Яркость', 75, 5, 100, { unit: '%', when: when('fxStarsOn') }),
      N('fxStarsDens', 'Густота', 55, 15, 100, { unit: '%', when: when('fxStarsOn') }),
      N('fxStarsSpeed', 'Мерцание: секунд на цикл', 4, 1, 12, { unit: 'с', step: 0.5, when: when('fxStarsOn') })
    ], 'Мерцающее звёздное небо внутри блока.', true));
    out.push(sec('fxScan', 'Эффект: сканлайны', [
      B('fxScanOn', 'Включить', false),
      N('fxScanOp', 'Сила', 28, 2, 80, { unit: '%', when: when('fxScanOn') }),
      N('fxScanGap', 'Расстояние между строками', 3, 2, 10, { unit: 'px', when: when('fxScanOn') }),
      B('fxScanRoll', 'Бегущая полоса', true, { when: when('fxScanOn') })
    ], 'Строки старого ЭЛТ-монитора поверх фона блока.', true));
    out.push(sec('fxAur', 'Эффект: аврора', [
      B('fxAurOn', 'Включить', false),
      C('fxAurC1', 'Цвет 1', '#7c3aed', { when: when('fxAurOn') }),
      C('fxAurC2', 'Цвет 2', '#06b6d4', { when: when('fxAurOn') }),
      C('fxAurC3', 'Цвет 3', '#ec4899', { when: when('fxAurOn') }),
      N('fxAurOp', 'Яркость', 55, 0, 100, { unit: '%', when: when('fxAurOn') }),
      N('fxAurSpeed', 'Скорость: секунд на цикл', 14, 3, 60, { unit: 'с', when: when('fxAurOn') })
    ], 'Цветные пятна медленно плывут внутри блока поверх заливки — получается «жидкий» переливающийся фон.', true));
    out.push(sec('fxGlow', 'Эффект: свечение', [
      B('fxGlowOn', 'Включить', false),
      C('fxGlowColor', 'Цвет', '#8b5cf6', { when: when('fxGlowOn') }),
      N('fxGlowSize', 'Размер', 24, 2, 120, { unit: 'px', when: when('fxGlowOn') }),
      N('fxGlowSpread', 'Растяжение', 0, -20, 40, { unit: 'px', when: when('fxGlowOn') }),
      N('fxGlowOp', 'Яркость', 60, 0, 100, { unit: '%', when: when('fxGlowOn') }),
      B('fxGlowPulse', 'Пульсация', false, { when: when('fxGlowOn') }),
      N('fxGlowSpeed', 'Период пульсации', 3, 0.8, 12, { unit: 'с', step: 0.1, when: function (v) { return !!v.fxGlowOn && !!v.fxGlowPulse; } }),
      N('fxGlowDepth', 'Глубина пульсации', 45, 5, 90, { unit: '%', when: function (v) { return !!v.fxGlowOn && !!v.fxGlowPulse; } })
    ], 'Ореол вокруг блока. Работает вместе с обычной тенью. В слитой форме чата пульсации нет.'));
    out.push(sec('fxRing', 'Эффект: бегущая рамка', [
      B('fxRingOn', 'Включить', false),
      N('fxRingW', 'Толщина', 2, 0.5, 10, { unit: 'px', step: 0.5, when: when('fxRingOn') }),
      C('fxRingC1', 'Цвет начала', '#22d3ee', { when: when('fxRingOn') }),
      C('fxRingC2', 'Цвет конца', '#d946ef', { when: when('fxRingOn') }),
      N('fxRingLen', 'Длина цветной дуги', 55, 15, 100, { unit: '%', when: when('fxRingOn') }),
      N('fxRingSpeed', 'Скорость: секунд на оборот', 5, 1, 30, { unit: 'с', step: 0.5, when: when('fxRingOn') })
    ], 'Цветная дуга бежит по краю блока. При длине 100% рамка переливается по кругу.', true));
    out.push(sec('fxSheen', 'Эффект: блик', [
      B('fxSheenOn', 'Включить', false),
      N('fxSheenOp', 'Яркость', 22, 2, 100, { unit: '%', when: when('fxSheenOn') }),
      N('fxSheenW', 'Ширина полосы', 30, 10, 80, { unit: '%', when: when('fxSheenOn') }),
      N('fxSheenSpeed', 'Период: секунд между проходами', 6, 1.5, 30, { unit: 'с', step: 0.5, when: when('fxSheenOn') })
    ], 'Световая полоса пробегает по блоку слева направо, потом пауза.', true));
    out.push(sec('fxGrain', 'Эффект: зерно', [
      B('fxGrainOn', 'Включить', false),
      N('fxGrainOp', 'Сила', 14, 1, 60, { unit: '%', when: when('fxGrainOn') })
    ], 'Тонкая плёнка шума поверх фона блока: убирает «пластиковость» градиентов.', true));
    return out;
  }
  SAW.blocks.fx = sections;

  // ——— Расчёт (чистые функции) ———————————————————————————————————————————————
  // Слитая форма включается только у чата в режиме «Отдельные блоки» (у остальных виджетов нет ключа layout).
  function isGoo(v) { return !!v.fxGooOn && v.layout === 'bubbles'; }
  // Слои, которые нужно вставить в блок (слитым блокам слои не нужны: фон рисует общая форма).
  function layers(v) {
    var a = [];
    if (isGoo(v)) return a;
    if (v.fxAurOn) a.push('aur');
    if (v.fxLiqOn) a.push('liq');
    if (v.fxHoloOn) a.push('holo');
    if (v.fxStarsOn) a.push('st');
    if (v.fxGrainOn) a.push('gr');
    if (v.fxScanOn) a.push('sc');
    if (v.fxSheenOn) a.push('sh');
    if (v.fxRingOn) a.push('ring');
    return a;
  }
  function round2(n) { return Math.round(n * 100) / 100; }
  var BLOB_K = [1, 1.31, 1.67, 2.13, 1.13, 1.49, 1.89, 2.39];   // периоды восьми радиусов (в долях «секунд на цикл»)

  // Дописывает в vars (CSS-переменные виджета) всё, что нужно эффектам, и возвращает классы корня.
  // v — очищенные значения (SAW.clean), px — функция «число → "NNpx"» с учётом масштаба виджета.
  // Вызывать после того, как посчитаны --shadow, --rad и --bd.
  function merge(v, px, vars) {
    var rgba = SAW.rgba, anim = [], goo = isGoo(v);

    // свечение: уходит в box-shadow блока (рядом с обычной тенью); пульсация — множитель --fx-gk, который крутится на корне
    var glow = '', pulse = !!v.fxGlowOn && !!v.fxGlowPulse && !goo;
    if (v.fxGlowOn) {
      var kk = pulse ? ' * var(--fx-gk,1)' : '';
      glow = '0 0 calc(' + px(v.fxGlowSize) + kk + ') calc(' + px(v.fxGlowSpread) + kk + ') ' + rgba(v.fxGlowColor, v.fxGlowOp);
    }
    if (pulse) anim.push('sawfx-gk var(--fx-gs) ease-in-out infinite alternate');
    vars['--fx-gs'] = v.fxGlowSpeed + 's';
    vars['--fx-gmin'] = String(round2(1 - v.fxGlowDepth / 100));
    if (glow) {
      var cur = vars['--shadow'];
      vars['--shadow'] = cur && cur !== 'none' ? cur + ',' + glow : glow;
    }

    // жидкая форма: восемь радиусов (по два на угол) меняются каждый со своим периодом — повтор формы не заметен
    vars['--fx-rmin'] = px(v.fxBlobMin); vars['--fx-rmax'] = px(v.fxBlobMax); vars['--fx-bs'] = v.fxBlobSpeed + 's';
    if (v.fxBlobOn) {
      vars['--rad'] = 'var(--fx-r1) var(--fx-r2) var(--fx-r3) var(--fx-r4) / var(--fx-r5) var(--fx-r6) var(--fx-r7) var(--fx-r8)';
      BLOB_K.forEach(function (m, i) { anim.push('sawfx-r' + (i + 1) + ' calc(var(--fx-bs) * ' + m + ') ease-in-out infinite alternate'); });
    }
    vars['--fx-anim'] = anim.length ? anim.join(',') : 'none';

    // слои внутри блока
    vars['--fx-a1'] = v.fxAurC1; vars['--fx-a2'] = v.fxAurC2; vars['--fx-a3'] = v.fxAurC3;
    vars['--fx-aop'] = String(v.fxAurOp / 100); vars['--fx-as'] = v.fxAurSpeed + 's';
    vars['--fx-ll'] = v.fxLiqLevel + '%'; vars['--fx-lc1'] = v.fxLiqC1; vars['--fx-lc2'] = v.fxLiqC2;
    vars['--fx-lop'] = String(v.fxLiqOp / 100); vars['--fx-lw'] = px(v.fxLiqWave); vars['--fx-ls'] = v.fxLiqSpeed + 's';
    vars['--fx-lt'] = v.fxLiqSlosh + 'deg';
    vars['--fx-hop'] = String(v.fxHoloOp / 100); vars['--fx-hs'] = v.fxHoloSpeed + 's';
    vars['--fx-stc'] = v.fxStarsC; vars['--fx-stop'] = String(v.fxStarsOp / 100); vars['--fx-sts'] = v.fxStarsSpeed + 's';
    vars['--fx-stz'] = Math.round(STAR_TILE * Math.sqrt(100 / v.fxStarsDens)) + 'px';
    vars['--fx-scop'] = String(v.fxScanOp / 100); vars['--fx-scp'] = px(v.fxScanGap);
    vars['--fx-scs'] = v.fxScanRoll ? '7s' : '0s';
    vars['--fx-gop'] = String(v.fxGrainOp / 100);
    vars['--fx-sop'] = String(v.fxSheenOp / 100); vars['--fx-ss'] = round2(v.fxSheenSpeed + 2.4) + 's';   // пауза между проходами + сам проход vars['--fx-sw'] = v.fxSheenW + '%';
    vars['--fx-shx'] = Math.round(10000 / v.fxSheenW + 150) + '%';
    vars['--fx-rw'] = px(v.fxRingW); vars['--fx-rs'] = v.fxRingSpeed + 's';
    vars['--fx-bw'] = v.bxBw > 0 ? px(v.bxBw) : '0px';
    var L = v.fxRingLen, c1 = v.fxRingC1, c2 = v.fxRingC2, t1 = rgba(c1, 0), t2 = rgba(c2, 0);
    // только список цветовых остановок: угол --fx-ang крутится на самом слое рамки, а переменная с var() внутри
    // подставилась бы один раз на корне виджета и угол не менялся бы
    vars['--fx-rg'] = L >= 100
      ? c1 + ',' + c2 + ',' + c1
      : t1 + ' 0%,' + c1 + ' ' + round2(L * 0.35) + '%,' + c2 + ' ' + L + '%,' + t2 + ' ' + Math.min(100, L + 8) + '%,' + t2 + ' 100%';

    // слитая форма: тени общей формы (drop-shadow считается по готовому силуэту)
    var ds = [];
    if (goo) {
      if (v.bxShOn) ds.push('drop-shadow(' + px(v.bxShX) + ' ' + px(v.bxShY) + ' ' + px(v.bxShBlur) + ' ' + rgba(v.bxShColor, v.bxShOp) + ')');
      if (v.fxGlowOn) ds.push('drop-shadow(0 0 ' + px(v.fxGlowSize) + ' ' + rgba(v.fxGlowColor, v.fxGlowOp) + ')');
    }
    vars['--fx-goo-ds'] = ds.join(' ');
    // сплошной цвет фона для слитой формы: прозрачность общей формы задаётся отдельно (opacity), иначе перекрытия темнее перемычек
    vars['--fx-goo-bg'] = v.bxFillType === 'gradient'
      ? 'linear-gradient(' + v.bxAngle + 'deg,' + rgba(v.bxFill, 100) + ',' + rgba(v.bxFill2, 100) + ')'
      : v.bxFillType === 'solid' ? rgba(v.bxFill, 100) : 'transparent';
    vars['--fx-goo-op'] = String(v.bxFillType === 'none' ? 0 : v.bxFillOp / 100);

    var cls = ['fx-root'];
    if (goo) cls.push('is-goo');
    return cls;
  }

  // ——— Слитая форма: SVG-фильтр ———————————————————————————————————————————————
  // Фильтр = размытие + «резкость по прозрачности»: там, где размытые края соседних блоков складываются, получается перемычка.
  // Цвета не трогаются (матрица меняет только прозрачность), поэтому градиент заливки сохраняется.
  var SVGNS = 'http://www.w3.org/2000/svg';
  var GOO_A = 24;                                    // крутизна края
  function gooParams(v, k) {
    var t = 0.5 - (v.fxGooMerge / 100) * 0.35;       // порог: 0,5 — края там же, где были; ниже — форма «разбухает» и тянет перемычки
    return { sd: round2(v.fxGooBlur * k), a: GOO_A, b: -round2(GOO_A * t) };
  }
  function gooUpdate(svg, v, k) {
    var p = gooParams(v, k);
    svg.querySelector('feGaussianBlur').setAttribute('stdDeviation', String(p.sd));
    svg.querySelector('feColorMatrix').setAttribute('values', '1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 0 0 ' + p.a + ' ' + p.b);
  }
  function gooSvg(doc, id, v, k) {
    var svg = doc.createElementNS(SVGNS, 'svg');
    svg.setAttribute('width', '0'); svg.setAttribute('height', '0'); svg.setAttribute('aria-hidden', 'true');
    svg.setAttribute('class', 'sawfx-defs');
    var f = doc.createElementNS(SVGNS, 'filter');
    f.setAttribute('id', id); f.setAttribute('x', '-15%'); f.setAttribute('y', '-15%'); f.setAttribute('width', '130%'); f.setAttribute('height', '130%');
    f.setAttribute('color-interpolation-filters', 'sRGB');
    var b = doc.createElementNS(SVGNS, 'feGaussianBlur'); b.setAttribute('in', 'SourceGraphic');
    var m = doc.createElementNS(SVGNS, 'feColorMatrix'); m.setAttribute('type', 'matrix');
    f.appendChild(b); f.appendChild(m); svg.appendChild(f);
    gooUpdate(svg, v, k);
    return svg;
  }

  // ——— Слои внутри блока ——————————————————————————————————————————————————
  function mk(doc, cls) { var e = doc.createElement('div'); e.className = cls; return e; }
  // Жидкость: тело (градиент) + две волны (маска-синусоида, едет на один период) + пузырьки.
  // Пузырёк — «дорожка» высотой во всю жидкость: она целиком уезжает вверх (translateY(-100%)), а точка внизу дорожки
  // доезжает до поверхности. Так пузырьки двигаются одним transform, без анимации высоты.
  function liquid(doc, v) {
    var lq = mk(doc, 'sawfx-lq');
    lq.appendChild(mk(doc, 'sawfx-lq-b'));
    lq.appendChild(mk(doc, 'sawfx-lq-w sawfx-lq-w1'));
    lq.appendChild(mk(doc, 'sawfx-lq-w sawfx-lq-w2'));
    var box = mk(doc, 'sawfx-lqb'), n = v.fxLiqBub | 0, i, t, seed = 7;
    function rnd() { seed = (seed * 9301 + 49297) % 233280; return seed / 233280; }   // свой счётчик: вид не «прыгает» при пересборке
    for (i = 0; i < n; i++) {
      t = mk(doc, 'sawfx-bt');
      t.style.setProperty('--bx', Math.round(6 + rnd() * 86) + '%');
      t.style.setProperty('--bz', (3 + Math.round(rnd() * 6)) + 'px');
      t.style.setProperty('--bd', (4 + rnd() * 5).toFixed(1) + 's');
      t.style.setProperty('--bl', (-rnd() * 9).toFixed(1) + 's');
      t.style.setProperty('--bw', Math.round((rnd() - 0.5) * 22) + 'px');
      box.appendChild(t);
    }
    var wrap = mk(doc, 'sawfx-lqw');
    wrap.appendChild(lq); wrap.appendChild(box);
    return wrap;
  }

  // Ставит (или убирает) слои эффектов в блоке. Слои лежат ПОД содержимым (z-index:-1 внутри изолированного блока),
  // поэтому текст и значки всегда сверху. Повторный вызов заменяет слои.
  function decorate(host, v) {
    var doc = host.ownerDocument || document, i, kids = host.children;
    for (i = kids.length - 1; i >= 0; i--) if (kids[i].className === 'sawfx') host.removeChild(kids[i]);
    var kinds = layers(v);
    if (!kinds.length) { host.classList.remove('saw-box'); return; }
    host.classList.add('saw-box');
    var wrap = mk(doc, 'sawfx'), clip = mk(doc, 'sawfx-clip');
    wrap.setAttribute('aria-hidden', 'true');
    if (kinds.indexOf('aur') >= 0) { clip.appendChild(mk(doc, 'sawfx-b sawfx-b1')); clip.appendChild(mk(doc, 'sawfx-b sawfx-b2')); clip.appendChild(mk(doc, 'sawfx-b sawfx-b3')); }
    if (kinds.indexOf('liq') >= 0) clip.appendChild(liquid(doc, v));
    if (kinds.indexOf('holo') >= 0) clip.appendChild(mk(doc, 'sawfx-ho'));
    if (kinds.indexOf('st') >= 0) { clip.appendChild(mk(doc, 'sawfx-st sawfx-st1')); clip.appendChild(mk(doc, 'sawfx-st sawfx-st2')); }
    if (kinds.indexOf('gr') >= 0) clip.appendChild(mk(doc, 'sawfx-gr'));
    if (kinds.indexOf('sc') >= 0) clip.appendChild(mk(doc, 'sawfx-sc'));
    if (kinds.indexOf('sh') >= 0) { clip.appendChild(mk(doc, 'sawfx-sp')); clip.appendChild(mk(doc, 'sawfx-sh')); }   // статичный блик по верхней кромке + медленный проход
    if (clip.firstChild) wrap.appendChild(clip);
    if (kinds.indexOf('ring') >= 0) wrap.appendChild(mk(doc, 'sawfx-ring'));
    host.insertBefore(wrap, host.firstChild);
  }

  // ——— Стили страницы (один раз на страницу) ——————————————————————————————————
  // Шум — маленькая картинка SVG прямо в коде (внешних файлов нет; CSP оверлея разрешает data:).
  var GRAIN = "<svg xmlns='http://www.w3.org/2000/svg' width='160' height='160'><filter id='n' x='0' y='0' width='100%' height='100%'>" +
    "<feTurbulence type='fractalNoise' baseFrequency='.85' numOctaves='2' stitchTiles='stitch'/>" +
    "<feColorMatrix values='0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  0 0 0 1.1 -.3'/></filter><rect width='100%' height='100%' filter='url(%23n)'/></svg>";
  // Маска волны: один период синусоиды (растягивается по ширине слоя, поэтому сдвиг на половину слоя = ровно один период).
  var WAVE = 'url("data:image/svg+xml;utf8,<svg xmlns=\'http://www.w3.org/2000/svg\' viewBox=\'0 0 100 20\' preserveAspectRatio=\'none\'><path d=\'M0,20V10C16,2 34,2 50,10S84,18 100,10V20Z\'/></svg>")';
  // Маска звёзд: плитка со звёздами разного размера (расставлены по детерминированному счётчику, поэтому небо всегда одинаковое).
  var STAR_TILE = 160;
  var STARS = (function () {
    var seed = 11, i, out = '';
    function rnd() { seed = (seed * 9301 + 49297) % 233280; return seed / 233280; }
    for (i = 0; i < 15; i++) {
      var x = Math.round(rnd() * STAR_TILE), y = Math.round(rnd() * STAR_TILE), r = (0.6 + rnd() * 1.1).toFixed(1);
      out += "<circle cx='" + x + "' cy='" + y + "' r='" + r + "'/>";
      if (i % 5 === 0) out += "<path d='M" + (x - 3.5) + "," + y + "h7M" + x + "," + (y - 3.5) + "v7' stroke='black' stroke-width='.6'/>";
    }
    return 'url("data:image/svg+xml;utf8,<svg xmlns=\'http://www.w3.org/2000/svg\' width=\'' + STAR_TILE + '\' height=\'' + STAR_TILE + '\'>' + out + '</svg>")';
  })();
  var CSS = [
    // зарегистрированные переменные: только так браузер умеет плавно менять их внутри анимации
    '@property --fx-gk{syntax:"<number>";inherits:true;initial-value:1}',
    '@property --fx-ang{syntax:"<angle>";inherits:false;initial-value:0deg}',
    '@property --fx-r1{syntax:"<length>";inherits:true;initial-value:16px}',
    '@property --fx-r2{syntax:"<length>";inherits:true;initial-value:16px}',
    '@property --fx-r3{syntax:"<length>";inherits:true;initial-value:16px}',
    '@property --fx-r4{syntax:"<length>";inherits:true;initial-value:16px}',
    '@property --fx-r5{syntax:"<length>";inherits:true;initial-value:16px}',
    '@property --fx-r6{syntax:"<length>";inherits:true;initial-value:16px}',
    '@property --fx-r7{syntax:"<length>";inherits:true;initial-value:16px}',
    '@property --fx-r8{syntax:"<length>";inherits:true;initial-value:16px}',
    '.fx-root{animation:var(--fx-anim,none)}',
    '@keyframes sawfx-gk{from{--fx-gk:var(--fx-gmin,.55)}to{--fx-gk:1}}',
    '@keyframes sawfx-r1{from{--fx-r1:var(--fx-rmin)}to{--fx-r1:var(--fx-rmax)}}',
    '@keyframes sawfx-r2{from{--fx-r2:var(--fx-rmax)}to{--fx-r2:var(--fx-rmin)}}',
    '@keyframes sawfx-r3{from{--fx-r3:var(--fx-rmin)}to{--fx-r3:var(--fx-rmax)}}',
    '@keyframes sawfx-r4{from{--fx-r4:var(--fx-rmax)}to{--fx-r4:var(--fx-rmin)}}',
    '@keyframes sawfx-r5{from{--fx-r5:var(--fx-rmax)}to{--fx-r5:var(--fx-rmin)}}',
    '@keyframes sawfx-r6{from{--fx-r6:var(--fx-rmin)}to{--fx-r6:var(--fx-rmax)}}',
    '@keyframes sawfx-r7{from{--fx-r7:var(--fx-rmax)}to{--fx-r7:var(--fx-rmin)}}',
    '@keyframes sawfx-r8{from{--fx-r8:var(--fx-rmin)}to{--fx-r8:var(--fx-rmax)}}',
    // слои
    '.saw-box{position:relative;isolation:isolate}',
    '.sawfx{position:absolute;left:0;top:0;right:0;bottom:0;border-radius:inherit;pointer-events:none;z-index:-1}',
    '.sawfx-clip{position:absolute;left:0;top:0;right:0;bottom:0;border-radius:inherit;overflow:hidden;isolation:isolate}',
    '.sawfx-b{position:absolute;border-radius:50%;opacity:var(--fx-aop,.5);will-change:transform}',
    '.sawfx-b1{left:-15%;top:-70%;width:70%;height:200%;background:radial-gradient(closest-side,var(--fx-a1),transparent);animation:sawfx-d1 var(--fx-as) ease-in-out infinite alternate}',
    '.sawfx-b2{right:-15%;top:-40%;width:65%;height:190%;background:radial-gradient(closest-side,var(--fx-a2),transparent);animation:sawfx-d2 calc(var(--fx-as)*1.3) ease-in-out infinite alternate}',
    '.sawfx-b3{left:20%;bottom:-90%;width:60%;height:190%;background:radial-gradient(closest-side,var(--fx-a3),transparent);animation:sawfx-d3 calc(var(--fx-as)*1.7) ease-in-out infinite alternate}',
    '@keyframes sawfx-d1{from{transform:translate(0,0) scale(1)}to{transform:translate(55%,25%) scale(1.25)}}',
    '@keyframes sawfx-d2{from{transform:translate(0,10%) scale(1.15)}to{transform:translate(-60%,-20%) scale(.9)}}',
    '@keyframes sawfx-d3{from{transform:translate(-30%,0) scale(.9)}to{transform:translate(50%,-15%) scale(1.2)}}',
    // жидкость
    '.sawfx-lqw{position:absolute;left:0;top:0;right:0;bottom:0}',
    '.sawfx-lq{position:absolute;left:-25%;right:-25%;top:calc(100% - var(--fx-ll,50%));bottom:-60%;transform-origin:50% 0;opacity:var(--fx-lop,.65);' +
      'animation:sawfx-slosh calc(var(--fx-ls,7s) * 1.7) ease-in-out infinite alternate;transition:top 1.4s cubic-bezier(.4,0,.2,1);will-change:transform}',
    '.sawfx-lq-b{position:absolute;left:0;top:0;right:0;bottom:0;background:linear-gradient(180deg,var(--fx-lc1,#38bdf8),var(--fx-lc2,#1d4ed8))}',
    '.sawfx-lq-b:after{content:\"\";position:absolute;left:0;top:0;right:0;height:42%;background:linear-gradient(180deg,rgba(255,255,255,.3),rgba(255,255,255,0))}',
    '.sawfx-lq-w{position:absolute;left:0;width:200%;height:var(--fx-lw,10px);bottom:calc(100% - 1px);background:var(--fx-lc1,#38bdf8);' +
      '-webkit-mask:' + WAVE + ' 0 0/50% 100% repeat-x;mask:' + WAVE + ' 0 0/50% 100% repeat-x;will-change:transform}',
    '.sawfx-lq-w1{animation:sawfx-wv var(--fx-ls,7s) linear infinite}',
    '.sawfx-lq-w2{opacity:.5;height:calc(var(--fx-lw,10px) * 1.45);animation:sawfx-wv calc(var(--fx-ls,7s) * 1.45) linear infinite reverse;animation-delay:calc(var(--fx-ls,7s) * -.4)}',
    '@keyframes sawfx-wv{from{transform:translateX(0)}to{transform:translateX(-50%)}}',
    '@keyframes sawfx-slosh{from{transform:rotate(calc(var(--fx-lt,3deg) * -1)) translateY(-1.5%)}to{transform:rotate(var(--fx-lt,3deg)) translateY(1.5%)}}',
    '.sawfx-lqb{position:absolute;left:0;right:0;bottom:0;height:var(--fx-ll,50%);overflow:hidden;transition:height 1.4s cubic-bezier(.4,0,.2,1)}',
    '.sawfx-bt{position:absolute;bottom:0;height:100%;left:var(--bx,50%);width:var(--bz,5px);animation:sawfx-rise var(--bd,6s) linear var(--bl,0s) infinite;will-change:transform}',
    '.sawfx-bt:after{content:\"\";position:absolute;left:0;bottom:0;width:100%;height:var(--bz,5px);border-radius:50%;background:rgba(255,255,255,.22);box-shadow:inset 0 0 0 1px rgba(255,255,255,.55)}',
    '@keyframes sawfx-rise{0%{transform:translate(0,0);opacity:0}12%{opacity:1}80%{opacity:1}100%{transform:translate(var(--bw,0px),-100%);opacity:0}}',
    // голограмма
    '.sawfx-ho{position:absolute;top:0;bottom:0;left:0;width:300%;opacity:var(--fx-hop,.28);' +
      'background:linear-gradient(105deg,#ff6ec7 0%,#ffd86e 8%,#7dffb3 16%,#6ec7ff 25%,#b38bff 33%,#ff6ec7 41.6%,#ffd86e 50%,#7dffb3 58%,#6ec7ff 66%,#b38bff 75%,#ff6ec7 83%,#ffd86e 91%,#7dffb3 100%);' +
      'animation:sawfx-ho var(--fx-hs,12s) linear infinite;will-change:transform}',
    '@keyframes sawfx-ho{from{transform:translateX(0)}to{transform:translateX(-33.333%)}}',
    // звёзды: маска-«плитка» из точек, цвет задаётся фоном; две копии мерцают в противофазе
    '.sawfx-st{position:absolute;left:0;top:0;right:0;bottom:0;background:var(--fx-stc,#fff);opacity:var(--fx-stop,.75);' +
      '-webkit-mask:' + STARS + ' 0 0/var(--fx-stz,200px) var(--fx-stz,200px) repeat;mask:' + STARS + ' 0 0/var(--fx-stz,200px) var(--fx-stz,200px) repeat}',
    '.sawfx-st1{animation:sawfx-tw var(--fx-sts,4s) ease-in-out infinite alternate}',
    '.sawfx-st2{-webkit-mask-position:37% 61%;mask-position:37% 61%;animation:sawfx-tw calc(var(--fx-sts,4s) * 1.37) ease-in-out infinite alternate-reverse}',
    '@keyframes sawfx-tw{from{opacity:calc(var(--fx-stop,.75) * .15)}to{opacity:var(--fx-stop,.75)}}',
    // сканлайны
    '.sawfx-sc{position:absolute;left:0;top:0;right:0;bottom:0;background:repeating-linear-gradient(180deg,rgba(0,0,0,var(--fx-scop,.28)) 0,rgba(0,0,0,var(--fx-scop,.28)) 1px,transparent 1px,transparent var(--fx-scp,3px));overflow:hidden}',
    '.sawfx-sc:after{content:\"\";position:absolute;left:0;right:0;top:0;height:35%;background:linear-gradient(180deg,rgba(255,255,255,0),rgba(255,255,255,.07),rgba(255,255,255,0));' +
      'animation:sawfx-roll var(--fx-scs,7s) linear infinite;will-change:transform}',
    '@keyframes sawfx-roll{from{transform:translateY(-100%)}to{transform:translateY(300%)}}',
    '.sawfx-gr{position:absolute;left:0;top:0;right:0;bottom:0;opacity:var(--fx-gop,.14);background-image:url("data:image/svg+xml;utf8,' + GRAIN + '");background-size:160px 160px}',
    '.sawfx-sp{position:absolute;left:0;top:0;right:0;bottom:0;background:linear-gradient(180deg,rgba(255,255,255,calc(var(--fx-sop,.28) * .42)) 0,rgba(255,255,255,0) 46%);box-shadow:inset 0 1px 0 rgba(255,255,255,calc(var(--fx-sop,.28) * .75))}',
    '.sawfx-sh{position:absolute;top:-15%;bottom:-15%;left:0;width:calc(var(--fx-sw,30%) * 1.5);' +
      'background:linear-gradient(100deg,rgba(255,255,255,0) 0,rgba(255,255,255,calc(var(--fx-sop,.28) * .22)) 20%,rgba(255,255,255,calc(var(--fx-sop,.28) * .8)) 40%,rgba(255,255,255,calc(var(--fx-sop,.28) * 1.45)) 50%,rgba(255,255,255,calc(var(--fx-sop,.28) * .8)) 60%,rgba(255,255,255,calc(var(--fx-sop,.28) * .22)) 80%,rgba(255,255,255,0) 100%);' +
      'transform:translateX(-150%) skewX(-14deg);animation:sawfx-sh var(--fx-ss,8s) cubic-bezier(.45,0,.25,1) infinite;will-change:transform}',
    '@keyframes sawfx-sh{0%{transform:translateX(-150%) skewX(-14deg)}30%,100%{transform:translateX(var(--fx-shx,450%)) skewX(-14deg)}}',
    '.sawfx-ring{position:absolute;left:calc(var(--fx-bw,0px)*-1);top:calc(var(--fx-bw,0px)*-1);right:calc(var(--fx-bw,0px)*-1);bottom:calc(var(--fx-bw,0px)*-1);' +
      'border-radius:inherit;padding:var(--fx-rw,2px);background:conic-gradient(from var(--fx-ang),var(--fx-rg));' +
      '-webkit-mask:linear-gradient(#000 0 0) content-box,linear-gradient(#000 0 0);-webkit-mask-composite:xor;mask:linear-gradient(#000 0 0) content-box exclude,linear-gradient(#000 0 0);' +
      'animation:sawfx-ang var(--fx-rs,5s) linear infinite}',
    '@keyframes sawfx-ang{to{--fx-ang:360deg}}',
    '.sawfx-defs{position:absolute;width:0;height:0;overflow:hidden;pointer-events:none}'
  ].join('\n');
  function ensureCss(doc) {
    if (doc.getElementById('sawfx-css')) return;
    var st = doc.createElement('style');
    st.id = 'sawfx-css'; st.textContent = CSS;
    (doc.head || doc.documentElement).appendChild(st);
  }

  // ——— Готовые «образы» (библиотека стилей) ————————————————————————————————————
  // Образ — набор общих значений (ключи bx*, fx*, ac, ff, tcol, tcol2). Из образов собираются и готовые стили виджетов,
  // и готовые образы «Общего стиля». tcol — «цвет основного текста», tcol2 — «цвет второго текста» (ник, исполнитель, сумма):
  // у каждого виджета они называются по-своему (см. def.themeMap и lookPresets).
  // Образ может нести: cat — категория, desc — подпись, ext — свои дополнения для виджетов { chat, player, goal },
  // only — список виджетов, у которых образ имеет смысл (например, слияние капель есть только у чата).
  // Основная часть библиотеки — в wlooks.js (addLooks); здесь — несколько базовых образов.
  var CATS = [['all', 'Все'], ['glass', 'Стекло'], ['liquid', 'Жидкость'], ['neon', 'Неон'], ['nature', 'Природа и космос'],
    ['retro', 'Ретро'], ['sweet', 'Яркие и сладкие'], ['calm', 'Спокойные и строгие']];
  var LOOKS = [
    { id: 'glass', cat: 'glass', name: 'Жидкое стекло', values: {
      ac: '#8ab4ff', bxFill: '#14141f', bxFillOp: 42, bxBw: 1, bxBc: '#ffffff', bxBop: 26, bxR: 28,
      bxShOn: true, bxShY: 10, bxShBlur: 30, bxShOp: 40, bxInOn: true, bxInOp: 20, bxInY: 1,
      fxBlobOn: true, fxBlobMin: 18, fxBlobMax: 34, fxBlobSpeed: 9,
      fxAurOn: true, fxAurC1: '#6366f1', fxAurC2: '#22d3ee', fxAurC3: '#a78bfa', fxAurOp: 32, fxAurSpeed: 16,
      fxSheenOn: true, fxSheenOp: 16, fxSheenSpeed: 9 }, ext: { chat: { gap: 12, bxPr: 22 } } },
    { id: 'neon', cat: 'neon', name: 'Неоновая рамка', values: {
      ac: '#22d3ee', bxFill: '#07070d', bxFillOp: 82, bxBw: 0, bxR: 14,
      fxGlowOn: true, fxGlowColor: '#22d3ee', fxGlowSize: 22, fxGlowOp: 55, fxGlowPulse: true, fxGlowSpeed: 3.2, fxGlowDepth: 45,
      fxRingOn: true, fxRingW: 2, fxRingC1: '#22d3ee', fxRingC2: '#e879f9', fxRingLen: 55, fxRingSpeed: 5 },
      ext: { chat: { gap: 12 }, goal: { kind: 'ring' } } },
    { id: 'aurora', cat: 'nature', name: 'Аврора', values: {
      ac: '#34d399', bxFill: '#0b1020', bxFillOp: 88, bxBw: 1, bxBc: '#ffffff', bxBop: 14, bxR: 22,
      fxAurOn: true, fxAurC1: '#34d399', fxAurC2: '#3b82f6', fxAurC3: '#a855f7', fxAurOp: 60, fxAurSpeed: 12,
      fxGrainOn: true, fxGrainOp: 10,
      fxGlowOn: true, fxGlowColor: '#3b82f6', fxGlowSize: 18, fxGlowOp: 28 }, ext: { chat: { gap: 12, bxPr: 22 } } },
    { id: 'drops', cat: 'liquid', name: 'Капли', only: ['chat'], desc: 'Соседние сообщения сливаются', values: {
      ac: '#c4b5fd', bxFillType: 'gradient', bxFill: '#6d28d9', bxFill2: '#4f46e5', bxAngle: 135, bxFillOp: 92, bxBw: 0, bxR: 22,
      bxShOn: true, bxShY: 8, bxShBlur: 22, bxShColor: '#4c1d95', bxShOp: 45,
      fxGooOn: true, fxGooBlur: 9, fxGooMerge: 72,
      fxBlobOn: true, fxBlobMin: 14, fxBlobMax: 30, fxBlobSpeed: 10 },
      ext: { chat: { gap: 6, bxPt: 10, bxPb: 10, bxPr: 22, bxPl: 20, nameColorMode: 'fixed', nameColor: '#ffffff' } } },
    { id: 'candy', cat: 'sweet', name: 'Карамель', values: {
      ac: '#7a2a55', tcol: '#3b0d27', tcol2: '#7a2a55',
      bxFillType: 'gradient', bxFill: '#ff7ab6', bxFill2: '#ffb36b', bxAngle: 120, bxFillOp: 96,
      bxBw: 3, bxBc: '#ffffff', bxBop: 80, bxR: 30,
      bxShOn: true, bxShY: 7, bxShBlur: 0, bxShColor: '#c2417c', bxShOp: 55,
      fxSheenOn: true, fxSheenOp: 32, fxSheenSpeed: 7 }, ext: { chat: { gap: 12, fw: '800' }, goal: { kind: 'segments' } } },
    { id: 'terminal', cat: 'retro', name: 'Терминал', values: {
      ac: '#4ade80', ff: 'mono', tcol: '#86efac', tcol2: '#4ade80', bxFill: '#031208', bxFillOp: 90, bxBw: 1, bxBc: '#22c55e', bxBop: 70, bxR: 4,
      fxGlowOn: true, fxGlowColor: '#22c55e', fxGlowSize: 12, fxGlowOp: 35,
      fxGrainOn: true, fxGrainOp: 18 }, ext: { chat: { gap: 6, fs: 17, nameSize: 15 }, goal: { kind: 'segments' } } },
    { id: 'minimal', cat: 'calm', name: 'Минимализм', values: {
      ac: '#ffffff', bxFill: '#000000', bxFillOp: 55, bxBw: 0, bxR: 10, bxShOn: false, bxInOn: false } }
  ];
  // Цвет текста, читаемый на заливке hex: белый или почти чёрный — тот, у кого контраст больше (порог — относительная яркость 0,179).
  function lum(hex) {
    var c = [1, 3, 5].map(function (i) { var x = parseInt(hex.slice(i, i + 2), 16) / 255; return x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4); });
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
  }
  function onColor(hex) { return /^#[0-9a-fA-F]{6}$/.test(hex) && lum(hex) > 0.179 ? '#0b0b10' : '#ffffff'; }
  function lookById(id) { return LOOKS.filter(function (l) { return l.id === id; })[0] || null; }
  // Добавить образы в библиотеку (wlooks.js). Повтор id — ошибка: так опечатка не затрёт чужой образ.
  function addLooks(list) {
    list.forEach(function (l) {
      if (lookById(l.id)) throw new Error('SAW.fx.addLooks: образ «' + l.id + '» уже есть');
      LOOKS.push(l);
    });
  }
  // keys: строка (ключ цвета текста) или { tcol: ключ | [ключи], tcol2: … } — как цвета текста называются у этого виджета.
  function look(id, keys, extra) {
    var l = lookById(id), out = {};
    if (!l) throw new Error('SAW.fx.look: нет образа «' + id + '»');
    var map = typeof keys === 'string' ? { tcol: keys } : (keys || {});
    Object.keys(l.values).forEach(function (k) {
      if (k === 'tcol' || k === 'tcol2') {
        [].concat(map[k] || []).forEach(function (wk) { out[wk] = l.values[k]; });
      } else out[k] = l.values[k];
    });
    Object.keys(extra || {}).forEach(function (k) { out[k] = extra[k]; });
    return out;
  }
  // Готовые стили виджета wid из библиотеки: base(l) — общие дополнения виджета (например, «отдельные блоки» у чата),
  // затем свои дополнения образа ext[wid]. Образы с only, где виджета нет, пропускаются.
  function lookPresets(wid, keys, base) {
    return LOOKS.filter(function (l) { return !l.only || l.only.indexOf(wid) >= 0; }).map(function (l) {
      // порядок: основа виджета → значения образа → свои дополнения образа для этого виджета
      var vals = Object.assign({}, typeof base === 'function' ? base(l) : base, look(l.id, keys), (l.ext || {})[wid]);
      if (wid !== 'chat') Object.keys(vals).forEach(function (k) { if (k.indexOf('fxGoo') === 0) delete vals[k]; });   // слияние капель есть только у чата
      return { id: 'fx-' + l.id, name: l.name, cat: l.cat || 'calm', desc: l.desc || '', values: vals };
    });
  }

  SAW.fx = {
    sections: sections, merge: merge, decorate: decorate, layers: layers, isGoo: isGoo, ensureCss: ensureCss, css: CSS,
    goo: { svg: gooSvg, update: gooUpdate, params: gooParams },
    LOOKS: LOOKS, CATS: CATS, lookById: lookById, look: look, addLooks: addLooks, lookPresets: lookPresets, onColor: onColor
  };
})(typeof window !== 'undefined' ? window : globalThis);
