"""Сравнение двух папок со скриншотами. Запуск: python3 tests/shots-compare.py <до> <после> [<до-ещё-раз>]
Третья папка (второй прогон «до») нужна, чтобы отличить настоящие изменения от «дрожания» часов и канвы."""
import sys, pathlib
from PIL import Image, ImageChops
A, B = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]); C = pathlib.Path(sys.argv[3]) if len(sys.argv) > 3 else None
bad = 0; same = 0; noise = 0
for f in sorted(A.glob("*.png")):
    a = Image.open(f).convert("RGB"); b = Image.open(B / f.name).convert("RGB")
    d = ImageChops.difference(a, b).getbbox()
    if not d: same += 1; continue
    if C:
        n = ImageChops.difference(a, Image.open(C / f.name).convert("RGB")).getbbox()
        if n and d[0] >= n[0] - 2 and d[1] >= n[1] - 2 and d[2] <= n[2] + 2 and d[3] <= n[3] + 2:
            noise += 1; continue
    bad += 1; print("ОТЛИЧАЕТСЯ:", f.name, "область", d)
print("одинаковых: %d, в пределах шума: %d, отличающихся: %d" % (same, noise, bad)); sys.exit(1 if bad else 0)
