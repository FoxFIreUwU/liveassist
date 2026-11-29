#!/usr/bin/env python3
"""
Live Assist -> SteamVR: окно чата для шлема (виджет стримера).

Запускается программой LiveAssist как ОТДЕЛЬНЫЙ процесс (вкладка «VR-виджет»): если он упадёт, программа продолжит работать.
Руками тоже можно:  python live_vr.py --demo   (фальшивый чат, без LiveAssist)

Что делает: подключается к локальному серверу LiveAssist (WebSocket, как оверлей OBS), рисует чат (Pillow) и показывает
его в SteamVR: постоянное окно (курок — кнопка, хват — перенести) и вкладка «LiveAssist» в меню SteamVR.
Коды выхода: 0 — обычный выход; 2 — не хватает библиотеки / нет SteamVR / не найден LiveAssist (перезапускать бессмысленно).
"""
import argparse
import ctypes
import json
import os
import queue
import socket
import struct
import sys
import tempfile
import threading
import time
import base64
import hashlib
import functools
import math
from collections import deque

# ───────────────────────── Настройки по умолчанию ─────────────────────────
PORTS = range(47800, 47811)      # порты сервера LiveAssist (PORT_FIRST..PORT_LAST в server/mod.rs)
SLUG = "vr"                      # любое имя из латиницы/цифр/дефиса: сервер его принимает
W, H = 900, 520                  # размер картинки в пикселях
MAX_LINES = 9                    # сколько строк чата помещается
SWAP_DELAY = 0.08                # сколько ждать загрузки скрытого окна перед переключением, секунд
VERSION = "1.0"
PW, PH = 1000, 640               # размер картинки панели во вкладке меню SteamVR, пикселей
DASH_KEY = "foxfire.liveassist.vr.dash"   # ключ оверлея панели (латиница, точки; уникальный)
DASH_NAME = "LiveAssist"         # подпись вкладки в меню SteamVR
DASH_WIDTH_M = 1.5               # ширина панели в метрах (в примере Valve helloworldoverlay — 1.5)
ICON_SIZE = 256                  # размер иконки вкладки, пикселей (ТОЧНЫЙ размер документация не называет — взят квадрат 256)
ICON_SRC = None                  # путь к иконке приложения (--icon); нет — рисуем сами
# Палитра приложения (frontend/css/app.css): фон --bg/--panel, акцент --ac, текст --tx/--mu
C_BG, C_PANEL, C_LINE = (9, 7, 15), (19, 16, 32), (62, 58, 78)
C_AC, C_AC_HI, C_ON_AC = (255, 122, 26), (255, 148, 74), (26, 10, 0)
C_TX, C_MU, C_WARN = (245, 243, 249), (148, 143, 163), (229, 185, 74)
CHAT_COLORS = [(255, 148, 74), (139, 92, 246), (34, 197, 94), (229, 185, 74), (122, 208, 255)]   # запасные цвета ников
RADIUS = 8                       # как «мягкий» стиль приложения (data-style="soft")


# ───────────────────────── Мини-клиент WebSocket (без библиотек) ─────────────────────────
class WS:
    """Ровно столько WebSocket, сколько нужно: рукопожатие, чтение текстовых кадров, ответ на ping."""

    def __init__(self, port, slug):
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=5)
        key = base64.b64encode(os.urandom(16)).decode()
        # Host обязан быть 127.0.0.1:порт — так требует сервер LiveAssist.
        req = (f"GET /ws/{slug} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n"
               "Upgrade: websocket\r\nConnection: Upgrade\r\n"
               f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n")
        self.sock.sendall(req.encode())
        head = b""
        while b"\r\n\r\n" not in head:
            chunk = self.sock.recv(1024)
            if not chunk:
                raise ConnectionError("сервер закрыл соединение")
            head += chunk
            if len(head) > 8192:
                raise ConnectionError("слишком длинный ответ")
        head, self.buf = head.split(b"\r\n\r\n", 1)
        if b" 101 " not in head.split(b"\r\n", 1)[0] + b" ":
            raise ConnectionError("сервер не принял WebSocket: " + head.split(b"\r\n", 1)[0].decode(errors="replace"))
        want = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
        if want.encode() not in head:
            raise ConnectionError("неверный ответ рукопожатия")
        self.sock.settimeout(None)

    def _need(self, n):
        while len(self.buf) < n:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise ConnectionError("соединение закрыто")
            self.buf += chunk

    def _send(self, opcode, payload=b""):
        # Кадры клиента обязаны быть «замаскированы» (RFC 6455).
        mask = os.urandom(4)
        n = len(payload)
        if n < 126:
            hdr = struct.pack("!BB", 0x80 | opcode, 0x80 | n)
        else:
            hdr = struct.pack("!BBH", 0x80 | opcode, 0x80 | 126, n)
        self.sock.sendall(hdr + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))

    def recv_text(self):
        """Ждёт следующее текстовое сообщение. ping обрабатывает сама."""
        text = b""
        while True:
            self._need(2)
            b0, b1 = self.buf[0], self.buf[1]
            n, pos = b1 & 0x7F, 2
            if n == 126:
                self._need(4)
                n, pos = struct.unpack("!H", self.buf[2:4])[0], 4
            elif n == 127:
                self._need(10)
                n, pos = struct.unpack("!Q", self.buf[2:10])[0], 10
            self._need(pos + n)
            payload, self.buf = self.buf[pos:pos + n], self.buf[pos + n:]
            op = b0 & 0x0F
            if op == 0x8:
                raise ConnectionError("сервер закрыл соединение")
            if op == 0x9:
                self._send(0xA, payload)
                continue
            if op in (0x1, 0x0):
                text += payload
                if b0 & 0x80:
                    return text.decode("utf-8", errors="replace")


def find_port():
    """Ищет порт, на котором отвечает LiveAssist."""
    for p in PORTS:
        try:
            s = socket.create_connection(("127.0.0.1", p), timeout=0.4)
            s.sendall(f"GET / HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nConnection: close\r\n\r\n".encode())
            data = b""
            # Сервер шлёт заголовки и текст отдельными порциями и закрывает соединение: читаем до конца.
            while len(data) < 16384:
                chunk = s.recv(4096)
                if not chunk:
                    break
                data += chunk
            s.close()
            if b"LiveAssist" in data:
                return p
        except OSError:
            continue
    return None


def reader_thread(port, slug, q):
    """Читает события сервера и кладёт их в очередь. При обрыве сам переподключается."""
    while True:
        try:
            ws = WS(port, slug)
            q.put(("status", "подключено"))
            while True:
                try:
                    q.put(("raw", json.loads(ws.recv_text())))
                except json.JSONDecodeError:
                    pass
        except Exception as e:  # noqa: BLE001 — для теста достаточно показать причину
            q.put(("status", f"нет связи: {e}"))
            time.sleep(2)


def demo_thread(q):
    """Фальшивые события — чтобы проверить VR без LiveAssist."""
    names = ["Fox", "Мурка", "VR_Dude", "Luna", "Тоха"]
    texts = ["Привет из чата!", "Видно меня в шлеме?", "Классный мир в VRChat", "Ха-ха, это сработало!",
             "Покажи аватар поближе", "Шрифт читается нормально?"]
    i = 0
    while True:
        time.sleep(3)
        i += 1
        q.put(("raw", {"t": "msg", "m": {"author": names[i % 5], "kind": "message", "platform": "twitch",
                                          "color": ["#ff7ab8", "#7ad0ff", "#9cff7a", "#ffd24a", "#c79bff"][i % 5],
                                          "parts": [{"text": texts[i % len(texts)]}]}}))


# ───────────────────────── Состояние и рисование ─────────────────────────
class State:
    def __init__(self):
        self.lines = deque(maxlen=MAX_LINES * 3)   # (автор, текст, цвет)
        self.hidden = False
        self.status = "ожидание"

    def feed(self, ev):
        kind, data = ev
        if kind == "status":
            self.status = data
            return True
        t = data.get("t")
        if t == "hello":
            for m in data.get("messages", [])[-MAX_LINES:]:
                self._msg(m)
            return True
        if t == "msg":
            self._msg(data.get("m") or {})
            return True
        if t == "hidden":
            self.hidden = bool(data.get("v"))
            return True
        return False   # алерты, зрители, музыка и т. д. — пока только чат

    def _msg(self, m):
        text = " ".join(((p.get("text") or "") if not p.get("image") else (p.get("text") or p.get("alt") or "")).strip()
                        for p in m.get("parts", []) if isinstance(p, dict)).strip()
        text = " ".join(text.split())
        ev = m.get("event") or {}
        if not text and ev:
            text = ev.get("text") or ev.get("title") or ""
        if text:
            self.lines.append((m.get("author") or "·", text, m.get("color") or "#ff944a"))


@functools.lru_cache(maxsize=16)
def load_font(size, bold=False):
    from PIL import ImageFont
    names = (["segoeuib.ttf", "arialbd.ttf", "DejaVuSans-Bold.ttf"] if bold
             else ["segoeui.ttf", "arial.ttf", "DejaVuSans.ttf"])
    for n in names:   # Pillow сам ищет по системным папкам шрифтов
        try:
            return ImageFont.truetype(n, size)
        except OSError:
            continue
    return ImageFont.load_default()


def wrap(draw, text, font, width):
    words, lines, cur = text.split(" "), [], ""
    for w in words:
        trial = (cur + " " + w).strip()
        if draw.textlength(trial, font=font) <= width:
            cur = trial
        else:
            if cur:
                lines.append(cur)
            while draw.textlength(w, font=font) > width and len(w) > 1:   # очень длинное слово — режем
                k = len(w)
                while k > 1 and draw.textlength(w[:k], font=font) > width:
                    k -= 1
                lines.append(w[:k])
                w = w[k:]
            cur = w
    if cur:
        lines.append(cur)
    return lines


# ───────────────────────── Кнопки в окне ─────────────────────────
TB_Y, TB_H = H - 66, 48
BUTTONS = [("clear", 170), ("mode", 300), ("minus", 56), ("plus", 56)]


def button_rects():
    rects, x = [], 20
    for bid, w in BUTTONS:
        rects.append((bid, (x, TB_Y, x + w, TB_Y + TB_H)))
        x += w + 12
    return rects


def button_at(px, py):
    for bid, (x0, y0, x1, y1) in button_rects():
        if x0 <= px <= x1 and y0 <= py <= y1:
            return bid
    return None


# Одна таблица на ВСЕ кнопки — и в постоянном окне, и в панели меню. Обработчик один: VR.press(). Кнопки окна: clear, alert, minus, plus, mode.
BUTTON_ACTION = {
    "clear": "clear",
    "minus": "size_minus", "plus": "size_plus", "size_minus": "size_minus", "size_plus": "size_plus",
    "mode": "mode_cycle",
    "mode_world": "mode_world", "mode_left": "mode_left", "mode_right": "mode_right", "mode_head": "mode_head",
    "toggle": "toggle_window", "recenter": "recenter",
    "tilt_minus": "tilt_minus", "tilt_plus": "tilt_plus", "tilt_reset": "tilt_reset",
    "lock": "lock_toggle", "unlock_btn": "unlock_cycle", "grips": "grips_toggle",
}
DEFAULT_LOCK, DEFAULT_UNLOCK, DEFAULT_GRIPS = True, "a", True      # замок вкл; кнопка разблокировки A; возврат окна двумя хватами вкл
UNLOCK_BUTTONS = ["a", "b", "stick"]                                # порядок переключения кнопкой в панели
UNLOCK_RU = {"a": "A", "b": "B", "stick": "стик"}
TILT_STEP = 5.0          # шаг кнопок «Луч −/+» в градусах
SIZE_STEP = 1.15         # шаг кнопок размера: во сколько раз меняется ширина окна

MODES = ["world", "left", "right", "head"]
MODE_RU = {"world": "комната", "left": "лев. рука", "right": "прав. рука", "head": "голова"}


_BASE = {"key": None, "img": None}     # последняя нарисованная «текстовая» часть окна (без кнопок)


def _hex(c, default=C_AC_HI):
    """'#rrggbb' -> (r, g, b, 255). Ник слишком тёмный для тёмного фона — подсветляем."""
    try:
        c = c.lstrip("#")
        r, g, b = int(c[0:2], 16), int(c[2:4], 16), int(c[4:6], 16)
    except (ValueError, IndexError, AttributeError):
        r, g, b = default
    if 0.299 * r + 0.587 * g + 0.114 * b < 90:
        r, g, b = min(255, r + 90), min(255, g + 90), min(255, b + 90)
    return (r, g, b, 255)


def _render_base(state, ui, head_extra):
    from PIL import Image, ImageDraw
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((0, 0, W - 1, H - 1), RADIUS, fill=C_BG + (232,), outline=C_LINE + (255,), width=2)
    d.rectangle((RADIUS, 0, W - 1 - RADIUS, 4), fill=C_AC + (255,))          # оранжевая полоска сверху, как активная вкладка
    f_name, f_text, f_small = load_font(30, True), load_font(30), load_font(24)

    d.text((28, 18), "ЧАТ", font=f_small, fill=C_AC + (255,))
    d.text((28 + d.textlength("ЧАТ  ", font=f_small), 18), "Live Assist" + head_extra, font=f_small, fill=C_MU + (255,))
    if state.status != "подключено":
        d.text((W - 28, 18), state.status[:34], font=f_small, fill=C_WARN + (255,), anchor="ra")
    d.line((20, 56, W - 20, 56), fill=C_LINE + (255,), width=1)

    top = 66
    # Собираем строки снизу вверх, пока влезает (снизу — панель кнопок).
    bottom, y_items = TB_Y - 14, []
    for author, text, color in reversed(state.lines):
        wrapped = wrap(d, text, f_text, W - 60 - d.textlength(author + ": ", font=f_name)) or [""]
        h = 38 * len(wrapped)
        if bottom - h < top:
            break
        bottom -= h
        y_items.append((bottom, author, wrapped, color))
    if not y_items:
        d.text((28, top + 6), "Сообщений пока нет", font=f_text, fill=C_MU + (255,))
    for y, author, wrapped, color in y_items:
        d.text((28, y), author + ":", font=f_name, fill=_hex(color))
        x0 = 28 + d.textlength(author + ": ", font=f_name)
        for i, ln in enumerate(wrapped):
            d.text((x0 if i == 0 else 28, y + i * 38), ln, font=f_text, fill=C_TX + (255,))

    return img


def render(state, ui):
    """Окно целиком. Текст чата рисуется долго (~20 мс), поэтому, пока чат не менялся (наведение на кнопки), берём прошлый."""
    from PIL import ImageDraw
    head_extra = "   луч %d°" % round(ui.get("tilt", 0)) if (ui.get("tilt_until") or 0) > time.time() else ""
    if ui.get("locked"):
        head_extra += "   замок: зажмите " + str(ui.get("lock_hint") or "")
    key = repr((list(state.lines), state.status, head_extra))
    if _BASE["key"] != key:
        _BASE["img"], _BASE["key"] = _render_base(state, ui, head_extra), key
    img = _BASE["img"].copy()
    d = ImageDraw.Draw(img)
    f_small = load_font(24)
    labels = {"clear": "Очистить", "minus": "−", "plus": "+",
              "mode": "Место: " + MODE_RU.get(ui.get("mode", "world"), "")}
    for bid, rect in button_rects():
        hot = ui.get("hover") == bid
        d.rounded_rectangle(rect, RADIUS, fill=(C_AC if hot else C_PANEL) + (255,), outline=(C_AC_HI if hot else C_LINE) + (255,), width=2)
        cx, cy = (rect[0] + rect[2]) / 2, (rect[1] + rect[3]) / 2
        d.text((cx, cy), labels[bid], font=f_small, fill=(C_ON_AC if hot else C_TX) + (255,), anchor="mm")
    return img


_PANEL = {"key": None, "img": None}

# ——— Кнопки панели (картинка PW×PH, начало координат слева сверху). Крупные: в панель целятся лазером издалека. ———
PB_H, PB_STEP, PB_Y0 = 62, 76, 130
PB_COL = (40, 480)        # левая колонка: x0, x1
PB_COL2 = (520, 960)      # правая колонка
MODE_BTN = {"mode_world": "world", "mode_left": "left", "mode_right": "right", "mode_head": "head"}


def panel_buttons(pstate=None):
    """[(id, подпись, (x0, y0, x1, y1))]. Подписи некоторых кнопок зависят от состояния (pstate); id и места — нет."""
    ps = pstate or {}
    L, R = PB_COL, PB_COL2
    row = lambda i: PB_Y0 + PB_STEP * i
    half = lambda col, k: (col[0] + (k * ((col[1] - col[0]) // 2 + 6)), col[0] + (k * ((col[1] - col[0]) // 2 + 6)) + (col[1] - col[0]) // 2 - 6)
    out = [("clear", "Очистить чат", (L[0], row(0), L[1], row(0) + PB_H)),
           ("toggle", "Показать окно" if ps.get("win_hidden") else "Скрыть окно", (L[0], row(1), L[1], row(1) + PB_H))]
    for k, (bid, lab) in enumerate((("size_minus", "Размер −"), ("size_plus", "Размер +"))):
        x0, x1 = half(L, k)
        out.append((bid, lab, (x0, row(2), x1, row(2) + PB_H)))
    out.append(("recenter", "Вернуть окно перед лицом", (L[0], row(3), L[1], row(3) + PB_H)))
    for k, (bid, lab) in enumerate((("mode_world", "Комната"), ("mode_left", "Лев. рука"))):
        x0, x1 = half(R, k)
        out.append((bid, lab, (x0, row(0), x1, row(0) + PB_H)))
    for k, (bid, lab) in enumerate((("mode_right", "Прав. рука"), ("mode_head", "Голова"))):
        x0, x1 = half(R, k)
        out.append((bid, lab, (x0, row(1), x1, row(1) + PB_H)))
    for k, (bid, lab) in enumerate((("tilt_minus", "Луч −"), ("tilt_plus", "Луч +"))):
        x0, x1 = half(R, k)
        out.append((bid, lab, (x0, row(2), x1, row(2) + PB_H)))
    out.append(("tilt_reset", "Луч: сброс на %d°" % round(DEFAULT_TILT), (R[0], row(3), R[1], row(3) + PB_H)))
    out.append(("grips", "Возврат хватами: " + ("вкл" if ps.get("grips") else "выкл"), (L[0], row(4), L[1], row(4) + PB_H)))
    for k, (bid, lab) in enumerate((("lock", "Замок: " + ("вкл" if ps.get("lock") else "выкл")),
                                    ("unlock_btn", "Кнопка: " + UNLOCK_RU.get(ps.get("unlock") or DEFAULT_UNLOCK, "?")))):
        x0, x1 = half(R, k)
        out.append((bid, lab, (x0, row(4), x1, row(4) + PB_H)))
    return out


def panel_button_at(px, py, pstate=None):
    for bid, _lab, (x0, y0, x1, y1) in panel_buttons(pstate):
        if x0 <= px <= x1 and y0 <= py <= y1:
            return bid
    return None


def mouse_to_px(x, y, y_up=False):
    """Координаты мыши от SteamVR -> пиксель картинки панели (начало слева сверху).
    Проверено в шлеме (версия 4.0 с обратным допущением давала зеркальные кнопки): SteamVR отдаёт Y СВЕРХУ вниз, как у картинки,
    поэтому по умолчанию py = y — хотя в заголовке openvr.h сказано «bottom left of the texture is 0,0».
    y_up=True (запасной флаг --mouse-y-up) — старое допущение: Y снизу вверх, py = PH − y.
    Масштаб мыши (шаг 1) = PW×PH, значит x∈[0,PW], y∈[0,PH]. Значения чуть за краем прижимаем к краю."""
    py = PH - y if y_up else y
    return min(max(float(x), 0.0), float(PW)), min(max(float(py), 0.0), float(PH))


def render_panel(pstate=None):
    """Картинка панели для вкладки в меню SteamVR (PW×PH). Цвета те же, что у окна в render().
    Рисуем заново только если изменилось то, от чего зависит картинка (ключ = всё содержимое pstate)."""
    from PIL import Image, ImageDraw
    pstate = pstate or {}
    key = repr(sorted(pstate.items(), key=lambda kv: kv[0]))
    if _PANEL["key"] == key and _PANEL["img"] is not None:
        return _PANEL["img"].copy()
    img = Image.new("RGBA", (PW, PH), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((0, 0, PW - 1, PH - 1), RADIUS * 2, fill=C_BG + (240,), outline=C_LINE + (255,), width=3)
    d.rectangle((RADIUS * 2, 0, PW - 1 - RADIUS * 2, 6), fill=C_AC + (255,))
    f_big, f_btn, f_small = load_font(40, True), load_font(28), load_font(22)
    d.text((40, 30), "Live Assist · VR", font=f_big, fill=C_AC + (255,))
    d.text((PW - 40, 42), "версия " + VERSION, font=f_small, fill=C_MU + (255,), anchor="ra")
    d.line((40, 100, PW - 40, 100), fill=C_LINE + (255,), width=2)
    hover, pressed, mode = pstate.get("hover"), pstate.get("pressed"), pstate.get("mode")
    for bid, label, rect in panel_buttons(pstate):
        active = MODE_BTN.get(bid) == mode and mode is not None
        if pressed == bid:
            fill, line, tx = C_AC_HI, C_AC_HI, C_ON_AC
        elif hover == bid:
            fill, line, tx = C_AC, C_AC_HI, C_ON_AC
        elif active:
            fill, line, tx = (60, 34, 12), C_AC, C_TX
        else:
            fill, line, tx = C_PANEL, C_LINE, C_TX
        d.rounded_rectangle(rect, RADIUS, fill=fill + (255,), outline=line + (255,), width=3 if active else 2)
        d.text(((rect[0] + rect[2]) / 2, (rect[1] + rect[3]) / 2), label, font=f_btn, fill=tx + (255,), anchor="mm")
    d.text((40, PH - 58), pstate.get("info") or "", font=f_small, fill=C_MU + (255,))
    d.text((40, PH - 30), pstate.get("last") or "наведите лазер и нажмите курок", font=f_small, fill=C_WARN + (255,))
    _PANEL["key"], _PANEL["img"] = key, img
    return img.copy()


def make_icon_png(path, size=ICON_SIZE):
    """Иконка вкладки: иконка приложения (--icon) с оранжевой отметкой «VR». Нет файла или Pillow не открыл — рисуем похожую сами."""
    from PIL import Image, ImageDraw
    im = None
    if ICON_SRC and os.path.isfile(ICON_SRC):
        try:
            im = Image.open(ICON_SRC).convert("RGBA").resize((size, size), Image.LANCZOS)
        except Exception:  # noqa: BLE001
            im = None
    if im is None:
        im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
        d = ImageDraw.Draw(im)
        d.rounded_rectangle((0, 0, size - 1, size - 1), size // 5, fill=(13, 13, 15, 255))
        d.rectangle((size * .22, size * .3, size * .78, size * .64), outline=C_AC + (255,), width=max(3, size // 28))
        d.rectangle((size * .4, size * .72, size * .6, size * .76), fill=C_AC + (255,))
    d = ImageDraw.Draw(im)
    bw, bh = int(size * .42), int(size * .24)
    box = (size - bw - size // 16, size - bh - size // 16, size - size // 16, size - size // 16)
    d.rounded_rectangle(box, size // 24, fill=C_AC + (255,))
    d.text(((box[0] + box[2]) / 2, (box[1] + box[3]) / 2), "VR", font=load_font(int(bh * .72), True), fill=C_ON_AC + (255,), anchor="mm")
    im.save(path)


def unpack_handles(res):
    """Что вернул createDashboardOverlay -> (главный_оверлей, миниатюра). Python-обёртка pyopenvr, по моим сведениям, отдаёт пару
    (main, thumbnail) и при ошибке бросает исключение; на случай другого вида ответа принимаем и (код_ошибки, main, thumbnail)."""
    if isinstance(res, (tuple, list)) and len(res) in (2, 3):
        main_h, thumb_h = res[-2], res[-1]
        if isinstance(main_h, int) and isinstance(thumb_h, int) and main_h and thumb_h:
            return int(main_h), int(thumb_h)
    raise ValueError("createDashboardOverlay вернул неожиданное значение: %r" % (res,))


# ───────────────────────── Матрицы 3×4 (поворот + сдвиг) ─────────────────────────
def m_trans(tx, ty, tz, tilt=0.0):
    a = math.radians(tilt)
    c, s = math.cos(a), math.sin(a)
    return [[1, 0, 0, tx], [0, c, -s, ty], [0, s, c, tz]]    # поворот вокруг оси X + сдвиг


def m_mul(a, b):
    r = [[0.0] * 4 for _ in range(3)]
    for i in range(3):
        for j in range(3):
            r[i][j] = sum(a[i][k] * b[k][j] for k in range(3))
        r[i][3] = sum(a[i][k] * b[k][3] for k in range(3)) + a[i][3]
    return r


def m_inv(a):
    """Обратная матрица для «поворот + сдвиг» (без масштаба)."""
    rt = [[a[j][i] for j in range(3)] for i in range(3)]
    t = [-sum(rt[i][k] * a[k][3] for k in range(3)) for i in range(3)]
    return [rt[0] + [t[0]], rt[1] + [t[1]], rt[2] + [t[2]]]


def m_dir(a, v):
    """Повернуть вектор матрицей (без сдвига)."""
    return [sum(a[i][k] * v[k] for k in range(3)) for i in range(3)]


def m_pos(a):
    return [a[0][3], a[1][3], a[2][3]]


def plane_hit(base, width_m, origin, direction):
    """Куда луч попадает в окно. Считаем сами, а не берём uv у SteamVR (оттуда курсор «уезжал»).

    base — матрица окна в комнате (центр окна, ось Z смотрит на зрителя), width_m — ширина окна в метрах.
    Высота окна = ширина * H / W (картинка не растягивается).
    Возвращает (px, py, расстояние) — пиксель картинки W×H, начало слева сверху, — или None (мимо / луч назад).
    """
    inv = m_inv(base)
    o = [sum(inv[i][k] * origin[k] for k in range(3)) + inv[i][3] for i in range(3)]
    d = m_dir(inv, direction)
    if abs(d[2]) < 1e-6:
        return None
    t = -o[2] / d[2]
    if t <= 0:
        return None
    x, y = o[0] + t * d[0], o[1] + t * d[1]
    height_m = width_m * H / W
    if abs(x) > width_m / 2 or abs(y) > height_m / 2:
        return None
    return (x / width_m + 0.5) * W, (0.5 - y / height_m) * H, t


# Наклон луча вниз от оси контроллера. У SteamVR луч идёт ниже, чем «прямо вперёд» из рукоятки.
DEFAULT_TILT, TILT_MIN, TILT_MAX = 40.0, -20.0, 80.0
TILT_SPEED = 25.0       # градусов в секунду при стике до упора


def step_tilt(tilt, stick, dt):
    """Подстройка наклона стиком: вверх — луч выше, вниз — ниже. Мёртвая зона 0.35, чтобы не менять случайно."""
    if abs(stick) < 0.35:
        return tilt
    return min(TILT_MAX, max(TILT_MIN, tilt - stick * TILT_SPEED * min(dt, 0.1)))


# ───────────────────────── Текстура на видеокарте (OpenGL) ─────────────────────────
class GpuTexture:
    """Картинка окна живёт в текстуре видеокарты (OpenGL); SteamVR берёт её оттуда без файлов и без копирования через диск.
    Нужны: pip install glfw PyOpenGL. Окно glfw невидимое — оно нужно только для контекста OpenGL.
    Всё вызывается из главного потока (контекст OpenGL привязан к потоку, где создан)."""

    def __init__(self, openvr, width, height, flip=True, share=None):
        """share — другой GpuTexture: тогда берём его контекст OpenGL (второе окно glfw не создаём; закрывать надо сначала зависимую)."""
        GL_STEP[0] = "загрузка библиотек glfw / PyOpenGL"
        import glfw
        # Обходим PyOpenGL wrapper для glGenTextures: в некоторых конфигурациях
        # вызов обёртки зависает, тогда как прямой вызов функции OpenGL работает.
        import OpenGL
        OpenGL.ERROR_CHECKING = False
        OpenGL.ERROR_LOGGING = False
        from OpenGL import GL as gl
        self.glfw, self.gl, self.openvr = glfw, gl, openvr
        self.w, self.h, self.flip = width, height, flip
        self.owner = share is None
        if share is not None:
            self.win = share.win
        else:
            GL_STEP[0] = "glfw.init()"
            if not glfw.init():
                raise RuntimeError("glfw.init() не удался")
            glfw.window_hint(glfw.VISIBLE, glfw.FALSE)
            GL_STEP[0] = "glfw.create_window() — создание контекста OpenGL"
            self.win = glfw.create_window(width, height, "LiveAssist VR gl", None, None)
            if not self.win:
                glfw.terminate()
                raise RuntimeError("не удалось создать контекст OpenGL")
        GL_STEP[0] = "make_context_current"
        glfw.make_context_current(self.win)
        # Две текстуры по очереди: заливаем ту, которую SteamVR сейчас НЕ показывает (иначе картинка рвётся / моргает).
        self.texs, self.vr_texs, self.cur = [], [], 0
        for index in range(2):
            GL_STEP[0] = f"glGenTextures, текстура {index + 1}/2"
            # Вызываем glGenTextures напрямую через адрес, предоставленный GLFW,
            # минуя обёртку PyOpenGL, которая зависала в диагностическом запуске.
            proc = glfw.get_proc_address("glGenTextures")
            if not proc:
                raise RuntimeError("GLFW не вернул адрес glGenTextures")
            address = ctypes.cast(proc, ctypes.c_void_p).value
            if not address:
                raise RuntimeError("не удалось преобразовать адрес glGenTextures")
            gl_gen_textures = ctypes.CFUNCTYPE(None, ctypes.c_int, ctypes.POINTER(ctypes.c_uint))(address)
            texture_ids = (ctypes.c_uint * 1)()
            gl_gen_textures(1, texture_ids)
            tex = int(texture_ids[0])
            if tex == 0:
                raise RuntimeError("OpenGL вернул ID текстуры 0")

            GL_STEP[0] = f"glBindTexture, текстура {index + 1}/2"
            gl.glBindTexture(gl.GL_TEXTURE_2D, tex)

            for pname, pvalue, label in (
                (gl.GL_TEXTURE_MIN_FILTER, gl.GL_LINEAR, "MIN_FILTER"),
                (gl.GL_TEXTURE_MAG_FILTER, gl.GL_LINEAR, "MAG_FILTER"),
                (gl.GL_TEXTURE_WRAP_S, gl.GL_CLAMP_TO_EDGE, "WRAP_S"),
                (gl.GL_TEXTURE_WRAP_T, gl.GL_CLAMP_TO_EDGE, "WRAP_T"),
            ):
                GL_STEP[0] = f"glTexParameteri {label}, текстура {index + 1}/2"
                gl.glTexParameteri(gl.GL_TEXTURE_2D, pname, pvalue)

            GL_STEP[0] = f"glTexImage2D {width}x{height}, текстура {index + 1}/2"
            gl.glTexImage2D(gl.GL_TEXTURE_2D, 0, gl.GL_RGBA8, width, height, 0, gl.GL_RGBA, gl.GL_UNSIGNED_BYTE, None)

            vt = openvr.Texture_t()
            vt.handle = int(tex)
            vt.eType = openvr.TextureType_OpenGL
            vt.eColorSpace = openvr.ColorSpace_Auto
            self.texs.append(tex)
            self.vr_texs.append(vt)

    def upload(self, overlay_api, handle, img):
        """Залить картинку в текстуру и сказать SteamVR, что она обновилась."""
        gl = self.gl
        self.glfw.make_context_current(self.win)
        data = (img.transpose(1) if self.flip else img).tobytes()     # 1 = FLIP_TOP_BOTTOM: у OpenGL первая строка — нижняя
        self.cur ^= 1
        gl.glBindTexture(gl.GL_TEXTURE_2D, self.texs[self.cur])
        gl.glPixelStorei(gl.GL_UNPACK_ALIGNMENT, 1)
        gl.glTexSubImage2D(gl.GL_TEXTURE_2D, 0, 0, 0, self.w, self.h, gl.GL_RGBA, gl.GL_UNSIGNED_BYTE, data)
        gl.glFinish()                                                   # дождаться конца заливки, и только потом показывать SteamVR
        overlay_api.setOverlayTexture(handle, self.vr_texs[self.cur])

    def close(self):
        try:
            self.glfw.make_context_current(self.win)
            self.gl.glDeleteTextures(self.texs)
            if self.owner:
                self.glfw.destroy_window(self.win)
                self.glfw.terminate()
        except Exception:  # noqa: BLE001
            pass


# ───────────────────────── VR (SteamVR оверлей) ─────────────────────────
CFG_DIR = os.path.join(os.environ.get("APPDATA") or os.path.expanduser("~"), "LiveAssistVR")
CFG_PATH = os.path.join(CFG_DIR, "config.json")
REL = {"left": (0.0, 0.05, -0.12, -60), "right": (0.0, 0.05, -0.12, -60), "head": (-0.45, -0.25, -1.0, 0)}


def default_cfg():
    return {"mode": "world", "width": 0.6, "world": None, "tilt": DEFAULT_TILT,
            "lock": DEFAULT_LOCK, "unlock": DEFAULT_UNLOCK, "grips": DEFAULT_GRIPS}


def load_cfg():
    cfg = default_cfg()
    try:
        with open(CFG_PATH, encoding="utf-8") as f:
            data = json.load(f)
        if data.get("mode") in MODES:
            cfg["mode"] = data["mode"]
        if isinstance(data.get("width"), (int, float)):
            cfg["width"] = min(2.0, max(0.2, float(data["width"])))
        if isinstance(data.get("tilt"), (int, float)):
            cfg["tilt"] = min(TILT_MAX, max(TILT_MIN, float(data["tilt"])))
        if isinstance(data.get("lock"), bool):
            cfg["lock"] = data["lock"]
        if data.get("unlock") in UNLOCK_BUTTONS:
            cfg["unlock"] = data["unlock"]
        if isinstance(data.get("grips"), bool):
            cfg["grips"] = data["grips"]
        w = data.get("world")
        if isinstance(w, list) and len(w) == 3 and all(isinstance(r, list) and len(r) == 4 for r in w):
            cfg["world"] = [[float(x) for x in r] for r in w]
    except (OSError, ValueError):
        pass
    return cfg


def save_cfg(cfg):
    try:
        os.makedirs(CFG_DIR, exist_ok=True)
        with open(CFG_PATH, "w", encoding="utf-8") as f:
            json.dump(cfg, f)
    except OSError:
        pass


class VR:
    def __init__(self, cfg, flip_v=True, ray_tilt=DEFAULT_TILT, debug=False, raw=False, dbuf=True, gpu=False, gpu_flip=True, dash=False, mouse_y_up=False):
        import openvr   # ставится командой: pip install openvr
        self.openvr = openvr
        print("[запуск] подключаюсь к SteamVR…", flush=True)
        openvr.init(openvr.VRApplication_Overlay)
        print("[запуск] SteamVR ответил, создаю окна…", flush=True)
        self.ov = openvr.VROverlay()
        self.sys = openvr.VRSystem()
        self.cfg, self.flip_v, self.ray_tilt, self.debug = cfg, flip_v, ray_tilt, debug
        self._tick_t = time.time()
        self._tilt_hold = 0.0             # до какого момента стик ещё меняет наклон, даже если луч сошёл с окна
        self._tilt_dirty = False          # наклон менялся, но ещё не записан на диск
        self._tilt_redraw = 0.0           # когда в последний раз перерисовывали подпись с углом
        self.width = cfg["width"]
        self.mode = cfg["mode"]
        self.world_m = cfg["world"]
        print("[запуск] создаю окна SteamVR…", flush=True)
        # Два одинаковых окна: новую картинку грузим в скрытое, потом показываем его и прячем старое.
        # Так при смене картинки нет «пустого» кадра, который был виден как моргание.
        self.hs = [self.ov.createOverlay("foxfire.liveassist.vr", "Live Assist · чат"),
                   self.ov.createOverlay("foxfire.liveassist.vr.b", "Live Assist · чат (B)")]
        print("[запуск] окна созданы", flush=True)
        self.front = 0                    # какое из двух сейчас на виду
        self.h = self.hs[0]
        self.swap_at = None               # когда переключить на свежезагруженное
        self.dbuf = dbuf
        self.dbuf_wanted = dbuf
        self.gpu = None
        self.gpu_flip = gpu_flip
        if gpu:
            print("[запуск] готовлю OpenGL (если зависает здесь — выключите «Видеокарта вместо файлов» в настройках)…", flush=True)
            GL_T[0] = time.time()
            try:
                self.gpu = GpuTexture(openvr, W, H, flip=gpu_flip)
                GL_T[0] = None
                self.dbuf = False            # текстура обновляется на месте, второе окно не нужно
                print("Режим GPU: картинка идёт в SteamVR текстурой OpenGL.")
            except Exception as e:  # noqa: BLE001
                GL_T[0] = None
                print(f"--gpu не получился ({e}). Нужны: pip install glfw PyOpenGL. Работаю без него.")
                self.gpu = None
        for hh in self.hs:
            self.ov.setOverlayWidthInMeters(hh, self.width)
            self.ov.setOverlayAlpha(hh, 1.0)
        # Две картинки по очереди: SteamVR не читает файл, который мы в этот момент пишем (от этого мерцало).
        self.pngs = [os.path.join(tempfile.gettempdir(), f"liveassist_vr_overlay_{i}.png") for i in (0, 1)]
        self.png_i = 0
        self.png = self.pngs[0]
        self.last_img = None
        self.raw = raw                    # пробовать отдавать картинку прямо из памяти (--raw), без файла
        self.cur_png = os.path.join(tempfile.gettempdir(), "liveassist_vr_cursor.png")
        self._make_cursor_png()
        print("[запуск] создаю курсор…", flush=True)
        self.cur = self.ov.createOverlay("foxfire.liveassist.vr.cursor", "Live Assist · курсор")
        self.ov.setOverlayWidthInMeters(self.cur, 0.025)
        self.ov.setOverlaySortOrder(self.cur, 10)
        self.ov.setOverlayFromFile(self.cur, self.cur_png)
        self.cur_visible = False
        self.visible = False
        self.attached = None          # ("world"|"left"|"right"|"head", индекс устройства)
        self.grab = None              # {"hand":…, "rel": матрица}
        self.prev = {}                # прошлые состояния кнопок: для «нажали / отпустили»
        self.hover_px = None
        self.active = False
        self._poses_t = (openvr.TrackedDevicePose_t * openvr.k_unMaxTrackedDeviceCount)()
        self._dbg_t = 0.0
        self._warned_input = False
        self.refresh_at = time.time() + 1.0     # через секунду ещё раз отдать картинку SteamVR (на случай, если первая не прижилась)
        self.both_since, self.recentered = None, False
        if self.world_m is not None and not self.placement_ok(self.world_m):
            print("Сохранённое место окна выглядит неподходящим (слишком далеко от головы или повёрнуто спиной) — "
                  "ставлю окно перед вами заново.")
            self.world_m = None
        self.apply_transform()
        print(f"Окно: режим «{MODE_RU[self.mode]}», ширина {self.width:.2f} м, расстояние до головы: {self.dist_to_head()}")
        # Вкладка в меню SteamVR (Dashboard Overlay). Любой сбой тут не должен ронять постоянное окно.
        self.dash_h = self.dash_thumb = None
        self.dash_gpu = None
        self.dash_img = None
        self.dash_open = False
        self.mouse_y_up = mouse_y_up
        self.dash_dirty = False            # панель надо перерисовать (подсветка изменилась)
        self.dash_hover = self.dash_pressed = None
        self.dash_last = ""                # строка внизу панели: последнее событие мыши
        self.dash_clicks = []              # нажатые кнопки панели (для проверок)
        self.lock_on = bool(cfg.get("lock", DEFAULT_LOCK))
        self.unlock_btn = cfg.get("unlock") if cfg.get("unlock") in UNLOCK_BUTTONS else DEFAULT_UNLOCK
        self.grips_recenter = bool(cfg.get("grips", DEFAULT_GRIPS))
        self.user_hidden = False           # окно скрыто кнопкой «Скрыть окно» (отдельно от «hidden» из LiveAssist)
        self._ctx = None                   # (state, ui, poses) на время разбора событий панели — нужны общему обработчику press()
        self._win_dirty = False            # действие из панели изменило постоянное окно — его надо перерисовать
        self._panel_shown = None           # состояние, с которым панель нарисована в последний раз
        self._panel_t = 0.0
        self._mouse_t = 0.0
        self._mouse_n, self._mouse_max = 0, (0.0, 0.0)
        self._scale_warned = self._coord_told = False
        self.dash_png = os.path.join(tempfile.gettempdir(), "liveassist_vr_dash.png")
        self.icon_png = os.path.join(tempfile.gettempdir(), "liveassist_vr_icon.png")
        if dash:
            self._make_dashboard()

    # ——— служебное ———
    def _make_cursor_png(self):
        from PIL import Image, ImageDraw
        im = Image.new("RGBA", (64, 64), (0, 0, 0, 0))
        d = ImageDraw.Draw(im)
        d.ellipse((4, 4, 59, 59), fill=(255, 255, 255, 235), outline=(90, 95, 230, 255), width=8)
        im.save(self.cur_png)

    @staticmethod
    def to_hmd(a):
        import openvr
        m = openvr.HmdMatrix34_t()
        for i in range(3):
            for j in range(4):
                m.m[i][j] = a[i][j]
        return m

    @staticmethod
    def from_hmd(m):
        return [[float(m.m[i][j]) for j in range(4)] for i in range(3)]

    def poses(self):
        o = self.openvr
        res = self.sys.getDeviceToAbsoluteTrackingPose(o.TrackingUniverseStanding, 0, self._poses_t)
        return res if res is not None else self._poses_t

    def hand_index(self, name):
        o = self.openvr
        role = o.TrackedControllerRole_LeftHand if name == "left" else o.TrackedControllerRole_RightHand
        idx = self.sys.getTrackedDeviceIndexForControllerRole(role)
        return None if idx == o.k_unTrackedDeviceIndexInvalid else idx

    def ctrl_state(self, idx):
        try:
            r = self.sys.getControllerState(idx)
        except Exception:  # noqa: BLE001
            return None
        if isinstance(r, tuple):
            return r[1] if r[0] else None
        return r

    # ——— положение окна ———
    def _default_world(self):
        try:
            p = self.poses()[self.openvr.k_unTrackedDeviceIndex_Hmd]
            if p.bPoseIsValid:
                return m_mul(self.from_hmd(p.mDeviceToAbsoluteTracking), m_trans(-0.3, -0.2, -0.9))
        except Exception:  # noqa: BLE001
            pass
        return m_trans(-0.3, 1.0, -0.9)

    def apply_transform(self):
        o = self.openvr
        mode, idx = self.mode, None
        if mode in ("left", "right"):
            idx = self.hand_index(mode)
            if idx is None:
                mode = "head"      # контроллера нет — временно у головы
        if mode == "world":
            if self.world_m is None:
                self.world_m = self._default_world()
            for hh in self.hs:
                self.ov.setOverlayTransformAbsolute(hh, o.TrackingUniverseStanding, self.to_hmd(self.world_m))
        else:
            dev = o.k_unTrackedDeviceIndex_Hmd if mode == "head" else idx
            for hh in self.hs:
                self.ov.setOverlayTransformTrackedDeviceRelative(hh, dev, self.to_hmd(m_trans(*REL[mode])))
        self.attached = (mode, idx)

    def hmd_matrix(self):
        try:
            p = self.poses()[self.openvr.k_unTrackedDeviceIndex_Hmd]
            return self.from_hmd(p.mDeviceToAbsoluteTracking) if p.bPoseIsValid else None
        except Exception:  # noqa: BLE001
            return None

    def placement_ok(self, m):
        """Окно в комнате должно быть в 0.25–5 м от головы и смотреть на неё лицом. Нет данных о голове — верим."""
        hmd = self.hmd_matrix()
        if hmd is None:
            return True
        to_head = [hmd[i][3] - m[i][3] for i in range(3)]
        dist = math.sqrt(sum(c * c for c in to_head))
        if not (0.25 <= dist <= 5.0) or any(c != c for r in m for c in r):
            return False
        normal = m_dir(m, (0.0, 0.0, 1.0))
        return sum(normal[i] * to_head[i] for i in range(3)) / dist > 0.0

    def dist_to_head(self):
        hmd = self.hmd_matrix()
        if hmd is None:
            return "неизвестно (шлем не отслеживается)"
        try:
            m = self.current_abs(self.poses())
            return "%.2f м" % math.sqrt(sum((hmd[i][3] - m[i][3]) ** 2 for i in range(3)))
        except Exception:  # noqa: BLE001
            return "неизвестно"

    def recenter(self, poses):
        """Поставить окно в комнате перед лицом (если окно потерялось)."""
        self.grab = None
        self.mode, self.world_m = "world", self._default_world()
        self.apply_transform()
        self.persist()
        print("Окно возвращено перед вами (оба хвата).")
        for name in ("left", "right"):
            idx = self.hand_index(name)
            if idx is not None:
                try:
                    self.sys.triggerHapticPulse(idx, 0, 3000)
                except Exception:  # noqa: BLE001
                    pass

    def maintain(self):
        """Контроллер включили или переподключили — перепривязать окно."""
        if self.mode in ("left", "right"):
            now = self.hand_index(self.mode)
            if (self.attached[0] == "head" and now is not None) or (self.attached[0] == self.mode and now != self.attached[1]):
                self.apply_transform()

    def current_abs(self, poses):
        mode, idx = self.attached
        if mode == "world" and self.world_m is not None:
            return self.world_m
        dev = self.openvr.k_unTrackedDeviceIndex_Hmd if mode == "head" else idx
        if dev is not None and poses[dev].bPoseIsValid:
            return m_mul(self.from_hmd(poses[dev].mDeviceToAbsoluteTracking), m_trans(*REL[mode]))
        return self.world_m or self._default_world()

    def set_mode(self, new, poses):
        if new == "world":
            self.world_m = self.current_abs(poses)      # окно остаётся там, где висело
        self.mode = new
        self.apply_transform()
        self.persist()

    def persist(self):
        self.cfg.update(mode=self.mode, width=round(self.width, 3), world=self.world_m, tilt=round(self.ray_tilt, 1),
                        lock=self.lock_on, unlock=self.unlock_btn, grips=self.grips_recenter)
        save_cfg(self.cfg)

    def set_width(self, w):
        self.width = min(2.0, max(0.2, w))
        for hh in self.hs:
            self.ov.setOverlayWidthInMeters(hh, self.width)

    def hand_unlocked(self, st):
        """Руке можно пользоваться окном? Замок выключен — да; кнопок руки не видно (st=None) — тоже да (запереть нечем);
        иначе — только пока этой рукой зажата выбранная кнопка (A / B / нажатие стика)."""
        if not self.lock_on or st is None:
            return True
        o = self.openvr
        bit = {"a": getattr(o, "k_EButton_A", 7), "b": getattr(o, "k_EButton_ApplicationMenu", 1),
               "stick": getattr(o, "k_EButton_SteamVR_Touchpad", 32)}[self.unlock_btn]
        return bool(st.ulButtonPressed & (1 << bit))

    def set_tilt(self, value, ui):
        """Наклон луча кнопками (в пределах TILT_MIN…TILT_MAX), с записью в config.json и подписью «луч N°» в окне."""
        self.ray_tilt = min(TILT_MAX, max(TILT_MIN, float(value)))
        ui["tilt"], ui["tilt_until"] = self.ray_tilt, time.time() + 2.5
        self.persist()
        print(f"Наклон луча: {self.ray_tilt:.0f}° (запомнил).")

    # ——— лазер ———
    def hit(self, origin, direction):
        o = self.openvr
        p = o.VROverlayIntersectionParams_t()
        for vec, src in ((p.vSource, origin), (p.vDirection, direction)):
            for i in range(3):
                vec.v[i] = src[i]
        p.eOrigin = o.TrackingUniverseStanding
        try:
            r = self.ov.computeOverlayIntersection(self.h, p)
        except Exception:  # noqa: BLE001
            return None
        ok, res = (r[0], r[1]) if isinstance(r, tuple) else (True, r)
        if not ok or res.fDistance <= 0:
            return None
        return float(res.vUVs.v[0]), float(res.vUVs.v[1]), float(res.fDistance)

    def tick(self, state, ui):
        """Один шаг управления. Возвращает True, если картинку надо перерисовать."""
        o = self.openvr
        dirty = False
        poses = self.poses()
        self.maintain()
        self.swap_if_ready()
        dirty |= self.dash_poll(state, ui, poses)
        self._panel_follow()
        now = time.time()
        dt, self._tick_t = now - self._tick_t, now
        base = self.current_abs(poses)
        if ui.get("tilt_until") and now > ui["tilt_until"]:      # подпись «луч N°» пора убрать
            ui["tilt_until"] = None
            dirty = True
        hands = {}
        for name in ("left", "right"):
            idx = self.hand_index(name)
            if idx is None or not poses[idx].bPoseIsValid:
                continue
            m = self.from_hmd(poses[idx].mDeviceToAbsoluteTracking)
            a = math.radians(self.ray_tilt)
            direction = m_dir(m, (0.0, -math.sin(a), -math.cos(a)))
            origin = m_pos(m)
            st = self.ctrl_state(idx)
            trig = grip = False
            stick = 0.0
            if st is not None:
                trig = bool(st.ulButtonPressed & (1 << o.k_EButton_SteamVR_Trigger))
                grip = bool(st.ulButtonPressed & (1 << o.k_EButton_Grip))
                ys = [st.rAxis[0].y, st.rAxis[3].y]
                stick = max(ys, key=abs)
            unlocked = self.hand_unlocked(st)
            hit = None
            if self.visible and not self.grab and unlocked:
                hit = plane_hit(base, self.width, origin, direction)
                if hit and not self.flip_v:
                    hit = (hit[0], H - hit[1], hit[2])
            # Наклон луча стиком (без хвата: с хватом стик меняет размер окна). ТОЛЬКО когда луч направлен на окно
            # (или секунду после того, как наклон начали менять и луч сошёл с окна): иначе стик — это ходьба в игре.
            if st is not None and not grip and not self.grab and abs(stick) >= 0.35 and (hit is not None or now < self._tilt_hold):
                new = step_tilt(self.ray_tilt, stick, dt)
                if new != self.ray_tilt:
                    self._tilt_hold = now + 1.0
                    self.ray_tilt, self._tilt_dirty = new, True
                    ui["tilt"], ui["tilt_until"] = self.ray_tilt, now + 2.5
                    if now - self._tilt_redraw > 0.25:       # подпись «луч N°» обновляем не чаще 4 раз в секунду
                        self._tilt_redraw, dirty = now, True
            elif self._tilt_dirty and abs(stick) < 0.35:
                self._tilt_dirty = False
                self.persist()
                print(f"Наклон луча: {self.ray_tilt:.0f}° (запомнил).")
                dirty = True
            hands[name] = dict(idx=idx, m=m, origin=origin, dir=direction, trig=trig, grip=grip, stick=stick,
                               hit=hit, has_state=st is not None, unlocked=unlocked,
                               buttons=int(st.ulButtonPressed) if st is not None else None)

        if self.refresh_at and time.time() > self.refresh_at and self.visible:
            if self.last_img is not None:
                self.upload(self.last_img)
            self.refresh_at = None

        # ——— оба хвата удерживать секунду: вернуть окно перед лицом (даже если оно не видно) ———
        if self.grips_recenter and len(hands) == 2 and all(h["grip"] for h in hands.values()):
            if self.both_since is None:
                self.both_since = time.time()
            elif time.time() - self.both_since >= 1.0 and not self.recentered:
                self.recentered = True
                self.recenter(poses)
                self._remember(hands)
                return True
        else:
            self.both_since, self.recentered = None, False

        # ——— перенос окна хватом ———
        if self.grab:
            hd = hands.get(self.grab["hand"])
            if hd is None or not hd["grip"]:
                self.grab = None
                self.persist()
            else:
                self.world_m = m_mul(hd["m"], self.grab["rel"])
                for hh in self.hs:
                    self.ov.setOverlayTransformAbsolute(hh, o.TrackingUniverseStanding, self.to_hmd(self.world_m))
                if abs(hd["stick"]) > 0.15:      # стик вверх — больше, вниз — меньше
                    self.set_width(self.width * (1 + 0.02 * hd["stick"]))
                self._cursor(None, poses)
                self.active = True
                return False

        best = None
        for name, hd in hands.items():
            if hd["hit"] and (best is None or hd["hit"][2] < best[1]["hit"][2]):
                best = (name, hd)

        hover = None
        if best:
            name, hd = best
            px, py, dist = hd["hit"]
            self.hover_px = (px, py)
            hover = button_at(px, py)
            prev_trig = self.prev.get((name, "trig"), False)
            prev_grip = self.prev.get((name, "grip"), False)
            if hd["grip"] and not prev_grip:                      # схватили окно
                abs_m = self.current_abs(poses)
                self.mode, self.world_m = "world", abs_m
                self.apply_transform()
                self.grab = {"hand": name, "rel": m_mul(m_inv(hd["m"]), abs_m)}
                self.hover_px = None
                dirty |= ui.get("hover") is not None
                ui["hover"], ui["mode"] = None, "world"
                self._cursor(None, poses)
                self._remember(hands)
                return True
            if hd["trig"] and not prev_trig and hover:             # нажали кнопку
                dirty |= self.press(hover, state, ui, poses)
                try:
                    self.sys.triggerHapticPulse(hd["idx"], 0, 1500)
                except Exception:  # noqa: BLE001
                    pass
            self._cursor((hd["origin"], hd["dir"], dist), poses)
        else:
            self._cursor(None, poses)
        if ui.get("hover") != hover:
            ui["hover"] = hover
            dirty = True
        locked = bool(self.lock_on and hands and not any(hd["unlocked"] for hd in hands.values()))
        if ui.get("locked") != locked or ui.get("lock_hint") != UNLOCK_RU[self.unlock_btn]:
            ui["locked"], ui["lock_hint"] = locked, UNLOCK_RU[self.unlock_btn]
            dirty = True
        ui["mode"] = self.mode if self.mode == self.attached[0] or self.mode in ("left", "right") else self.attached[0]
        self.active = best is not None
        self._remember(hands)
        self._debug(hands, best, poses, state)
        return dirty

    def _remember(self, hands):
        self.prev = {}
        for name, hd in hands.items():
            self.prev[(name, "trig")], self.prev[(name, "grip")] = hd["trig"], hd["grip"]

    def press(self, bid, state, ui, poses):
        """ЕДИНЫЙ обработчик кнопок: его вызывают и кнопки в постоянном окне (курок), и кнопки в панели меню SteamVR (клик).
        bid — любой id из BUTTON_ACTION. Возвращает True, если постоянное окно надо перерисовать."""
        act = BUTTON_ACTION.get(bid)
        if act == "clear":
            state.lines.clear()
        elif act == "size_minus":
            self.set_width(self.width / SIZE_STEP)
            self.persist()
        elif act == "size_plus":
            self.set_width(self.width * SIZE_STEP)
            self.persist()
        elif act == "mode_cycle":
            self.set_mode(MODES[(MODES.index(self.mode) + 1) % len(MODES)], poses)
            ui["mode"] = self.mode
        elif act in ("mode_world", "mode_left", "mode_right", "mode_head"):
            self.set_mode(act[5:], poses)
            ui["mode"] = self.mode
        elif act == "toggle_window":
            self.user_hidden = not self.user_hidden
            print("Постоянное окно " + ("скрыто." if self.user_hidden else "показано."))
        elif act == "recenter":
            self.user_hidden = False         # вернуть окно — значит и показать его
            self.recenter(poses)
            ui["mode"] = self.mode
        elif act == "tilt_minus":
            self.set_tilt(self.ray_tilt - TILT_STEP, ui)
        elif act == "tilt_plus":
            self.set_tilt(self.ray_tilt + TILT_STEP, ui)
        elif act == "tilt_reset":
            self.set_tilt(DEFAULT_TILT, ui)
        elif act == "lock_toggle":
            self.lock_on = not self.lock_on
            self.persist()
            print("Замок интерфейса " + (f"включён: окно работает, пока зажата кнопка {UNLOCK_RU[self.unlock_btn]}." if self.lock_on else "выключен: окно реагирует всегда."))
        elif act == "unlock_cycle":
            self.unlock_btn = UNLOCK_BUTTONS[(UNLOCK_BUTTONS.index(self.unlock_btn) + 1) % len(UNLOCK_BUTTONS)]
            self.persist()
            print(f"Кнопка разблокировки: {UNLOCK_RU[self.unlock_btn]}.")
        elif act == "grips_toggle":
            self.grips_recenter = not self.grips_recenter
            self.both_since, self.recentered = None, False
            self.persist()
            print("Возврат окна двумя хватами " + ("включён." if self.grips_recenter else "выключен."))
        else:
            print(f"Кнопка «{bid}» неизвестна — ничего не делаю.")
        return True

    def _cursor(self, hit, poses):
        """Точка-курсор — отдельный крошечный оверлей в месте, куда указывает контроллер."""
        o = self.openvr
        if hit is None:
            if self.cur_visible:
                self.ov.hideOverlay(self.cur)
                self.cur_visible = False
            return
        origin, direction, dist = hit
        pt = [origin[i] + direction[i] * dist for i in range(3)]
        base = self.current_abs(poses)
        normal = m_dir(base, (0.0, 0.0, 1.0))
        m = [base[0][:3] + [pt[0] + normal[0] * 0.003],
             base[1][:3] + [pt[1] + normal[1] * 0.003],
             base[2][:3] + [pt[2] + normal[2] * 0.003]]
        self.ov.setOverlayTransformAbsolute(self.cur, o.TrackingUniverseStanding, self.to_hmd(m))
        if not self.cur_visible:
            self.ov.showOverlay(self.cur)
            self.cur_visible = True

    def _debug(self, hands, best, poses, state):
        if not self.debug or time.time() - self._dbg_t < 1.0:
            return
        self._dbg_t = time.time()
        print(f"[отладка] окно: режим={self.mode} ширина={self.width:.2f} м показано={self.visible} "
              f"скрыто_из_LiveAssist={state.hidden} расстояние_до_головы={self.dist_to_head()}")
        if not hands:
            print("[отладка] контроллеры не найдены или не отслеживаются")
            return
        for name, hd in hands.items():
            sv = self.hit(hd["origin"], hd["dir"]) if self.visible else None
            print(f"[отладка] {name}: кнопки={'да' if hd['has_state'] else 'НЕТ'} курок={hd['trig']} хват={hd['grip']} "
                  f"стик={hd['stick']:.2f} замок={'открыт' if hd['unlocked'] else 'закрыт'} маска_кнопок={hd['buttons']} наклон={self.ray_tilt:.0f}° "
                  f"луч={'попал в пиксель %.0f,%.0f' % hd['hit'][:2] if hd['hit'] else 'мимо'} "
                  f"(для сравнения SteamVR: {'uv=%.2f,%.2f' % sv[:2] if sv else 'мимо'})")
        if not self._warned_input and all(not hd["has_state"] for hd in hands.values()):
            self._warned_input = True
            print("[отладка] SteamVR не отдаёт кнопки контроллеров (часто так, пока фокус у игры). "
                  "Скажите мне — это решается следующим шагом (система действий SteamVR Input).")

    # ——— вкладка в меню SteamVR ———
    def _make_dashboard(self):
        """CreateDashboardOverlay -> пара (панель, миниатюра). Ввод — мышь, масштаб мыши = размер картинки в пикселях."""
        o = self.openvr
        try:
            res = self.ov.createDashboardOverlay(DASH_KEY, DASH_NAME)
            print(f"[вкладка] createDashboardOverlay вернул: {res!r}")
            self.dash_h, self.dash_thumb = unpack_handles(res)
        except Exception as e:  # noqa: BLE001
            self.dash_h = self.dash_thumb = None
            print(f"Вкладку в меню SteamVR создать не удалось ({e}). Постоянное окно работает как раньше.")
            return
        try:
            self.ov.setOverlayWidthInMeters(self.dash_h, DASH_WIDTH_M)
            self.ov.setOverlayInputMethod(self.dash_h, o.VROverlayInputMethod_Mouse)
            scale = o.HmdVector2_t()
            scale.v[0], scale.v[1] = float(PW), float(PH)
            self.ov.setOverlayMouseScale(self.dash_h, scale)
        except Exception as e:  # noqa: BLE001
            print(f"[вкладка] ввод мышью настроить не удалось ({e}) — картинка будет, а нажатия (шаг 2) могут не прийти.")
        self._set_icon()
        if self.gpu:
            try:
                self.dash_gpu = GpuTexture(o, PW, PH, flip=self.gpu_flip, share=self.gpu)
            except Exception as e:  # noqa: BLE001
                print(f"[вкладка] текстура GPU для панели не создалась ({e}) — панель пойдёт через файл.")
                self.dash_gpu = None
        self.dash_upload(render_panel(self.panel_state()))
        print(f"Вкладка «{DASH_NAME}» создана в меню SteamVR (панель {PW}×{PH}, ширина {DASH_WIDTH_M} м).")

    def _set_icon(self):
        try:
            make_icon_png(self.icon_png)
            self.ov.setOverlayFromFile(self.dash_thumb, self.icon_png)
        except Exception as e:  # noqa: BLE001
            print(f"[вкладка] иконку поставить не удалось ({e}) — вкладка будет без картинки.")

    def dash_upload(self, img):
        """Отдать картинку панели SteamVR: текстурой GPU, а если не вышло — через файл. Не падает."""
        if self.dash_h is None:
            return
        self.dash_img = img
        if self.dash_gpu:
            try:
                self.dash_gpu.upload(self.ov, self.dash_h, img)
                return
            except Exception as e:  # noqa: BLE001
                print(f"[вкладка] GPU для панели не сработал ({e}) — панель идёт через файл.")
                try:
                    self.dash_gpu.close()
                except Exception:  # noqa: BLE001
                    pass
                self.dash_gpu = None
        try:
            img.save(self.dash_png)
            self.ov.setOverlayFromFile(self.dash_h, self.dash_png)
        except Exception as e:  # noqa: BLE001
            print(f"[вкладка] картинку панели отдать не удалось ({e}).")

    def panel_state(self):
        """Всё, от чего зависит картинка панели (для кэша рисования)."""
        st = self._ctx[0] if self._ctx else getattr(self, "_state", None)
        hidden_la = bool(st is not None and st.hidden)
        info = "наклон луча %d°   ширина окна %.2f м   место: %s" % (round(self.ray_tilt), self.width, MODE_RU.get(self.mode, ""))
        if self.user_hidden or hidden_la:
            info += "   окно скрыто" + (" LiveAssist" if hidden_la and not self.user_hidden else "")
        return {"hover": self.dash_hover, "pressed": self.dash_pressed, "mode": self.mode,
                "win_hidden": self.user_hidden, "lock": self.lock_on, "unlock": self.unlock_btn,
                "grips": self.grips_recenter, "info": info, "last": self.dash_last}

    def _panel_follow(self):
        """Панель открыта, а значения (наклон, ширина, место) изменились не из неё — стиком, хватом — обновить надписи (не чаще 4 раз в секунду)."""
        if self.dash_h is None or not self.dash_open or self.dash_dirty:
            return
        now = time.time()
        if now - self._panel_t > 0.25 and self.panel_state() != self._panel_shown:
            self._panel_t = now
            self.dash_dirty = True

    def dash_redraw(self):
        """Перерисовать панель и отдать SteamVR (только если что-то изменилось)."""
        self.dash_dirty = False
        self._panel_shown = self.panel_state()
        self.dash_upload(render_panel(self._panel_shown))

    def _mouse_reset(self, why):
        if self.dash_hover or self.dash_pressed:
            print(f"[вкладка] {why}: подсветку сняли.")
        if self.dash_hover or self.dash_pressed:
            self.dash_hover = self.dash_pressed = None
            self.dash_dirty = True

    def _on_mouse(self, kind, x, y, button):
        """Одно событие мыши от SteamVR -> пиксель панели -> кнопка. kind: move / down / up."""
        o = self.openvr
        self._mouse_n += 1
        self._mouse_max = (max(self._mouse_max[0], x), max(self._mouse_max[1], y))
        if not self._coord_told:
            self._coord_told = True
            if self.mouse_y_up:
                print(f"[вкладка] координаты мыши: масштаб {PW}×{PH}, начало СНИЗУ слева (режим --mouse-y-up): пиксель = (x, {PH} − y).")
            else:
                print(f"[вкладка] координаты мыши: масштаб {PW}×{PH}, начало СВЕРХУ слева (проверено в шлеме): пиксель = (x, y).")
        if not self._scale_warned:
            if x > PW * 1.05 or y > PH * 1.05:
                self._scale_warned = True
                print(f"[вкладка] ВНИМАНИЕ: x={x:.1f}, y={y:.1f} больше размера панели {PW}×{PH} — масштаб мыши, похоже, не применился.")
            elif self._mouse_n >= 15 and self._mouse_max[0] <= 1.0 and self._mouse_max[1] <= 1.0:
                self._scale_warned = True
                print("[вкладка] ВНИМАНИЕ: за 15 событий x и y ни разу не вышли за 1.0 — похоже, SteamVR отдаёт 0…1, а масштаб не применился.")
        px, py = mouse_to_px(x, y, self.mouse_y_up)
        bid = panel_button_at(px, py, self.panel_state())
        now = time.time()
        if kind == "move":
            if bid != self.dash_hover:
                self.dash_hover = bid
                self.dash_dirty = True
                print(f"[вкладка] наведение: сырой ({x:.0f}, {y:.0f}) → пиксель ({px:.0f}, {py:.0f}) → кнопка: {bid or 'нет'}")
                self._mouse_t = now
            elif now - self._mouse_t > 0.7:
                self._mouse_t = now
                print(f"[вкладка] наведение: сырой ({x:.0f}, {y:.0f}) → пиксель ({px:.0f}, {py:.0f}) → кнопка: {bid or 'нет'}")
            return
        left = getattr(o, "VRMouseButton_Left", 1)
        if button != left:
            print(f"[вкладка] {'нажатие' if kind == 'down' else 'отпускание'} не левой кнопкой (button={button}) — пропускаю.")
            return
        if kind == "down":
            print(f"[вкладка] нажатие: сырой ({x:.0f}, {y:.0f}) → пиксель ({px:.0f}, {py:.0f}) → кнопка: {bid or 'нет'}")
            self.dash_hover = bid
            self.dash_pressed = bid
            self.dash_dirty = True
        else:
            was = self.dash_pressed
            print(f"[вкладка] отпускание: сырой ({x:.0f}, {y:.0f}) → пиксель ({px:.0f}, {py:.0f}) → кнопка: {bid or 'нет'}")
            self.dash_pressed = None
            self.dash_hover = bid
            self.dash_dirty = True
            if was and was == bid:       # нажали и отпустили на той же кнопке = клик
                self.dash_click(bid)

    def dash_click(self, bid):
        """Клик по кнопке панели -> тот же обработчик press(), что и у кнопок в окне."""
        self.dash_clicks.append(bid)
        label = dict((b, l) for b, l, _ in panel_buttons(self.panel_state())).get(bid, bid)
        ctx = self._ctx
        if not ctx or ctx[0] is None or ctx[1] is None:
            print(f"[вкладка] клик по «{bid}», но состояния программы нет — действие не выполнено.")
            self.dash_last = f"клик: {label} (действие не выполнено)"
        else:
            state, ui, poses = ctx
            try:
                if poses is None:
                    poses = self.poses()
                if self.press(bid, state, ui, poses):
                    self._win_dirty = True
                self.dash_last = f"нажато: {label}"
                print(f"[вкладка] кнопка «{bid}» нажата.")
            except Exception as e:  # noqa: BLE001
                self.dash_last = f"ошибка: {label}"
                print(f"[вкладка] кнопка «{bid}»: действие не выполнилось ({e}).")
        self.dash_dirty = True

    def dash_poll(self, state=None, ui=None, poses=None):
        """События панели (PollNextOverlayEvent на её оверлее): показ/скрытие, фокус, мышь, клики.
        Возвращает True, только если клик изменил постоянное окно (его надо перерисовать). Саму панель перерисовывает dash_redraw (по dash_dirty)."""
        if self.dash_h is None:
            return False
        if state is not None:
            self._state = state
        self._ctx = (state, ui, poses) if state is not None else None
        self._win_dirty = False
        o = self.openvr
        g = lambda n: getattr(o, n, None)
        shown, hidden = g("VREvent_OverlayShown"), g("VREvent_OverlayHidden")
        mv, dn, up = g("VREvent_MouseMove"), g("VREvent_MouseButtonDown"), g("VREvent_MouseButtonUp")
        fin, fout = g("VREvent_FocusEnter"), g("VREvent_FocusLeave")
        for handle in (self.dash_h, self.dash_thumb):
            ev = o.VREvent_t()
            for _ in range(256):                      # не больше 256 событий за раз: зависнуть тут нельзя
                try:
                    r = self.ov.pollNextOverlayEvent(handle, ev)
                except Exception as e:  # noqa: BLE001
                    print(f"[вкладка] pollNextOverlayEvent не сработал ({e}) — события панели отключены.")
                    self.dash_h = None
                    self._ctx = None
                    return False
                if not (r[0] if isinstance(r, tuple) else r):
                    break
                et = ev.eventType
                if handle == self.dash_h:
                    if et == shown:
                        self.dash_open = True
                        print("[вкладка] панель открыта.")
                        self.dash_dirty = True
                    elif et == hidden:
                        self.dash_open = False
                        print("[вкладка] панель закрыта.")
                        self._mouse_reset("панель закрыта")
                    elif et in (mv, dn, up) and et is not None:
                        try:
                            m = ev.data.mouse
                            self._on_mouse("move" if et == mv else "down" if et == dn else "up", float(m.x), float(m.y), int(m.button))
                        except Exception as e:  # noqa: BLE001
                            print(f"[вкладка] не разобрал событие мыши ({e}).")
                    elif et == fout and et is not None:
                        self._mouse_reset("лазер ушёл с панели (FocusLeave)")
                    elif et == fin and et is not None:
                        print("[вкладка] лазер на панели (FocusEnter).")
                elif et == shown:
                    self._set_icon()
        self._ctx = None
        return self._win_dirty

    def _drop_gpu(self):
        """Выключить GPU-режим целиком (сначала панель, потом общий контекст) — после сбоя, без падения."""
        for name in ("dash_gpu", "gpu"):
            g = getattr(self, name, None)
            if g:
                try:
                    g.close()
                except Exception:  # noqa: BLE001
                    pass
            setattr(self, name, None)

    # ——— показ ———
    def _load(self, i, img):
        """Загрузить картинку в i-е окно (GPU при --gpu, из памяти при --raw, иначе через файл — у каждого окна свой файл)."""
        if self.gpu:
            try:
                self.gpu.upload(self.ov, self.hs[i], img)
                return
            except Exception as e:  # noqa: BLE001
                print(f"--gpu не сработал ({e}) — возвращаюсь к прежнему способу.")
                self._drop_gpu()
                self.dbuf = self.dbuf_wanted
                if self.dash_img is not None:
                    self.dash_upload(self.dash_img)      # панель теперь тоже через файл
        if self.raw:
            try:
                import ctypes
                data = img.tobytes()                                   # RGBA, 4 байта на пиксель
                buf = (ctypes.c_char * len(data)).from_buffer_copy(data)
                self.ov.setOverlayRaw(self.hs[i], buf, img.width, img.height, 4)
                return
            except Exception as e:  # noqa: BLE001
                print(f"--raw не сработал ({e}) — возвращаюсь к файлам.")
                self.raw = False
        self.png = self.pngs[i]
        img.save(self.png)
        self.ov.setOverlayFromFile(self.hs[i], self.png)

    def upload(self, img):
        """Отдать SteamVR новую картинку окна."""
        self.last_img = img
        if not self.visible or not self.dbuf:
            self._load(self.front, img)          # окно не на виду (или двойной буфер выключен) — грузим прямо в него
            return
        self._load(1 - self.front, img)          # на виду — сначала в скрытое, переключим чуть позже
        self.swap_at = time.time() + SWAP_DELAY

    def swap_if_ready(self):
        """Скрытое окно загрузилось — показать его и спрятать старое (в одном шаге, без провала)."""
        if self.swap_at is None or time.time() < self.swap_at:
            return
        self.swap_at = None
        if not self.visible:
            return
        new = 1 - self.front
        self.ov.setOverlaySortOrder(self.hs[new], 1)
        self.ov.setOverlaySortOrder(self.hs[self.front], 0)
        self.ov.showOverlay(self.hs[new])
        self.ov.hideOverlay(self.hs[self.front])
        self.front = new
        self.h = self.hs[new]

    def update(self, img, hidden):
        hidden = hidden or self.user_hidden          # скрыто LiveAssist'ом или кнопкой «Скрыть окно»
        if hidden and self.visible:
            self.swap_at = None
            for hh in self.hs:
                self.ov.hideOverlay(hh)
            self.visible = False
            self._cursor(None, None)
            self._load(self.front, img)
        elif not hidden and not self.visible:
            self._load(self.front, img)
            self.ov.showOverlay(self.h)
            self.visible = True
            self.refresh_at = time.time() + 1.0
        else:
            self.upload(img)

    def steamvr_quit(self):
        o = self.openvr
        ev = o.VREvent_t()
        while self.sys.pollNextEvent(ev):
            if ev.eventType == o.VREvent_Quit:
                return True
        return False

    def shutdown(self):
        try:
            self.persist()
            self.ov.destroyOverlay(self.cur)
            for hh in self.hs:
                self.ov.destroyOverlay(hh)
            for hh in (self.dash_h, self.dash_thumb):
                if hh is not None:
                    try:
                        self.ov.destroyOverlay(hh)
                    except Exception:  # noqa: BLE001
                        pass
            if self.dash_gpu:
                self.dash_gpu.close()
            if self.gpu:
                self.gpu.close()
        finally:
            self.openvr.shutdown()


# ───────────────────────── OSC для VRChat ─────────────────────────
# ───────────────────────── Корректное закрытие ─────────────────────────
STOP, DONE = threading.Event(), threading.Event()
GL_STEP = [""]     # на каком шаге OpenGL сейчас (для сообщения о зависании)
GL_T = [None]      # когда началась подготовка OpenGL (None — не идёт); по ней сторож замечает зависание драйвера
GL_LIMIT = 10      # секунд на подготовку OpenGL, дальше — выход с кодом 3 (программа попробует ещё раз)


def init_watchdog(ready, seconds=25):
    """Подключение к SteamVR иногда зависает (SteamVR занят, перезапускается или ещё не отпустил прошлое окно).
    Не готовы за `seconds` — честно выходим с кодом 2; «Остановить» во время запуска тоже срабатывает сразу."""
    end = time.time() + seconds
    while not ready.is_set():
        if STOP.is_set():
            print("Остановлено во время запуска.", flush=True)
            os._exit(0)
        if GL_T[0] and time.time() - GL_T[0] > GL_LIMIT:
            print(f"OpenGL не ответил за {GL_LIMIT} с (драйвер видеокарты завис при запуске). Шаг: {GL_STEP[0]}", flush=True)
            os._exit(3)
        if time.time() > end:
            print(f"SteamVR не ответил за {seconds} с. Проверьте, что SteamVR запущен и не завис (при необходимости перезапустите его), и запустите виджет снова.", flush=True)
            os._exit(2)
        time.sleep(0.2)


def kill_stale():
    """Прошлый виджет мог остаться живым (программа упала, процесс не убился) и держать окна SteamVR — новый тогда зависает.
    Номер процесса лежит в pid-файле; убиваем только если это действительно python (номера процессов переиспользуются)."""
    pid_path = os.path.join(CFG_DIR, "pid")
    try:
        old = int(open(pid_path).read().strip())
    except (OSError, ValueError):
        old = 0
    try:
        os.makedirs(CFG_DIR, exist_ok=True)
        with open(pid_path, "w") as f:
            f.write(str(os.getpid()))
    except OSError:
        pass
    if not old or old == os.getpid() or sys.platform != "win32":
        return
    try:
        import subprocess
        flags = 0x08000000
        raw = subprocess.run(["tasklist", "/FI", f"PID eq {old}", "/FO", "CSV", "/NH"], capture_output=True, creationflags=flags).stdout
        out = raw.decode("mbcs", errors="replace").lower()
        if "python" in out:
            subprocess.run(["taskkill", "/F", "/PID", str(old)], capture_output=True, creationflags=flags)
            print(f"[запуск] закрыт зависший прошлый виджет (процесс {old}).", flush=True)
            time.sleep(1.0)
    except Exception:  # noqa: BLE001
        pass


def stdin_watch():
    """Режим --managed: «quit» от программы или закрытие её конца трубки (программа закрыта / упала) — выходим сами,
    чтобы окно не осталось висеть в SteamVR без хозяина."""
    try:
        for line in sys.stdin:
            if line.strip().lower() == "quit":
                break
    except (OSError, ValueError):
        pass
    STOP.set()


def install_close_handler():
    """Windows: закрыли окно консоли крестиком / выход из системы — даём главному циклу убрать окна из SteamVR."""
    if sys.platform != "win32":
        return
    try:
        import ctypes
        handler_t = ctypes.WINFUNCTYPE(ctypes.c_int, ctypes.c_uint)

        def handler(_event):
            STOP.set()
            DONE.wait(4)      # Windows даёт на это около 5 секунд
            return 1
        install_close_handler.keep = handler_t(handler)    # не дать сборщику мусора удалить обработчик
        ctypes.windll.kernel32.SetConsoleCtrlHandler(install_close_handler.keep, 1)
    except Exception:  # noqa: BLE001
        pass


# ───────────────────────── Главный цикл ─────────────────────────
def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--port", type=int, help="порт LiveAssist (по умолчанию ищется сам: 47800–47810)")
    ap.add_argument("--scene", default=SLUG, help="любое имя из a-z, 0-9 и «-» (по умолчанию vr)")
    ap.add_argument("--mode", choices=MODES + ["hand"], help="где висит окно (иначе — как запомнено; сначала «world» — в комнате)")
    ap.add_argument("--width", type=float, help="ширина окна в метрах (иначе — как запомнено, сначала 0.6)")
    ap.add_argument("--demo", action="store_true", help="фальшивый чат вместо LiveAssist")
    ap.add_argument("--no-vr", action="store_true", help="не трогать SteamVR, а сохранять preview.png")
    ap.add_argument("--managed", action="store_true", help="запущен программой LiveAssist: команда «quit» в stdin = выйти; закрылся stdin (программа закрыта) = выйти")
    ap.add_argument("--no-watchdog", action="store_true", help="диагностика: не запускать сторож зависаний (поток, следящий за SteamVR и OpenGL)")
    ap.add_argument("--icon", help="путь к иконке вкладки (иконка приложения)")
    ap.add_argument("--debug-input", action="store_true", help="раз в секунду печатать, что видят контроллеры")
    ap.add_argument("--no-flip-v", action="store_true", help="если курсор попадает по кнопкам «зеркально» по вертикали")
    ap.add_argument("--ray-tilt", type=float, help="наклон луча вниз в градусах (иначе — как запомнено; сначала 30). "
                    "Подстраивается и в шлеме: стик вверх/вниз без хвата")
    ap.add_argument("--raw", action="store_true", help="опыт против мерцания: отдавать картинку из памяти, а не через файл")
    ap.add_argument("--gpu", action="store_true", help="(теперь включено по умолчанию) картинка в SteamVR текстурой видеокарты (OpenGL)")
    ap.add_argument("--no-gpu", action="store_true", help="выключить текстуру видеокарты и вернуться к файлам / --raw (если нет glfw и PyOpenGL — переключится само)")
    ap.add_argument("--gpu-no-flip", action="store_true", help="с --gpu: если картинка вверх ногами, добавьте это (или уберите, если она была ок)")
    ap.add_argument("--no-dbuf", action="store_true", help="выключить двойное окно против моргания (вернуть прежнюю загрузку картинки)")
    ap.add_argument("--no-dash", action="store_true", help="не создавать вкладку «LiveAssist» в меню SteamVR (только постоянное окно)")
    ap.add_argument("--mouse-y-up", action="store_true", help="для панели меню (запасной): Y мыши считать снизу вверх, если подсвечивается кнопка не там, куда целитесь")
    ap.add_argument("--mouse-y-down", action="store_true", help="(устарело, теперь так по умолчанию — флаг ничего не меняет)")
    ap.add_argument("--no-lock", action="store_true", help="выключить замок интерфейса (окно реагирует на лазер всегда); навсегда — кнопкой «Замок» в панели")
    ap.add_argument("--reset", action="store_true", help="забыть сохранённое место и размер окна")
    ap.add_argument("--seconds", type=float, default=0, help="для проверок: выйти через N секунд")
    args = ap.parse_args()
    global ICON_SRC
    ICON_SRC = args.icon

    print(f"LiveAssist VR, версия {VERSION}", flush=True)
    print(f"[диагностика] файл скрипта: {os.path.abspath(__file__)}", flush=True)
    if args.managed:
        threading.Thread(target=stdin_watch, daemon=True).start()
    q = queue.Queue()
    if args.demo:
        threading.Thread(target=demo_thread, args=(q,), daemon=True).start()
        q.put(("status", "подключено"))
    else:
        port = args.port or find_port()
        if not port:
            print("LiveAssist не найден на портах 47800–47810. Запущен ли он? Или укажите --port.\n"
                  "Для проверки одного VR запустите с --demo.")
            return 2
        print(f"LiveAssist найден: порт {port}")
        threading.Thread(target=reader_thread, args=(port, args.scene, q), daemon=True).start()

    cfg = load_cfg() if not args.reset else default_cfg()
    if args.reset:
        save_cfg(cfg)
        print("Место, размер и наклон луча сброшены.")
    if args.no_lock:
        cfg["lock"] = False
    if args.ray_tilt is not None:
        cfg["tilt"] = min(TILT_MAX, max(TILT_MIN, args.ray_tilt))
    if args.mode:
        cfg["mode"] = "left" if args.mode == "hand" else args.mode
    if args.width:
        cfg["width"] = min(2.0, max(0.2, args.width))

    kill_stale()
    vr = None
    ready = threading.Event()
    if not args.no_watchdog:
        threading.Thread(target=init_watchdog, args=(ready,), daemon=True).start()
    if not args.no_vr:
        try:
            vr = VR(cfg, flip_v=not args.no_flip_v, ray_tilt=cfg["tilt"], debug=args.debug_input, raw=args.raw, dbuf=not args.no_dbuf,
                    gpu=not args.no_gpu, gpu_flip=not args.gpu_no_flip, dash=not args.no_dash, mouse_y_up=args.mouse_y_up)
        except ImportError:
            print("Нет библиотеки openvr или pillow. Выполните: pip install openvr pillow glfw PyOpenGL")
            return 2
        except Exception as e:  # noqa: BLE001
            print(f"Не удалось подключиться к SteamVR: {e}\nSteamVR запущен? Шлем включён?")
            return 2
        print("Окно показано в SteamVR. Курок — нажать, хват — схватить и перенести (стик — размер).")
    ready.set()
    print("@@ready", flush=True)      # программа LiveAssist по этой строке понимает, что всё запустилось

    install_close_handler()
    state, ui = State(), {"hover": None, "mode": cfg["mode"]}
    started = time.time()
    dirty = True
    try:
        while True:
            # С включённым лазером опрашиваем контроллеры чаще, в покое — реже.
            timeout = (1 / 72 if vr.active else 1 / 30) if vr else 0.5
            try:
                ev = q.get(timeout=timeout)
                while True:   # забрать всё, что накопилось, и нарисовать один раз
                    dirty |= state.feed(ev)
                    try:
                        ev = q.get_nowait()
                    except queue.Empty:
                        break
            except queue.Empty:
                pass
            if STOP.is_set():
                break
            if vr:
                if vr.steamvr_quit():
                    print("SteamVR закрыт — выходим.")
                    break
                dirty |= vr.tick(state, ui)
                if vr.dash_dirty:
                    vr.dash_redraw()
            if dirty:
                t0 = time.perf_counter()
                img = render(state, ui)
                t1 = time.perf_counter()
                if vr:
                    vr.update(img, state.hidden)
                else:
                    img.save("preview.png")
                    render_panel().save("preview_panel.png")
                if args.debug_input and time.perf_counter() - t0 > 0.020:
                    print(f"[отладка] перерисовка медленная: рисование {(t1 - t0) * 1000:.0f} мс, отдача в SteamVR "
                          f"{(time.perf_counter() - t1) * 1000:.0f} мс")
                dirty = False
            if args.seconds and time.time() - started > args.seconds:
                break
    except KeyboardInterrupt:
        pass
    finally:
        if vr:
            vr.shutdown()
        DONE.set()
    return 0


if __name__ == "__main__":
    sys.exit(main())
