/* wlooks.js — БИБЛИОТЕКА ОБРАЗОВ (SAW.fx.LOOKS).
   Образ — готовый вид блока: заливка, рамка, углы, тень, цвета текста и набор эффектов (wfx.js). Из каждого образа
   автоматически получаются:
     • готовый стиль «Чата», «Плеера» и «Цели донатов» (SAW.fx.lookPresets — см. wchat.js, wplayer.js, wgoal.js);
     • готовый образ «Общего стиля» (wtheme.js): один клик — и все виджеты в одном стиле.
   Здесь нет ни Tauri, ни сети: файл нужен только окну программы (оверлею OBS библиотека не нужна — он получает
   готовые значения). Подключается СРАЗУ ПОСЛЕ wfx.js и ДО виджетов.

   Как добавить свой образ: одна запись { id, cat, name, desc, values, ext?, only? }.
     cat    — категория из SAW.fx.CATS (glass, liquid, neon, nature, retro, sweet, calm)
     values — общие ключи: ac, ff, tcol (основной текст), tcol2 (второй текст), bx* (блок), fx* (эффекты)
     ext    — дополнения для отдельных виджетов: { chat: {…}, player: {…}, goal: {…} }
     only   — список виджетов, где образ имеет смысл
   Светлые образы обязаны задавать tcol и tcol2 (тёмный текст), иначе текст не прочитать. */
(function (root) {
  'use strict';
  var SAW = root.SAW;
  if (!SAW || !SAW.fx) throw new Error('wlooks.js: сначала подключите wstyle.js и wfx.js');

  SAW.fx.addLooks([
    // ——— Жидкость: внутри блока налита жидкость, форма «дышит» ————————————————————————————
    { id: 'ocean', cat: 'liquid', name: 'Океан', desc: 'Волны и пузырьки', values: {
      ac: '#7dd3fc', tcol2: '#bae6fd', bxFill: '#06162f', bxFillOp: 82, bxBw: 1, bxBc: '#7dd3fc', bxBop: 28, bxR: 26,
      bxShOn: true, bxShY: 8, bxShBlur: 22, bxShOp: 40,
      fxBlobOn: true, fxBlobMin: 16, fxBlobMax: 34, fxBlobSpeed: 9,
      fxLiqOn: true, fxLiqLevel: 48, fxLiqC1: '#38bdf8', fxLiqC2: '#0c4a9e', fxLiqOp: 70, fxLiqWave: 11, fxLiqSpeed: 6, fxLiqSlosh: 3, fxLiqBub: 7,
      fxGlowOn: true, fxGlowColor: '#0ea5e9', fxGlowSize: 18, fxGlowOp: 25 } },
    { id: 'lava', cat: 'liquid', name: 'Лава-лампа', desc: 'Тягучая, с сильным покачиванием', values: {
      ac: '#ff8fb1', tcol2: '#ffc2d6', bxFill: '#1a0b2e', bxFillOp: 90, bxBw: 1, bxBc: '#ff8fb1', bxBop: 22, bxR: 30,
      fxBlobOn: true, fxBlobMin: 20, fxBlobMax: 46, fxBlobSpeed: 7,
      fxLiqOn: true, fxLiqLevel: 62, fxLiqC1: '#ff5e8a', fxLiqC2: '#ff9a3c', fxLiqOp: 80, fxLiqWave: 14, fxLiqSpeed: 9, fxLiqSlosh: 5, fxLiqBub: 6,
      fxGlowOn: true, fxGlowColor: '#ff5e8a', fxGlowSize: 20, fxGlowOp: 30 } },
    { id: 'potion', cat: 'liquid', name: 'Зелье', desc: 'Кипит пузырьками', values: {
      ac: '#bef264', tcol2: '#d9f99d', bxFill: '#07140d', bxFillOp: 90, bxBw: 1, bxBc: '#a3e635', bxBop: 30, bxR: 22,
      fxBlobOn: true, fxBlobMin: 12, fxBlobMax: 26, fxBlobSpeed: 8,
      fxLiqOn: true, fxLiqLevel: 55, fxLiqC1: '#a3e635', fxLiqC2: '#15803d', fxLiqOp: 75, fxLiqWave: 9, fxLiqSpeed: 5, fxLiqSlosh: 4, fxLiqBub: 12,
      fxGlowOn: true, fxGlowColor: '#84cc16', fxGlowSize: 20, fxGlowOp: 38, fxGlowPulse: true, fxGlowSpeed: 3, fxGlowDepth: 40 } },
    { id: 'latte', cat: 'liquid', name: 'Латте', desc: 'Светлый, с кофейной волной', values: {
      ac: '#8a5a34', tcol: '#3a2312', tcol2: '#8a5a34', bxFill: '#f6ead9', bxFillOp: 97, bxBw: 2, bxBc: '#c79a6b', bxBop: 65, bxR: 28,
      bxShOn: true, bxShY: 6, bxShBlur: 18, bxShColor: '#5a3a1f', bxShOp: 30,
      fxBlobOn: true, fxBlobMin: 22, fxBlobMax: 38, fxBlobSpeed: 10,
      fxLiqOn: true, fxLiqLevel: 28, fxLiqC1: '#c08a5a', fxLiqC2: '#7a4a2a', fxLiqOp: 80, fxLiqWave: 8, fxLiqSpeed: 8, fxLiqSlosh: 2, fxLiqBub: 4 } },
    { id: 'lemonade', cat: 'liquid', name: 'Лимонад', desc: 'Светлый, много пузырьков', values: {
      ac: '#a16207', tcol: '#4a3200', tcol2: '#a16207', bxFill: '#fffbe0', bxFillOp: 97, bxBw: 2, bxBc: '#facc15', bxBop: 90, bxR: 30,
      bxShOn: true, bxShY: 6, bxShBlur: 16, bxShColor: '#a16207', bxShOp: 25,
      fxBlobOn: true, fxBlobMin: 22, fxBlobMax: 40, fxBlobSpeed: 8,
      fxLiqOn: true, fxLiqLevel: 36, fxLiqC1: '#fde047', fxLiqC2: '#f59e0b', fxLiqOp: 85, fxLiqWave: 8, fxLiqSpeed: 5, fxLiqSlosh: 3, fxLiqBub: 12,
      fxSheenOn: true, fxSheenOp: 30, fxSheenSpeed: 8 } },
    { id: 'mercury', cat: 'liquid', name: 'Ртуть', desc: 'Тяжёлый серебристый металл', values: {
      ac: '#e2e8f0', tcol2: '#cbd5e1', bxFillType: 'gradient', bxFill: '#3a3f4a', bxFill2: '#12151c', bxAngle: 160, bxFillOp: 96, bxBw: 1, bxBc: '#ffffff', bxBop: 35, bxR: 30,
      bxShOn: true, bxShY: 8, bxShBlur: 20, bxShOp: 45, bxInOn: true, bxInOp: 22, bxInY: 1,
      fxBlobOn: true, fxBlobMin: 20, fxBlobMax: 42, fxBlobSpeed: 12,
      fxLiqOn: true, fxLiqLevel: 36, fxLiqC1: '#f1f5f9', fxLiqC2: '#64748b', fxLiqOp: 55, fxLiqWave: 7, fxLiqSpeed: 11, fxLiqSlosh: 2, fxLiqBub: 0,
      fxSheenOn: true, fxSheenOp: 24, fxSheenSpeed: 7 } },
    { id: 'slime', cat: 'liquid', name: 'Слайм', desc: 'Густая зелёная масса (в чате — слияние)', values: {
      ac: '#14532d', tcol: '#052e16', tcol2: '#14532d', bxFillType: 'gradient', bxFill: '#a3e635', bxFill2: '#22c55e', bxAngle: 150, bxFillOp: 97, bxBw: 0, bxR: 24,
      bxShOn: true, bxShY: 8, bxShBlur: 0, bxShColor: '#14532d', bxShOp: 50,
      fxGooOn: true, fxGooBlur: 10, fxGooMerge: 80,
      fxBlobOn: true, fxBlobMin: 14, fxBlobMax: 36, fxBlobSpeed: 8,
      fxGlowOn: true, fxGlowColor: '#a3e635', fxGlowSize: 16, fxGlowOp: 35 },
      ext: { chat: { gap: 6, bxPt: 10, bxPb: 10, bxPr: 22, bxPl: 20 } } },
    { id: 'berry', cat: 'liquid', name: 'Ягодный смузи', desc: 'Густой, розовый', values: {
      ac: '#f9a8d4', tcol2: '#fbcfe8', bxFillType: 'gradient', bxFill: '#4a044e', bxFill2: '#831843', bxAngle: 160, bxFillOp: 94, bxBw: 1, bxBc: '#f9a8d4', bxBop: 25, bxR: 28,
      bxShOn: true, bxShY: 8, bxShBlur: 22, bxShColor: '#500724', bxShOp: 50,
      fxBlobOn: true, fxBlobMin: 16, fxBlobMax: 36, fxBlobSpeed: 9,
      fxLiqOn: true, fxLiqLevel: 42, fxLiqC1: '#f472b6', fxLiqC2: '#be185d', fxLiqOp: 70, fxLiqWave: 12, fxLiqSpeed: 7, fxLiqSlosh: 4, fxLiqBub: 8 } },
    { id: 'oil', cat: 'liquid', name: 'Нефть', desc: 'Чёрная плёнка с радужным отливом', values: {
      ac: '#c4b5fd', tcol2: '#ddd6fe', bxFill: '#050507', bxFillOp: 92, bxBw: 1, bxBc: '#ffffff', bxBop: 14, bxR: 26,
      bxShOn: true, bxShY: 8, bxShBlur: 22, bxShOp: 50,
      fxBlobOn: true, fxBlobMin: 18, fxBlobMax: 42, fxBlobSpeed: 11,
      fxHoloOn: true, fxHoloOp: 24, fxHoloSpeed: 14, fxSheenOn: true, fxSheenOp: 14, fxSheenSpeed: 10 } },

    // ——— Стекло ———————————————————————————————————————————————————————————————————————
    { id: 'ice', cat: 'glass', name: 'Лёд', desc: 'Холодное матовое стекло', values: {
      ac: '#bfe6ff', tcol2: '#bfe6ff', bxFill: '#0e2a47', bxFillOp: 55, bxBw: 1, bxBc: '#bfe6ff', bxBop: 50, bxR: 22,
      bxShOn: true, bxShY: 8, bxShBlur: 24, bxShColor: '#0369a1', bxShOp: 35, bxInOn: true, bxInColor: '#ffffff', bxInOp: 30, bxInY: 1, bxInBlur: 6,
      fxAurOn: true, fxAurC1: '#7dd3fc', fxAurC2: '#e0f2fe', fxAurC3: '#93c5fd', fxAurOp: 26, fxAurSpeed: 18,
      fxSheenOn: true, fxSheenOp: 30, fxSheenSpeed: 7, fxGrainOn: true, fxGrainOp: 8 } },
    { id: 'crystal', cat: 'glass', name: 'Кристалл', desc: 'Фиолетовая грань с переливом', values: {
      ac: '#e9d5ff', tcol2: '#e9d5ff', bxFill: '#1b1035', bxFillOp: 60, bxBw: 1, bxBc: '#e9d5ff', bxBop: 40, bxR: 18,
      bxInOn: true, bxInOp: 18, bxInY: 1,
      fxHoloOn: true, fxHoloOp: 30, fxHoloSpeed: 10, fxSheenOn: true, fxSheenOp: 22, fxSheenSpeed: 6,
      fxGlowOn: true, fxGlowColor: '#c084fc', fxGlowSize: 18, fxGlowOp: 25 } },
    { id: 'hologram', cat: 'glass', name: 'Голограмма', desc: 'Проекция со строками развёртки', values: {
      ac: '#67e8f9', tcol: '#d9fbff', tcol2: '#67e8f9', bxFill: '#0a1a2a', bxFillOp: 52, bxBw: 1, bxBc: '#22d3ee', bxBop: 65, bxR: 12,
      fxHoloOn: true, fxHoloOp: 36, fxHoloSpeed: 9, fxScanOn: true, fxScanOp: 16, fxScanGap: 3, fxScanRoll: true,
      fxGlowOn: true, fxGlowColor: '#22d3ee', fxGlowSize: 18, fxGlowOp: 28 } },
    { id: 'smoke', cat: 'glass', name: 'Дымчатое стекло', desc: 'Сдержанный тёмный туман', values: {
      ac: '#cbd5e1', tcol2: '#cbd5e1', bxFill: '#0f1115', bxFillOp: 58, bxBw: 1, bxBc: '#ffffff', bxBop: 12, bxR: 20,
      bxShOn: true, bxShY: 8, bxShBlur: 24, bxShOp: 40, bxInOn: true, bxInOp: 10, bxInY: 1,
      fxBlobOn: true, fxBlobMin: 16, fxBlobMax: 28, fxBlobSpeed: 14,
      fxAurOn: true, fxAurC1: '#94a3b8', fxAurC2: '#475569', fxAurC3: '#cbd5e1', fxAurOp: 16, fxAurSpeed: 22 } },

    // ——— Неон ———————————————————————————————————————————————————————————————————————————
    { id: 'cyber', cat: 'neon', name: 'Киберпанк', desc: 'Жёлтый контур и бегущий голубой луч', values: {
      ac: '#fcee0a', tcol2: '#00f0ff', bxFill: '#0b0b10', bxFillOp: 92, bxBw: 2, bxBc: '#fcee0a', bxBop: 100, bxR: 3,
      fxGlowOn: true, fxGlowColor: '#fcee0a', fxGlowSize: 14, fxGlowOp: 30,
      fxRingOn: true, fxRingW: 2, fxRingC1: '#00f0ff', fxRingC2: '#ff2a6d', fxRingLen: 25, fxRingSpeed: 4,
      fxScanOn: true, fxScanOp: 22, fxScanGap: 3, fxScanRoll: false } },
    { id: 'synthwave', cat: 'neon', name: 'Синтвейв', desc: 'Закат 80-х со звёздами', values: {
      ac: '#ff9bea', tcol2: '#7df9ff', bxFillType: 'gradient', bxFill: '#1a0638', bxFill2: '#b5179e', bxAngle: 180, bxFillOp: 94, bxBw: 2, bxBc: '#ff4fd8', bxBop: 85, bxR: 8,
      fxGlowOn: true, fxGlowColor: '#ff4fd8', fxGlowSize: 22, fxGlowOp: 45, fxGlowPulse: true, fxGlowSpeed: 3.5, fxGlowDepth: 40,
      fxStarsOn: true, fxStarsOp: 60, fxStarsDens: 45, fxStarsSpeed: 3, fxScanOn: true, fxScanOp: 16, fxScanGap: 3, fxScanRoll: false } },
    { id: 'matrix', cat: 'neon', name: 'Матрица', desc: 'Зелёный код на чёрном', values: {
      ac: '#00ff41', ff: 'mono', tcol: '#7dff9b', tcol2: '#00ff41', bxFill: '#000000', bxFillOp: 92, bxBw: 1, bxBc: '#00ff41', bxBop: 50, bxR: 2,
      fxScanOn: true, fxScanOp: 30, fxScanGap: 2, fxScanRoll: true,
      fxGlowOn: true, fxGlowColor: '#00ff41', fxGlowSize: 14, fxGlowOp: 28, fxGrainOn: true, fxGrainOp: 14 },
      ext: { goal: { kind: 'segments' } } },
    { id: 'plasma', cat: 'neon', name: 'Плазма', desc: 'Переливающаяся рамка и аврора', values: {
      ac: '#e879f9', tcol2: '#a5f3fc', bxFill: '#0a0614', bxFillOp: 88, bxBw: 0, bxR: 20,
      fxRingOn: true, fxRingW: 3, fxRingC1: '#22d3ee', fxRingC2: '#e879f9', fxRingLen: 100, fxRingSpeed: 4,
      fxAurOn: true, fxAurC1: '#7c3aed', fxAurC2: '#06b6d4', fxAurC3: '#ec4899', fxAurOp: 40, fxAurSpeed: 8,
      fxGlowOn: true, fxGlowColor: '#a855f7', fxGlowSize: 22, fxGlowOp: 40 },
      ext: { goal: { kind: 'ring' } } },
    { id: 'laser', cat: 'neon', name: 'Лазер', desc: 'Красный луч по кромке', values: {
      ac: '#ff6b6b', tcol2: '#ffb4b4', bxFill: '#0a0505', bxFillOp: 90, bxBw: 1, bxBc: '#ff2d2d', bxBop: 60, bxR: 6,
      fxRingOn: true, fxRingW: 2, fxRingC1: '#ff2d2d', fxRingC2: '#ffc2c2', fxRingLen: 30, fxRingSpeed: 2.5,
      fxGlowOn: true, fxGlowColor: '#ff2d2d', fxGlowSize: 16, fxGlowOp: 45, fxGlowPulse: true, fxGlowSpeed: 2, fxGlowDepth: 50 } },

    // ——— Природа и космос ————————————————————————————————————————————————————————————————
    { id: 'northern', cat: 'nature', name: 'Северное сияние', desc: 'Звёздное небо и зелёная аврора', values: {
      ac: '#6ee7b7', tcol2: '#a7f3d0', bxFill: '#04101f', bxFillOp: 90, bxBw: 1, bxBc: '#ffffff', bxBop: 10, bxR: 24,
      fxAurOn: true, fxAurC1: '#34d399', fxAurC2: '#22d3ee', fxAurC3: '#a78bfa', fxAurOp: 70, fxAurSpeed: 9,
      fxStarsOn: true, fxStarsOp: 70, fxStarsDens: 40, fxStarsSpeed: 4 } },
    { id: 'space', cat: 'nature', name: 'Космос', desc: 'Глубокая ночь с мерцающими звёздами', values: {
      ac: '#c4b5fd', tcol2: '#c4b5fd', bxFillType: 'gradient', bxFill: '#05030f', bxFill2: '#150a35', bxAngle: 160, bxFillOp: 94, bxBw: 1, bxBc: '#c4b5fd', bxBop: 18, bxR: 20,
      fxStarsOn: true, fxStarsOp: 90, fxStarsDens: 70, fxStarsSpeed: 3,
      fxAurOn: true, fxAurC1: '#4c1d95', fxAurC2: '#1e3a8a', fxAurC3: '#831843', fxAurOp: 28, fxAurSpeed: 20 } },
    { id: 'nebula', cat: 'nature', name: 'Туманность', desc: 'Розово-синее облако звёздной пыли', values: {
      ac: '#f0abfc', tcol2: '#f5d0fe', bxFill: '#0b0420', bxFillOp: 90, bxBw: 0, bxR: 26,
      fxBlobOn: true, fxBlobMin: 18, fxBlobMax: 36, fxBlobSpeed: 11,
      fxAurOn: true, fxAurC1: '#f472b6', fxAurC2: '#6366f1', fxAurC3: '#22d3ee', fxAurOp: 65, fxAurSpeed: 10,
      fxStarsOn: true, fxStarsOp: 60, fxStarsDens: 30, fxStarsSpeed: 5, fxGrainOn: true, fxGrainOp: 10 } },
    { id: 'sakura', cat: 'nature', name: 'Сакура', desc: 'Светлый, нежно-розовый', values: {
      ac: '#be185d', tcol: '#4a1530', tcol2: '#be185d', bxFill: '#ffe4ee', bxFillOp: 95, bxBw: 2, bxBc: '#f9a8c9', bxBop: 90, bxR: 28,
      bxShOn: true, bxShY: 6, bxShBlur: 18, bxShColor: '#be185d', bxShOp: 25,
      fxBlobOn: true, fxBlobMin: 22, fxBlobMax: 40, fxBlobSpeed: 10,
      fxAurOn: true, fxAurC1: '#fbcfe8', fxAurC2: '#fda4af', fxAurC3: '#fef3c7', fxAurOp: 55, fxAurSpeed: 14 } },
    { id: 'forest', cat: 'nature', name: 'Лес', desc: 'Тёмно-зелёный с мягким светом', values: {
      ac: '#86efac', tcol: '#ecfdf5', tcol2: '#86efac', bxFillType: 'gradient', bxFill: '#052e16', bxFill2: '#14532d', bxAngle: 160, bxFillOp: 93, bxBw: 1, bxBc: '#86efac', bxBop: 25, bxR: 16,
      bxShOn: true, bxShY: 8, bxShBlur: 20, bxShOp: 40,
      fxAurOn: true, fxAurC1: '#4ade80', fxAurC2: '#a3e635', fxAurC3: '#14b8a6', fxAurOp: 30, fxAurSpeed: 16, fxGrainOn: true, fxGrainOp: 14 } },
    { id: 'sunset', cat: 'nature', name: 'Закат', desc: 'Оранжевое небо переходит в фиолетовое', values: {
      ac: '#ffe4b5', tcol2: '#ffe4b5', bxFillType: 'gradient', bxFill: '#c2410c', bxFill2: '#6b21a8', bxAngle: 135, bxFillOp: 95, bxBw: 0, bxR: 26,
      bxShOn: true, bxShY: 8, bxShBlur: 20, bxShColor: '#3b0764', bxShOp: 40,
      fxGlowOn: true, fxGlowColor: '#fb923c', fxGlowSize: 22, fxGlowOp: 35, fxSheenOn: true, fxSheenOp: 22, fxSheenSpeed: 8 } },

    // ——— Ретро ———————————————————————————————————————————————————————————————————————————
    { id: 'crt', cat: 'retro', name: 'Монитор (янтарь)', desc: 'Старый ЭЛТ с развёрткой', values: {
      ac: '#ffb000', ff: 'mono', tcol: '#ffc233', tcol2: '#ff9500', bxFill: '#120a00', bxFillOp: 94, bxBw: 1, bxBc: '#ffb000', bxBop: 55, bxR: 14,
      fxScanOn: true, fxScanOp: 35, fxScanGap: 3, fxScanRoll: true,
      fxGlowOn: true, fxGlowColor: '#ffb000', fxGlowSize: 14, fxGlowOp: 35, fxGlowPulse: true, fxGlowSpeed: 4, fxGlowDepth: 20,
      fxGrainOn: true, fxGrainOp: 14 }, ext: { goal: { kind: 'segments' } } },
    { id: 'gameboy', cat: 'retro', name: 'Гейм-бой', desc: 'Четыре оттенка зелёного', values: {
      ac: '#0f380f', ff: 'mono', tcol: '#0f380f', tcol2: '#306230', bxFill: '#9bbc0f', bxFillOp: 100, bxBw: 3, bxBc: '#0f380f', bxBop: 100, bxR: 4,
      bxShOn: true, bxShX: 4, bxShY: 4, bxShBlur: 0, bxShColor: '#0f380f', bxShOp: 60,
      fxScanOn: true, fxScanOp: 12, fxScanGap: 4, fxScanRoll: false }, ext: { goal: { kind: 'segments' } } },
    { id: 'vhs', cat: 'retro', name: 'VHS', desc: 'Плёнка с шумом и цветным сдвигом', values: {
      ac: '#5ee7ff', tcol2: '#ff5ea8', bxFill: '#101020', bxFillOp: 85, bxBw: 1, bxBc: '#ffffff', bxBop: 20, bxR: 4,
      bxShOn: true, bxShX: -3, bxShY: 0, bxShBlur: 0, bxShColor: '#ff2d95', bxShOp: 60,
      fxGrainOn: true, fxGrainOp: 30, fxScanOn: true, fxScanOp: 30, fxScanGap: 3, fxScanRoll: true, fxHoloOn: true, fxHoloOp: 10, fxHoloSpeed: 8 } },
    { id: 'arcade', cat: 'retro', name: 'Аркада', desc: 'Синий автомат с жёлтой рамкой', values: {
      ac: '#ffe600', ff: 'impact', tcol2: '#ffe600', bxFill: '#1a1ba8', bxFillOp: 100, bxBw: 3, bxBc: '#ffe600', bxBop: 100, bxR: 6,
      bxShOn: true, bxShX: 4, bxShY: 4, bxShBlur: 0, bxShColor: '#000000', bxShOp: 70,
      fxStarsOn: true, fxStarsOp: 40, fxStarsDens: 50, fxStarsSpeed: 2 }, ext: { goal: { kind: 'segments' } } },
    { id: 'paper', cat: 'retro', name: 'Бумага', desc: 'Лист в пунктирной рамке', values: {
      ac: '#8b4513', ff: 'georgia', tcol: '#3b2f1e', tcol2: '#8b4513', bxFill: '#f4ecd8', bxFillOp: 100, bxBw: 2, bxBc: '#8b7355', bxBop: 70, bxBs: 'dashed', bxR: 6,
      bxShOn: true, bxShY: 5, bxShBlur: 10, bxShColor: '#3b2f1e', bxShOp: 30, fxGrainOn: true, fxGrainOp: 20 } },

    // ——— Яркие и сладкие ————————————————————————————————————————————————————————————————
    { id: 'bubblegum', cat: 'sweet', name: 'Жвачка', desc: 'Розово-голубая, пружинная форма', values: {
      ac: '#86198f', tcol: '#3b0764', tcol2: '#86198f', bxFillType: 'gradient', bxFill: '#ff7eb9', bxFill2: '#7afcff', bxAngle: 120, bxFillOp: 96, bxBw: 3, bxBc: '#ffffff', bxBop: 90, bxR: 34,
      bxShOn: true, bxShY: 7, bxShBlur: 0, bxShColor: '#a21caf', bxShOp: 45,
      fxBlobOn: true, fxBlobMin: 24, fxBlobMax: 46, fxBlobSpeed: 9, fxSheenOn: true, fxSheenOp: 38, fxSheenSpeed: 5 } },
    { id: 'mint', cat: 'sweet', name: 'Мята', desc: 'Светлый, свежий', values: {
      ac: '#047857', tcol: '#064e3b', tcol2: '#047857', bxFill: '#d9fbea', bxFillOp: 96, bxBw: 2, bxBc: '#34d399', bxBop: 90, bxR: 24,
      bxShOn: true, bxShY: 6, bxShBlur: 14, bxShColor: '#047857', bxShOp: 22,
      fxAurOn: true, fxAurC1: '#a7f3d0', fxAurC2: '#99f6e4', fxAurC3: '#bbf7d0', fxAurOp: 50, fxAurSpeed: 14, fxSheenOn: true, fxSheenOp: 30, fxSheenSpeed: 8 } },
    { id: 'peach', cat: 'sweet', name: 'Персик', desc: 'Тёплый, светлый', values: {
      ac: '#b4472a', tcol: '#5a1f10', tcol2: '#b4472a', bxFillType: 'gradient', bxFill: '#ffd6c0', bxFill2: '#ffb4a2', bxAngle: 140, bxFillOp: 97, bxBw: 2, bxBc: '#ffffff', bxBop: 70, bxR: 28,
      bxShOn: true, bxShY: 6, bxShBlur: 16, bxShColor: '#b4472a', bxShOp: 25, fxSheenOn: true, fxSheenOp: 26, fxSheenSpeed: 7 } },
    { id: 'cotton', cat: 'sweet', name: 'Сахарная вата', desc: 'Воздушная, переливается', values: {
      ac: '#a23b9c', tcol: '#4a2a6a', tcol2: '#a23b9c', bxFillType: 'gradient', bxFill: '#ffd1f0', bxFill2: '#c8e7ff', bxAngle: 135, bxFillOp: 96, bxBw: 2, bxBc: '#ffffff', bxBop: 80, bxR: 30,
      bxShOn: true, bxShY: 6, bxShBlur: 16, bxShColor: '#a23b9c', bxShOp: 22,
      fxBlobOn: true, fxBlobMin: 24, fxBlobMax: 44, fxBlobSpeed: 10,
      fxAurOn: true, fxAurC1: '#ffffff', fxAurC2: '#ffb6ec', fxAurC3: '#b9e2ff', fxAurOp: 55, fxAurSpeed: 11, fxGrainOn: true, fxGrainOp: 8 } },

    // ——— Спокойные и строгие ————————————————————————————————————————————————————————————
    { id: 'midnight', cat: 'calm', name: 'Полночь', desc: 'Тёмно-синий, без эффектов', values: {
      ac: '#93a8ff', tcol2: '#93a8ff', bxFill: '#0b1226', bxFillOp: 88, bxBw: 1, bxBc: '#3b4a78', bxBop: 60, bxR: 14,
      bxShOn: true, bxShY: 6, bxShBlur: 18, bxShOp: 40 } },
    { id: 'graphite', cat: 'calm', name: 'Графит', desc: 'Нейтральный тёмно-серый', values: {
      ac: '#9ca3af', tcol2: '#9ca3af', bxFill: '#1c1d21', bxFillOp: 96, bxBw: 1, bxBc: '#3a3c44', bxBop: 100, bxR: 12,
      bxShOn: true, bxShY: 5, bxShBlur: 14, bxShOp: 35, bxInOn: true, bxInOp: 8, bxInY: 1 } },
    { id: 'slate', cat: 'calm', name: 'Сланец', desc: 'Сине-серый градиент', values: {
      ac: '#cbd5e1', tcol2: '#cbd5e1', bxFillType: 'gradient', bxFill: '#334155', bxFill2: '#1e293b', bxAngle: 180, bxFillOp: 94, bxBw: 1, bxBc: '#64748b', bxBop: 45, bxR: 10,
      bxShOn: true, bxShY: 5, bxShBlur: 14, bxShOp: 35 } },
    { id: 'gold', cat: 'calm', name: 'Золото', desc: 'Чёрный с золотой кромкой', values: {
      ac: '#d4af37', tcol: '#fdf3d0', tcol2: '#d4af37', bxFill: '#0c0a05', bxFillOp: 94, bxBw: 1, bxBc: '#d4af37', bxBop: 95, bxR: 12,
      fxRingOn: true, fxRingW: 1.5, fxRingC1: '#f6d365', fxRingC2: '#b8860b', fxRingLen: 28, fxRingSpeed: 7,
      fxSheenOn: true, fxSheenOp: 22, fxSheenSpeed: 8, fxGlowOn: true, fxGlowColor: '#d4af37', fxGlowSize: 12, fxGlowOp: 22 } },
    { id: 'pearl', cat: 'calm', name: 'Жемчуг', desc: 'Светлый, с лёгким радужным отливом', values: {
      ac: '#7a6f64', tcol: '#2a2622', tcol2: '#7a6f64', bxFill: '#f7f5f2', bxFillOp: 96, bxBw: 1, bxBc: '#d9d4cc', bxBop: 100, bxR: 22,
      bxShOn: true, bxShY: 6, bxShBlur: 18, bxShColor: '#000000', bxShOp: 20,
      fxHoloOn: true, fxHoloOp: 18, fxHoloSpeed: 14, fxSheenOn: true, fxSheenOp: 30, fxSheenSpeed: 8 } },
    { id: 'outline', cat: 'calm', name: 'Контур (без фона)', desc: 'Только рамка', values: {
      ac: '#ffffff', bxFillType: 'none', bxFillOp: 0, bxBw: 2, bxBc: '#ffffff', bxBop: 90, bxR: 8, bxShOn: false, bxInOn: false } }
  ]);
})(typeof window !== 'undefined' ? window : globalThis);
