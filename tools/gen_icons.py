#!/usr/bin/env python3
"""Генератор иконок Live Assist: каждый размер рисуется заново (не уменьшается
из большого), штрихи привязаны к пиксельной сетке -> чёткие иконки на панели задач.
Запуск: python3 tools/gen_icons.py   (нужен Pillow)"""
import io, struct, sys
from pathlib import Path
from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "src-tauri" / "icons"
DARK = (14, 13, 18)
# акцент: (светлый верх плашки, тёмный низ плашки, цвет молнии)
VARIANTS = {
    "":        ((255, 170, 40), (226, 112, 6), (255, 216, 110)),
    "-violet": ((167, 125, 255), (112, 66, 225), (232, 220, 255)),
    "-error":  ((255, 110, 100), (214, 42, 48), (255, 214, 210)),
}
BOLT = [(.66, 0), (.04, .57), (.44, .57), (.30, 1), (.96, .40), (.55, .40), (.82, 0)]

def render(s, top, bot, bolt_c):
    k = 16 if s <= 64 else 4
    S = s * k
    snap = (lambda v: round(v)) if s <= 64 else (lambda v: v)
    # плашка на весь холст с вертикальным градиентом
    grad = Image.new("RGBA", (S, S))
    gp = grad.load()
    for y in range(S):
        f = y / (S - 1)
        c = tuple(round(top[i] + (bot[i] - top[i]) * f) for i in range(3)) + (255,)
        for x in range(S):
            gp[x, y] = c
    mask = Image.new("L", (S, S), 0)
    r = max(3, .23 * s) * k
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], r, fill=255)
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0)); img.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(img)
    # экран (тёмный), крупный
    mx = snap(.13 * s); x0, x1 = mx, s - mx
    w = x1 - x0
    h = snap(w * .66)
    y0 = snap(.16 * s) if s > 20 else 2
    y1 = y0 + h
    gap = max(1, snap(.055 * s)); sh = max(1, snap(.065 * s))
    sw = snap(w * .40)
    if s <= 64 and (s - sw) % 2: sw += 1
    sy0 = y1 + gap; sy1 = sy0 + sh
    # центрируем композицию по вертикали
    shift = (s - (sy1 - y0)) / 2 - y0
    if s <= 64: shift = round(shift)
    y0 += shift; y1 += shift; sy0 += shift; sy1 += shift
    rr = max(1.0, .09 * s) * k if s > 20 else 1.5 * k
    d.rounded_rectangle([x0 * k, y0 * k, x1 * k - 1, y1 * k - 1], rr, fill=DARK + (255,))
    d.rounded_rectangle([(s - sw) / 2 * k, sy0 * k, (s + sw) / 2 * k - 1, sy1 * k - 1], max(1, sh / 2) * k * .6, fill=DARK + (255,))
    # молния: крупная, жирная
    bh = h * (.78 if s > 20 else .80)
    bw = bh * .82
    bx = s / 2 - bw / 2; by = (y0 + y1) / 2 - bh / 2
    pts = [((bx + px * bw) * k, (by + py * bh) * k) for px, py in BOLT]
    d.polygon(pts, fill=bolt_c + (255,))
    fat = .5 if s <= 20 else .45 if s <= 32 else .3 if s <= 64 else .12
    d.line(pts + [pts[0]], fill=bolt_c + (255,), width=max(1, int(k * fat)), joint="curve")
    return img.resize((s, s), Image.BOX)

def ico_bytes(frames):
    """ICO: BMP-кадры для <256 (максимальная совместимость), PNG для 256."""
    entries, blobs = [], []
    for s, im in frames:
        if s >= 256:
            b = io.BytesIO(); im.save(b, "PNG"); data = b.getvalue()
        else:
            px = im.convert("RGBA").tobytes("raw", "BGRA")
            rows = [px[y * s * 4:(y + 1) * s * 4] for y in range(s)][::-1]
            mask_row = ((s + 31) // 32) * 4
            data = struct.pack("<IiiHHIIiiII", 40, s, s * 2, 1, 32, 0, 0, 0, 0, 0, 0)
            data += b"".join(rows) + b"\x00" * (mask_row * s)
        blobs.append(data)
        entries.append((s % 256, len(data)))
    head = struct.pack("<HHH", 0, 1, len(frames))
    off = 6 + 16 * len(frames); body = b""; table = b""
    for (wh, ln), data in zip(entries, blobs):
        table += struct.pack("<BBBBHHII", wh, wh, 0, 0, 1, 32, ln, off + len(body))
        body += data
    return head + table + body

def main():
    for suf, (tp, bt, bc) in VARIANTS.items():
        R = {s: render(s, tp, bt, bc) for s in (16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 128, 256, 512, 1024)}
        R[32].save(OUT / f"32x32{suf}.png"); R[128].save(OUT / f"128x128{suf}.png")
        R[256].save(OUT / f"128x128@2x{suf}.png")
        (OUT / f"icon{suf}.ico").write_bytes(ico_bytes([(s, R[s]) for s in (16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 128, 256)]))
        if suf == "":
            R[1024].save(OUT / "icon.icns", append_images=[R[s] for s in (16, 32, 64, 128, 256, 512)])
    print("ok")
main()
