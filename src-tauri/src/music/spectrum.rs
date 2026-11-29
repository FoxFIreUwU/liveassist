//! Анализ звука для визуализатора: из потока отсчётов получаем 16 «столбиков» (0…255) 25 раз в секунду.
//! Чистая математика без Windows и без потоков — проверяется обычными тестами (`cargo test`).
//!
//! Как считается:
//!   1. Последние 2048 отсчётов (≈43 мс при 48 кГц) умножаются на окно Ханна и раскладываются БПФ.
//!   2. Спектр делится на 16 полос по логарифмической шкале от 50 Гц до ≈14 кГц (как слышит ухо).
//!   3. Каждая полоса — в децибелы с небольшим подъёмом верхних частот (+3 дБ на октаву: в музыке они тише).
//!   4. «Автоусиление»: самая громкая полоса последних секунд — это верх шкалы, диапазон — 40 дБ.
//!      Громкость при этом чувствуется: если музыка стала тише на 20 дБ, столбики опускаются примерно вдвое;
//!      но очень тихий звук не растягивается на весь размер (нижняя граница верха шкалы −40 дБ),
//!      а почти тишина (ниже −62 дБ) даёт нули.
//!   5. Вверх столбики прыгают сразу, вниз опускаются плавно.
use std::f32::consts::PI;

pub const BANDS: usize = 16;
/// Размер БПФ (степень двойки).
pub const FFT_SIZE: usize = 2048;
/// Сколько кадров в секунду отдаём.
pub const FPS: u32 = 25;

const F_LOW: f32 = 50.0;
const F_HIGH_MAX: f32 = 14_000.0;
/// Подъём верхних частот, дБ на октаву относительно 1 кГц.
const TILT_DB_PER_OCT: f32 = 3.0;
/// Ширина шкалы: от верха на 40 дБ ниже — ноль.
const RANGE_DB: f32 = 40.0;
/// Ниже этого (после подъёма) считаем, что играет тишина.
const SILENCE_DB: f32 = -62.0;
/// Верх шкалы не опускается ниже этого значения: тихий звук не растягивается на весь размер.
const PEAK_FLOOR_DB: f32 = -40.0;
/// Верх шкалы «забывается» на столько дБ за кадр (≈3 дБ в секунду).
const PEAK_DECAY_DB: f32 = 0.12;
/// Как быстро столбик опускается: доля нового значения за кадр.
const RELEASE_MIX: f32 = 0.3;

/// Быстрое преобразование Фурье (по основанию 2) на месте. Длина — степень двойки.
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    // перестановка по обратному порядку битов
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        let half = len / 2;
        let mut i = 0;
        while i < n {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..half {
                let (ur, ui) = (re[i + k], im[i + k]);
                let (xr, xi) = (re[i + k + half], im[i + k + half]);
                let (vr, vi) = (xr * cr - xi * ci, xr * ci + xi * cr);
                re[i + k] = ur + vr;
                im[i + k] = ui + vi;
                re[i + k + half] = ur - vr;
                im[i + k + half] = ui - vi;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
            i += len;
        }
        len <<= 1;
    }
}

/// Полоса: границы (номера бинов, включительно) и средняя частота.
#[derive(Clone, Copy, Debug)]
struct Band {
    lo: usize,
    hi: usize,
    center: f32,
}

pub struct Analyzer {
    hop: usize,
    buf: Vec<f32>,
    since: usize,
    window: Vec<f32>,
    window_sum: f32,
    bands: [Band; BANDS],
    peak_db: f32,
    smooth: [f32; BANDS],
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Analyzer {
    pub fn new(sample_rate: u32) -> Analyzer {
        let sr = sample_rate.max(8_000) as f32;
        let window: Vec<f32> = (0..FFT_SIZE).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / FFT_SIZE as f32).cos()).collect();
        let window_sum = window.iter().sum::<f32>();
        let f_high = F_HIGH_MAX.min(sr * 0.45);
        let edge = |k: usize| F_LOW * (f_high / F_LOW).powf(k as f32 / BANDS as f32);
        let bin = |f: f32| (f * FFT_SIZE as f32 / sr + 0.5).floor() as usize;
        let mut bands = [Band { lo: 1, hi: 1, center: 1000.0 }; BANDS];
        let mut prev_hi = 0usize;
        for k in 0..BANDS {
            let lo = bin(edge(k)).max(1).max(prev_hi + 1);
            let hi = bin(edge(k + 1)).saturating_sub(1).max(lo).min(FFT_SIZE / 2 - 1);
            bands[k] = Band { lo: lo.min(FFT_SIZE / 2 - 1), hi, center: (edge(k) * edge(k + 1)).sqrt() };
            prev_hi = hi;
        }
        Analyzer {
            hop: (sample_rate.max(8_000) / FPS) as usize,
            buf: Vec::with_capacity(FFT_SIZE * 2),
            since: 0,
            window,
            window_sum,
            bands,
            peak_db: -90.0,
            smooth: [0.0; BANDS],
            re: vec![0.0; FFT_SIZE],
            im: vec![0.0; FFT_SIZE],
        }
    }

    /// Номер полосы, в которую попадает частота (для тестов и отладки).
    pub fn band_of(&self, freq: f32) -> usize {
        let mut best = 0;
        let mut dist = f32::MAX;
        for (i, b) in self.bands.iter().enumerate() {
            let d = (b.center.ln() - freq.ln()).abs();
            if d < dist {
                dist = d;
                best = i;
            }
        }
        best
    }

    /// Добавляет моно-отсчёты (−1…1). Когда накопился очередной кадр (раз в 1/25 с), возвращает свежие столбики.
    /// Если за один вызов набралось на несколько кадров, возвращается последний.
    pub fn push(&mut self, mono: &[f32]) -> Option<[u8; BANDS]> {
        self.buf.extend_from_slice(mono);
        if self.buf.len() > FFT_SIZE {
            let cut = self.buf.len() - FFT_SIZE;
            self.buf.drain(..cut);
        }
        self.since += mono.len();
        if self.since >= self.hop && self.buf.len() >= FFT_SIZE {
            self.since %= self.hop;
            Some(self.frame())
        } else {
            None
        }
    }

    fn frame(&mut self) -> [u8; BANDS] {
        for i in 0..FFT_SIZE {
            self.re[i] = self.buf[i] * self.window[i];
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);
        let scale = 2.0 / self.window_sum;
        let mut db = [0f32; BANDS];
        let mut frame_max = -200f32;
        for (k, b) in self.bands.iter().enumerate() {
            let mut p = 0f32;
            for i in b.lo..=b.hi {
                let m = (self.re[i] * self.re[i] + self.im[i] * self.im[i]).sqrt() * scale;
                p += m * m;
            }
            let m = (p / (b.hi - b.lo + 1) as f32).sqrt().max(1e-7);
            db[k] = 20.0 * m.log10() + TILT_DB_PER_OCT * (b.center / 1000.0).log2();
            frame_max = frame_max.max(db[k]);
        }
        let mut level = [0f32; BANDS];
        if frame_max < SILENCE_DB {
            self.peak_db = (self.peak_db - PEAK_DECAY_DB).max(-90.0);
        } else {
            self.peak_db = frame_max.max(self.peak_db - PEAK_DECAY_DB).max(PEAK_FLOOR_DB);
            for k in 0..BANDS {
                level[k] = ((db[k] - (self.peak_db - RANGE_DB)) / RANGE_DB).clamp(0.0, 1.0);
            }
        }
        let mut out = [0u8; BANDS];
        for k in 0..BANDS {
            let s = if level[k] > self.smooth[k] { level[k] } else { self.smooth[k] * (1.0 - RELEASE_MIX) + level[k] * RELEASE_MIX };
            self.smooth[k] = s;
            out[k] = (s * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        out
    }

    /// Сбросить память (после паузы или смены устройства), чтобы старый «верх шкалы» не мешал.
    pub fn reset(&mut self) {
        self.buf.clear();
        self.since = 0;
        self.peak_db = -90.0;
        self.smooth = [0.0; BANDS];
    }
}

/// Из перемешанных каналов (`channels` штук подряд) — одно моно: среднее.
pub fn mono_f32(data: &[f32], channels: usize, out: &mut Vec<f32>) {
    out.clear();
    let ch = channels.max(1);
    for frame in data.chunks_exact(ch) {
        out.push(frame.iter().sum::<f32>() / ch as f32);
    }
}

pub fn mono_i16(data: &[i16], channels: usize, out: &mut Vec<f32>) {
    out.clear();
    let ch = channels.max(1);
    for frame in data.chunks_exact(ch) {
        out.push(frame.iter().map(|&x| x as f32 / 32768.0).sum::<f32>() / ch as f32);
    }
}

pub fn mono_u16(data: &[u16], channels: usize, out: &mut Vec<f32>) {
    out.clear();
    let ch = channels.max(1);
    for frame in data.chunks_exact(ch) {
        out.push(frame.iter().map(|&x| (x as f32 - 32768.0) / 32768.0).sum::<f32>() / ch as f32);
    }
}

/// Столбики как текст для страницы: `[12,200,…]`.
pub fn to_json(b: &[u8; BANDS]) -> String {
    let mut s = String::with_capacity(BANDS * 4 + 2);
    s.push('[');
    for (i, v) in b.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&v.to_string());
    }
    s.push(']');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 48_000;

    fn tone(f: f32, amp: f32, secs: f32) -> Vec<f32> {
        (0..(SR as f32 * secs) as usize).map(|i| amp * (2.0 * PI * f * i as f32 / SR as f32).sin()).collect()
    }
    /// Скармливает звук порциями по 10 мс, как это делает звуковая карта; возвращает последний кадр.
    fn run(an: &mut Analyzer, sig: &[f32]) -> Option<[u8; BANDS]> {
        let mut last = None;
        for chunk in sig.chunks((SR / 100) as usize) {
            if let Some(f) = an.push(chunk) {
                last = Some(f);
            }
        }
        last
    }
    fn argmax(b: &[u8; BANDS]) -> usize {
        (0..BANDS).max_by_key(|&i| b[i]).unwrap()
    }

    #[test]
    fn fft_of_impulse_is_flat_and_of_sine_peaks_in_its_bin() {
        let n = 64;
        let (mut re, mut im) = (vec![0f32; n], vec![0f32; n]);
        re[0] = 1.0;
        fft(&mut re, &mut im);
        for i in 0..n {
            assert!(((re[i] * re[i] + im[i] * im[i]).sqrt() - 1.0).abs() < 1e-4, "бин {}", i);
        }
        let mut re: Vec<f32> = (0..n).map(|i| (2.0 * PI * 5.0 * i as f32 / n as f32).sin()).collect();
        let mut im = vec![0f32; n];
        fft(&mut re, &mut im);
        let mag: Vec<f32> = (0..n).map(|i| (re[i] * re[i] + im[i] * im[i]).sqrt()).collect();
        assert!((mag[5] - n as f32 / 2.0).abs() < 0.01 && (mag[n - 5] - n as f32 / 2.0).abs() < 0.01);
        assert!(mag[3] < 0.01 && mag[10] < 0.01);
    }

    #[test]
    fn bands_cover_the_range_without_gaps_or_overlap() {
        for sr in [44_100u32, 48_000, 96_000] {
            let an = Analyzer::new(sr);
            let mut prev_hi = 0;
            for b in an.bands.iter() {
                assert!(b.lo >= 1 && b.lo > prev_hi && b.hi >= b.lo && b.hi < FFT_SIZE / 2, "sr {}: {:?}", sr, b);
                prev_hi = b.hi;
            }
            assert!(an.bands[BANDS - 1].center > 8_000.0 && an.bands[0].center < 100.0);
        }
    }

    #[test]
    fn silence_gives_zeros_and_first_frame_arrives_after_enough_samples() {
        let mut an = Analyzer::new(SR);
        assert!(an.push(&vec![0.0; 1000]).is_none(), "кадра ещё нет: мало отсчётов");
        let last = run(&mut an, &vec![0.0; SR as usize / 2]).unwrap();
        assert_eq!(last, [0u8; BANDS]);
    }

    #[test]
    fn tone_lights_only_its_own_band() {
        for (f, amp) in [(100.0f32, 0.5f32), (1000.0, 0.5), (8000.0, 0.5), (1000.0, 0.02)] {
            let mut an = Analyzer::new(SR);
            let last = run(&mut an, &tone(f, amp, 0.5)).unwrap();
            let want = an.band_of(f);
            assert!(argmax(&last) == want || (argmax(&last) as i32 - want as i32).abs() <= 1, "{} Гц: {:?}", f, last);
            let peak = last[argmax(&last)];
            if amp < 0.1 {
                assert!((200..=245).contains(&peak), "тихий тон должен быть заметен, но не растягиваться до полного уровня: {} Гц, амплитуда {}, {:?}", f, amp, last);
            } else {
                assert!(peak >= 250, "{} Гц амплитуда {}: {:?}", f, amp, last);
            }
            let far = (0..BANDS).filter(|&i| (i as i32 - want as i32).abs() >= 4).map(|i| last[i]).max().unwrap();
            assert!(far < 20, "далёкие полосы молчат: {:?}", last);
        }
    }

    #[test]
    fn volume_drop_lowers_the_bars_but_loud_passages_stay_full() {
        let mut an = Analyzer::new(SR);
        let loud = run(&mut an, &tone(1000.0, 0.5, 0.5)).unwrap();
        // громкость упала в 10 раз (−20 дБ): столбик заметно ниже, но звук ещё слышен
        let quiet = run(&mut an, &tone(1000.0, 0.05, 0.3)).unwrap();
        let k = an.band_of(1000.0);
        assert!(loud[k] >= 250);
        assert!(quiet[k] < 200 && quiet[k] > 30, "после падения громкости: {:?}", quiet);
    }

    #[test]
    fn broadband_noise_moves_all_bands() {
        let mut seed = 12345u32;
        let noise: Vec<f32> = (0..SR as usize / 2)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * 0.3
            })
            .collect();
        let mut an = Analyzer::new(SR);
        let last = run(&mut an, &noise).unwrap();
        assert!(last.iter().all(|&v| v > 90), "шум закрывает все полосы: {:?}", last);
    }

    #[test]
    fn bars_fall_smoothly_after_sound_stops() {
        let mut an = Analyzer::new(SR);
        run(&mut an, &tone(1000.0, 0.5, 0.5)).unwrap();
        let k = an.band_of(1000.0);
        let mut seen = vec![];
        for chunk in vec![0.0f32; SR as usize / 5].chunks((SR / 100) as usize) {
            if let Some(f) = an.push(chunk) {
                seen.push(f[k]);
            }
        }
        assert!(seen.len() >= 3);
        assert!(seen.windows(2).all(|w| w[1] <= w[0] + 1), "только вниз: {:?}", seen);
        assert!(seen[0] < 255, "первый кадр уже опускается: {:?}", seen);
    }

    #[test]
    fn reset_forgets_everything() {
        let mut an = Analyzer::new(SR);
        run(&mut an, &tone(1000.0, 0.5, 0.5)).unwrap();
        an.reset();
        assert!(an.push(&vec![0.0; 100]).is_none());
        let last = run(&mut an, &vec![0.0; SR as usize / 2]).unwrap();
        assert_eq!(last, [0u8; BANDS]);
    }

    #[test]
    fn channel_mixing_and_json() {
        let mut out = Vec::new();
        mono_f32(&[1.0, 0.0, 0.5, 0.5, 0.25], 2, &mut out);
        assert_eq!(out, vec![0.5, 0.5], "последний неполный кадр отбрасывается");
        mono_i16(&[16384, -16384, 32767, 32767], 2, &mut out);
        assert!(out[0].abs() < 1e-6 && (out[1] - 0.99997).abs() < 1e-3);
        mono_u16(&[32768, 32768], 1, &mut out);
        assert_eq!(out, vec![0.0, 0.0]);
        mono_f32(&[0.5, 0.5], 0, &mut out);
        assert_eq!(out.len(), 2, "0 каналов считаем как 1");
        let mut b = [0u8; BANDS];
        b[0] = 7;
        b[15] = 255;
        let j = to_json(&b);
        assert!(j.starts_with("[7,0,") && j.ends_with(",255]"));
        assert_eq!(j.matches(',').count(), BANDS - 1);
    }
}
