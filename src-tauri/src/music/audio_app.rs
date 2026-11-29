//! Захват звука ОДНОГО приложения (например, только Яндекс Музыки), а не всего компьютера.
//! Используется возможность Windows 10 версии 2004 и новее («application loopback»): Windows сама отдаёт
//! только звук указанного процесса и всех его дочерних процессов (у приложений на Electron звук играет
//! из дочернего процесса, поэтому берётся всё дерево от главного). Дальше всё то же, что и при захвате
//! всего звука: спектр (`spectrum.rs`) → 16 столбиков → оверлей и окно.
//!
//! Захват живёт в своём потоке и спит на событии Windows (просыпается раз в 250 мс проверить сигнал остановки).
//! Если процесс закрылся и чтение сломалось, поток просит `audio.rs` открыть захват заново.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use wasapi::{initialize_mta, AudioClient, Direction, SampleType, StreamMode, WaveFormat};

use super::spectrum::Analyzer;
use super::{AudioCtl, Shared};

/// Формат, который просим у Windows (с автопреобразованием): стерео, 32-битные дробные, 44,1 кГц.
const SAMPLE_RATE: u32 = 44_100;
/// Сколько ждём, пока поток захвата сообщит «получилось / не получилось».
const START_TIMEOUT: Duration = Duration::from_secs(3);

/// Работающий захват одного приложения. При удалении останавливается и ждёт завершения потока.
pub struct AppCapture {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for AppCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join(); // поток проверяет сигнал не реже раза в 250 мс
        }
    }
}

/// Превращает ошибку библиотеки в понятную строку.
fn msg<E: std::fmt::Display>(what: &'static str) -> impl FnOnce(E) -> String {
    move |err| format!("{}: {}", what, err)
}

/// Запускает захват звука процесса `pid` (вместе с дочерними). Ошибка — понятная строка.
pub fn start(pid: u32, shared: Arc<Shared>, tx: Sender<AudioCtl>) -> Result<AppCapture, String> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);
    let handle = std::thread::Builder::new()
        .name("audio-app".to_string())
        .spawn(move || run(pid, shared, tx, stop_thread, ready_tx))
        .map_err(|e| format!("Не удалось запустить захват звука приложения: {}", e))?;
    match ready_rx.recv_timeout(START_TIMEOUT) {
        Ok(Ok(())) => Ok(AppCapture { stop, handle: Some(handle) }),
        Ok(Err(e)) => {
            let _ = handle.join();
            Err(e)
        }
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            Err("Windows не ответила на запрос захвата звука приложения.".to_string())
        }
    }
}

fn run(pid: u32, shared: Arc<Shared>, tx: Sender<AudioCtl>, stop: Arc<AtomicBool>, ready: Sender<Result<(), String>>) {
    let _ = initialize_mta();
    let init = (|| -> Result<_, String> {
        let mut client = AudioClient::new_application_loopback_client(pid, true).map_err(msg("Захват звука приложения недоступен"))?;
        let format = WaveFormat::new(32, 32, &SampleType::Float, SAMPLE_RATE as usize, 2, None);
        let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 };
        client.initialize_client(&format, &Direction::Capture, &mode).map_err(msg("Не удалось настроить захват"))?;
        let event = client.set_get_eventhandle().map_err(msg("Не удалось подписаться на звук"))?;
        let capture = client.get_audiocaptureclient().map_err(msg("Не удалось начать чтение звука"))?;
        client.start_stream().map_err(msg("Не удалось запустить захват"))?;
        Ok((client, event, capture))
    })();
    let (client, event, capture) = match init {
        Ok(v) => {
            let _ = ready.send(Ok(()));
            v
        }
        Err(msg) => {
            let _ = ready.send(Err(msg));
            return;
        }
    };

    let mut analyzer = Analyzer::new(SAMPLE_RATE);
    let mut raw: VecDeque<u8> = VecDeque::new();
    let mut mono: Vec<f32> = Vec::with_capacity(4096);
    while !stop.load(Ordering::SeqCst) {
        if event.wait_for_event(250).is_err() {
            continue; // за 250 мс звука не было
        }
        if capture.read_from_device_to_deque(&mut raw).is_err() {
            break;
        }
        let usable = raw.len() / 8 * 8; // кадр: два канала по 4 байта
        if usable == 0 {
            continue;
        }
        let bytes: Vec<u8> = raw.drain(..usable).collect();
        mono.clear();
        for fr in bytes.chunks_exact(8) {
            let l = f32::from_le_bytes([fr[0], fr[1], fr[2], fr[3]]);
            let r = f32::from_le_bytes([fr[4], fr[5], fr[6], fr[7]]);
            mono.push((l + r) * 0.5);
        }
        if let Some(frame) = analyzer.push(&mono) {
            shared.push_levels(&frame);
        }
    }
    let _ = client.stop_stream();
    if !stop.load(Ordering::SeqCst) {
        // остановили не мы (процесс закрылся, Windows прервала чтение) — пусть захват откроется заново
        let _ = tx.send(AudioCtl::Rebuild);
    }
}
