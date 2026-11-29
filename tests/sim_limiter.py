# Модель ограничителя на Python: та же математика, что в src-tauri/src/mixer/limiter.rs. Запуск: python3 tests/sim_limiter.py
# Нужна, чтобы подбирать константы и видеть поведение глазами; числа из неё продублированы в тестах limiter.rs.
"""Симуляция ограничителя (та же математика, что будет в limiter.rs).
Измеритель Windows показывает пик ПОСЛЕ ползунка громкости программы: peak = S * applied_prev.
"""
import math, random

DT = 0.05
ATTACK = 0.6
PANIC_RATIO = 1.5
RELEASE = 1 - math.exp(-DT / 2.0)
HOLD_TICKS = 6
MIN_PEAK = 0.003
MIN_USER = 0.01
MIN_APPLIED = 0.02
EXT_EPS = 0.015
WRITE_EPS = 0.002
SNAP_ONE = 0.995


def ui_to_peak(u):
    return 10 ** (((u / 100.0) * 60.0 - 60.0) / 20.0)


def peak_to_ui(p):
    if p <= 0.0:
        return 0
    db = 20 * math.log10(p)
    return max(0, min(100, round((db + 60.0) / 60.0 * 100.0)))


class Cfg:
    def __init__(self, enabled=True, threshold=95, max_cut=50):
        self.enabled, self.threshold, self.max_cut = enabled, threshold, max_cut


class Gain:
    def __init__(self, observed):
        self.user = observed
        self.r = 1.0
        self.last_set = observed
        self.hold = 0
        self.last_s = 0.0              # последняя оценка пика источника (до ползунка)

    def differs(self, cur):
        return abs(cur - self.last_set) > EXT_EPS

    def user_set(self, cfg, v):
        """Пользователь (окно или Windows) поставил громкость v. Возвращает, что записать в Windows."""
        self.user = min(1.0, max(0.0, v))
        t = ui_to_peak(cfg.threshold)
        if not (cfg.enabled and self.last_s * self.user > t):
            self.r = 1.0
            self.hold = 0
        applied = self.user * self.r
        self.last_set = applied
        return applied

    def step(self, cfg, peak, active):
        t = ui_to_peak(cfg.threshold)
        rmin = 1.0 - cfg.max_cut / 100.0
        if not cfg.enabled or not active or self.user < MIN_USER:
            self.r = 1.0
            self.hold = 0
            self.last_s = 0.0
        else:
            if peak < MIN_PEAK or self.last_set < MIN_APPLIED:
                s_est, p_user, target = 0.0, 0.0, 1.0
            else:
                s_est = peak / self.last_set
                p_user = s_est * self.user
                need = t / p_user if p_user > t else 1.0
                target = min(1.0, max(rmin, need))
            self.last_s = s_est
            if target < self.r:
                k = 1.0 if p_user > t * PANIC_RATIO else ATTACK
                self.r += (target - self.r) * k
                self.hold = HOLD_TICKS
            elif self.hold > 0:
                self.hold -= 1
            else:
                self.r += (target - self.r) * RELEASE
            self.r = min(1.0, max(rmin, self.r))
            if self.r > SNAP_ONE:
                self.r = 1.0
        applied = self.user * self.r
        out = None
        if abs(applied - self.last_set) >= WRITE_EPS or (self.r == 1.0 and self.last_set != self.user):
            self.last_set = applied
            out = applied
        return out


def run(signal, cfg, user=1.0, noise=0.0, seconds=None, events=None, lag=False):
    """signal(t)->S (пик источника до ползунка).
    events: {тик: новая громкость пользователя}. lag=True: в тик сразу после события измеритель ещё показывает пик
    при СТАРОЙ громкости (самый неудачный тайминг)."""
    g = Gain(user)
    applied = user
    n = int(seconds / DT)
    rs, ps, ap = [], [], []
    random.seed(1)
    for i in range(n):
        t = i * DT
        old = applied
        if events and i in events:
            applied = g.user_set(cfg, events[i])
            gain_seen = old if lag else applied
        else:
            gain_seen = applied
        S = signal(t)
        peak = min(1.0, S * gain_seen) * (1 + random.uniform(-noise, noise))
        peak = max(0.0, min(1.0, peak))
        w = g.step(cfg, peak, True)
        if w is not None:
            applied = w
        rs.append(g.r); ps.append(peak); ap.append(applied)
    return rs, ps, g, ap


def sign_changes(xs, eps=0.004):
    ch, last = 0, 0
    for a, b in zip(xs, xs[1:]):
        d = b - a
        s = 0 if abs(d) < eps else (1 if d > 0 else -1)
        if s and last and s != last:
            ch += 1
        if s:
            last = s
    return ch


def settle(rs, target, tol=0.02):
    for i, r in enumerate(rs):
        if abs(r - target) <= tol and all(abs(x - target) <= tol for x in rs[i:]):
            return i * DT
    return None


if __name__ == "__main__":
    i_ = lambda sec: int(sec / DT)
    T95 = ui_to_peak(95)
    print(f"порог UI 95 = {T95:.3f} лин ({20*math.log10(T95):.2f} дБ);  UI 100 = {ui_to_peak(100):.3f};  UI 90 = {ui_to_peak(90):.3f}")
    print(f"peak_to_ui: 1.0->{peak_to_ui(1.0)}, 0.5->{peak_to_ui(0.5)}, 0.1->{peak_to_ui(0.1)}, 0.001->{peak_to_ui(0.001)}")

    print("\n1) постоянный громкий источник (S=1.0), порог 90 (=0.501), max_cut 60")
    cfg = Cfg(True, 90, 60)
    rs, ps, g, ap = run(lambda t: 1.0, cfg, seconds=6)
    tgt = ui_to_peak(90)
    print(f"   r: 0.05с {rs[0]:.3f}, 0.1с {rs[1]:.3f}, конец {rs[-1]:.3f}; цель {tgt:.3f}; смен направления: {sign_changes(rs)}; макс пик после 0.2с: {max(ps[4:]):.3f}")

    print("\n2) тихо (S=0.3) -> громко (S=1.0) с 2-й по 6-ю секунду -> тихо")
    cfg = Cfg(True, 95, 50)
    sig = lambda t: 1.0 if 2 <= t < 6 else 0.3
    rs, ps, g, ap = run(sig, cfg, seconds=14)
    print(f"   до скачка r={rs[i_(1.9)]:.3f}; +0.1с {rs[i_(2.1)]:.3f}; +0.5с {rs[i_(2.5)]:.3f}; конец громкого {rs[i_(5.9)]:.3f}")
    print(f"   после затишья: 0.5с {rs[i_(6.5)]:.3f}, 2с {rs[i_(8)]:.3f}, 4с {rs[i_(10)]:.3f}, 8с {rs[-1]:.3f}")
    print(f"   пик в первые 3 тика скачка: {[round(p,2) for p in ps[i_(2):i_(2)+3]]}")

    print("\n3) ударные: пик S=1.0 раз в 0.5с (1 тик), между ударами S=0.4")
    cfg = Cfg(True, 95, 50)
    sig = lambda t: 1.0 if int(round(t / DT)) % 10 == 0 else 0.4
    rs, ps, g, ap = run(sig, cfg, seconds=20)
    tail = rs[i_(8):]
    print(f"   r после 8с: мин {min(tail):.3f}, макс {max(tail):.3f}, размах {max(tail)-min(tail):.3f}  (цель по пикам {T95:.3f})")

    print("\n4) Windows: пользователь ставит 30% во время ограничения (S=1.0, порог 90)")
    cfg = Cfg(True, 90, 60)
    rs, ps, g, ap = run(lambda t: 1.0, cfg, seconds=8, events={i_(3): 0.3})
    print(f"   user={g.user:.3f} (ждём 0.3); r до {rs[i_(3)-1]:.3f}, сразу после {rs[i_(3)]:.3f}, конец {rs[-1]:.3f}; applied конец {ap[-1]:.3f}")

    print("\n5) предел снижения: очень громко, порог 50 (=0.0316), max_cut 50")
    cfg = Cfg(True, 50, 50)
    rs, ps, g, ap = run(lambda t: 1.0, cfg, seconds=4)
    print(f"   r внизу = {min(rs):.3f} (ждём 0.5)")

    print("\n6) выключили ограничитель посреди работы")
    g = Gain(1.0); cfg = Cfg(True, 90, 60); applied = 1.0
    for _ in range(20):
        pk = min(1.0, applied); w = g.step(cfg, pk, True); applied = w if w is not None else applied
    before = g.r; cfg.enabled = False; w = g.step(cfg, 0.5, True)
    print(f"   r до {before:.3f}, после {g.r:.3f}, записано {w}")

    print("\n7) шум измерителя ±8% на постоянном громком источнике")
    cfg = Cfg(True, 90, 60)
    rs, ps, g, ap = run(lambda t: 1.0, cfg, noise=0.08, seconds=20)
    tail = rs[i_(5):]
    print(f"   r после 5с: мин {min(tail):.3f}, макс {max(tail):.3f} (цель {tgt:.3f})")

    print("\n8) источник тише порога (S=0.3, порог 95)")
    rs, ps, g, ap = run(lambda t: 0.3, Cfg(True, 95, 50), seconds=5)
    print(f"   r всегда {min(rs):.3f}..{max(rs):.3f}")

    print("\n9) громкость 30%, источник S=1.0 (пик после ползунка 0.3), порог 95")
    rs, ps, g, ap = run(lambda t: 1.0, Cfg(True, 95, 50), user=0.3, seconds=4)
    print(f"   r всегда {min(rs):.3f}..{max(rs):.3f}")

    print("\n10) окно: громкость 100% -> 40% во время ограничения (S=1.0, порог 90=0.501)")
    cfg = Cfg(True, 90, 60)
    rs, ps, g, ap = run(lambda t: 1.0, cfg, seconds=8, events={i_(3): 0.4}, lag=False)
    print(f"   r до {rs[i_(3)-1]:.3f}, сразу после {rs[i_(3)]:.3f} (ждём 1.0, а не ползти), applied сразу {ap[i_(3)]:.3f} (ждём 0.4), конец {ap[-1]:.3f}; мин r после {min(rs[i_(3):]):.3f}")

    print("\n11) окно: громкость 40% -> 100% на 2-й секунде (S=1.0, порог 90)")
    rs, ps, g, ap = run(lambda t: 1.0, cfg, user=0.4, seconds=6, events={i_(2): 1.0}, lag=False)
    print(f"   пик по тикам после подъёма: {[round(p,2) for p in ps[i_(2):i_(2)+4]]}, r: {[round(r,2) for r in rs[i_(2):i_(2)+4]]}; конец r {rs[-1]:.3f}")

    print("\n12) плавное перетаскивание ползунка 30% -> 100% за 2 секунды (S=1.0, порог 90)")
    ev = {i_(1) + k: 0.3 + 0.7 * k / 40 for k in range(41)}
    rs, ps, g, ap = run(lambda t: 1.0, cfg, user=0.3, seconds=6, events=ev, lag=False)
    print(f"   макс пик за всё время: {max(ps):.3f} (порог {tgt:.3f}); пик после 0.2с от конца ({ps[i_(3.2)]:.3f}); конец r {rs[-1]:.3f}")

    print("\n--- Неудачный тайминг: измеритель в тик после действия пользователя ещё видит старую громкость ---")
    rs, ps, g, ap = run(lambda t: 1.0, cfg, user=0.4, seconds=6, events={i_(2): 1.0}, lag=True)
    print(f"11b) 40% -> 100%: пики {[round(p,2) for p in ps[i_(2):i_(2)+4]]}, r {[round(r,2) for r in rs[i_(2):i_(2)+5]]}, конец r {rs[-1]:.3f} (ждём ~0.501, не дно 0.4)")
    rs, ps, g, ap = run(lambda t: 1.0, cfg, seconds=8, events={i_(3): 0.4}, lag=True)
    print(f"10b) 100% -> 40% при ограничении: r после {rs[i_(3)]:.3f}, applied {ap[i_(3)]:.3f}, конец {ap[-1]:.3f}, мин r {min(rs[i_(3):]):.3f}")
