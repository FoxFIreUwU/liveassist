//! Tauri commands. KEEP IN SYNC with `ui/src/api.ts` (types + names).

use crate::state::{ApplyError, AppState};
use bypass_core::config::{AppConfig, GameFilterConfig, Group, Mode, Profile, Subscription};
use bypass_core::links::{parse_link, parse_subscription};
use bypass_core::manager::{LogSource, Status};
use bypass_core::zapret::{
    delete_custom, format_template, normalize_text, parse_list_text, save_custom, valid_ports, validate_extra_args, IpsetMode,
    Strategy, UserList,
};
use bypass_core::zapret::release::{self, versions_root, InstalledRelease, RemoteRelease, ReleaseStore, BUNDLED};
use serde::Serialize;
use tauri::{Manager, State};

fn e<T: std::fmt::Display>(x: T) -> String {
    x.to_string()
}

fn new_id(prefix: &str) -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{prefix}-{t:x}")
}

#[derive(Serialize)]
pub struct StateDto {
    config: AppConfig,
    status: Status,
    strategies: Vec<Strategy>,
    ipset: IpsetMode,
    versions: VersionsDto,
}

/// Версии Zapret: куда сохраняются, какая активна, что установлено.
#[derive(Serialize)]
pub struct VersionsDto {
    root: String,
    default_root: String,
    active: String,
    previous: Option<String>,
    installed: Vec<InstalledRelease>,
}

fn versions_dto(cfg: &AppConfig, paths: &bypass_core::paths::Paths) -> VersionsDto {
    let root = versions_root(cfg, paths);
    VersionsDto {
        installed: ReleaseStore::new(root.clone()).list(),
        root: root.to_string_lossy().into_owned(),
        default_root: paths.default_versions_dir().to_string_lossy().into_owned(),
        active: cfg.active_release.clone(),
        previous: cfg.previous_release.clone(),
    }
}

#[tauri::command]
pub async fn get_state(state: State<'_, AppState>) -> Result<StateDto, String> {
    let config = state.cfg.lock().await.clone();
    let versions = versions_dto(&config, &state.paths);
    let mut mgr = state.mgr.lock().await;
    Ok(StateDto { config, status: mgr.status(), strategies: mgr.strategies().map_err(e)?, ipset: state.lists().ipset_mode(), versions })
}

/// Применить режим из любого места (главное окно, мини-окно, трей, автозапуск). Если быстрая проверка сервера VPN
/// не прошла, спрашивает системным окном «Да/Нет»: «Да» — подключаемся без проверки, «Нет» — остаёмся как были.
/// `restore_on_no`: при «Нет» вернуть прежний режим, если проверка успела его остановить.
pub async fn apply_mode_prompted(app: &tauri::AppHandle, mode: Mode, restore_on_no: bool) -> Result<(), String> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let state = app.state::<AppState>();
    let prev = state.cfg.lock().await.mode;
    match state.apply_mode(mode).await {
        Ok(()) => Ok(()),
        Err(ApplyError::Other(m)) => Err(m),
        Err(ApplyError::ServerUnreachable(msg)) => {
            let question = format!("{msg}\n\nВозможно, сервер выключен или заблокирован. Всё равно попробовать подключиться?");
            let handle = app.clone();
            let yes = tauri::async_runtime::spawn_blocking(move || {
                handle
                    .dialog()
                    .message(question)
                    .title("BypassHub — сервер недоступен")
                    .kind(MessageDialogKind::Warning)
                    .buttons(MessageDialogButtons::YesNo)
                    .blocking_show()
            })
            .await
            .unwrap_or(false);
            if yes {
                return state.apply_mode_opts(mode, true).await.map_err(|e| e.to_string());
            }
            let now = state.cfg.lock().await.mode;
            if restore_on_no && prev != Mode::Off && prev != mode && now != prev {
                // Проверка уже остановила прежний режим (так бывает, когда работал VPN) — поднимаем его обратно.
                let _ = state.apply_mode_opts(prev, true).await;
            }
            Ok(())
        }
    }
}

#[tauri::command]
pub async fn set_mode(app: tauri::AppHandle, mode: Mode) -> Result<(), String> {
    apply_mode_prompted(&app, mode, true).await
}

/// «Пинг» серверов VPN-ключей: время TCP-подключения к порту сервера (см. core `diag::probe_server`).
/// `ids == None` — все ключи. Ничего секретного наружу не отдаёт: только id, признак доступности и миллисекунды.
#[tauri::command]
pub async fn ping_profiles(state: State<'_, AppState>, ids: Option<Vec<String>>) -> Result<Vec<bypass_core::diag::PingResult>, String> {
    use bypass_core::diag::{is_udp_protocol, ping_many, PingResult};
    let profiles = state.cfg.lock().await.vpn.profiles.clone();
    let mut items = Vec::new();
    let mut bad = Vec::new();
    for p in profiles.iter().filter(|p| ids.as_ref().map_or(true, |v| v.contains(&p.id))) {
        match parse_link(&p.link) {
            Ok(l) => items.push((p.id.clone(), l.server.clone(), l.port, is_udp_protocol(&l.protocol))),
            Err(err) => bad.push(PingResult { id: p.id.clone(), ok: false, checked: true, ms: None, detail: format!("ключ не разбирается: {err}") }),
        }
    }
    let mut out = ping_many(items, std::time::Duration::from_secs(4)).await;
    out.extend(bad);
    Ok(out)
}

/// Прервать идущее переключение режима (не ждёт блокировок: только будит `apply_mode`).
#[tauri::command]
pub fn cancel_mode(state: State<'_, AppState>) {
    state.cancel.notify_waiters();
}

#[tauri::command]
pub async fn select_strategy(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.cfg.lock().await.strategy_id = Some(id);
    state.save_cfg().await?;
    state.reapply_if_running().await
}

/// Everything the advanced Zapret page needs about one strategy.
#[derive(Serialize)]
pub struct StrategyDetails {
    pub id: String,
    pub name: String,
    pub custom: bool,
    /// Editable template text (placeholders %BIN% %LISTS% %GameFilterTCP% %GameFilterUDP% left intact).
    pub text: String,
    pub base_tcp: String,
    pub base_udp: String,
    /// The exact command line that will run now (paths, game filter, overrides and extra args applied).
    pub command: String,
}

/// `id = None` → the strategy currently selected in the config.
#[tauri::command]
pub async fn strategy_details(state: State<'_, AppState>, id: Option<String>) -> Result<StrategyDetails, String> {
    let cfg = state.cfg.lock().await.clone();
    let mgr = state.mgr.lock().await;
    let s = match &id {
        Some(id) => mgr.strategy_by_id(id),
        None => mgr.chosen_strategy(&cfg),
    }
    .map_err(e)?;
    let (base_tcp, base_udp) = s.base_ports();
    let mut shown = cfg;
    shown.strategy_id = Some(s.id.clone());
    let command = mgr.zapret_command_line(&shown).map_err(e)?;
    Ok(StrategyDetails { id: s.id.clone(), name: s.name.clone(), custom: s.custom, text: s.template_text(), base_tcp, base_udp, command })
}

/// Validate + normalise arbitrary text (plain args or a whole .bat) without saving anything.
#[tauri::command]
pub async fn strategy_normalize(text: String) -> Result<String, String> {
    normalize_text(&text).map(|t| format_template(&t)).map_err(e)
}

#[tauri::command]
pub async fn custom_strategy_save(state: State<'_, AppState>, name: String, text: String) -> Result<String, String> {
    save_custom(&state.paths.custom_strategies_dir(), &name, &text).map_err(e)
}

#[tauri::command]
pub async fn custom_strategy_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    delete_custom(&state.paths.custom_strategies_dir(), &id).map_err(e)?;
    {
        let mut cfg = state.cfg.lock().await;
        if cfg.strategy_id.as_deref() == Some(id.as_str()) {
            cfg.strategy_id = None;
        }
    }
    state.save_cfg().await?;
    state.reapply_if_running().await
}

#[tauri::command]
pub async fn set_extra_args(state: State<'_, AppState>, text: String) -> Result<(), String> {
    validate_extra_args(&text).map_err(e)?;
    state.cfg.lock().await.extra_args = text.trim().to_string();
    state.save_cfg().await?;
    state.reapply_if_running().await
}

/// Empty / None = use the strategy's own base ports.
#[tauri::command]
pub async fn set_wf_ports(state: State<'_, AppState>, tcp: Option<String>, udp: Option<String>) -> Result<(), String> {
    let norm = |v: Option<String>| -> Result<Option<String>, String> {
        match v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            None => Ok(None),
            Some(s) if valid_ports(&s) => Ok(Some(s)),
            Some(s) => Err(format!("недопустимые порты `{s}` — только цифры, запятые и дефисы, например 80,443,2053-2083")),
        }
    };
    let (tcp, udp) = (norm(tcp)?, norm(udp)?);
    {
        let mut cfg = state.cfg.lock().await;
        cfg.wf_tcp = tcp;
        cfg.wf_udp = udp;
    }
    state.save_cfg().await?;
    state.reapply_if_running().await
}

#[tauri::command]
pub async fn set_game_filter(state: State<'_, AppState>, filter: GameFilterConfig) -> Result<(), String> {
    state.cfg.lock().await.game_filter = filter;
    state.save_cfg().await?;
    state.reapply_if_running().await
}

#[tauri::command]
pub async fn set_ipset(state: State<'_, AppState>, mode: IpsetMode) -> Result<(), String> {
    state.lists().set_ipset_mode(mode).map_err(e)?;
    state.reapply_if_running().await
}

#[tauri::command]
pub async fn update_ipset(state: State<'_, AppState>) -> Result<usize, String> {
    state.lists().update_ipset().await.map_err(e)
}

#[tauri::command]
pub async fn get_user_list(state: State<'_, AppState>, kind: UserList) -> Result<Vec<String>, String> {
    state.lists().read(kind).map_err(e)
}

/// Download a plain-text list (https only, max 2 MB) and return its cleaned entries; nothing is saved.
#[tauri::command]
pub async fn fetch_list_url(url: String) -> Result<Vec<String>, String> {
    let url = url.trim();
    if !url.starts_with("https://") {
        return Err("поддерживаются только ссылки https://".into());
    }
    let body = bypass_core::links::fetch_text(url).await.map_err(e)?;
    if body.len() > 2_000_000 {
        return Err("файл слишком большой (больше 2 МБ)".into());
    }
    Ok(parse_list_text(&body))
}

#[tauri::command]
pub async fn set_user_list(state: State<'_, AppState>, kind: UserList, items: Vec<String>) -> Result<(), String> {
    state.lists().write(kind, &items).map_err(e)?;
    state.reapply_if_running().await
}

// ---------- версии Zapret (GitHub), папка установки, первичная настройка ----------

/// Системный диалог выбора папки. `None` — пользователь отменил.
#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle, start: Option<String>) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let mut dialog = app.dialog().file().set_title("Папка для версий Zapret");
    if let Some(s) = start.filter(|s| !s.trim().is_empty()) {
        dialog = dialog.set_directory(s);
    }
    match dialog.blocking_pick_folder() {
        Some(p) => Ok(Some(p.into_path().map_err(e)?.to_string_lossy().into_owned())),
        None => Ok(None),
    }
}

/// Приводит выбранную папку к виду для конфига: `None`, если это папка по умолчанию.
fn root_for_config(state: &AppState, root: &str) -> Result<Option<String>, String> {
    let p = release::validate_root(root, &state.paths).map_err(e)?;
    Ok(if p == state.paths.default_versions_dir() { None } else { Some(p.to_string_lossy().into_owned()) })
}

/// Конец мастера первого запуска: папка для версий (пусто = по умолчанию) и автопроверка обновлений.
#[tauri::command]
pub async fn setup_complete(state: State<'_, AppState>, root: Option<String>, auto_check: bool) -> Result<(), String> {
    let root = match root.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) => root_for_config(&state, r)?,
        None => {
            std::fs::create_dir_all(state.paths.default_versions_dir()).map_err(e)?;
            None
        }
    };
    {
        let mut cfg = state.cfg.lock().await;
        cfg.zapret_root = root;
        cfg.auto_check_updates = auto_check;
        cfg.setup_done = true;
    }
    state.save_cfg().await
}

/// Папки, которые стоит добавить в исключения Защитника Windows, если он ошибочно блокирует программу.
#[derive(Serialize)]
pub struct DefenderInfo {
    /// Только Windows: на других ОС окно с подсказкой не показываем.
    windows: bool,
    paths: Vec<String>,
}

/// Только сведения для подсказки — приложение само НИЧЕГО не добавляет в исключения.
#[tauri::command]
pub async fn defender_info(state: State<'_, AppState>) -> Result<DefenderInfo, String> {
    let mut paths: Vec<String> = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        paths.push(dir.to_string_lossy().into_owned());
    }
    let data = state.paths.app_data.to_string_lossy().into_owned();
    if !paths.contains(&data) {
        paths.push(data);
    }
    Ok(DefenderInfo { windows: cfg!(windows), paths })
}

/// Открыть «Безопасность Windows → Защита от вирусов и угроз → Параметры». Исключения добавляет сам пользователь.
#[tauri::command]
pub fn open_defender_settings() -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("explorer.exe")
            .arg("windowsdefender://threatsettings")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
            .map_err(e)
    }
    #[cfg(not(windows))]
    {
        Err("Доступно только в Windows".to_string())
    }
}

#[tauri::command]
pub async fn set_auto_check(state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    state.cfg.lock().await.auto_check_updates = enabled;
    state.save_cfg().await
}

/// Сменить папку версий; `move_existing` переносит уже скачанные версии и архивы.
#[tauri::command]
pub async fn zapret_set_root(state: State<'_, AppState>, path: String, move_existing: bool) -> Result<(), String> {
    let new_cfg_value = root_for_config(&state, &path)?;
    let mut cfg = state.cfg.lock().await;
    let old = versions_root(&cfg, &state.paths);
    cfg.zapret_root = new_cfg_value;
    let new = versions_root(&cfg, &state.paths);
    if move_existing {
        if let Err(err) = release::move_root(&old, &new) {
            cfg.zapret_root = if old == state.paths.default_versions_dir() { None } else { Some(old.to_string_lossy().into_owned()) };
            return Err(e(err));
        }
    }
    drop(cfg);
    state.save_cfg().await
}

#[derive(Serialize)]
pub struct UpdateInfo {
    release: RemoteRelease,
    /// Этот релиз уже установлен (лежит в папке версий).
    installed: bool,
    /// Новее активной версии и ещё не установлен — стоит предложить.
    newer: bool,
    active: String,
}

/// Спросить у GitHub последний релиз. Ничего не скачивает и не меняет.
#[tauri::command]
pub async fn zapret_check_update(state: State<'_, AppState>) -> Result<UpdateInfo, String> {
    let rel = release::fetch_latest().await.map_err(e)?;
    let (root, active) = {
        let c = state.cfg.lock().await;
        (versions_root(&c, &state.paths), c.active_release.clone())
    };
    let installed_list = ReleaseStore::new(root).list();
    Ok(UpdateInfo {
        installed: installed_list.iter().any(|i| i.tag == rel.tag),
        newer: release::update_available(&rel.tag, &installed_list, &active),
        active,
        release: rel,
    })
}

/// Скачать и установить версию `tag` (вызывается только после подтверждения пользователя в интерфейсе).
/// Адрес архива берётся из ответа GitHub по тегу. `activate` — сразу переключиться на неё.
#[tauri::command]
pub async fn zapret_install_release(state: State<'_, AppState>, tag: String, allow_unverified: bool, activate: bool) -> Result<(), String> {
    let rel = release::fetch_by_tag(&tag).await.map_err(e)?;
    let root = versions_root(&*state.cfg.lock().await, &state.paths);
    ReleaseStore::new(root).install(&rel, allow_unverified).await.map_err(e)?;
    if activate {
        state.activate_release(&rel.tag).await?;
    }
    Ok(())
}

/// Сделать активной установленную версию или `"bundled"` (встроенную) — это и есть откат.
#[tauri::command]
pub async fn zapret_activate(state: State<'_, AppState>, tag: String) -> Result<(), String> {
    state.activate_release(&tag).await
}

/// Удалить установленную версию с диска. Активную и встроенную удалить нельзя.
#[tauri::command]
pub async fn zapret_delete_version(state: State<'_, AppState>, tag: String) -> Result<(), String> {
    let root = {
        let mut cfg = state.cfg.lock().await;
        if tag == BUNDLED || cfg.active_release == tag {
            return Err("активную и встроенную версии удалить нельзя — сначала переключитесь на другую".into());
        }
        if cfg.previous_release.as_deref() == Some(tag.as_str()) {
            cfg.previous_release = None;
        }
        versions_root(&cfg, &state.paths)
    };
    ReleaseStore::new(root).delete(&tag).map_err(e)?;
    state.save_cfg().await
}

// ---------- VPN profiles ----------

#[tauri::command]
pub async fn vpn_add_link(state: State<'_, AppState>, link: String, group: Option<String>) -> Result<(), String> {
    let parsed = parse_link(&link).map_err(e)?;
    let id = new_id("p");
    let mut cfg = state.cfg.lock().await;
    // группа должна быть своей и существующей, иначе ключ попадает в «Ключи»
    let group = group.filter(|g| cfg.vpn.groups.iter().any(|x| &x.id == g));
    cfg.vpn.profiles.push(Profile { id: id.clone(), name: parsed.name, link: link.trim().to_string(), subscription: None, group });
    cfg.vpn.active_profile.get_or_insert(id);
    drop(cfg);
    state.save_cfg().await
}

async fn import_subscription(state: &AppState, sub: &Subscription) -> Result<usize, String> {
    let t = bypass_core::activity::start("net", format!("Загрузка подписки: {}", bypass_core::activity::host_of(&sub.url)));
    let body = t.finish(reqwest_get(&sub.url).await, "получено")?;
    let mut cfg = state.cfg.lock().await;
    // обновление группы не должно сбивать выбранный ключ: запоминаем его ссылку и находим после перезагрузки
    let active_link = cfg.vpn.active_profile.as_ref()
        .and_then(|a| cfg.vpn.profiles.iter().find(|p| &p.id == a && p.subscription.as_deref() == Some(&sub.id)))
        .map(|p| p.link.clone());
    cfg.vpn.profiles.retain(|p| p.subscription.as_deref() != Some(&sub.id));
    let mut n = 0;
    for (raw, parsed) in parse_subscription(&body) {
        if let Ok(p) = parsed {
            cfg.vpn.profiles.push(Profile { id: new_id("p"), name: p.name, link: raw, subscription: Some(sub.id.clone()), group: None });
            n += 1;
        }
    }
    if let Some(l) = active_link {
        if let Some(p) = cfg.vpn.profiles.iter().find(|p| p.subscription.as_deref() == Some(&sub.id) && p.link == l) {
            cfg.vpn.active_profile = Some(p.id.clone());
        }
    }
    if cfg.vpn.active_profile.as_ref().map_or(true, |a| !cfg.vpn.profiles.iter().any(|p| &p.id == a)) {
        cfg.vpn.active_profile = cfg.vpn.profiles.first().map(|p| p.id.clone());
    }
    bypass_core::activity::note("net", "Подписка обработана", format!("ключей добавлено: {n}"));
    Ok(n)
}

/// Subscriptions are fetched through core's reqwest (re-exported helper).
async fn reqwest_get(url: &str) -> Result<String, String> {
    bypass_core::links::fetch_text(url).await.map_err(e)
}

#[tauri::command]
pub async fn vpn_add_subscription(state: State<'_, AppState>, url: String, name: Option<String>) -> Result<usize, String> {
    let sub = Subscription { id: new_id("s"), name: name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| bypass_core::activity::host_of(&url)), url };
    let n = import_subscription(&state, &sub).await?;
    state.cfg.lock().await.vpn.subscriptions.push(sub);
    state.save_cfg().await?;
    Ok(n)
}

#[tauri::command]
pub async fn vpn_refresh_subscription(state: State<'_, AppState>, id: String) -> Result<usize, String> {
    let sub = state.cfg.lock().await.vpn.subscriptions.iter().find(|s| s.id == id).cloned().ok_or("unknown subscription")?;
    let n = import_subscription(&state, &sub).await?;
    state.save_cfg().await?;
    Ok(n)
}

#[tauri::command]
pub async fn vpn_remove_profile(state: State<'_, AppState>, id: String) -> Result<(), String> {
    {
        let mut cfg = state.cfg.lock().await;
        cfg.vpn.profiles.retain(|p| p.id != id);
        if cfg.vpn.active_profile.as_deref() == Some(&id) {
            cfg.vpn.active_profile = cfg.vpn.profiles.first().map(|p| p.id.clone());
        }
    }
    state.save_cfg().await
}

fn fix_active(cfg: &mut AppConfig) {
    if cfg.vpn.active_profile.as_ref().map_or(true, |a| !cfg.vpn.profiles.iter().any(|p| &p.id == a)) {
        cfg.vpn.active_profile = cfg.vpn.profiles.first().map(|p| p.id.clone());
    }
}

/// Создать свою группу ключей; возвращает её id.
#[tauri::command]
pub async fn vpn_create_group(state: State<'_, AppState>, name: String) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("введите название группы".into());
    }
    let id = new_id("g");
    state.cfg.lock().await.vpn.groups.push(Group { id: id.clone(), name });
    state.save_cfg().await?;
    Ok(id)
}

/// Переименовать свою группу или группу-подписку.
#[tauri::command]
pub async fn vpn_rename_group(state: State<'_, AppState>, id: String, name: String) -> Result<(), String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("название не может быть пустым".into());
    }
    {
        let mut cfg = state.cfg.lock().await;
        if let Some(g) = cfg.vpn.groups.iter_mut().find(|g| g.id == id) {
            g.name = name;
        } else if let Some(s) = cfg.vpn.subscriptions.iter_mut().find(|s| s.id == id) {
            s.name = name;
        } else {
            return Err("группа не найдена".into());
        }
    }
    state.save_cfg().await
}

/// Удалить группу. Своя группа: ключи переезжают в «Ключи». Подписка: удаляется вместе со своими ключами.
#[tauri::command]
pub async fn vpn_remove_group(state: State<'_, AppState>, id: String) -> Result<(), String> {
    {
        let mut cfg = state.cfg.lock().await;
        if cfg.vpn.groups.iter().any(|g| g.id == id) {
            cfg.vpn.groups.retain(|g| g.id != id);
            for p in cfg.vpn.profiles.iter_mut().filter(|p| p.group.as_deref() == Some(&id)) {
                p.group = None;
            }
        } else if cfg.vpn.subscriptions.iter().any(|s| s.id == id) {
            cfg.vpn.subscriptions.retain(|s| s.id != id);
            cfg.vpn.profiles.retain(|p| p.subscription.as_deref() != Some(&id));
            fix_active(&mut cfg);
        } else {
            return Err("группа не найдена".into());
        }
    }
    state.save_cfg().await
}

/// Перенести ключ в свою группу (`None` = «Ключи»). Ключ из подписки при этом перестаёт обновляться вместе с ней.
#[tauri::command]
pub async fn vpn_move_profile(state: State<'_, AppState>, id: String, group: Option<String>) -> Result<(), String> {
    {
        let mut cfg = state.cfg.lock().await;
        if let Some(g) = &group {
            if !cfg.vpn.groups.iter().any(|x| &x.id == g) {
                return Err("группа не найдена".into());
            }
        }
        let p = cfg.vpn.profiles.iter_mut().find(|p| p.id == id).ok_or("ключ не найден")?;
        p.group = group;
        p.subscription = None;
    }
    state.save_cfg().await
}

#[tauri::command]
pub async fn vpn_select_profile(app: tauri::AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.cfg.lock().await.vpn.active_profile = Some(id);
    state.save_cfg().await?;
    // Новый ключ = новый сервер: перед переключением быстро проверяем, что он отвечает (при «нет» — спросим).
    let mode = state.cfg.lock().await.mode;
    if mode == Mode::Off {
        return Ok(());
    }
    // Прежний ключ уже заменён, вернуть «как было» нечем — при «Нет» режим остаётся выключенным.
    apply_mode_prompted(&app, mode, false).await
}

#[tauri::command]
pub async fn vpn_set_routing(state: State<'_, AppState>, domains: Vec<String>, cidrs: Vec<String>, processes: Vec<String>) -> Result<(), String> {
    {
        let mut cfg = state.cfg.lock().await;
        cfg.vpn.hybrid_domains = domains;
        cfg.vpn.hybrid_cidrs = cidrs;
        cfg.vpn.hybrid_processes = processes;
    }
    state.save_cfg().await?;
    state.reapply_if_running().await
}

#[tauri::command]
pub async fn set_app_options(state: State<'_, AppState>, restore_mode_on_launch: bool, start_minimized: bool) -> Result<(), String> {
    {
        let mut cfg = state.cfg.lock().await;
        cfg.restore_mode_on_launch = restore_mode_on_launch;
        cfg.start_minimized = start_minimized;
    }
    state.save_cfg().await
}

#[tauri::command]
pub async fn get_logs(state: State<'_, AppState>, source: String) -> Result<Vec<String>, String> {
    let which = if source == "vpn" { LogSource::Vpn } else { LogSource::Zapret };
    Ok(state.mgr.lock().await.logs(which))
}

/// Connectivity probe used by the UI to show whether the bypass works (see core `diag`).
#[tauri::command]
pub async fn check_targets() -> Vec<bypass_core::diag::TargetResult> {
    bypass_core::diag::check_targets().await
}

// ---------- tray popup ----------

/// Mini popup → open the full window.
#[tauri::command]
pub fn open_main(app: tauri::AppHandle) {
    crate::tray::hide_mini(&app);
    crate::tray::show_main(&app);
}

#[tauri::command]
pub fn hide_mini(app: tauri::AppHandle) {
    crate::tray::hide_mini(&app);
}

#[tauri::command]
pub fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

/// Mini popup reports its content height (logical px) so the window can fit it.
#[tauri::command]
pub fn fit_mini(app: tauri::AppHandle, height: f64) {
    crate::tray::fit_mini(&app, height);
}

/// Журнал активности: записи, изменившиеся после ревизии `since` (0 — все).
#[tauri::command]
pub fn get_activity(since: u64) -> bypass_core::activity::Snapshot {
    bypass_core::activity::since(since)
}

#[tauri::command]
pub fn clear_activity() {
    bypass_core::activity::clear_finished();
}

/// «Применить ко всем программам» из FoxFire Hub: `<AppData>/FoxFire/themes/_global.json` (тема + номер версии `rev`).
#[tauri::command]
pub fn theme_global(app: tauri::AppHandle) -> Option<String> {
    use tauri::Manager;
    let p = app.path().data_dir().ok()?.join("FoxFire").join("themes").join("_global.json");
    let m = std::fs::metadata(&p).ok()?;
    if !m.is_file() || m.len() > 8192 {
        return None;
    }
    std::fs::read_to_string(p).ok()
}

/// Темы других программ FoxFire: `<AppData>/FoxFire/themes/*.json` (кладёт, например, LiveAssist).
/// Возвращает тексты файлов (до 8 КБ, не больше 16 штук); разбор и проверка цветов — в интерфейсе.
#[tauri::command]
pub fn themes_discover(app: tauri::AppHandle) -> Vec<String> {
    use tauri::Manager;
    let Ok(base) = app.path().data_dir() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(base.join("FoxFire").join("themes")) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        if entry.metadata().map(|m| m.is_file() && m.len() <= 8192).unwrap_or(false) {
            if let Ok(t) = std::fs::read_to_string(&p) {
                out.push(t);
            }
        }
        if out.len() >= 16 {
            break;
        }
    }
    out
}
