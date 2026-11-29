//! «Защита от оглушения»: чистая логика без Windows и без Tauri (проверяется обычными тестами).
//!
//! Идея. Windows для каждой программы показывает уровень её звука ПОСЛЕ её ползунка громкости. Поэтому
//! ограничитель работает как «автоматическая рука на ползунке»: слышит пик, и если он выше порога —
//! понемногу опускает громкость ИМЕННО этой программы; стало тише — так же плавно возвращает.
//! Остальные программы он не трогает, а саму громкость никогда не поднимает выше той, что выбрал пользователь.
//!
//! Как это считается (по одной программе, 20 раз в секунду):
//!   • `user` — громкость, которую хочет пользователь (то, что показывает ползунок);
//!   • `r` — коэффициент ограничителя от «Макс. снижение» до 1.0; в Windows уходит `user × r`;
//!   • оценка звука программы без ограничителя: `S = пик / текущая громкость`, пик без ограничения = `S × user`;
//!   • нужный коэффициент = порог / пик без ограничения (но не ниже предела снижения и не выше 1.0);
//!   • вниз — быстро (60% пути за такт; если превышение больше чем в 1,5 раза — сразу), вверх — медленно
//!     (около 2 секунд) и не раньше, чем через 0,3 с после последнего снижения: ударные в музыке не «дышат».
//!
//! Что ограничитель НЕ умеет (важно знать): он реагирует на пик, замеренный 20 раз в секунду, то есть
//! защищает от долгой громкости и резких скачков, но не заменяет настоящий «жёсткий лимитер»,
//! который обрабатывает каждый звуковой отсчёт. Для этого нужен драйвер/виртуальное устройство, а не микшер.
//!
//! Шкала уровней в окне — децибельная: 0 % = −60 дБ, 100 % = 0 дБ (полная шкала). Порог в настройках
//! задан в той же шкале, поэтому «полоска зашла за порог» = «ограничитель включился».
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

pub const THRESHOLD_MIN: u8 = 50;
pub const THRESHOLD_MAX: u8 = 100;
pub const THRESHOLD_DEFAULT: u8 = 95;
pub const CUT_MIN: u8 = 10;
pub const CUT_MAX: u8 = 90;
pub const CUT_DEFAULT: u8 = 50;
/// «Атака»: за сколько мс ограничитель проходит 60% пути вниз (умеренное превышение). Чем меньше — тем резче.
pub const ATTACK_MIN: u16 = 20;
pub const ATTACK_MAX: u16 = 1000;
pub const ATTACK_DEFAULT: u16 = 50;
/// «Возврат»: постоянная времени, с которой громкость плавно возвращается после затишья, мс.
pub const RELEASE_MIN: u16 = 300;
pub const RELEASE_MAX: u16 = 8000;
pub const RELEASE_DEFAULT: u16 = 2000;
/// Сколько программ помним в «журнале возврата громкости» (см. `Engine`).
pub const JOURNAL_MAX: usize = 64;
/// Период работы ограничителя, мс (20 раз в секунду).
pub const TICK_MS: u64 = 50;

/// Доля пути вниз за один такт при умеренном превышении.
const ATTACK: f32 = 0.6;
/// Если «пик без ограничения» выше порога в столько раз — опускаем сразу до нужного.
const PANIC_RATIO: f32 = 1.5;
/// Доля пути вверх за такт: 1 − e^(−0,05 / 2 с) ≈ 0,0247.
const RELEASE: f32 = 0.0247;
/// Столько тактов (по 50 мс) после снижения не поднимаем громкость обратно.
const HOLD_TICKS: u8 = 6;
/// Тише этого пика (по шкале 0…1) звук считаем тишиной.
const MIN_PEAK: f32 = 0.003;
/// Громкость программы ниже 1% ограничитель не трогает.
const MIN_USER: f32 = 0.01;
/// При громкости меньше 2% оценить звук нельзя.
const MIN_APPLIED: f32 = 0.02;
/// Громкость в Windows отличается от последней записанной больше чем на это — значит, её поменял пользователь или программа.
const EXT_EPS: f32 = 0.015;
/// Разницу меньше этой в Windows не записываем.
const WRITE_EPS: f32 = 0.002;
/// Коэффициент ближе к единице — считаем единицей.
const SNAP_ONE: f32 = 0.995;
/// Коэффициент ниже этого — программа «приглушена» (попадает в журнал возврата).
const LIMITED_BELOW: f32 = 0.98;
/// Разница, после которой громкость из журнала возвращается.
const RESTORE_EPS: f32 = 0.02;

/// Настройки ограничителя (хранятся в `mixer.json`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    /// Включён ли ограничитель.
    pub enabled: bool,
    /// Порог, 50…100 по шкале уровней в окне (95 ≈ −3 дБ). Выше этого пика звук приглушается.
    pub threshold: u8,
    /// Насколько можно приглушить программу, % от её громкости (50 = вдвое тише), 10…90.
    pub max_cut: u8,
    /// Скорость снижения, мс (20…1000): время, за которое проходится 60% пути вниз.
    pub attack: u16,
    /// Скорость возврата громкости, мс (300…8000): чем больше, тем медленнее.
    pub release: u16,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            enabled: false,
            threshold: THRESHOLD_DEFAULT,
            max_cut: CUT_DEFAULT,
            attack: ATTACK_DEFAULT,
            release: RELEASE_DEFAULT,
        }
    }
}

impl Config {
    /// Приводит значения к допустимым (вызывать для всего, что пришло из окна или с диска).
    pub fn sanitize(self) -> Config {
        Config {
            enabled: self.enabled,
            threshold: self.threshold.max(THRESHOLD_MIN).min(THRESHOLD_MAX),
            max_cut: self.max_cut.max(CUT_MIN).min(CUT_MAX),
            attack: self.attack.max(ATTACK_MIN).min(ATTACK_MAX),
            release: self.release.max(RELEASE_MIN).min(RELEASE_MAX),
        }
    }

    /// Доля пути вниз за один такт при умеренном превышении (при стандартной атаке — ровно `ATTACK`).
    fn attack_k(&self) -> f32 {
        if self.attack == ATTACK_DEFAULT {
            ATTACK
        } else {
            1.0 - (1.0 - ATTACK).powf(TICK_MS as f32 / self.attack as f32)
        }
    }

    /// Доля пути вверх за один такт (при стандартном возврате — ровно `RELEASE`).
    fn release_k(&self) -> f32 {
        if self.release == RELEASE_DEFAULT {
            RELEASE
        } else {
            1.0 - (-(TICK_MS as f32) / self.release as f32).exp()
        }
    }

    /// Порог как пик 0…1.
    fn limit(&self) -> f32 {
        ui_to_peak(self.threshold as f32)
    }

    /// Самый низкий коэффициент ограничителя.
    fn floor(&self) -> f32 {
        1.0 - self.max_cut as f32 / 100.0
    }
}

/// Шкала окна (0…100, −60…0 дБ) → пик 0…1.
pub fn ui_to_peak(u: f32) -> f32 {
    10f32.powf(((u / 100.0) * 60.0 - 60.0) / 20.0)
}

/// Пик 0…1 → шкала окна 0…100.
pub fn peak_to_ui(p: f32) -> u8 {
    if !(p > 0.0) {
        return 0;
    }
    let db = 20.0 * p.log10();
    ((db + 60.0) / 60.0 * 100.0).round().max(0.0).min(100.0) as u8
}

/// Громкость 0…1 → проценты 0…100.
pub fn to_pct(v: f32) -> u8 {
    (v * 100.0).round().max(0.0).min(100.0) as u8
}

/// Как ограничитель относится к конкретной программе.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Как у всех: общие настройки.
    Global,
    /// Свой порог и свой предел снижения.
    Custom,
    /// Не ограничивать: полоска звука видна, громкость ограничитель не трогает.
    Off,
    /// Не считать источником звука: нет полоски и нет ограничения (для программ, которые только записывают звук).
    Ignore,
}

impl Default for Mode {
    fn default() -> Mode {
        Mode::Global
    }
}

/// Личные настройки программы (хранятся в `mixer.json` под её именем-ключом).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppRule {
    pub mode: Mode,
    /// Свой порог (50…100), действует при `Mode::Custom`.
    pub threshold: u8,
    /// Свой предел снижения (10…90), действует при `Mode::Custom`.
    pub max_cut: u8,
}

impl Default for AppRule {
    fn default() -> AppRule {
        AppRule { mode: Mode::Global, threshold: THRESHOLD_DEFAULT, max_cut: CUT_DEFAULT }
    }
}

impl AppRule {
    pub fn sanitize(self) -> AppRule {
        AppRule {
            mode: self.mode,
            threshold: self.threshold.max(THRESHOLD_MIN).min(THRESHOLD_MAX),
            max_cut: self.max_cut.max(CUT_MIN).min(CUT_MAX),
        }
    }

    /// Правило ничем не отличается от «как у всех» — хранить его не нужно.
    pub fn is_default(&self) -> bool {
        *self == AppRule::default()
    }

    /// Настройки, по которым ограничитель работает с этой программой.
    pub fn effective(&self, base: &Config) -> Config {
        match self.mode {
            Mode::Global => *base,
            Mode::Custom => Config { threshold: self.threshold, max_cut: self.max_cut, ..*base },
            Mode::Off | Mode::Ignore => Config { enabled: false, ..*base },
        }
    }
}

/// Состояние одной программы.
#[derive(Debug, Clone)]
struct Gain {
    /// Громкость, которую хочет пользователь.
    user: f32,
    /// Коэффициент ограничителя.
    r: f32,
    /// Что мы записали в Windows последним (по этому замечаем, что громкость поменял кто-то другой).
    last_set: f32,
    /// Сколько тактов ещё нельзя поднимать громкость.
    hold: u8,
    /// Последняя оценка звука программы без ползунка (нужна, чтобы понять, превысится ли порог после правки ползунка).
    last_s: f32,
}

impl Gain {
    fn new(observed: f32) -> Gain {
        Gain { user: observed, r: 1.0, last_set: observed, hold: 0, last_s: 0.0 }
    }

    /// Громкость в Windows не та, что мы записывали: её поменял пользователь (в Windows) или сама программа.
    fn differs(&self, current: f32) -> bool {
        (current - self.last_set).abs() > EXT_EPS
    }

    /// Пользователь поставил громкость `v`. Возвращает, что записать в Windows.
    /// Если при новой громкости порог уже не превышается — ограничитель сразу отпускает, иначе продолжает работать
    /// (так ползунок не «дерётся» с ограничителем и не ползёт вверх после «сделать тише»).
    fn user_set(&mut self, cfg: &Config, v: f32) -> f32 {
        self.user = v.max(0.0).min(1.0);
        if !(cfg.enabled && self.last_s * self.user > cfg.limit()) {
            self.r = 1.0;
            self.hold = 0;
        }
        let applied = self.user * self.r;
        self.last_set = applied;
        applied
    }

    /// Один такт. `peak` — пик программы после её громкости (0…1), `active` — программа сейчас играет и не выключена.
    /// Возвращает новую громкость для записи в Windows или `None`, если менять нечего.
    fn step(&mut self, cfg: &Config, peak: f32, active: bool) -> Option<f32> {
        let t = cfg.limit();
        let floor = cfg.floor();
        if !cfg.enabled || !active || self.user < MIN_USER {
            // Выключено, не играет или без звука: возвращаем всё сразу. Это важно: Windows запоминает громкость
            // программы, и если программа закроется приглушённой, в следующий раз она запустится тише.
            self.r = 1.0;
            self.hold = 0;
            self.last_s = 0.0;
        } else {
            let (s_est, p_user, target) = if peak < MIN_PEAK || self.last_set < MIN_APPLIED {
                (0.0, 0.0, 1.0)
            } else {
                let s = peak / self.last_set;
                let p = s * self.user;
                let need = if p > t { t / p } else { 1.0 };
                (s, p, need.max(floor).min(1.0))
            };
            self.last_s = s_est;
            if target < self.r {
                let k = if p_user > t * PANIC_RATIO { 1.0 } else { cfg.attack_k() };
                self.r += (target - self.r) * k;
                self.hold = HOLD_TICKS;
            } else if self.hold > 0 {
                self.hold -= 1;
            } else {
                self.r += (target - self.r) * cfg.release_k();
            }
            self.r = self.r.max(floor).min(1.0);
            if self.r > SNAP_ONE {
                self.r = 1.0;
            }
        }
        let applied = self.user * self.r;
        if (applied - self.last_set).abs() >= WRITE_EPS || (self.r == 1.0 && self.last_set != self.user) {
            self.last_set = applied;
            Some(applied)
        } else {
            None
        }
    }
}

/// Что видит ограничитель о программе в этот момент (программы с одним именем уже сведены в одну).
#[derive(Debug, Clone)]
pub struct AppSnap {
    pub key: String,
    /// Громкость программы сейчас в Windows, 0…1.
    pub volume: f32,
    pub muted: bool,
    /// Программа сейчас воспроизводит звук (сессия активна).
    pub active: bool,
    /// Пик звука программы после её громкости, 0…1.
    pub peak: f32,
}

/// Результат одного такта.
#[derive(Debug, Default)]
pub struct Out {
    /// Что записать в Windows: (программа, громкость 0…1).
    pub writes: Vec<(String, f32)>,
    /// На сколько процентов программа приглушена ограничителем (0 — не приглушена).
    pub cuts: HashMap<String, u8>,
    /// Громкость, которую хочет пользователь, % (её и показывает ползунок).
    pub users: HashMap<String, u8>,
}

/// Все программы вместе + «журнал возврата громкости».
///
/// Журнал нужен потому, что Windows запоминает громкость каждой программы. Если программа закрылась (или сама
/// наша программа упала), пока ограничитель её приглушал, она в следующий раз запустится тише, и так по кругу.
/// Поэтому, как только программу впервые приглушили, её настоящая громкость записывается в журнал (на диск) и
/// убирается оттуда, когда громкость возвращена. Если при следующем запуске программа найдена тише записанного —
/// громкость возвращается.
#[derive(Debug, Default)]
pub struct Engine {
    apps: HashMap<String, Gain>,
    journal: BTreeMap<String, u8>,
    dirty: bool,
    /// Личные настройки программ (см. `AppRule`).
    rules: HashMap<String, AppRule>,
}

impl Engine {
    pub fn new(journal: BTreeMap<String, u8>) -> Engine {
        Engine { apps: HashMap::new(), journal, dirty: false, rules: HashMap::new() }
    }

    /// Новые личные настройки программ. Программа, переведённая в «не ограничивать», на следующем такте получает громкость обратно.
    pub fn set_rules(&mut self, rules: HashMap<String, AppRule>) {
        self.rules = rules;
    }

    /// Настройки, по которым считается эта программа.
    fn cfg_for(&self, cfg: &Config, key: &str) -> Config {
        match self.rules.get(key) {
            Some(r) => r.effective(cfg),
            None => *cfg,
        }
    }

    pub fn journal(&self) -> &BTreeMap<String, u8> {
        &self.journal
    }

    /// Журнал изменился с прошлого вопроса (его надо записать на диск).
    pub fn take_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.dirty, false)
    }

    pub fn knows(&self, key: &str) -> bool {
        self.apps.contains_key(key)
    }

    /// Забыть все программы (сменили устройство вывода). Перед этим вызвать `restore_all`.
    pub fn forget(&mut self) {
        self.apps.clear();
    }

    fn journal_set(&mut self, key: &str, pct: u8) {
        if let Some(v) = self.journal.get_mut(key) {
            if *v != pct {
                *v = pct;
                self.dirty = true;
            }
        }
    }

    /// Один такт для всех программ.
    pub fn process(&mut self, cfg: &Config, snaps: &[AppSnap]) -> Out {
        let mut out = Out::default();
        // программы, которых больше нет, забываем (их запись в журнале остаётся)
        self.apps.retain(|k, _| snaps.iter().any(|s| &s.key == k));
        for s in snaps {
            let vol = s.volume.max(0.0).min(1.0);
            let c = match self.rules.get(&s.key) {
                Some(r) => r.effective(cfg),
                None => *cfg,
            };
            let is_new = !self.apps.contains_key(&s.key);
            let g = self.apps.entry(s.key.clone()).or_insert_with(|| Gain::new(vol));
            let mut write: Option<f32> = None;
            if is_new {
                // Программа появилась. Если в журнале записано, что её приглушали, а она тише — вернуть.
                if let Some(saved) = self.journal.remove(&s.key) {
                    self.dirty = true;
                    let want = (saved as f32 / 100.0).min(1.0);
                    if vol + RESTORE_EPS < want {
                        g.user = want;
                        g.last_set = want;
                        write = Some(want);
                    }
                }
            } else if g.differs(vol) {
                // Громкость поменял кто-то другой (ползунок в Windows, сама программа): принимаем как желаемую.
                let applied = g.user_set(&c, vol);
                if (applied - vol).abs() >= WRITE_EPS {
                    write = Some(applied);
                }
                let pct = to_pct(g.user);
                if let Some(v) = self.journal.get_mut(&s.key) {
                    if *v != pct {
                        *v = pct;
                        self.dirty = true;
                    }
                }
            }
            let active = s.active && !s.muted;
            if let Some(w) = g.step(&c, s.peak, active) {
                write = Some(w);
            }
            // Журнал: приглушили — записать настоящую громкость; программа молчит и всё возвращено — убрать запись.
            if g.r < LIMITED_BELOW && !self.journal.contains_key(&s.key) && self.journal.len() < JOURNAL_MAX {
                self.journal.insert(s.key.clone(), to_pct(g.user));
                self.dirty = true;
            } else if g.r == 1.0 && !active && self.journal.remove(&s.key).is_some() {
                self.dirty = true;
            }
            if let Some(w) = write {
                out.writes.push((s.key.clone(), w));
            }
            out.cuts.insert(s.key.clone(), to_pct(1.0 - g.r));
            out.users.insert(s.key.clone(), to_pct(g.user));
        }
        out
    }

    /// Пользователь двигает ползунок программы в окне. `None` — такой программы нет.
    /// Иначе — что записать в Windows.
    pub fn user_set(&mut self, cfg: &Config, key: &str, v: f32) -> Option<f32> {
        let c = self.cfg_for(cfg, key);
        let (applied, pct) = {
            let g = self.apps.get_mut(key)?;
            let applied = g.user_set(&c, v);
            (applied, to_pct(g.user))
        };
        self.journal_set(key, pct);
        Some(applied)
    }

    /// Вернуть всем программам громкость, которую хочет пользователь (ограничитель выключили, сменили
    /// устройство, программа закрывается). Возвращает, что записать в Windows.
    pub fn restore_all(&mut self) -> Vec<(String, f32)> {
        let mut writes = Vec::new();
        for (k, g) in self.apps.iter_mut() {
            if g.r < 1.0 {
                g.r = 1.0;
                g.hold = 0;
                g.last_set = g.user;
                writes.push((k.clone(), g.user));
            }
            if self.journal.remove(k).is_some() {
                self.dirty = true;
            }
        }
        writes
    }
}

// ——— «Зеркальные» сессии ———
//
// Программы, которые ЗАПИСЫВАЮТ звук компьютера (OBS, Discord при показе экрана, визуализаторы подсветки), Windows показывает
// в том же списке, что и играющие. Измеритель такой сессии показывает не её собственный звук, а общий звук устройства
// (после общей громкости), умноженный на её ползунок. Если им верить, полоски «играют» у всех, а ограничитель начал бы
// приглушать запись в OBS. Признак: у зеркальной сессии `пик ≈ общий пик устройства × её громкость`, у настоящего
// источника — нет (общая громкость и его ползунок почти никогда не дают ровно единицу).
// Решение принимается только когда есть «улика»: рядом слышна настоящая программа, у которой признак НЕ выполняется.
// Если играет одна программа или все совпадают — ничего не скрываем (лучше лишняя полоска, чем пропавшая настоящая).
// Известный предел: если у настоящей программы громкость 100% и общая громкость 100% (признак выполняется сам собой)
// и при этом играет ещё одна программа, она может быть принята за зеркальную: у неё пропадёт полоска и защита.

/// Что известно о программе в этот момент.
#[derive(Debug, Clone)]
pub struct MirrorObs {
    pub key: String,
    /// Громкость программы 0…1.
    pub volume: f32,
    /// Пик её сессии 0…1.
    pub peak: f32,
}

/// Тише этого пик считаем тишиной.
const MIRROR_MIN: f32 = 0.01;
/// Допуск совпадения «пик ≈ общий пик × громкость».
const MIRROR_TOL: f32 = 0.15;
/// Сколько подтверждений подряд нужно, чтобы признать сессию зеркальной.
const MIRROR_CONFIRM: u8 = 4;
/// Предел накопленных подтверждений (чтобы отказаться от решения можно было за пару тактов).
const MIRROR_CAP: u8 = 10;
/// Сколько подтверждений снимает один такт, где признак не выполнился.
const MIRROR_DECAY: u8 = 3;

#[derive(Debug, Default)]
pub struct MirrorDetector {
    hits: HashMap<String, u8>,
}

impl MirrorDetector {
    /// Один такт. `endpoint_peak` — пик всего устройства (после общей громкости). Возвращает ключи зеркальных программ.
    /// Решение «липкое»: в тишине оно не меняется, а настоящий звук с невыполненным признаком быстро его снимает.
    pub fn update(&mut self, endpoint_peak: f32, obs: &[MirrorObs]) -> HashSet<String> {
        self.hits.retain(|k, _| obs.iter().any(|o| &o.key == k));
        if endpoint_peak > MIRROR_MIN {
            let matches = |o: &MirrorObs| -> bool {
                let expect = endpoint_peak * o.volume;
                o.volume >= MIN_APPLIED && (o.peak - expect).abs() <= MIRROR_TOL * expect + 0.002
            };
            let audible: Vec<&MirrorObs> = obs.iter().filter(|o| o.peak > MIRROR_MIN).collect();
            let proven_real = audible.iter().any(|o| !matches(*o));
            for o in audible.iter().copied() {
                let h = self.hits.entry(o.key.clone()).or_insert(0);
                if !matches(o) {
                    *h = h.saturating_sub(MIRROR_DECAY);
                } else if proven_real {
                    *h = (*h + 1).min(MIRROR_CAP);
                }
            }
        }
        self.hits.iter().filter(|(_, h)| **h >= MIRROR_CONFIRM).map(|(k, _)| k.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(th: u8, cut: u8) -> Config {
        Config { enabled: true, threshold: th, max_cut: cut, ..Config::default() }
    }

    fn snap(key: &str, volume: f32, peak: f32, active: bool) -> AppSnap {
        AppSnap { key: key.to_string(), volume, muted: false, active, peak }
    }

    /// Модель Windows: измеритель показывает S × (последняя записанная громкость).
    struct Sim {
        g: Gain,
        applied: f32,
        cfg: Config,
        rs: Vec<f32>,
        ps: Vec<f32>,
    }

    impl Sim {
        fn new(cfg: Config, user: f32) -> Sim {
            Sim { g: Gain::new(user), applied: user, cfg, rs: Vec::new(), ps: Vec::new() }
        }
        fn tick(&mut self, s: f32) {
            let peak = (s * self.applied).min(1.0);
            if let Some(w) = self.g.step(&self.cfg, peak, true) {
                self.applied = w;
            }
            self.rs.push(self.g.r);
            self.ps.push(peak);
        }
        fn run(&mut self, ticks: usize, s: f32) {
            for _ in 0..ticks {
                self.tick(s);
            }
        }
        /// Пользователь двигает ползунок в окне.
        fn user(&mut self, v: f32) {
            self.applied = self.g.user_set(&self.cfg, v);
        }
    }

    #[test]
    fn config_sanitize_clamps_and_keeps_flag() {
        let c = Config { enabled: true, threshold: 3, max_cut: 200, ..Config::default() }.sanitize();
        assert_eq!((c.enabled, c.threshold, c.max_cut), (true, THRESHOLD_MIN, CUT_MAX));
        let d = Config { enabled: false, threshold: 255, max_cut: 0, ..Config::default() }.sanitize();
        assert_eq!((d.enabled, d.threshold, d.max_cut), (false, THRESHOLD_MAX, CUT_MIN));
        assert_eq!(Config::default().sanitize(), Config::default());
    }

    #[test]
    fn config_reads_from_partial_json() {
        let c: Config = serde_json::from_str("{\"enabled\":true,\"maxCut\":30}").unwrap();
        assert_eq!((c.enabled, c.threshold, c.max_cut), (true, THRESHOLD_DEFAULT, 30));
        let e: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(e, Config::default());
    }

    #[test]
    fn meter_scale_is_consistent() {
        assert_eq!(peak_to_ui(0.0), 0);
        assert_eq!(peak_to_ui(f32::NAN), 0);
        assert_eq!(peak_to_ui(1.0), 100);
        assert_eq!(peak_to_ui(0.001), 0);
        assert_eq!(peak_to_ui(ui_to_peak(90.0)), 90);
        assert_eq!(peak_to_ui(ui_to_peak(95.0)), 95);
        assert!((ui_to_peak(100.0) - 1.0).abs() < 1e-5);
        assert!((ui_to_peak(95.0) - 0.7079).abs() < 1e-3); // −3 дБ
        assert!((ui_to_peak(90.0) - 0.5012).abs() < 1e-3); // −6 дБ
    }

    #[test]
    fn steady_loud_source_is_held_at_threshold() {
        // источник на полной шкале, порог 90 (−6 дБ), можно снизить до 40% — сразу выходим на порог и не колеблемся
        let mut s = Sim::new(cfg(90, 60), 1.0);
        s.run(120, 1.0);
        let t = ui_to_peak(90.0);
        assert!((s.g.r - t).abs() < 0.01, "r = {}", s.g.r);
        assert!(s.ps[10..].iter().all(|p| *p <= t + 0.02), "пик выше порога");
        let moving = s.rs[10..].windows(2).filter(|w| (w[1] - w[0]).abs() > 0.004).count();
        assert_eq!(moving, 0, "громкость не должна дрожать на ровном звуке");
    }

    #[test]
    fn moderate_overshoot_is_soft_and_release_is_slow() {
        // тихо 2 с → громко 4 с (пик 1,0 при пороге 0,708) → тихо 8 с
        let mut s = Sim::new(cfg(95, 50), 1.0);
        s.run(40, 0.3);
        s.run(80, 1.0);
        s.run(160, 0.3);
        assert!(s.rs[39] == 1.0, "до скачка вмешательства нет");
        assert!(s.rs[40] > 0.80 && s.rs[40] < 0.85, "первый такт мягкий: {}", s.rs[40]); // модель: 0,825
        assert!(s.rs[42] > 0.70 && s.rs[42] < 0.78, "через 0,1 с: {}", s.rs[42]); // модель: 0,727
        assert!(s.rs[50] > 0.70 && s.rs[50] < 0.72, "через 0,5 с у порога: {}", s.rs[50]); // 0,708
        // после затишья (тик 120): возвращается медленно
        assert!(s.rs[130] < 0.82, "в первые полсекунды почти не растёт: {}", s.rs[130]); // 0,778
        assert!(s.rs[160] > 0.87 && s.rs[160] < 0.92, "через 2 с: {}", s.rs[160]); // 0,895
        assert!(s.rs[200] > 0.94 && s.rs[200] < 0.98, "через 4 с: {}", s.rs[200]); // 0,961
        assert!(*s.rs.last().unwrap() > 0.99, "в конце вернулась");
    }

    #[test]
    fn beats_do_not_make_volume_pump() {
        // удар раз в 0,5 с (один такт), между ударами тише
        let mut s = Sim::new(cfg(95, 50), 1.0);
        for i in 0..400 {
            s.tick(if i % 10 == 0 { 1.0 } else { 0.4 });
        }
        let tail = &s.rs[160..];
        let lo = tail.iter().cloned().fold(f32::MAX, f32::min);
        let hi = tail.iter().cloned().fold(f32::MIN, f32::max);
        assert!(hi - lo < 0.04, "размах {}", hi - lo); // модель: 0,020
        assert!(lo > 0.70, "не уходит ниже порога: {}", lo);
    }

    #[test]
    fn never_cuts_below_the_limit_and_never_boosts() {
        let mut s = Sim::new(cfg(50, 50), 1.0); // порог −30 дБ, предел снижения 50%
        s.run(80, 1.0);
        assert!(s.rs.iter().all(|r| *r >= 0.5 - 1e-4 && *r <= 1.0));
        assert!((s.g.r - 0.5).abs() < 0.01);
        assert!(s.applied <= 1.0);
    }

    #[test]
    fn quiet_source_or_low_volume_is_left_alone() {
        let mut a = Sim::new(cfg(95, 50), 1.0);
        a.run(100, 0.3);
        assert!(a.rs.iter().all(|r| *r == 1.0));
        // громкость 30%: пик после ползунка 0,3 — ниже порога
        let mut b = Sim::new(cfg(95, 50), 0.3);
        b.run(80, 1.0);
        assert!(b.rs.iter().all(|r| *r == 1.0));
    }

    #[test]
    fn switching_off_restores_instantly() {
        let mut s = Sim::new(cfg(90, 60), 1.0);
        s.run(20, 1.0);
        assert!(s.g.r < 0.6);
        s.cfg.enabled = false;
        let w = s.g.step(&s.cfg, 0.5, true);
        assert_eq!(s.g.r, 1.0);
        assert_eq!(w, Some(1.0));
    }

    #[test]
    fn silent_or_inactive_session_is_restored_at_once() {
        // программа перестала играть приглушённой — громкость возвращается сразу, чтобы Windows не запомнила сниженную
        let mut s = Sim::new(cfg(90, 60), 0.8);
        s.run(30, 1.0);
        assert!(s.g.r < 0.9);
        let w = s.g.step(&s.cfg, 0.0, false);
        assert_eq!(s.g.r, 1.0);
        assert_eq!(w, Some(0.8));
    }

    #[test]
    fn outside_change_becomes_the_wanted_volume() {
        // пользователь поставил 30% в Windows во время ограничения
        let mut s = Sim::new(cfg(90, 60), 1.0);
        s.run(60, 1.0);
        assert!(s.g.differs(0.3));
        assert!(!s.g.differs(s.applied));
        let w = s.g.user_set(&s.cfg, 0.3);
        assert!((w - 0.3).abs() < 1e-6);
        assert_eq!(s.g.r, 1.0, "при 30% порог не превышается — ограничитель отпускает");
        s.applied = w;
        s.run(40, 1.0);
        assert!(s.rs.iter().skip(60).all(|r| *r == 1.0));
    }

    #[test]
    fn lowering_the_slider_while_limited_applies_at_once() {
        // 100% → 40% при ограничении: сразу 40%, а не «ползёт» вверх от сниженного
        let mut s = Sim::new(cfg(90, 60), 1.0);
        s.run(60, 1.0);
        s.user(0.4);
        assert_eq!(s.g.r, 1.0);
        assert!((s.applied - 0.4).abs() < 1e-6);
        s.run(60, 1.0);
        assert!(s.rs[60..].iter().all(|r| *r == 1.0), "дальше ограничивать нечего: пик 0,4 < порога 0,5");
    }

    #[test]
    fn raising_the_slider_is_caught_in_one_tick() {
        let mut s = Sim::new(cfg(90, 60), 0.4);
        s.run(40, 1.0);
        s.user(1.0);
        s.tick(1.0);
        assert!(s.g.r < 0.55, "r = {}", s.g.r);
        s.run(20, 1.0);
        assert!((s.g.r - ui_to_peak(90.0)).abs() < 0.01);
    }

    // ——— Engine ———

    #[test]
    fn engine_limits_reports_cut_and_journals_the_real_volume() {
        let mut e = Engine::new(BTreeMap::new());
        let c = cfg(90, 60);
        let out = e.process(&c, &[snap("game", 1.0, 1.0, true)]);
        assert_eq!(out.writes.len(), 1);
        assert!((out.writes[0].1 - ui_to_peak(90.0)).abs() < 0.01);
        assert_eq!(out.users["game"], 100);
        assert_eq!(out.cuts["game"], 50);
        assert_eq!(e.journal().get("game"), Some(&100));
        assert!(e.take_dirty());
        assert!(!e.take_dirty());
        // следующий такт: в Windows уже записанное значение, пик на пороге — ничего менять не надо
        let t = ui_to_peak(90.0);
        let out = e.process(&c, &[snap("game", t, t, true)]);
        assert!(out.writes.is_empty());
        assert_eq!(out.users["game"], 100);
    }

    #[test]
    fn engine_takes_outside_volume_change_and_updates_journal() {
        let mut e = Engine::new(BTreeMap::new());
        let c = cfg(90, 60);
        let t = ui_to_peak(90.0);
        e.process(&c, &[snap("game", 1.0, 1.0, true)]);
        e.take_dirty();
        let out = e.process(&c, &[snap("game", 0.3, 0.3, true)]); // кто-то поставил 30%
        assert_eq!(out.users["game"], 30);
        assert_eq!(out.cuts["game"], 0);
        assert!(out.writes.is_empty(), "Windows уже на 0,3 — писать нечего");
        assert_eq!(e.journal().get("game"), Some(&30));
        assert!(e.take_dirty());
        let _ = t;
    }

    #[test]
    fn engine_without_limiter_just_follows_windows() {
        let mut e = Engine::new(BTreeMap::new());
        let off = Config { enabled: false, ..cfg(90, 60) };
        let out = e.process(&off, &[snap("a", 0.7, 1.0, true)]);
        assert!(out.writes.is_empty());
        assert_eq!(out.users["a"], 70);
        let out = e.process(&off, &[snap("a", 0.2, 1.0, true)]);
        assert!(out.writes.is_empty());
        assert_eq!(out.users["a"], 20);
        assert!(e.journal().is_empty());
    }

    #[test]
    fn engine_forgets_vanished_apps_and_keeps_their_journal() {
        let mut e = Engine::new(BTreeMap::new());
        let c = cfg(90, 60);
        e.process(&c, &[snap("game", 1.0, 1.0, true), snap("chat", 0.5, 0.1, true)]);
        assert!(e.knows("game") && e.knows("chat"));
        e.process(&c, &[snap("chat", 0.5, 0.1, true)]);
        assert!(!e.knows("game"));
        assert_eq!(e.journal().get("game"), Some(&100), "закрылась приглушённой — запись остаётся до следующего запуска");
    }

    #[test]
    fn engine_restores_volume_from_journal_when_app_returns() {
        let mut j = BTreeMap::new();
        j.insert("game".to_string(), 80u8);
        let mut e = Engine::new(j);
        let c = cfg(90, 60);
        // Windows помнит сниженные 40%, а было 80% → вернуть
        let out = e.process(&c, &[snap("game", 0.4, 0.0, false)]);
        assert_eq!(out.writes, vec![("game".to_string(), 0.8)]);
        assert_eq!(out.users["game"], 80);
        assert!(e.journal().is_empty());
        assert!(e.take_dirty());
    }

    #[test]
    fn engine_journal_entry_is_just_dropped_if_volume_is_fine() {
        let mut j = BTreeMap::new();
        j.insert("game".to_string(), 80u8);
        let mut e = Engine::new(j);
        let out = e.process(&cfg(90, 60), &[snap("game", 0.8, 0.0, false)]);
        assert!(out.writes.is_empty());
        assert!(e.journal().is_empty());
    }

    #[test]
    fn engine_clears_journal_when_app_goes_quiet_and_is_restored() {
        let mut e = Engine::new(BTreeMap::new());
        let c = cfg(90, 60);
        let out = e.process(&c, &[snap("game", 1.0, 1.0, true)]);
        let applied = out.writes[0].1;
        assert!(e.journal().contains_key("game"));
        // программа замолчала (сессия не активна)
        let out = e.process(&c, &[snap("game", applied, 0.0, false)]);
        assert_eq!(out.writes.len(), 1);
        assert!((out.writes[0].1 - 1.0).abs() < 1e-6);
        assert!(e.journal().is_empty());
    }

    #[test]
    fn engine_restore_all_returns_everything_and_clears_journal() {
        let mut e = Engine::new(BTreeMap::new());
        let c = cfg(90, 60);
        e.process(&c, &[snap("game", 1.0, 1.0, true), snap("chat", 0.5, 0.1, true)]);
        let w = e.restore_all();
        assert_eq!(w.len(), 1, "кроме приглушённой ничего писать не нужно");
        assert_eq!(w[0].0, "game");
        assert!((w[0].1 - 1.0).abs() < 1e-6);
        assert!(e.journal().is_empty());
        assert!(e.restore_all().is_empty());
    }

    #[test]
    fn engine_user_set_unknown_app_is_none_and_known_updates_journal() {
        let mut e = Engine::new(BTreeMap::new());
        let c = cfg(90, 60);
        assert_eq!(e.user_set(&c, "nope", 0.5), None);
        e.process(&c, &[snap("game", 1.0, 1.0, true)]);
        e.take_dirty();
        let w = e.user_set(&c, "game", 0.4).unwrap();
        assert!((w - 0.4).abs() < 1e-6);
        assert_eq!(e.journal().get("game"), Some(&40));
        assert!(e.take_dirty());
    }

    #[test]
    fn engine_muted_app_is_treated_as_silent() {
        let mut e = Engine::new(BTreeMap::new());
        let c = cfg(90, 60);
        let out = e.process(&c, &[snap("game", 1.0, 1.0, true)]);
        let applied = out.writes[0].1;
        let mut s = snap("game", applied, 0.0, true);
        s.muted = true;
        let out = e.process(&c, &[s]);
        assert_eq!(out.cuts["game"], 0, "выключенную программу сразу возвращаем");
    }

    #[test]
    fn journal_is_capped() {
        let mut e = Engine::new(BTreeMap::new());
        let c = cfg(90, 60);
        let snaps: Vec<AppSnap> = (0..(JOURNAL_MAX + 10)).map(|i| snap(&format!("app{}", i), 1.0, 1.0, true)).collect();
        e.process(&c, &snaps);
        assert!(e.journal().len() <= JOURNAL_MAX);
    }

    // ——— зеркальные сессии ———

    fn obs(key: &str, volume: f32, peak: f32) -> MirrorObs {
        MirrorObs { key: key.to_string(), volume, peak }
    }

    /// Сцена со скриншота: играет только Яндекс Музыка (ползунок 25%), а OBS, Discord, FoxFire и MusicPlug её записывают.
    fn scene(master: f32) -> (f32, Vec<MirrorObs>) {
        let yandex_peak = 0.30; // пик после ползунка программы
        let e = yandex_peak * master; // общий пик устройства
        (
            e,
            vec![
                obs("yandex", 0.25, yandex_peak),
                obs("discord", 0.86, e * 0.86),
                obs("foxfire", 0.86, e * 0.86),
                obs("obs64", 0.86, e * 0.86),
                obs("musicplug", 1.0, e),
                obs("steam", 0.49, 0.0),
            ],
        )
    }

    #[test]
    fn mirror_sessions_of_recording_apps_are_found_and_real_app_is_kept() {
        let mut d = MirrorDetector::default();
        let (e, list) = scene(0.23);
        let mut m = HashSet::new();
        for _ in 0..6 {
            m = d.update(e, &list);
        }
        for k in ["discord", "foxfire", "obs64", "musicplug"] {
            assert!(m.contains(k), "{} должна быть признана зеркальной", k);
        }
        assert!(!m.contains("yandex"), "настоящий источник не трогаем");
        assert!(!m.contains("steam"), "молчащая программа не затрагивается");
    }

    #[test]
    fn mirror_decision_needs_a_few_ticks_not_one() {
        let mut d = MirrorDetector::default();
        let (e, list) = scene(0.23);
        for _ in 0..(MIRROR_CONFIRM - 1) {
            assert!(d.update(e, &list).is_empty());
        }
        assert_eq!(d.update(e, &list).len(), 4);
    }

    #[test]
    fn single_playing_app_is_never_called_a_mirror() {
        // играет одна программа, общая громкость 100%, ползунок 100%: признак выполняется сам собой, улик нет
        let mut d = MirrorDetector::default();
        for _ in 0..30 {
            assert!(d.update(0.5, &[obs("game", 1.0, 0.5), obs("chat", 0.8, 0.0)]).is_empty());
        }
        // а если ползунок не 100% — признак не выполняется вовсе
        for _ in 0..30 {
            assert!(d.update(0.5, &[obs("game", 0.8, 0.5)]).is_empty());
        }
    }

    #[test]
    fn only_lookalikes_audible_means_no_decision() {
        let mut d = MirrorDetector::default();
        let e = 0.2;
        for _ in 0..30 {
            let m = d.update(e, &[obs("a", 0.86, e * 0.86), obs("b", 0.5, e * 0.5)]);
            assert!(m.is_empty(), "без настоящего источника рядом решать нечем");
        }
    }

    #[test]
    fn decision_is_sticky_in_silence_and_dropped_when_real_sound_appears() {
        let mut d = MirrorDetector::default();
        let (e, list) = scene(0.23);
        for _ in 0..6 {
            d.update(e, &list);
        }
        // тишина: решение сохраняется
        let silent = vec![obs("obs64", 0.86, 0.0), obs("yandex", 0.25, 0.0)];
        assert!(d.update(0.0, &silent).contains("obs64"));
        // «obs64» внезапно играет по-настоящему (его пик не равен общий × ползунок) — через пару тактов решение снято
        let mut m = HashSet::new();
        for _ in 0..3 {
            m = d.update(0.2, &[obs("obs64", 0.86, 0.6)]);
        }
        assert!(!m.contains("obs64"));
    }

    #[test]
    fn mirror_detector_forgets_vanished_apps() {
        let mut d = MirrorDetector::default();
        let (e, list) = scene(0.23);
        for _ in 0..6 {
            d.update(e, &list);
        }
        let m = d.update(e, &[obs("yandex", 0.25, 0.30)]);
        assert!(m.is_empty());
    }

    #[test]
    fn attack_and_release_speed_come_from_config() {
        let d = Config::default();
        assert_eq!(d.attack_k(), ATTACK);
        assert_eq!(d.release_k(), RELEASE);
        let slow = Config { attack: 500, release: 6000, ..d };
        assert!(slow.attack_k() < ATTACK && slow.release_k() < RELEASE);
        let fast = Config { attack: 20, release: 300, ..d };
        assert!(fast.attack_k() > ATTACK && fast.release_k() > RELEASE);
        let c = Config { attack: 1, release: 1, ..d }.sanitize();
        assert_eq!((c.attack, c.release), (ATTACK_MIN, RELEASE_MIN));
        let c = Config { attack: 60000, release: 60000, ..d }.sanitize();
        assert_eq!((c.attack, c.release), (ATTACK_MAX, RELEASE_MAX));
    }

    #[test]
    fn config_without_speed_fields_gets_defaults() {
        let c: Config = serde_json::from_str("{\"enabled\":true,\"threshold\":80}").unwrap();
        assert_eq!((c.attack, c.release), (ATTACK_DEFAULT, RELEASE_DEFAULT));
    }

    #[test]
    fn app_rule_reads_from_partial_json_and_is_sanitized() {
        let r: AppRule = serde_json::from_str("{\"mode\":\"custom\",\"maxCut\":30}").unwrap();
        assert_eq!((r.mode, r.threshold, r.max_cut), (Mode::Custom, THRESHOLD_DEFAULT, 30));
        let bad = AppRule { mode: Mode::Custom, threshold: 1, max_cut: 255 }.sanitize();
        assert_eq!((bad.threshold, bad.max_cut), (THRESHOLD_MIN, CUT_MAX));
        assert!(AppRule::default().is_default());
        assert!(!r.is_default());
    }

    #[test]
    fn rule_off_keeps_that_app_untouched_while_others_are_limited() {
        let c = cfg(90, 60);
        let mut e = Engine::new(BTreeMap::new());
        let mut rules = HashMap::new();
        rules.insert("b".to_string(), AppRule { mode: Mode::Off, ..AppRule::default() });
        e.set_rules(rules);
        let out = e.process(&c, &[snap("a", 1.0, 1.0, true), snap("b", 1.0, 1.0, true)]);
        assert!(out.cuts["a"] > 0, "обычная программа приглушается");
        assert_eq!(out.cuts["b"], 0);
        assert!(out.writes.iter().all(|(k, _)| k != "b"), "громкость «не ограничивать» не пишется");
    }

    #[test]
    fn rule_custom_uses_its_own_threshold() {
        // общий порог 95 (пик 0,71) — пик 0,1 его не превышает; свой порог 50 (пик 0,03) — превышает
        let c = cfg(95, 50);
        let mut e = Engine::new(BTreeMap::new());
        let mut rules = HashMap::new();
        rules.insert("b".to_string(), AppRule { mode: Mode::Custom, threshold: 50, max_cut: 50 });
        e.set_rules(rules);
        let out = e.process(&c, &[snap("a", 1.0, 0.1, true), snap("b", 1.0, 0.1, true)]);
        assert_eq!(out.cuts["a"], 0);
        assert!(out.cuts["b"] > 0);
    }

    #[test]
    fn rules_never_switch_on_a_disabled_global_limiter() {
        let off = Config { enabled: false, ..cfg(90, 60) };
        let r = AppRule { mode: Mode::Custom, threshold: 50, max_cut: 50 };
        assert!(!r.effective(&off).enabled, "свои настройки не включают выключенный ограничитель");
        let ign = AppRule { mode: Mode::Ignore, ..AppRule::default() };
        assert!(!ign.effective(&cfg(90, 60)).enabled);
    }
}
