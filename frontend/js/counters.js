/* counters.js — «Новые фоллоу» в блоке «Счётчики».
   Число приходит от Rust: команда events_totals при открытии, события events-new (вместе с новым фоллоу) и
   events-totals (начался эфир — счёт с нуля). Опросов нет. Подпись под числом показывает, почему фоллоу могут
   не считаться: не вошли в Twitch, нужен перевход (новое право), связь потеряна. Данные о входе — из connections-changed. */
(function () {
  'use strict';
  var SA = window.SA || (window.SA = {}), api = SA.api || window.api;
  var follows = 0, conn = null;
  var NORMAL = 'Twitch · с начала эфира';

  function $(id) { return document.getElementById(id); }

  // Что написать под числом и нужно ли подсветить как предупреждение.
  function caption(c) {
    if (!c) return { text: NORMAL, tip: '', warn: false };
    var a = c.twitchAuth && c.twitchAuth.state, f = c.twitchFollows || {};
    if (a === 'out' || a === 'requesting' || a === 'waiting') return { text: 'Войдите в Twitch', tip: 'Фоллоу считаются после входа в Twitch (раздел «Подключения»)', warn: true };
    if (a === 'relogin' || f.state === 'relogin') return { text: 'Войдите в Twitch заново', tip: f.message || 'Нужно выдать новое право на чтение фоллоу', warn: true };
    if (f.state === 'error') return { text: 'Фоллоу недоступны', tip: f.message || '', warn: true };
    if (f.state === 'retry') return { text: 'Связь с Twitch потеряна', tip: f.message || '', warn: true };
    if (f.state === 'connecting') return { text: 'Подключаемся к Twitch…', tip: '', warn: false };
    return { text: NORMAL, tip: '', warn: false };
  }

  function render() {
    var n = $('fl'), s = $('fls');
    if (!n || !s) return;
    n.textContent = Number(follows).toLocaleString('ru-RU');
    var c = caption(conn);
    s.textContent = c.text; s.title = c.tip; s.classList.toggle('warn', c.warn);
    // Когда блок низкий и подписи нет, о проблеме говорит цвет числа и подсказка карточки.
    var card = n.parentNode;
    if (card && card.classList) { card.classList.toggle('warn', c.warn); card.title = c.warn ? (c.text + (c.tip ? '. ' + c.tip : '')) : ''; }
  }

  function setTotals(t) {
    if (!t || typeof t.follows !== 'number') return;
    follows = t.follows; render();
  }

  SA.counters = { caption: caption, set: setTotals };
  render();
  if (!api) return;
  if (api.eventsTotals) api.eventsTotals().then(setTotals, function () { /* нет приложения — остаётся 0 */ });
  if (api.onEventsNew) api.onEventsNew(function (p) { if (p && p.totals) setTotals(p.totals); });
  if (api.onEventsTotals) api.onEventsTotals(setTotals);
  if (api.onConnections) api.onConnections(function (v) { conn = v; render(); });
  if (api.connectionsGet) api.connectionsGet().then(function (v) { conn = v; render(); }, function () { /* без данных остаётся обычная подпись */ });
})();
