/* api.js — ЕДИНСТВЕННОЕ место, где интерфейс разговаривает с Rust.
   Остальные файлы (app.js, interactive.js, shell.js) не вызывают Tauri напрямую.
   Если страницу открыть просто в браузере (без приложения), слой работает в режиме
   «предпросмотр»: бэкенда нет, адрес сервера показывается как в макете (47800). */
(function () {
  'use strict';
  var T = window.__TAURI__;
  var inApp = !!(T && T.tauri && typeof T.tauri.invoke === 'function');
  var PREVIEW_PORT = 47800;

  // Любая ошибка из Rust приходит строкой (на русском). Приводим к Error с понятным текстом.
  function errText(e) {
    if (e && e.message) return e.message;
    if (typeof e === 'string' && e) return e;
    return 'Неизвестная ошибка. Попробуйте ещё раз.';
  }

  function invoke(cmd, args) {
    if (!inApp) {
      return Promise.reject(new Error('Это действие работает только в приложении, а не в браузере.'));
    }
    return T.tauri.invoke(cmd, args || {}).catch(function (e) { throw new Error(errText(e)); });
  }

  // Копирование: сначала через Tauri (как в Hub), потом через браузерный буфер обмена.
  function copyText(text) {
    var steps = [];
    if (inApp && T.clipboard && typeof T.clipboard.writeText === 'function') {
      steps.push(function () { return T.clipboard.writeText(text); });
    }
    if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
      steps.push(function () { return navigator.clipboard.writeText(text); });
    }
    return steps.reduce(function (p, step) {
      return p.catch(function () { return step(); });
    }, Promise.reject(new Error('start'))).catch(function () {
      throw new Error('Не удалось скопировать в буфер обмена.');
    });
  }

  var api = {
    inApp: inApp,
    // Адрес локального сервера для OBS: { status:'ok'|'error', port, address, message, portChanged }
    serverInfo: function () {
      if (!inApp) return Promise.resolve(previewServer());
      return invoke('get_server_info');
    },
    winMinimize: function () { return invoke('win_minimize'); },
    winToggleMaximize: function () { return invoke('win_toggle_maximize'); },
    winClose: function () { return invoke('win_close'); },
    winExitFullscreen: function () { return invoke('win_exit_fullscreen'); },
    winToggleFullscreen: function () { return invoke('win_toggle_fullscreen'); },
    copyText: copyText,
    // Окно выбора файла Windows. filters: [{name, extensions:['png','jpg']}]. Вернёт полный путь или null (отмена).
    // В обычном браузере путь узнать нельзя — там выбор файла недоступен.
    pickFile: function (title, filters) {
      if (!inApp || !T.dialog || typeof T.dialog.open !== 'function') return Promise.reject(new Error('Выбор файла работает только в программе. Вставьте путь вручную.'));
      return T.dialog.open({ title: title || 'Выберите файл', multiple: false, directory: false, filters: filters || [] }).then(function (r) {
        return typeof r === 'string' ? r : (Array.isArray(r) && typeof r[0] === 'string' ? r[0] : null);
      }, function (e) { throw new Error(errText(e)); });
    },

    // ---- Подключения (Twitch / YouTube / донаты). Секреты назад не приходят: только маски. ----
    connectionsGet: function () {
      if (!inApp) return Promise.resolve(previewConnections());
      return invoke('connections_get');
    },
    twitchConnect: function (channel) { return invoke('twitch_connect', { channel: channel }); },
    twitchDisconnect: function () { return invoke('twitch_disconnect'); },
    youtubeConnect: function (channel, mode, apiKey) {
      return invoke('youtube_connect', { channel: channel, mode: mode, apiKey: apiKey || null });
    },
    youtubeDisconnect: function () { return invoke('youtube_disconnect'); },
    donatexConnect: function (token) { return invoke('donatex_connect', { token: token }); },
    donatexDisconnect: function () { return invoke('donatex_disconnect'); },
    // MemeAlerts (неофициальный способ). Пустое поле = оставить сохранённое значение. Монеты при подключении не выдаются.
    memealertsConnect: function (token, streamerId) {
      return invoke('memealerts_connect', { token: token || null, streamerId: streamerId || null });
    },
    memealertsDisconnect: function () { return invoke('memealerts_disconnect'); },
    // «Войти через MemeAlerts»: Rust открывает окно входа; токен и ID в окно программы не приходят (только состояние и тексты).
    memealertsLoginStart: function () { return inApp ? invoke('memealerts_login_start') : Promise.resolve(previewConnections()); },
    memealertsLoginCancel: function () { return inApp ? invoke('memealerts_login_cancel') : Promise.resolve(previewConnections()); },
    memealertsStatus: function () {
      if (!inApp) return Promise.resolve(previewConnections().memealerts);
      return invoke('memealerts_status');
    },
    // ---- Вход стримера через Twitch (токены в окно не приходят: только состояние, ник и код для ввода) ----
    twitchLoginStart: function () { return invoke('twitch_login_start'); },
    twitchLoginCancel: function () { return invoke('twitch_login_cancel'); },
    twitchLoginOpen: function () { return invoke('twitch_login_open'); },   // открывает twitch.tv в браузере; адрес берёт Rust
    twitchLogout: function () { return invoke('twitch_logout'); },
    twitchAuthRecheck: function () { return invoke('twitch_auth_recheck'); },
    // ---- Награды за баллы канала (Twitch). Токены сюда не приходят: всё делает Rust ----
    twitchRewardsList: function () { return invoke('twitch_rewards_list'); },
    twitchRewardSetAction: function (rewardId, action) {   // action: 'alert' | 'track' | 'auction' | null
      return invoke('twitch_reward_set_action', { rewardId: rewardId, action: action || null });
    },
    // Создание, изменение и удаление наград идут ТОЛЬКО через черновик: сначала draftAdd, на Twitch уходит лишь draftApply.
    draftGet: function () { return inApp ? invoke('draft_get') : Promise.resolve(null); },
    draftAdd: function (request) { return invoke('draft_add', { request: request }); },   // {kind:'create'|'update'|'delete', rewardId, title, cost, enabled, askInput, action}
    draftRemove: function (id) { return invoke('draft_remove', { id: id }); },
    draftClear: function () { return invoke('draft_clear'); },
    draftApply: function (ids) { return invoke('draft_apply', { ids: ids }); },   // номера пунктов черновика
    // Группы (шаблоны) наград: «Использовать» кладёт всю группу в черновик одним действием (на Twitch ничего не уходит).
    templateList: function () { return inApp ? invoke('template_list') : Promise.resolve(null); },
    templateSave: function (name, items) { return invoke('template_save', { name: name, items: items }); },   // items: [{title, cost, coins}]
    templateDelete: function (id) { return invoke('template_delete', { id: id }); },
    templateUse: function (id, costs) { return invoke('template_use', { id: id, costs: costs }); },   // costs — цены баллами по порядку наград
    // ---- Вкладка «Мемкоины»: таблица «награда → N мемкоинов». Ничего никуда не отправляет, выдачу делает Rust при выкупе ----
    memecoinsGet: function () { return inApp ? invoke('memecoins_get') : Promise.resolve(null); },
    memecoinsSet: function (rewardId, coins) { return invoke('memecoins_set', { rewardId: rewardId, coins: coins }); },
    memecoinsRemove: function (rewardId) { return invoke('memecoins_remove', { rewardId: rewardId }); },
    // Ручная выдача стримером. Список зрителей хранится в Rust (в памяти); `memecoinsViewersLoad` читает его из MemeAlerts,
    // `memecoinsGive` выдаёт выбранным по `coins` КАЖДОМУ (в фоне), ход приходит событием `memecoins-run` (cb получает объект хода).
    memecoinsViewers: function () { return inApp ? invoke('memecoins_viewers_get') : Promise.resolve(null); },
    memecoinsViewersLoad: function () { return invoke('memecoins_viewers_load'); },
    memecoinsViewerFind: function (nick) { return invoke('memecoins_viewer_find', { nick: nick }); },
    memecoinsGive: function (ids, coins) { return invoke('memecoins_give', { ids: ids, coins: coins }); },
    onMemecoinsRun: function (cb) { return listen('memecoins-run', cb); },
    twitchRedemptionStatus: function (redemptionId, status) {   // status: 'fulfilled' | 'canceled'
      return invoke('twitch_redemption_status', { redemptionId: redemptionId, status: status });
    },
    twitchRedemptionsRecent: function () { return inApp ? invoke('twitch_redemptions_recent') : Promise.resolve([]); },
    twitchAlertTest: function () { return invoke('twitch_alert_test'); },
    // ---- Заказ музыки: очередь хранится в Rust, поиск YouTube работает без API-ключа. ----
    songreqGet: function () { return invoke('songreq_get'); },
    songreqCheck: function (input) { return invoke('songreq_check', { input: input }); },
    songreqSearch: function (query) { return invoke('songreq_search', { query: query }); },
    songreqVideoInfo: function (videoId) { return invoke('songreq_video_info', { videoId: videoId }); },
    songreqResolveCurrent: function (currentId, videoId) { return invoke('songreq_resolve_current', { currentId: currentId, videoId: videoId }); },
    songreqAdd: function (input) { return invoke('songreq_add', { input: input }); },
    songreqRemove: function (id) { return invoke('songreq_remove', { id: id }); },
    songreqSkip: function () { return invoke('songreq_skip'); },
    songreqClear: function () { return invoke('songreq_clear'); },
    songreqSetRules: function (open, perViewer, maxLenMin, maxQueue, who) {
      return invoke('songreq_set_rules', { open: open, perViewer: perViewer, maxLenMin: maxLenMin, maxQueue: maxQueue, who: who });
    },
    onSongreq: function (cb) { return listen('songreq-changed', cb); },
    songreqReport: function (trackId, status, posMs, durMs, title, author, error) {
      return invoke('songreq_report', { trackId: trackId, status: status, posMs: posMs, durMs: durMs, title: title || null, author: author || null, error: error || null });
    },
    songreqControl: function (action, value) { return invoke('songreq_control', { action: action, value: value == null ? null : value }); },
    onSongreqPlayback: function (cb) { return listen('songreq-playback', cb); },
    onSongreqControl: function (cb) { return listen('songreq-control', cb); },

    // ---- Сценарии раздела «Баллы». Хранит и запускает Rust; в браузере без приложения их нет (редактор живёт в localStorage) ----
    flowsGet: function () { return inApp ? invoke('flows_get') : Promise.resolve(null); },   // что сохранено (или null)
    flowsSave: function (data) { return inApp ? invoke('flows_save', { data: data }) : Promise.resolve(); },
    flowsTest: function (index) { return invoke('flows_test', { index: index }); },   // прогон сценария с выдуманным зрителем
    onRedemptionUpdated: function (cb) { return listen('redemption-updated', cb); },
    // Подписка на изменения статусов. Возвращает Promise функции «отписаться».
    onConnections: function (cb) { return listen('connections-changed', cb); },

    // ---- Единый чат ----
    // История ленты: сообщения с seq > since (по умолчанию все, до 500).
    chatSnapshot: function (since) {
      if (!inApp) return Promise.resolve([]);
      return invoke('chat_snapshot', { since: since || 0 });
    },
    // Каждое новое сообщение (cb получает объект сообщения).
    // Связь с чатом пропала / вернулась / подтянуто пропущенное: { platform, state: down|up|recovered, since, recovered }.
    onChatLink: function (cb) { return listen('chat-link', cb); },
    onChatMessage: function (cb) { return listen('chat-message', cb); },

    // ---- Оверлей для OBS ----
    // Передать серверу сцены (раздел «Оверлей»): страницы в OBS обновятся сами.
    overlayPublish: function (scenes) {
      if (!inApp) return Promise.resolve();
      return invoke('overlay_publish', { scenes: scenes });
    },
    // Сколько страниц оверлея сейчас открыто (источники в OBS и вкладки браузера).
    obsClients: function () {
      if (!inApp) return Promise.resolve(0);
      return invoke('obs_clients');
    },
    onObsClients: function (cb) { return listen('obs-clients', cb); },

    // ---- Окно стримера (3.5) ----
    // Раскладка блоков: { layout:{order,span,hidden}, saved } — saved=false, если на диске её ещё нет.
    // В браузере без приложения раскладка лежит в localStorage (только для предпросмотра макета).
    dashLayoutGet: function () {
      if (!inApp) {
        var l = null;
        try { l = JSON.parse(localStorage.getItem('ffla-dash')); } catch (e) { /* нет сохранённой */ }
        return Promise.resolve({ layout: l, saved: !!l });
      }
      return invoke('dash_layout_get');
    },
    // Возвращает то, что реально сохранено (Rust проверяет и исправляет раскладку).
    dashLayoutSave: function (layout) {
      if (!inApp) {
        try { localStorage.setItem('ffla-dash', JSON.stringify(layout)); } catch (e) { /* не сохранилось */ }
        return Promise.resolve(layout);
      }
      return invoke('dash_layout_save', { layout: layout });
    },
    // Быстрые переключатели: { overlayHidden, alertsMuted }. Меняются сразу во всех окнах программы.
    // Перенос данных в новую папку (окно при первом запуске новой версии) и обмен темой с другими программами FoxFire
    safeModeStatus: function () { return invoke('safe_mode_status'); },
    safeModeEnter: function () { return invoke('safe_mode_enter'); },
    safeModeExit: function (off) { return invoke('safe_mode_exit', { off: off }); },
    watchdogPing: function () { return inApp ? invoke('watchdog_ping') : Promise.resolve(); },
    watchdogDisarm: function () { return inApp ? invoke('watchdog_disarm') : Promise.resolve(); },
    crashLogRead: function () { return invoke('crash_log_read'); },
    crashLogClear: function () { return invoke('crash_log_clear'); },
    migrateStatus: function () { return invoke('migrate_status'); },
    migrateBackup: function () { return invoke('migrate_backup'); },
    migrateRun: function () { return invoke('migrate_run'); },
    migrateExit: function () { return invoke('migrate_exit'); },
    themeDiscover: function () { return invoke('themes_discover'); },
    themeGlobal: function () { return invoke('theme_global'); },
    themeExport: function (json) { return invoke('theme_export', { json: json }); },
    uiFlagsGet: function () { return invoke('ui_flags_get'); },
    overlaySetHidden: function (hidden) { return invoke('overlay_set_hidden', { hidden: !!hidden }); },
    overlaySetInter: function (json) { return invoke('overlay_set_inter', { json: String(json) }); },   // состояние аукциона и колеса для виджетов в OBS
    alertsSetMuted: function (muted) { return invoke('alerts_set_muted', { muted: !!muted }); },
    onUiFlags: function (cb) { return listen('ui-flags', cb); },
    // Тестовый донат → событие `events-new` { item, totals } во все окна.
    eventsTestDonation: function () { return invoke('events_test_donation'); },
    onEventsNew: function (cb) { return listen('events-new', cb); },
    // Выкуп награды с действием «Ставка в аукцион»: { id, who, cost, text, close }. Окно принимает ставку и закрывает выкуп.
    onAuctionBid: function (cb) { return listen('auction-bid', cb); },
    // Итоги (донаты, новые фоллоу): при открытии и когда они изменились без нового события (начался эфир — фоллоу с нуля).
    eventsTotals: function () { return inApp ? invoke('events_totals') : Promise.resolve(null); },
    // История эфиров (копится в Rust): таблица и один эфир целиком (точки графика, категории).
    historyList: function () { return inApp ? invoke('history_list') : Promise.resolve([]); },
    historySession: function (id) { return inApp ? invoke('history_session', { id: id }) : Promise.resolve(null); },
    historyChatAll: function (n) { return inApp ? invoke('history_chat_all', { limit: n || 10 }) : Promise.resolve([]); },
    onEventsTotals: function (cb) { return listen('events-totals', cb); },
    // Блок в отдельное окно / обратно. `pop-closed` приходит и когда окно закрыли крестиком.
    popOut: function (id) { return invoke('window_pop_out', { id: id }); },
    popClose: function (id) { return invoke('window_pop_close', { id: id }); },
    onPopClosed: function (cb) { return listen('pop-closed', cb); },

    // ---- Музыка из Windows («Сейчас играет») ----
    // { rev, supported, note, source:{mode,appId,appName}, sources:[{id,name,playing,missing}], state:{status,title,artist,app,cover,pos,dur} }
    musicGet: function () {
      if (!inApp) return Promise.resolve(previewMusic());
      return invoke('music_get');
    },
    // mode: 'auto' (любое приложение, где играет музыка) или 'app' (только выбранное; appId — его идентификатор).
    musicDiag: function (view) { return inApp ? invoke('music_diag_run', { view: view || {} }) : Promise.resolve({ text: 'Диагностика доступна только в приложении.', path: '' }); },
    musicSetSource: function (mode, appId) { return invoke('music_set_source', { mode: mode, appId: appId || null }); },
    // Каждое изменение трека, паузы, перемотки или списка приложений — полное состояние (как у подключений).
    onMusic: function (cb) { return listen('music-changed', cb); },
    // Зрители и время эфира Twitch и YouTube: { twitch:{live,viewers,since}, youtube:{…} }. В браузере без приложения — null.
    liveStats: function () { return inApp ? invoke('live_stats_get') : Promise.resolve(null); },
    onLiveStats: function (cb) { return listen('live-stats', cb); },
    // Живой визуализатор: окно просит включить захват звука (on=true) на время предпросмотра виджета «Плеер».
    musicWatchLevels: function (on) {
      if (!inApp) return Promise.resolve();
      return invoke('music_levels_watch', { on: !!on });
    },
    // Уровни звука для предпросмотра: массив из 16 чисел 0…255 или null (звука нет).
    onMusicLevels: function (cb) { return listen('music-levels', cb); },

    // ---- Микшер (громкость программ в Windows) и «Защита от оглушения» ----
    // { rev, supported, note, device:{selected,activeName,list:[{id,name,isDefault}]}, master:{volume,muted}|null,
    //   apps:[{key,name,pid,count,volume,muted}], limiter:{enabled,threshold,maxCut,attack,release},
    //   rules:{ключ программы:{mode,threshold,maxCut}} — личные настройки программ }
    mixerGet: function () {
      if (!inApp) return Promise.resolve(previewMixer());
      return invoke('mixer_get');
    },
    // Микшер показан (on=true) или скрыт: уровни звука идут в окно только пока он виден.
    mixerWatch: function (on) {
      if (!inApp) return Promise.resolve();
      return invoke('mixer_watch', { on: !!on });
    },
    mixerSetVolume: function (key, volume) { return invoke('mixer_set_volume', { key: key, volume: volume }); },
    mixerSetMute: function (key, muted) { return invoke('mixer_set_mute', { key: key, muted: !!muted }); },
    mixerSetMaster: function (volume) { return invoke('mixer_set_master', { volume: volume }); },
    // id устройства из списка или null — «по умолчанию».
    mixerSetDevice: function (id) { return invoke('mixer_set_device', { id: id || null }); },
    // threshold 50…100 (шкала индикаторов), maxCut 10…90 (%). Rust вернёт то, что реально действует.
    // attack 20…1000 мс — как быстро снижает, release 300…8000 мс — как медленно возвращает громкость.
    mixerSetLimiter: function (enabled, threshold, maxCut, attack, release) {
      return invoke('mixer_set_limiter', { enabled: !!enabled, threshold: threshold, maxCut: maxCut, attack: attack, release: release });
    },
    // Личные настройки программы. mode: 'global' (как у всех) | 'custom' (свой порог и предел) | 'off' (не ограничивать) |
    // 'ignore' (не считать источником звука). threshold и maxCut нужны только для 'custom'.
    mixerSetRule: function (key, mode, threshold, maxCut) {
      return invoke('mixer_set_rule', { key: key, mode: mode, threshold: threshold, maxCut: maxCut });
    },
    // Структура (программы, громкости, устройства) — полное состояние; уровни звука — массив [{k,l,c}].
    onMixer: function (cb) { return listen('mixer-changed', cb); },
    onMixerLevels: function (cb) { return listen('mixer-levels', cb); },

    // ---- VR-виджет (SteamVR): отдельный процесс, см. src-tauri/src/vrwidget.rs ----
    // Состояние: { state:'stopped'|'starting'|'running'|'stopping'|'crashed', pid, startedMs, message, installing, scriptFound,
    //   settings:{python,place,gpu,demo,autostart,autoRestart,debug}, log:[строки] }
    vrGet: function () { return invoke('vr_get'); },
    vrSettingsSet: function (settings) { return invoke('vr_settings_set', { settings: settings }); },
    vrStart: function () { return invoke('vr_start'); },
    vrStop: function () { return invoke('vr_stop'); },
    vrKill: function () { return invoke('vr_kill'); },
    vrReset: function () { return invoke('vr_reset'); },
    vrCheck: function () { return invoke('vr_check'); },     // { python, missing:[], optionalMissing:[] }
    vrInstall: function () { return invoke('vr_install'); },
    onVrStatus: function (cb) { return listen('vr-status', cb); },
    onVrLog: function (cb) { return listen('vr-log', cb); }
  };

  function listen(name, cb) {
    if (!inApp || !T.event || typeof T.event.listen !== 'function') {
      return Promise.resolve(function () {});
    }
    return T.event.listen(name, function (e) { cb(e.payload); });
  }

  // В браузере без приложения бэкенда нет: честно показываем «не подключено».
  function previewConnections() {
    var off = { state: 'off', message: null, detail: null };
    return {
      rev: 0,
      twitch: { channel: null, status: off },
      youtube: { channel: null, mode: 'nokey', hasKey: false, keyHint: null, status: off },
      donations: { service: 'DonateX', hasToken: false, tokenHint: null, status: off },
      memealerts: { service: 'MemeAlerts', hasToken: false, tokenHint: null, hasStreamerId: false, streamerIdHint: null,
        note: 'Неофициальный способ, официального пока нет; MemeAlerts может изменить его без предупреждения.', status: off,
        login: { state: 'idle', message: null, detail: null }, reauth: false },
      twitchAuth: { state: 'out', login: null, userCode: null, expiresAt: null, message: null },
      twitchPoints: { state: 'off', message: null },
      twitchFollows: { state: 'off', message: null }
    };
  }

  function previewMusic() {
    return { rev: 0, supported: false, note: 'Музыка из Windows доступна только в приложении, а не в браузере.',
      source: { mode: 'auto', appId: null, appName: null }, sources: [], state: { status: 'none' } };
  }

  function previewMixer() {
    return { rev: 0, supported: false, note: 'Микшер работает только в приложении на Windows, а не в браузере.',
      device: { selected: '', activeName: null, list: [] }, master: null, apps: [],
      limiter: { enabled: false, threshold: 95, maxCut: 50, attack: 50, release: 2000 }, rules: {} };
  }

  function previewServer() {
    return { status: 'ok', port: PREVIEW_PORT, address: '127.0.0.1:' + PREVIEW_PORT, message: null, portChanged: false };
  }

  // Общий объект интерфейса. server — последнее известное состояние сервера для OBS.
  window.SA = {
    api: api,
    server: inApp ? null : previewServer(),
    // Начало ссылки на оверлей или null, если сервер не запущен / адрес ещё не получен.
    overlayBase: function () {
      var s = window.SA.server;
      return s && s.status === 'ok' ? 'http://127.0.0.1:' + s.port + '/overlay/' : null;
    },
    // Почему ссылки пока нет — текст для пользователя.
    noServer: function () {
      var s = window.SA.server;
      if (!s) return 'Адрес сервера ещё не получен — попробуйте через секунду.';
      return s.message || 'Сервер для OBS не запущен.';
    }
  };
})();
