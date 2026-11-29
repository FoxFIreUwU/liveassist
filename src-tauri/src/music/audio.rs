//! Захват звука для визуализатора. Два способа, выбирается сам:
//!   • Выбрано конкретное приложение («Подключения» → «Музыка из Windows», например Яндекс Музыка) и его процесс найден —
//!     слушается ТОЛЬКО звук этого приложения (`audio_app.rs`, нужна Windows 10 версии 2004+ и библиотека wasapi).
//!   • Иначе (режим «Автоматически», приложение не найдено, старая Windows) — слушается ВЕСЬ звук компьютера
//!     (WASAPI loopback устройства вывода по умолчанию, библиотека cpal): и музыка, и игра, и уведомления.
//! Интерфейс показывает, какой способ работает и почему выбран запасной (`Shared::set_levels_scope`).
//!
//! Нагрузка и приватность:
//!   • Захват включается, только когда он нужен: трек играет И (в сцене OBS есть виджет «Плеер» с живым
//!     визуализатором и страница оверлея открыта ИЛИ в окне программы открыт предпросмотр такого виджета).
//!     Пауза, закрытый OBS, анимация вместо живого режима — захвата нет, устройство не занято.
//!   • Звук нигде не сохраняется и не уходит из программы: из него считаются 16 чисел 25 раз в секунду
//!     (`spectrum.rs`), и только эти числа летят в страницу OBS и в окно.
//!   • Поток спит между сообщениями; раз в 250 мс «просыпается» проверить, не наступила ли тишина
//!     (Windows в тишине вообще не присылает звук), и раз в 5 секунд — не сменили ли устройство вывода
//!     по умолчанию и не запустилось/закрылось ли выбранное приложение.
//! Поток заканчивается по `AudioCtl::Stop`.
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};

use super::spectrum::{self, Analyzer};
use super::{AudioCtl, Shared};

#[cfg(feature = "app-loopback")]
use super::{audio_app, pick, procs};

const TICK: Duration = Duration::from_millis(250);
/// Каждый N-й «тик» перепроверяем устройство и процесс приложения (20 × 250 мс = 5 с).
const RECHECK_EVERY: u32 = 20;
/// Пауза перед повторным открытием после ошибки: чтобы не крутиться, если ошибка повторяется.
const REOPEN_DELAY: Duration = Duration::from_millis(400);

#[cfg(feature = "app-loopback")]
type AppCap = audio_app::AppCapture;
#[cfg(not(feature = "app-loopback"))]
struct AppCap;

/// Что сейчас слушаем. Поля с подчёркиванием нужны только чтобы захват не закрылся раньше времени.
enum Cap {
    /// Весь звук компьютера (устройство вывода по умолчанию).
    System { _stream: Stream, device: String },
    /// Только выбранное приложение.
    App { _cap: AppCap, pid: u32 },
}

fn default_device_name() -> Option<String> {
    cpal::default_host().default_output_device().and_then(|d| d.name().ok())
}

/// Процесс выбранного приложения и его имя; `None` — режим «Автоматически», приложения нет среди процессов
/// или эта сборка без возможности захвата одного приложения.
#[cfg(feature = "app-loopback")]
fn resolve_app(shared: &Shared) -> Option<(u32, String)> {
    let src = shared.source();
    if src.mode != "app" {
        return None;
    }
    let id = src.app_id.as_deref()?;
    let pid = pick::find_process(&procs::list(), id, src.app_name.as_deref())?;
    Some((pid, src.app_name.clone().unwrap_or_else(|| pick::display_name(id))))
}
#[cfg(not(feature = "app-loopback"))]
fn resolve_app(_shared: &Shared) -> Option<(u32, String)> {
    None
}

#[cfg(feature = "app-loopback")]
fn start_app(pid: u32, shared: &Arc<Shared>, tx: &Sender<AudioCtl>) -> Result<AppCap, String> {
    audio_app::start(pid, Arc::clone(shared), tx.clone())
}
#[cfg(not(feature = "app-loopback"))]
fn start_app(_pid: u32, _shared: &Arc<Shared>, _tx: &Sender<AudioCtl>) -> Result<AppCap, String> {
    Err("эта сборка программы не умеет слушать отдельное приложение".to_string())
}

/// Открывает захват всего звука с устройства вывода по умолчанию.
fn open_system(shared: &Arc<Shared>, tx: &Sender<AudioCtl>) -> Result<(Stream, String), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "Не найдено устройство вывода звука.".to_string())?;
    let name = device.name().unwrap_or_default();
    let supported = device
        .default_output_config()
        .map_err(|e| format!("Не удалось узнать формат звука устройства: {}", e))?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let channels = config.channels as usize;
    let mut analyzer = Analyzer::new(config.sample_rate.0);
    let mut mono: Vec<f32> = Vec::with_capacity(4096);
    let sh = Arc::clone(shared);
    let tx_err = tx.clone();
    // устройство пропало или сменилось — просим поток открыть захват заново
    let on_error = move |_e: cpal::StreamError| {
        let _ = tx_err.send(AudioCtl::Rebuild);
    };
    // Захват устройства ВЫВОДА как входа — это и есть loopback: cpal включает его сам.
    let stream = match format {
        SampleFormat::F32 => device.build_input_stream(
            &config,
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                spectrum::mono_f32(data, channels, &mut mono);
                if let Some(frame) = analyzer.push(&mono) {
                    sh.push_levels(&frame);
                }
            },
            on_error,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            &config,
            move |data: &[i16], _: &cpal::InputCallbackInfo| {
                spectrum::mono_i16(data, channels, &mut mono);
                if let Some(frame) = analyzer.push(&mono) {
                    sh.push_levels(&frame);
                }
            },
            on_error,
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            &config,
            move |data: &[u16], _: &cpal::InputCallbackInfo| {
                spectrum::mono_u16(data, channels, &mut mono);
                if let Some(frame) = analyzer.push(&mono) {
                    sh.push_levels(&frame);
                }
            },
            on_error,
            None,
        ),
        other => return Err(format!("Формат звука устройства ({:?}) не поддерживается.", other)),
    }
    .map_err(|e| format!("Не удалось начать захват звука: {}", e))?;
    stream.play().map_err(|e| format!("Не удалось запустить захват звука: {}", e))?;
    Ok((stream, name))
}

/// Открывает лучший из доступных захватов: приложение, а если не вышло — весь звук. Записывает в интерфейс, что слушаем.
fn open(shared: &Arc<Shared>, tx: &Sender<AudioCtl>) -> Result<Cap, String> {
    let wants_app = shared.source().mode == "app";
    let mut why_all: Option<String> = None;
    if wants_app {
        match resolve_app(shared) {
            Some((pid, name)) => match start_app(pid, shared, tx) {
                Ok(c) => {
                    shared.set_levels_scope("app", Some(name));
                    return Ok(Cap::App { _cap: c, pid });
                }
                Err(e) => why_all = Some(e),
            },
            None => why_all = Some("приложение не найдено среди запущенных процессов".to_string()),
        }
    }
    let (stream, device) = open_system(shared, tx)?;
    shared.set_levels_scope("all", why_all);
    Ok(Cap::System { _stream: stream, device })
}

/// Тело потока. `tx` — чтобы обработчики ошибок могли попросить пересоздать захват.
pub fn run(shared: Arc<Shared>, tx: Sender<AudioCtl>, rx: Receiver<AudioCtl>) {
    let mut cap: Option<Cap> = None;
    let mut want = false;
    let mut ticks: u32 = 0;
    let open_now = |cap: &mut Option<Cap>| match open(&shared, &tx) {
        Ok(c) => {
            shared.levels_ok();
            *cap = Some(c);
        }
        Err(e) => {
            *cap = None;
            shared.levels_failed(&e);
        }
    };
    loop {
        let msg = if cap.is_some() {
            match rx.recv_timeout(TICK) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => break,
            }
        };
        match msg {
            Some(AudioCtl::Stop) => break,
            Some(AudioCtl::Want(w)) => {
                want = w;
                if !w {
                    cap = None;
                    shared.set_levels_scope("none", None);
                    shared.levels_stopped();
                } else if cap.is_none() {
                    open_now(&mut cap);
                }
            }
            Some(AudioCtl::Rebuild) => {
                cap = None;
                if want {
                    std::thread::sleep(REOPEN_DELAY);
                    open_now(&mut cap);
                }
            }
            None => {
                shared.levels_tick();
                ticks = ticks.wrapping_add(1);
                if ticks % RECHECK_EVERY == 0 {
                    // Что мы должны слушать сейчас: приложение (если оно запущено) или весь звук.
                    let desired_pid = resolve_app(&shared).map(|(pid, _)| pid);
                    let stale = match &cap {
                        Some(Cap::App { pid, .. }) => desired_pid != Some(*pid),
                        Some(Cap::System { device, .. }) => {
                            desired_pid.is_some() || default_device_name().map_or(false, |n| &n != device)
                        }
                        None => false,
                    };
                    if stale {
                        cap = None;
                        open_now(&mut cap);
                    }
                }
            }
        }
    }
    drop(cap);
}
