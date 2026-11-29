/* sidebar.js — сворачивание левой панели вкладок и подсказка при наведении.
   В свёрнутом виде видны только значки; при наведении появляется карточка с названием вкладки и коротким пояснением.
   Без Tauri и без сети. Состояние («свёрнута / развёрнута») помнит localStorage, как и остальные настройки вида. */
(function () {
  'use strict';
  var nav = document.getElementById('nav');
  var app = document.querySelector('.app');
  var tg = document.getElementById('navTg');
  if (!nav || !app || !tg) return;

  var KEY = 'ffla-rail';

  // Пояснение к каждой вкладке (data-p). Можно переопределить атрибутом data-tip прямо в разметке.
  var TIPS = {
    home: 'Всё, что происходит на стриме, в одном месте',
    stream: 'Блоки чата, донатов и музыки, расставленные под вас',
    vr: 'Чат в шлеме SteamVR: запуск, настройки и защита от зависаний',
    overlay: 'Сцены и виджеты для OBS: расставить и настроить',
    mixer: 'Громкость каждого приложения отдельно',
    music: 'Заказ треков с YouTube из чата по команде !song',
    auction: 'Лоты и ставки: каждая ставка продлевает таймер',
    wheel: 'Колесо фортуны: чем больше вес сегмента, тем выше шанс',
    ptset: 'Награды канала Twitch и что делать, когда их выкупают',
    points: 'Что происходит, когда зритель тратит баллы канала: ноды и связи',
    memecoins: 'Награда Twitch → мемкоины MemeAlerts (неофициальный способ)',
    bot: 'Команды и ответы бота (раздел пока пуст)',
    conn: 'Аккаунты и сервисы, с которыми работает LiveAssist',
    settings: 'Тема, углы, анимации и запуск программы'
  };
  var GROUP_TIPS = { gI: 'Аукцион и колесо фортуны', gP: 'Настройки наград и ноды сценариев' };
  var GROUP_HINT = '. Нажмите, чтобы показать или скрыть список';

  // Значки для пунктов внутри «Интерактива» — видны только в свёрнутом виде
  var SUB_ICONS = {
    auction: 'M14 4l6 6M12 6l6 6M4 20l8-8M3 21h8',
    ptset: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 4v6M9 14v6',
    points: 'M5 5h5v5H5zM14 14h5v5h-5zM10 7.500h2.500a2 2 0 012 2V14',
    wheel: 'M12 3a9 9 0 100 18 9 9 0 000-18zM12 3v18M3 12h18M5.600 5.600l12.800 12.800M18.400 5.600L5.600 18.400'
  };
  var NS = 'http://www.w3.org/2000/svg';

  // Подписи оборачиваем в span, чтобы скрывать их отдельно от значков; имя запоминаем для подсказки и экранных чтецов
  [].slice.call(nav.querySelectorAll('a')).forEach(function (a) {
    [].slice.call(a.childNodes).forEach(function (n) {
      if (n.nodeType === 3 && n.nodeValue.trim()) {
        var s = document.createElement('span');
        s.className = 'lb';
        s.textContent = n.nodeValue;
        a.replaceChild(s, n);
      }
    });
    var lb = a.querySelector('.lb');
    var name = lb ? lb.textContent.trim() : '';
    a.setAttribute('data-name', name);
    a.setAttribute('aria-label', name);
    var p = a.getAttribute('data-p');
    if (p && SUB_ICONS[p] && !a.querySelector('svg')) {
      var svg = document.createElementNS(NS, 'svg');
      svg.setAttribute('viewBox', '0 0 24 24');
      var path = document.createElementNS(NS, 'path');
      path.setAttribute('d', SUB_ICONS[p]);
      svg.appendChild(path);
      a.insertBefore(svg, a.firstChild);
    }
  });

  // ---- Клавиатура: у ссылок нет href, поэтому Tab их пропускал ----
  // Каждая вкладка получает tabindex="0" и роль; Enter и Пробел работают как щелчок.
  [].slice.call(nav.querySelectorAll('a')).forEach(function (a) {
    a.tabIndex = 0;
    a.setAttribute('role', a.classList.contains('gh') ? 'button' : 'link');
  });
  [].slice.call(nav.querySelectorAll('.ng')).forEach(function (ng) {
    var gh = ng.querySelector('.gh');
    if (!gh) return;
    var syncGroup = function () { gh.setAttribute('aria-expanded', ng.classList.contains('open') ? 'true' : 'false'); };
    syncGroup();
    if (window.MutationObserver) new MutationObserver(syncGroup).observe(ng, { attributes: true, attributeFilter: ['class'] });
  });
  nav.addEventListener('keydown', function (e) {
    if (e.key !== 'Enter' && e.key !== ' ') return;
    var a = e.target;
    if (!a || a.tagName !== 'A' || !nav.contains(a)) return;
    e.preventDefault();
    a.click();
  });

  // ---- Свернуть / развернуть ----
  function setMini(mini, save) {
    app.classList.toggle('mini', mini);
    tg.setAttribute('aria-expanded', mini ? 'false' : 'true');
    var label = mini ? 'Развернуть панель' : 'Свернуть панель';
    tg.setAttribute('aria-label', label);
    tg.querySelector('.lb').textContent = label;
    hideTip();
    if (save) { try { localStorage.setItem(KEY, mini ? '1' : '0'); } catch (e) { /* не сохранилось */ } }
  }
  tg.addEventListener('click', function () { setMini(!app.classList.contains('mini'), true); });

  // ---- Подсказка ----
  var tip = document.createElement('div');
  tip.className = 'rail-tip';
  tip.setAttribute('role', 'tooltip');
  tip.hidden = true;
  var tipName = document.createElement('b');
  var tipText = document.createElement('span');
  tip.appendChild(tipName);
  tip.appendChild(tipText);
  document.body.appendChild(tip);

  function hideTip() { tip.hidden = true; }

  function info(el) {
    if (el === tg) {
      return app.classList.contains('mini')
        ? ['Развернуть панель', 'Вернуть названия вкладок']
        : null;
    }
    if (el.classList.contains('gh')) return [el.getAttribute('data-name'), (GROUP_TIPS[el.id] || '') + GROUP_HINT];
    var p = el.getAttribute('data-p');
    return [el.getAttribute('data-name'), el.getAttribute('data-tip') || TIPS[p] || ''];
  }

  function showTip(el) {
    if (!app.classList.contains('mini')) { hideTip(); return; } // в развёрнутом виде названия и так видны
    var d = info(el);
    if (!d || !d[0]) { hideTip(); return; }
    tipName.textContent = d[0];
    tipText.textContent = d[1];
    tipText.hidden = !d[1];
    tip.hidden = false;
    var r = el.getBoundingClientRect();
    var h = tip.offsetHeight;
    var top = Math.max(4, Math.min(window.innerHeight - h - 4, r.top + (r.height - h) / 2));
    tip.style.left = (nav.getBoundingClientRect().right + 8) + 'px';
    tip.style.top = top + 'px';
  }

  function target(e) { return e.target.closest ? e.target.closest('a, .rail-tg') : null; }
  nav.addEventListener('mouseover', function (e) {
    var el = target(e);
    if (el && nav.contains(el)) showTip(el); else hideTip();
  });
  nav.addEventListener('mouseleave', hideTip);
  nav.addEventListener('focusin', function (e) { var el = target(e); if (el) showTip(el); });
  nav.addEventListener('focusout', hideTip);
  nav.addEventListener('click', function (e) { var el = target(e); if (el && el !== tg) hideTip(); });
  nav.addEventListener('scroll', hideTip, true);
  window.addEventListener('blur', hideTip);
  document.addEventListener('keydown', function (e) { if (e.key === 'Escape') hideTip(); });

  // ---- Старт: вспомнить прошлое состояние ----
  var saved = null;
  try { saved = localStorage.getItem(KEY); } catch (e) { /* нет сохранённого */ }
  if (saved === '1') setMini(true, false);
})();
