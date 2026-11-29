"""Рисует картинки установщика (NSIS) в стиле программы: sidebar.bmp (164x314) и header.bmp (150x57).
Запуск из корня проекта: python3 src-tauri/windows/make_installer_art.py  (нужен Pillow и шрифт Inter)."""
import os, random
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
FOX = os.path.join(HERE, '..', '..', 'frontend', 'assets', 'mascot', 'fox-happy.png')
BG0, BG1, AC, AM, OK, WARN, TX, MU = (6, 5, 11), (19, 16, 32), (255, 122, 26), (139, 92, 246), (34, 197, 94), (229, 185, 74), (245, 243, 249), (148, 143, 163)
S = 4  # рисуем в 4 раза крупнее и уменьшаем: текст и края получаются гладкими

def font(size, bold=False):
    for p in ('/usr/share/fonts/opentype/inter/Inter-%s.otf' % ('Bold' if bold else 'Regular'), 'C:/Windows/Fonts/segoeuib.ttf' if bold else 'C:/Windows/Fonts/segoeui.ttf'):
        if os.path.exists(p): return ImageFont.truetype(p, size * S)
    return ImageFont.load_default()

def gradient(w, h, top, bot):
    im = Image.new('RGB', (w, h)); d = ImageDraw.Draw(im)
    for y in range(h): d.line([(0, y), (w, y)], fill=tuple(int(top[i] + (bot[i] - top[i]) * y / max(1, h - 1)) for i in range(3)))
    return im

def glow(im, cx, cy, r, color, a):
    layer = Image.new('RGBA', im.size, (0, 0, 0, 0)); d = ImageDraw.Draw(layer)
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=color + (int(255 * a),))
    im.paste(Image.alpha_composite(im.convert('RGBA'), layer.filter(ImageFilter.GaussianBlur(r / 2))).convert('RGB'))

def confetti(im, box, n, seed):
    rnd = random.Random(seed); d = ImageDraw.Draw(im)
    for i in range(n):
        x = rnd.randint(box[0], box[2]); y = rnd.randint(box[1], box[3]); s = rnd.choice((2, 3, 3, 4)) * S
        d.rectangle([x, y, x + s, y + s], fill=(AC, AM, OK, WARN)[i % 4])

def fox(width):
    f = Image.open(FOX).convert('RGBA'); return f.resize((width, int(f.height * width / f.width)), Image.LANCZOS)

def save(im, name, w, h):
    im.resize((w, h), Image.LANCZOS).convert('RGB').save(os.path.join(HERE, name), 'BMP')

# ---- боковая картинка 164x314 ----
W, H = 164 * S, 314 * S
im = gradient(W, H, BG1, BG0)
glow(im, W // 2, int(H * .62), 70 * S, AC, .42)
confetti(im, (8 * S, 90 * S, 150 * S, 290 * S), 26, 7)
f = fox(138 * S); im.paste(f, ((W - f.width) // 2, 112 * S), f)
d = ImageDraw.Draw(im)
d.text((14 * S, 18 * S), 'LIVE ASSIST', font=font(15, True), fill=TX)
d.rectangle([14 * S, 42 * S, 62 * S, 44 * S], fill=AC)
d.text((14 * S, 286 * S), 'Создано', font=font(8), fill=MU)
d.text((14 * S, 296 * S), 'FoxFire Teams', font=font(10, True), fill=TX)
d.rectangle([W - 2 * S, 0, W, H], fill=AC)   # тонкая акцентная кромка у края
save(im, 'sidebar.bmp', 164, 314)

# ---- верхняя полоса 150x57 (справа вверху на страницах выбора папки и установки) ----
W, H = 150 * S, 57 * S
im = gradient(W, H, BG1, BG0)
glow(im, 36 * S, 34 * S, 40 * S, AC, .35)
f = fox(66 * S); im.paste(f, (6 * S, 4 * S), f)
d = ImageDraw.Draw(im)
d.text((74 * S, 13 * S), 'LiveAssist', font=font(14, True), fill=TX)
d.text((74 * S, 33 * S), 'FoxFire Teams', font=font(8), fill=MU)
d.rectangle([0, H - 3 * S, W, H], fill=AC)
save(im, 'header.bmp', 150, 57)
print('ok')
