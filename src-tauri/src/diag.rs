//! Диагностика музыки/звука: собирает в один текстовый отчёт всё, из-за чего «не видит браузер» или «нет звука».
//! Запускается кнопкой в разделе «Музыка» (после того как человек включил музыку). Ничего не меняет в системе:
//! только читает списки Windows и ~5 секунд замеряет громкость каждой аудио-сессии на каждом устройстве вывода.
//! Отчёт сохраняется в папку данных (`diagnostics/`) и возвращается в окно — его можно скопировать и прислать.
use serde::Serialize;

#[derive(Serialize)]
pub struct DiagOut {
    pub path: String,
    pub text: String,
}

fn civil(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC", y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

fn data_dir(app: &tauri::AppHandle) -> std::path::PathBuf {
    app.path_resolver()
        .app_data_dir()
        .unwrap_or_else(|| tauri::api::path::data_dir().unwrap_or_else(std::env::temp_dir).join("FoxFire"))
}

#[tauri::command]
pub async fn music_diag_run(app: tauri::AppHandle, state: tauri::State<'_, crate::state::SharedState>, view: serde_json::Value) -> Result<DiagOut, String> {
    let dir = data_dir(&app);
    let info = state.server_info();
    let port = info.port;
    let server = format!("{:?}", info);
    tauri::async_runtime::spawn_blocking(move || run(dir, view, server, port))
        .await
        .map_err(|e| format!("диагностика упала: {}", e))
}

#[cfg(not(windows))]
fn run(_dir: std::path::PathBuf, _view: serde_json::Value, _server: String, _port: Option<u16>) -> DiagOut {
    DiagOut { path: String::new(), text: "Диагностика звука работает только на Windows.".into() }
}

#[cfg(windows)]
#[allow(unused_variables, unused_mut)]
fn run(dir: std::path::PathBuf, view: serde_json::Value, server: String, server_port: Option<u16>) -> DiagOut {
    use std::fmt::Write as _;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut r = String::new();
    let mut hints: Vec<String> = Vec::new();
    applog("запущена диагностика");
    let _ = writeln!(r, "=== StreamAssist: диагностика музыки и звука ===");
    let _ = writeln!(r, "Время: {}", civil(now));
    let _ = writeln!(r, "Версия программы: {}", env!("CARGO_PKG_VERSION"));

    // — Windows —
    let ver = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd").args(["/c", "ver"]).creation_flags(0x0800_0000).output().ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    };
    let build: u32 = ver.split(|c: char| !c.is_ascii_digit() && c != '.').find_map(|t| {
        let p: Vec<&str> = t.split('.').collect();
        if p.len() >= 3 && p[0] == "10" { p[2].parse().ok() } else { None }
    }).unwrap_or(0);
    let _ = writeln!(r, "Windows: {} (сборка {})", ver, build);
    if build != 0 && build < 17763 { hints.push("Windows старше 10 версии 1809: чтение музыки из Windows (медиа-сессии) не поддерживается.".into()); }
    if build != 0 && build < 19041 { hints.push("Windows старше 10 версии 2004 (сборка 19041): захват звука ОДНОГО приложения не работает, возможен только весь звук.".into()); }

    // — то, что прислал интерфейс —
    let _ = writeln!(r, "\n--- Что видит программа сейчас (из окна) ---");
    let _ = writeln!(r, "{}", serde_json::to_string_pretty(&view).unwrap_or_default());

    // — медиа-сессии Windows —
    let _ = writeln!(r, "\n--- Медиа-сессии Windows (то, что в окошке громкости) ---");
    let mut smtc_count = 0usize;
    match smtc_list() {
        Ok(list) => {
            smtc_count = list.len();
            if list.is_empty() { let _ = writeln!(r, "(пусто)"); }
            for l in &list { let _ = writeln!(r, "• {}", l); }
        }
        Err(e) => { let _ = writeln!(r, "ОШИБКА: {}", e); hints.push(format!("Windows не отдала список медиа-сессий: {}. Проверьте службы Windows и обновления.", e)); }
    }

    // — процессы —
    let procs = crate::music::procs_list();
    let interesting = ["chrome", "msedge", "firefox", "opera", "browser", "brave", "vivaldi", "spotify", "yandexmusic", "яндекс музыка", "vlc", "aimp", "foobar", "itunes", "applemusic", "discord", "obs"];
    let _ = writeln!(r, "\n--- Запущенные плееры и браузеры ---");
    let mut found_player = false;
    for p in &procs {
        let l = p.exe.to_lowercase();
        if interesting.iter().any(|k| l.contains(k)) { found_player = true; let _ = writeln!(r, "pid {:>6}  родитель {:>6}  {}", p.pid, p.parent, p.exe); }
    }
    if !found_player { let _ = writeln!(r, "(ничего знакомого не запущено)"); }

    // — устройства и аудио-сессии с замером громкости —
    let _ = writeln!(r, "\n--- Аудио-устройства вывода и сессии (замер ~5 с: музыка должна играть) ---");
    let mut loud_any = false;
    let mut loud_on_default = false;
    let mut loud_names: Vec<String> = Vec::new();
    let mut dev_names: Vec<String> = Vec::new();
    let mut default_name = String::new();
    let mut playing_pids: Vec<u32> = Vec::new();
    match audio_scan(&procs) {
        Ok(devs) => {
            if devs.is_empty() { hints.push("Нет ни одного активного устройства вывода звука. Подключите колонки/наушники или включите устройство в «Параметры звука».".into()); }
            for d in &devs {
                dev_names.push(d.name.clone());
                if d.default { default_name = d.name.clone(); }
                let _ = writeln!(r, "\n[{}] {}{}", if d.default { "по умолчанию" } else { "не по умолчанию" }, d.name,
                    if d.mute { "  — ВЫКЛЮЧЕН ЗВУК (mute)" } else { "" });
                let _ = writeln!(r, "  громкость устройства: {}%   пик устройства за замер: {:.3}", (d.vol * 100.0).round(), d.peak);
                if d.default && d.mute { hints.push("Звук на устройстве по умолчанию выключен (mute).".into()); }
                if d.default && d.vol < 0.02 { hints.push("Громкость устройства по умолчанию ~0%.".into()); }
                for s in &d.sessions {
                    let _ = writeln!(r, "  • pid {:>6} {:<28} состояние: {:<9} громкость: {:>3}%{} пик: {:.3}", s.pid, s.exe, s.state,
                        (s.vol * 100.0).round(), if s.mute { " MUTE" } else { "" }, s.peak);
                    if s.peak > 0.002 && !s.mute { loud_any = true; loud_names.push(s.exe.clone()); if s.pid != 0 { playing_pids.push(s.pid); } if d.default { loud_on_default = true; } }
                }
            }
            if !devs.iter().any(|d| d.default) && !devs.is_empty() { hints.push("Windows не выбрала устройство вывода по умолчанию.".into()); }
        }
        Err(e) => { let _ = writeln!(r, "ОШИБКА: {}", e); hints.push(format!("Не удалось прочитать аудио-устройства: {}", e)); }
    }
    if !loud_any {
        hints.push("За время замера НИ ОДНА программа не выдавала звук (пик 0). Музыка не играла, была на паузе, заглушена в микшере Windows или идёт через устройство/программу, которую Windows не показывает (exclusive-режим, ASIO).".into());
    } else if !loud_on_default {
        hints.push("Звук есть, но НЕ на устройстве вывода по умолчанию. Захват слушает устройство по умолчанию — поменяйте его в Windows или включите вывод браузера на него.".into());
    }
    if loud_any && smtc_count == 0 {
        hints.push(format!("Звук идёт ({}), но приложение не публикует себя в медиа-сессии Windows — поэтому названия трека нет. У браузера включите «Управление мультимедиа» (Chrome/Edge: chrome://flags → Hardware Media Key Handling; Firefox: media.hardwaremediakeys.enabled), либо сайт не использует Media Session.", loud_names.join(", ")));
    }
    if smtc_count > 0 && !loud_any {
        hints.push("Медиа-сессия есть, но звука нет: плеер «играет» без звука (пауза/mute/другое устройство).".into());
    }

    // — cpal —
    let _ = writeln!(r, "\n--- Захват звука (cpal / WASAPI loopback) ---");
    {
        use cpal::traits::{DeviceTrait, HostTrait};
        let host = cpal::default_host();
        match host.default_output_device() {
            Some(d) => {
                let _ = writeln!(r, "Устройство по умолчанию: {}", d.name().unwrap_or_else(|e| format!("(имя недоступно: {})", e)));
                match d.default_output_config() {
                    Ok(c) => { let _ = writeln!(r, "Формат: {} Гц, {} каналов, {:?}", c.sample_rate().0, c.channels(), c.sample_format()); }
                    Err(e) => { let _ = writeln!(r, "Формат не получен: {}", e); hints.push(format!("Формат устройства вывода не читается ({}). Закройте программы в эксклюзивном режиме, перезапустите службу «Windows Audio».", e)); }
                }
            }
            None => { let _ = writeln!(r, "Устройства по умолчанию нет"); hints.push("cpal не нашёл устройство вывода по умолчанию — захват невозможен.".into()); }
        }
        if let Ok(it) = host.output_devices() { for d in it { let _ = writeln!(r, "• {}", d.name().unwrap_or_default()); } }
    }
    let _ = writeln!(r, "Захват одного приложения: {}", if cfg!(feature = "app-loopback") { if build >= 19041 { "включён в сборку, система поддерживает" } else { "включён в сборку, но Windows слишком старая" } } else { "ОТКЛЮЧЁН в сборке (нет feature app-loopback)" });
    if !cfg!(feature = "app-loopback") { hints.push("Программа собрана без захвата одного приложения: доступен только «автоматический»/весь звук.".into()); }

    // — реальные пробы захвата —
    let _ = writeln!(r, "\n--- ПРОБА захвата всего звука (как делает программа, 3 с) ---");
    match probe_system() {
        Ok((fmt, peak, calls)) => {
            let _ = writeln!(r, "Захват открылся: {}; вызовов {}; пик звука {:.4}", fmt, calls, peak);
            if peak <= 0.0005 && loud_on_default { hints.push("Захват всего звука открывается, но принёс тишину, хотя микшер Windows показывает звук. Частая причина: эксклюзивный режим устройства, «улучшения» звука (Nahimic/Sonar/Equalizer APO) или виртуальный драйвер.".into()); }
        }
        Err(e) => { let _ = writeln!(r, "ОШИБКА открытия захвата: {}", e); hints.push(format!("Захват всего звука НЕ открывается: {}", e)); }
    }
    let _ = writeln!(r, "\n--- ПРОБА захвата одного приложения ---");
    #[cfg(feature = "app-loopback")]
    {
        let mut cands: Vec<(u32, String)> = Vec::new();
        for &pid in playing_pids.iter() {
            let exe = procs.iter().find(|p| p.pid == pid).map(|p| p.exe.clone()).unwrap_or_default();
            let mut root = pid;
            for _ in 0..8 {
                match procs.iter().find(|p| p.pid == root).and_then(|c| procs.iter().find(|q| q.pid == c.parent && q.pid != c.pid && q.exe.eq_ignore_ascii_case(&exe))) {
                    Some(par) => root = par.pid,
                    None => break,
                }
            }
            for (p, label) in [(pid, "процесс со звуком"), (root, "главный процесс дерева")] {
                if p != 0 && !cands.iter().any(|(x, _)| *x == p) { cands.push((p, format!("{} {} ({})", label, p, exe))); }
            }
        }
        cands.truncate(6);
        if build != 0 && build < 19041 { let _ = writeln!(r, "Пропущено: Windows старше сборки 19041."); }
        else if cands.is_empty() { let _ = writeln!(r, "Пропущено: нет приложения, которое сейчас выдаёт звук (включите музыку и повторите)."); }
        else {
            let mut any_ok = false;
            for (pid, label) in &cands {
                match probe_app(*pid) {
                    Ok(peak) => { any_ok = true; let _ = writeln!(r, "• {} → захват открылся, пик {:.4}{}", label, peak, if peak <= 0.0005 { "  (ТИШИНА)" } else { "" }); }
                    Err(e) => { let _ = writeln!(r, "• {} → ОШИБКА: {}{}", label, e, if e.contains("0x8000FFFF") { "  (вероятно, этот процесс уже слушает сама программа — это не поломка)" } else { "" }); }
                }
            }
            if !any_ok { hints.push("Захват одного приложения не открывается ни для одного процесса со звуком (см. ошибки выше): возможна разница прав (одно от администратора, другое нет), антивирус или старая Windows.".into()); }
        }
    }
    #[cfg(not(feature = "app-loopback"))]
    { let _ = writeln!(r, "Пропущено: сборка без app-loopback."); }

    // — система: службы, права, драйверы, версии —
    let _ = writeln!(r, "\n--- Службы Windows ---");
    for (svc, title) in [("Audiosrv", "Windows Audio"), ("AudioEndpointBuilder", "Конструктор конечных точек")] {
        let out = cmd_out("sc", &["query", svc]);
        let st = if out.contains("RUNNING") { "работает".to_string() } else if out.contains("STOPPED") { "ОСТАНОВЛЕНА".to_string() } else { "нет ответа".to_string() };
        let _ = writeln!(r, "{} ({}): {}", title, svc, st);
        if st != "работает" { hints.push(format!("Служба «{}» не запущена — звук работать не будет.", title)); }
    }
    let admin = cmd_out("whoami", &["/groups"]).contains("S-1-16-12288");
    let _ = writeln!(r, "\n--- Права ---\nПрограмма запущена {}", if admin { "ОТ АДМИНИСТРАТОРА" } else { "обычным пользователем" });
    if admin { hints.push("Программа запущена от администратора: захват звука приложений, запущенных без прав администратора, и перетаскивание файлов могут не работать. Запускайте обычным способом.".into()); }
    let _ = writeln!(r, "\n--- Звуковые «надстройки» и виртуальные драйверы ---");
    let bad_proc = ["voicemeeter", "vbaudio", "nahimic", "steelseries", "sonar", "equalizerapo", "sonicstudio", "soundblaster", "waves"];
    let mut found_fx = false;
    for p in &procs { let l = p.exe.to_lowercase(); if bad_proc.iter().any(|k| l.contains(k)) { found_fx = true; let _ = writeln!(r, "процесс: {}", p.exe); } }
    for n in &dev_names { let l = n.to_lowercase(); if ["virtual", "vb-audio", "voicemeeter", "cable", "nahimic", "steam streaming", "oculus", "sonar"].iter().any(|k| l.contains(k)) { let _ = writeln!(r, "устройство: {}{}", n, if *n == default_name { "  ← ПО УМОЛЧАНИЮ" } else { " (не по умолчанию — обычно не мешает)" }); if *n == default_name { found_fx = true; } } }
    if found_fx { hints.push("Найдены виртуальные звуковые устройства или «улучшатели» звука (см. список) — они часто ломают захват или направляют звук мимо устройства по умолчанию.".into()); } else { let _ = writeln!(r, "(не найдено)"); }
    let _ = writeln!(r, "\n--- Версии и сеть Windows ---");
    let regv = |k: &str, v: &str| cmd_out("reg", &["query", k, "/v", v]).lines().find(|l| l.contains(v)).map(|l| l.split_whitespace().last().unwrap_or("").to_string()).unwrap_or_else(|| "не найден".into());
    let _ = writeln!(r, "WebView2: {}", regv(r"HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}", "pv"));
    let _ = writeln!(r, "Chrome: {}", regv(r"HKCU\Software\Google\Chrome\BLBeacon", "version"));
    let _ = writeln!(r, "Edge: {}", regv(r"HKCU\Software\Microsoft\Edge\BLBeacon", "version"));
    let pe = regv(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings", "ProxyEnable");
    let _ = writeln!(r, "Системный прокси включён: {} (сервер: {})", pe, regv(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings", "ProxyServer"));
    let _ = writeln!(r, "Процессор: {} ядер, архитектура {}", std::env::var("NUMBER_OF_PROCESSORS").unwrap_or_default(), std::env::var("PROCESSOR_ARCHITECTURE").unwrap_or_default());

    // — локальный сервер OBS —
    let _ = writeln!(r, "\n--- Локальный сервер (для OBS) ---\n{}", server);
    if let Some(port) = server_port {
        let ok = std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), std::time::Duration::from_secs(2)).is_ok();
        let _ = writeln!(r, "Подключение к 127.0.0.1:{}: {}", port, if ok { "успешно" } else { "НЕ УДАЛОСЬ" });
        if !ok { hints.push(format!("Локальный сервер не отвечает на порту {} (антивирус/брандмауэр или сервер упал).", port)); }
    } else { hints.push("Локальный сервер программы не запущен (см. раздел сервера).".into()); }

    // — интернет-сервисы —
    let _ = writeln!(r, "\n--- Интернет: DNS, TCP, TLS, часы ---");
    let hosts: Vec<(&'static str, u16, bool)> = vec![
        ("id.twitch.tv", 443, true), ("api.twitch.tv", 443, true), ("eventsub.wss.twitch.tv", 443, true), ("gql.twitch.tv", 443, true),
        ("irc.chat.twitch.tv", 6697, false), ("memealerts.com", 443, true), ("donatex.gg", 443, true), ("www.googleapis.com", 443, true),
        ("7tv.io", 443, false), ("api.betterttv.net", 443, false), ("recent-messages.robotty.de", 443, false),
    ];
    let hs: Vec<_> = hosts.into_iter().map(|(h, p, t)| std::thread::spawn(move || (h, net_check(h, p, t)))).collect();
    let mut twitch_bad = false;
    for h in hs {
        if let Ok((host, (line, skew))) = h.join() {
            let _ = writeln!(r, "{:<28} {}", host, line);
            if host.contains("twitch") && (line.contains("ОШИБКА")) { twitch_bad = true; }
            if let Some(s) = skew { if s.abs() > 120 { hints.push(format!("Часы компьютера расходятся с сервером на {} с — из-за этого ломается вход и TLS. Включите синхронизацию времени Windows.", s)); } }
        }
    }
    if twitch_bad { hints.push("Twitch недоступен (DNS/TCP/TLS ошибки выше): проверьте интернет, брандмауэр/антивирус (в т.ч. «веб-защиту»), прокси/VPN.".into()); }

    // — токены —
    let _ = writeln!(r, "\n--- Хранилище паролей Windows ---");
    match keyring::Entry::new("com.foxfire.streamassist", "twitch-streamer").map(|e| e.get_password()) {
        Ok(Ok(_)) => { let _ = writeln!(r, "Токен Twitch: есть"); }
        Ok(Err(keyring::Error::NoEntry)) => { let _ = writeln!(r, "Токен Twitch: нет (вход не выполнен)"); }
        Ok(Err(e)) => { let _ = writeln!(r, "Токен Twitch: ОШИБКА чтения: {}", e); hints.push(format!("Хранилище паролей Windows не читается: {}", e)); }
        Err(e) => { let _ = writeln!(r, "Хранилище недоступно: {}", e); }
    }

    // — файлы данных —
    let _ = writeln!(r, "\n--- Папка данных (без содержимого) ---");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut items: Vec<_> = rd.flatten().collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            let name = e.file_name().to_string_lossy().to_string();
            let md = match e.metadata() { Ok(m) => m, Err(_) => continue };
            if md.is_dir() { let _ = writeln!(r, "[папка] {}", name); continue; }
            let age = md.modified().ok().and_then(|m| m.elapsed().ok()).map(|d| d.as_secs() / 60).unwrap_or(0);
            let mut flag = String::new();
            if name.ends_with(".json") {
                match std::fs::read_to_string(e.path()).map(|t| serde_json::from_str::<serde_json::Value>(&t)) {
                    Ok(Ok(_)) => {}
                    _ => { flag = "  ← ФАЙЛ ПОВРЕЖДЁН (не читается как JSON)".into(); hints.push(format!("Файл настроек {} повреждён: программа может сбрасывать настройки.", name)); }
                }
            }
            let _ = writeln!(r, "{:<34} {:>9} байт, изменён {} мин назад{}", name, md.len(), age, flag);
        }
    }

    // — рабочий журнал —
    let _ = writeln!(r, "\n--- app.log (последние 60 строк) ---");
    let lg = std::fs::read_to_string(dir.join("app.log")).unwrap_or_default();
    let ll: Vec<&str> = lg.lines().collect();
    let _ = writeln!(r, "{}", if ll.is_empty() { "(пусто — журнал начнёт заполняться с этой версии)".to_string() } else { ll[ll.len().saturating_sub(60)..].join("\n") });

    // — журнал аварий —
    let _ = writeln!(r, "\n--- crash.log (последние 40 строк) ---");
    let crash = std::fs::read_to_string(dir.join("crash.log")).unwrap_or_default();
    let lines: Vec<&str> = crash.lines().collect();
    let _ = writeln!(r, "{}", if lines.is_empty() { "(пусто)".to_string() } else { lines[lines.len().saturating_sub(40)..].join("\n") });
    let _ = writeln!(r, "Папка данных: {}", dir.display());

    // — выводы —
    let mut head = String::from("=== ВЕРОЯТНЫЕ ПРИЧИНЫ ===\n");
    if hints.is_empty() { head.push_str("Явных проблем не найдено: звук и медиа-сессии есть. Пришлите отчёт целиком.\n"); }
    for (i, h) in hints.iter().enumerate() { let _ = writeln!(head, "{}. {}", i + 1, h); }
    let text = format!("{}\n{}", head, r);

    let out_dir = dir.join("diagnostics");
    let _ = std::fs::create_dir_all(&out_dir);
    let path = out_dir.join(format!("music-diag-{}.txt", now));
    let saved = std::fs::write(&path, &text).is_ok();
    DiagOut { path: if saved { path.display().to_string() } else { String::new() }, text }
}

#[cfg(windows)]
fn smtc_list() -> Result<Vec<String>, String> {
    use windows::Media::Control::{GlobalSystemMediaTransportControlsSessionManager as M, GlobalSystemMediaTransportControlsSessionPlaybackStatus as S};
    let mgr = M::RequestAsync().map_err(|e| e.to_string())?.get().map_err(|e| e.to_string())?;
    let cur = mgr.GetCurrentSession().ok().and_then(|s| s.SourceAppUserModelId().ok()).map(|h| h.to_string()).unwrap_or_default();
    let list = mgr.GetSessions().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for i in 0..list.Size().unwrap_or(0) {
        let s = match list.GetAt(i) { Ok(s) => s, Err(_) => continue };
        let id = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
        let st = match s.GetPlaybackInfo().ok().and_then(|p| p.PlaybackStatus().ok()) {
            Some(x) if x == S::Playing => "играет", Some(x) if x == S::Paused => "пауза", Some(_) => "другое", None => "?" };
        let (t, a) = s.TryGetMediaPropertiesAsync().ok().and_then(|f| f.get().ok())
            .map(|p| (p.Title().map(|h| h.to_string()).unwrap_or_default(), p.Artist().map(|h| h.to_string()).unwrap_or_default())).unwrap_or_default();
        out.push(format!("{}{} — {} — «{}» / {}", id, if id == cur { " [текущая]" } else { "" }, st, t, a));
    }
    Ok(out)
}

#[cfg(windows)]
struct SessInfo { pid: u32, exe: String, state: &'static str, vol: f32, mute: bool, peak: f32 }
#[cfg(windows)]
struct DevInfo { name: String, default: bool, mute: bool, vol: f32, peak: f32, sessions: Vec<SessInfo> }

#[cfg(windows)]
fn audio_scan(procs: &[crate::music::pick::Proc]) -> Result<Vec<DevInfo>, String> {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
    use windows::Win32::Media::Audio::{
        eConsole, eRender, AudioSessionStateActive, AudioSessionStateInactive, IAudioSessionControl2,
        IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};

    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let res = (|| -> Result<Vec<DevInfo>, String> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| format!("нет MMDeviceEnumerator: {}", e))?;
            let def_id = en.GetDefaultAudioEndpoint(eRender, eConsole).ok().and_then(|d| d.GetId().ok()).map(|p| p.to_string().unwrap_or_default());
            let coll = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).map_err(|e| format!("нет списка устройств: {}", e))?;
            let n = coll.GetCount().unwrap_or(0);
            let mut devs: Vec<DevInfo> = Vec::new();
            let mut meters: Vec<(Option<IAudioMeterInformation>, Vec<IAudioMeterInformation>)> = Vec::new();
            for i in 0..n {
                let d = match coll.Item(i) { Ok(d) => d, Err(_) => continue };
                let id = d.GetId().ok().map(|p| p.to_string().unwrap_or_default());
                let mut info = DevInfo { name: crate::mixer::device_name(&d), default: id.is_some() && id == def_id, mute: false, vol: 0.0, peak: 0.0, sessions: Vec::new() };
                if let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    info.mute = v.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    info.vol = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                }
                let dm = d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
                let mut sm = Vec::new();
                if let Ok(mgr) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                    if let Ok(se) = mgr.GetSessionEnumerator() {
                        for k in 0..se.GetCount().unwrap_or(0) {
                            let ctl = match se.GetSession(k) { Ok(c) => c, Err(_) => continue };
                            let c2: IAudioSessionControl2 = match ctl.cast() { Ok(c) => c, Err(_) => continue };
                            let pid = c2.GetProcessId().unwrap_or(0);
                            let exe = if pid == 0 { "(системные звуки)".to_string() } else {
                                procs.iter().find(|p| p.pid == pid).map(|p| p.exe.clone()).unwrap_or_else(|| "(процесс закрыт)".into()) };
                            let state = match ctl.GetState() { Ok(s) if s == AudioSessionStateActive => "активна", Ok(s) if s == AudioSessionStateInactive => "неактивна", _ => "истекла" };
                            let (vol, mute) = ctl.cast::<ISimpleAudioVolume>().ok()
                                .map(|v| (v.GetMasterVolume().unwrap_or(0.0), v.GetMute().map(|b| b.as_bool()).unwrap_or(false))).unwrap_or((0.0, false));
                            if let Ok(m) = ctl.cast::<IAudioMeterInformation>() { sm.push(m); } else { continue; }
                            info.sessions.push(SessInfo { pid, exe, state, vol, mute, peak: 0.0 });
                        }
                    }
                }
                devs.push(info);
                meters.push((dm, sm));
            }
            // замер: 25 раз по 200 мс, берём максимум
            for _ in 0..25 {
                for (di, (dm, sm)) in meters.iter().enumerate() {
                    if let Some(m) = dm { devs[di].peak = devs[di].peak.max(m.GetPeakValue().unwrap_or(0.0)); }
                    for (si, m) in sm.iter().enumerate() { devs[di].sessions[si].peak = devs[di].sessions[si].peak.max(m.GetPeakValue().unwrap_or(0.0)); }
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            drop(meters);
            Ok(devs)
        }
    })();
    if com.is_ok() { unsafe { CoUninitialize() }; }
    res
}

// ——— рабочий журнал app.log —————————————————————————————————————————————
static LOG_DIR: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
static LOG_LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn set_log_dir(d: &std::path::Path) {
    *LOG_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(d.to_path_buf());
}

/// Дописывает строку в `app.log` (повтор той же строки подряд пропускается; файл > 512 КБ переименовывается в app.log.old).
pub fn applog(line: &str) {
    let dir = match LOG_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone() { Some(d) => d, None => return };
    { let mut last = LOG_LAST.lock().unwrap_or_else(|e| e.into_inner()); if *last == line { return; } *last = line.to_string(); }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let p = dir.join("app.log");
    if std::fs::metadata(&p).map(|m| m.len() > 512 * 1024).unwrap_or(false) { let _ = std::fs::rename(&p, dir.join("app.log.old")); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        use std::io::Write;
        let _ = writeln!(f, "{} {}", civil(now), line);
    }
}

#[cfg(windows)]
fn cmd_out(prog: &str, args: &[&str]) -> String {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(prog).args(args).creation_flags(0x0800_0000).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
}

#[cfg(windows)]
fn net_check(host: &str, port: u16, tls: bool) -> (String, Option<i64>) {
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::{Duration, Instant};
    let t0 = Instant::now();
    let addr = match (host, port).to_socket_addrs() {
        Ok(mut a) => match a.next() { Some(a) => a, None => return ("DNS ОШИБКА: пустой ответ".into(), None) },
        Err(e) => return (format!("DNS ОШИБКА: {}", e), None),
    };
    let dns = t0.elapsed().as_millis();
    let s = match TcpStream::connect_timeout(&addr, Duration::from_secs(5)) {
        Ok(s) => s, Err(e) => return (format!("DNS {} мс, TCP ОШИБКА: {}", dns, e), None),
    };
    let tcp = t0.elapsed().as_millis();
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = tls;
    let conn = match native_tls::TlsConnector::new() { Ok(c) => c, Err(e) => return (format!("TLS ОШИБКА инициализации: {}", e), None) };
    let mut st = match conn.connect(host, s) { Ok(x) => x, Err(e) => return (format!("DNS {} мс, TCP {} мс, TLS ОШИБКА: {}", dns, tcp, e), None) };
    let tls_ms = t0.elapsed().as_millis();
    let mut skew = None;
    if port == 443 {
        let req = format!("HEAD / HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nUser-Agent: streamassist-diag\r\n\r\n", host);
        if st.write_all(req.as_bytes()).is_ok() {
            let mut buf = vec![0u8; 4096];
            let n = st.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).to_string();
            if let Some(d) = head.lines().find(|l| l.to_lowercase().starts_with("date:")) { skew = parse_http_date(d[5..].trim()); }
        }
    }
    (format!("ок: DNS {} мс, TCP {} мс, TLS {} мс{}", dns, tcp, tls_ms, skew.map(|s| format!(", часы {:+} с", s)).unwrap_or_default()), skew)
}

/// «Wed, 25 Nov 2026 12:00:00 GMT» → разница (сервер − компьютер) в секундах.
#[cfg(windows)]
fn parse_http_date(s: &str) -> Option<i64> {
    let p: Vec<String> = s.replace(',', "").split_whitespace().map(|x| x.to_string()).collect();
    if p.len() < 5 { return None; }
    let day: i64 = p[1].parse().ok()?;
    let mon = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|m| *m == p[2])? as i64 + 1;
    let year: i64 = p[3].parse().ok()?;
    let hms: Vec<i64> = p[4].split(':').filter_map(|x| x.parse().ok()).collect();
    if hms.len() != 3 { return None; }
    let y = if mon <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (mon + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let server = days * 86400 + hms[0] * 3600 + hms[1] * 60 + hms[2];
    let local = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(server - local)
}

#[cfg(windows)]
fn probe_system() -> Result<(String, f32, u32), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{SampleFormat, StreamConfig};
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    use std::sync::Arc;
    let dev = cpal::default_host().default_output_device().ok_or("нет устройства вывода по умолчанию")?;
    let sup = dev.default_output_config().map_err(|e| format!("формат устройства не читается: {}", e))?;
    let fmt = sup.sample_format();
    let cfg: StreamConfig = sup.into();
    let peak = Arc::new(AtomicU32::new(0));
    let calls = Arc::new(AtomicU32::new(0));
    macro_rules! mk {
        ($t:ty, $conv:expr) => {{
            let (p, c) = (peak.clone(), calls.clone());
            dev.build_input_stream(&cfg, move |d: &[$t], _: &cpal::InputCallbackInfo| {
                c.fetch_add(1, SeqCst);
                let mut m = 0f32;
                for s in d { let v: f32 = ($conv)(*s); m = m.max(v.abs()); }
                p.fetch_max(m.to_bits(), SeqCst);
            }, |_e| {}, None)
        }};
    }
    let stream = match fmt {
        SampleFormat::F32 => mk!(f32, |s: f32| s),
        SampleFormat::I16 => mk!(i16, |s: i16| s as f32 / 32768.0),
        SampleFormat::U16 => mk!(u16, |s: u16| (s as f32 - 32768.0) / 32768.0),
        o => return Err(format!("формат {:?} не поддерживается", o)),
    }.map_err(|e| format!("не удалось открыть захват: {}", e))?;
    stream.play().map_err(|e| format!("не удалось запустить захват: {}", e))?;
    std::thread::sleep(std::time::Duration::from_secs(3));
    drop(stream);
    Ok((format!("{:?}, {} Гц, {} кан.", fmt, cfg.sample_rate.0, cfg.channels), f32::from_bits(peak.load(SeqCst)), calls.load(SeqCst)))
}

#[cfg(all(windows, feature = "app-loopback"))]
fn probe_app(pid: u32) -> Result<f32, String> {
    use wasapi::{initialize_mta, AudioClient, Direction, SampleType, StreamMode, WaveFormat};
    let _ = initialize_mta();
    let mut client = AudioClient::new_application_loopback_client(pid, true).map_err(|e| format!("захват недоступен: {}", e))?;
    let format = WaveFormat::new(32, 32, &SampleType::Float, 44_100, 2, None);
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 };
    client.initialize_client(&format, &Direction::Capture, &mode).map_err(|e| format!("не удалось настроить захват: {}", e))?;
    let event = client.set_get_eventhandle().map_err(|e| format!("нет события: {}", e))?;
    let cap = client.get_audiocaptureclient().map_err(|e| format!("нет клиента чтения: {}", e))?;
    client.start_stream().map_err(|e| format!("не удалось запустить: {}", e))?;
    let mut raw: std::collections::VecDeque<u8> = std::collections::VecDeque::new();
    let t0 = std::time::Instant::now();
    let mut peak = 0f32;
    while t0.elapsed() < std::time::Duration::from_millis(1500) {
        if event.wait_for_event(200).is_err() { continue; }
        if cap.read_from_device_to_deque(&mut raw).is_err() { break; }
        let n = raw.len() / 4 * 4;
        let bytes: Vec<u8> = raw.drain(..n).collect();
        for c in bytes.chunks_exact(4) { peak = peak.max(f32::from_le_bytes([c[0], c[1], c[2], c[3]]).abs()); }
    }
    let _ = client.stop_stream();
    Ok(peak)
}
