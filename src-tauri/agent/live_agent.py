#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""FoxFire Agent — голосовой помощник стримера (сайдкар LiveAssist).

Запускается из программы (src-tauri/src/agent.rs), на старте нужен только сам Python:
всё тяжёлое (Piper, Silero/torch, faster-whisper) ставится кнопкой во вкладке «Агент».

Что умеет:
  • озвучка текста: «Лёгкая ИИ» (Piper) и «Мощная ИИ» (Silero v5), выбор голоса и настройки;
  • слух (необязательно): микрофон -> faster-whisper -> событие `heard` (команды разбирает интерфейс);
  • картинки: поиск и загрузка в кэш (DuckDuckGo -> запасной Wikimedia Commons);
  • «зачитать справку»: берёт выделенный текст (Ctrl+C) или буфер обмена (Windows).

Связь с интерфейсом: локальный HTTP (127.0.0.1) + SSE `/events`. Доступ по случайному токену.
Токен и порт печатаются одной строкой `AGENT_READY {...}`. Закрылся stdin (программа закрыта) — выходим.

Экономия ресурсов: модели грузятся лениво и выгружаются после простоя; Whisper живёт только пока включён микрофон;
для разбора команд нет ни нейросетей, ни токенов — это обычные правила в интерфейсе.
"""
import argparse
import collections
import gc
import hashlib
import html
import importlib
import importlib.util
import json
import os
import queue
import re
import secrets
import subprocess
import sys
import threading
import time
import traceback
import unicodedata
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

# ---------------------------------------------------------------- каталоги и настройки

PIPER_VOICES = {
    "ru_RU-irina-medium": ("Ирина", "женский", "ru/ru_RU/irina/medium"),
    "ru_RU-denis-medium": ("Денис", "мужской", "ru/ru_RU/denis/medium"),
    "ru_RU-dmitri-medium": ("Дмитрий", "мужской", "ru/ru_RU/dmitri/medium"),
    "ru_RU-ruslan-medium": ("Руслан", "мужской", "ru/ru_RU/ruslan/medium"),
}
PIPER_BASE = "https://huggingface.co/rhasspy/piper-voices/resolve/main/"
SILERO_URL = "https://models.silero.ai/models/tts/ru/v5_ru.pt"
SILERO_VOICES = {
    "xenia": "Ксения (женский, мягкий)",
    "baya": "Бая (женский, энергичный)",
    "kseniya": "Ксения-2 (женский, дикторский)",
    "aidar": "Айдар (мужской, спокойный)",
    "eugene": "Евгений (мужской, глубокий)",
}
PIP_PACKS = {
    "piper": ["piper-tts>=1.3", "sounddevice", "numpy"],
    "silero": ["torch", "num2words", "transliterate", "sounddevice", "numpy"],
    "stt": ["faster-whisper", "sounddevice", "numpy"],
}
PIP_MODULES = {
    "piper": ["piper", "sounddevice", "numpy"],
    "silero": ["torch", "num2words", "transliterate", "sounddevice", "numpy"],
    "stt": ["faster_whisper", "sounddevice", "numpy"],
}
DEFAULT_REPLACEMENTS = {
    "т.е.": "то есть", "т.к.": "так как", "т.д.": "так далее", "т.п.": "тому подобное",
    "РФ": "Российская Федерация", "ИИ": "искусственный интеллект",
    "gg": "джи джи", "wp": "вэ пэ", "донатер": "донатэр",
}
DEFAULTS = {
    "engine": "piper",                 # piper — лёгкая, silero — мощная
    "piper_voice": "ru_RU-irina-medium",
    "silero_speaker": "xenia",
    "device": None,                    # устройство вывода (None — по умолчанию)
    "mic": None,                       # устройство ввода
    "max_queue": 5,
    "idle_unload_sec": 120,            # через сколько секунд простоя выгрузить модель из памяти (0 — не выгружать)
    "whisper": "small",                # base | small
    "piper": {"speed": 1.0, "volume": 1.0, "pause": 0.12, "noise_scale": 0.55, "noise_w": 0.65},
    "silero": {"sample_rate": 48000, "speed": 1.0, "volume": 1.0, "pause": 0.15, "comma_pause_ms": 0,
               "put_accent": True, "put_yo": True, "put_stress_homo": True, "put_yo_homo": True, "cpu_threads": 4},
}
PIPER_BASE_LENGTH = 0.94
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36"
WIKI_UA = "FoxFireLiveAssist/0.2 (stream helper; local app)"
WHISPER_PROMPT = "Голосовой помощник стримера. Команды: найди фотографии, зачитай справку, выключи чат, замолчи."


def glog(text):
    print("[agent %s] %s" % (time.strftime("%H:%M:%S"), text), flush=True)


IMPORT_LOCK = threading.RLock()


def imp(name):
    """Тяжёлые библиотеки импортируем по одной и под общим замком (одновременный первый импорт из нескольких
    потоков на Windows может подвесить весь процесс). В журнал пишем начало и время: видно, на чём застряли."""
    m = sys.modules.get(name)
    if m is not None:
        return m
    with IMPORT_LOCK:
        m = sys.modules.get(name)
        if m is not None:
            return m
        glog("импорт %s… (первый раз может занять до минуты)" % name)
        t0 = time.time()
        try:
            m = importlib.import_module(name)
        except Exception:
            glog("ОШИБКА импорта %s:\n%s" % (name, traceback.format_exc().rstrip()))
            raise
        glog("импорт %s готов за %.1f с" % (name, time.time() - t0))
        return m


def deep_merge(dst, src):
    for k, v in (src or {}).items():
        if isinstance(v, dict) and isinstance(dst.get(k), dict):
            deep_merge(dst[k], v)
        else:
            dst[k] = v
    return dst


def have(mods):
    return all(importlib.util.find_spec(m) is not None for m in mods)


# ---------------------------------------------------------------- подготовка текста (по ulta.py)

def numbers_to_words(text):
    num2words = imp("num2words").num2words

    def rep(m):
        s = m.group(0)
        try:
            if len(s) > 12:
                return " ".join(num2words(int(d), lang="ru") for d in s)
            return num2words(int(s), lang="ru")
        except Exception:
            return s
    return re.sub(r"\b\d+\b", rep, text)


def prepare_text(text, repl, engine):
    text = unicodedata.normalize("NFC", text)
    text = re.sub(r"https?://\S+|www\.\S+", "ссылка", text)
    text = re.sub(r"(.)\1{3,}", r"\1\1\1", text)
    text = re.sub(r"\s+", " ", text).strip()
    for orig in sorted(repl, key=len, reverse=True):
        pat = re.escape(orig)
        if orig[0].isalnum() or orig[0] == "_":
            pat = r"(?<!\w)" + pat
        if orig[-1].isalnum() or orig[-1] == "_":
            pat += r"(?!\w)"
        text = re.sub(pat, lambda m, r=repl[orig]: r, text, flags=re.IGNORECASE)
    if engine == "silero":
        text = numbers_to_words(text)
        if re.search(r"[a-zA-Z]", text):
            translit = imp("transliterate").translit
            text = translit(text, "ru")
        text = re.sub(r"[^а-яА-ЯёЁ\s.,!?;:+\-—]", " ", text)
    else:
        text = text.replace("+", "")
    text = re.sub(r"\s+([.,!?;:])", r"\1", text)
    text = re.sub(r"([.,!?;:])([^\s.,!?;:])", r"\1 \2", text)
    return re.sub(r"\s+", " ", text).strip()


def split_sentences(text, max_len=220):
    out = []
    for part in re.split(r"(?<=[.!?])\s+", text):
        part = part.strip()
        while len(part) > max_len:
            i = max(part.rfind(", ", 0, max_len), part.rfind("; ", 0, max_len))
            i = i + 1 if i != -1 else part.rfind(" ", 0, max_len)
            if i <= 0:
                i = max_len
            out.append(part[:i].strip())
            part = part[i:].strip()
        if part:
            out.append(part)
    return out


JUNK = re.compile(r"^(обзор от ии|ai overview|показать больше|показать полностью|show more|подробнее|ещё|еще|"
                  r"спасибо за отзыв|поделиться|ответ ai|generative ai is experimental.*|"
                  r"ответы ии могут содержать ошибки.*|ии может ошибаться.*)$", re.I)


def clean_overview(text):
    """Из скопированной страницы Google оставляет читаемый текст справки."""
    lines = []
    for ln in text.replace("\r", "").split("\n"):
        ln = re.sub(r"\[\d+(?:[,\s]*\d+)*\]", "", ln)
        ln = re.sub(r"https?://\S+", "", ln).strip()
        if len(ln) < 3 or JUNK.match(ln):
            continue
        lines.append(ln)
    out = ". ".join(l.rstrip(".") for l in lines)
    return re.sub(r"\s+", " ", out).strip()


# ---------------------------------------------------------------- буфер обмена (Windows)

def _clip_seq():
    try:
        import ctypes
        return ctypes.windll.user32.GetClipboardSequenceNumber()
    except Exception:
        return 0


def clip_get():
    if os.name != "nt":
        return ""
    import ctypes
    from ctypes import wintypes
    u, k = ctypes.windll.user32, ctypes.windll.kernel32
    u.OpenClipboard.argtypes = [wintypes.HWND]
    u.GetClipboardData.restype = ctypes.c_void_p
    k.GlobalLock.argtypes = [ctypes.c_void_p]
    k.GlobalLock.restype = ctypes.c_void_p
    k.GlobalUnlock.argtypes = [ctypes.c_void_p]
    for _ in range(10):
        if u.OpenClipboard(None):
            break
        time.sleep(0.03)
    else:
        return ""
    try:
        h = u.GetClipboardData(13)  # CF_UNICODETEXT
        if not h:
            return ""
        p = k.GlobalLock(h)
        if not p:
            return ""
        try:
            return ctypes.wstring_at(p)
        finally:
            k.GlobalUnlock(h)
    finally:
        u.CloseClipboard()


def press_ctrl_c():
    if os.name != "nt":
        return
    import ctypes
    ke = ctypes.windll.user32.keybd_event
    ke(0x11, 0, 0, 0)
    ke(0x43, 0, 0, 0)
    ke(0x43, 0, 2, 0)
    ke(0x11, 0, 2, 0)


def grab_text():
    """Ctrl+C в активном окне (выделенное) -> текст; не вышло — берём то, что уже в буфере."""
    seq = _clip_seq()
    press_ctrl_c()
    for _ in range(12):
        time.sleep(0.04)
        if _clip_seq() != seq:
            return clip_get(), "selection"
    return clip_get(), "clipboard"


# ---------------------------------------------------------------- поиск картинок

def http_get(url, headers=None, timeout=10, limit=None):
    req = urllib.request.Request(url, headers={"User-Agent": UA, **(headers or {})})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        data = r.read(limit) if limit else r.read()
        return data, (r.headers.get("Content-Type") or "").split(";")[0].strip().lower()


def ddg_images(q):
    page, _ = http_get("https://duckduckgo.com/?" + urllib.parse.urlencode({"q": q, "iax": "images", "ia": "images"}))
    page = page.decode("utf-8", "replace")
    m = re.search(r"vqd=([\d-]+)&", page) or re.search(r"vqd=[\"']([\d-]+)", page)
    if not m:
        return []
    qs = urllib.parse.urlencode({"l": "ru-ru", "o": "json", "q": q, "vqd": m.group(1), "f": ",,,,,", "p": "1"})
    raw, _ = http_get("https://duckduckgo.com/i.js?" + qs, {"Referer": "https://duckduckgo.com/"})
    res = json.loads(raw.decode("utf-8", "replace")).get("results") or []
    return [{"url": r.get("image"), "title": r.get("title", ""), "src": r.get("url", "")} for r in res if r.get("image")]


def commons_images(q):
    qs = urllib.parse.urlencode({
        "action": "query", "format": "json", "generator": "search", "gsrnamespace": 6, "gsrlimit": 20,
        "gsrsearch": q + " filetype:bitmap", "prop": "imageinfo", "iiprop": "url|mime", "iiurlwidth": 1600})
    raw, _ = http_get("https://commons.wikimedia.org/w/api.php?" + qs, {"User-Agent": WIKI_UA})
    pages = (json.loads(raw.decode("utf-8", "replace")).get("query") or {}).get("pages") or {}
    out = []
    for p in sorted(pages.values(), key=lambda x: x.get("index", 0)):
        info = (p.get("imageinfo") or [{}])[0]
        u = info.get("thumburl") or info.get("url")
        if u:
            out.append({"url": u, "title": p.get("title", "").replace("File:", ""), "src": info.get("descriptionurl", "")})
    return out


EXT = {"image/png": "png", "image/jpeg": "jpg", "image/webp": "webp", "image/gif": "gif"}


# ---------------------------------------------------------------- ядро

class Agent:
    def __init__(self, data_dir):
        self.dir = Path(data_dir)
        self.cache = self.dir / "cache"
        self.models = self.dir / "models"
        for d in (self.cache, self.models / "piper"):
            d.mkdir(parents=True, exist_ok=True)
        self.cfg_path = self.dir / "agent.json"
        self.dict_path = self.dir / "pronunciation.json"
        self.cfg = json.loads(json.dumps(DEFAULTS))
        try:
            deep_merge(self.cfg, json.loads(self.cfg_path.read_text(encoding="utf-8")))
        except Exception:
            pass
        self.token = secrets.token_hex(16)
        self.port = 0
        self.subs, self.subs_lock = [], threading.Lock()
        self.task = None                      # {"name","msg","pct"} — текущая установка/загрузка
        self.task_lock = threading.Lock()
        self.img = {"q": "", "items": [], "idx": -1}
        self._piper = None
        self._silero = None
        self._idle = None
        self.tts_lock = threading.Lock()
        self.speaker = Speaker(self)
        self.listener = Listener(self)

    # ---- события
    def emit(self, ev, data=None):
        msg = "event: %s\ndata: %s\n\n" % (ev, json.dumps(data if data is not None else {}, ensure_ascii=False))
        with self.subs_lock:
            for q in list(self.subs):
                try:
                    q.put_nowait(msg)
                except queue.Full:
                    pass

    def log(self, text):
        # одна строка уходит в журнал программы (через stdout); отдельно по SSE не дублируем
        glog(text)

    def exc(self, where):
        """Подробная ошибка с трассировкой в журнал."""
        self.log("ОШИБКА в %s:\n%s" % (where, traceback.format_exc().rstrip()))

    def diag(self):
        """Что установлено и какие звуковые устройства видны — первым делом при старте."""
        self.log("Python %s, %s" % (sys.version.split()[0], sys.platform))
        try:
            from importlib import metadata
        except Exception:
            metadata = None
        for mod, dist in (("numpy", "numpy"), ("sounddevice", "sounddevice"), ("torch", "torch"), ("piper", "piper-tts"),
                          ("faster_whisper", "faster-whisper"), ("num2words", "num2words"), ("transliterate", "transliterate")):
            if importlib.util.find_spec(mod) is None:
                self.log("  модуль %-14s НЕ УСТАНОВЛЕН" % mod)
                continue
            try:
                ver = metadata.version(dist)
            except Exception:
                ver = "установлен"
            self.log("  модуль %-14s %s" % (mod, ver))
        self.log("  папка данных: %s" % self.dir)
        self.log("  Silero: %s (%s)" % (self.silero_path(), "есть" if self.silero_installed() else "НЕТ"))
        self.log("  режим: %s, голос Piper: %s, Silero: %s" % (self.cfg["engine"], self.cfg["piper_voice"], self.cfg["silero_speaker"]))
        try:
            sd = imp("sounddevice")
            self.log("  вывод по умолчанию: %s" % (sd.query_devices(kind="output")["name"],))
            self.log("  ввод по умолчанию: %s" % (sd.query_devices(kind="input")["name"],))
            self.log("  выбрано в настройках: вывод=%s, микрофон=%s" % (self.cfg.get("device"), self.cfg.get("mic")))
        except Exception as e:
            self.log("  звуковые устройства: %s" % e)

    def set_task(self, name=None, msg="", pct=None):
        self.task = {"name": name, "msg": msg, "pct": pct} if name else None
        self.emit("status", self.status())

    # ---- настройки
    def save_cfg(self):
        try:
            self.cfg_path.write_text(json.dumps(self.cfg, ensure_ascii=False, indent=2), encoding="utf-8")
        except Exception as e:
            self.log("не удалось сохранить настройки: %s" % e)

    def set_cfg(self, patch):
        old_e = (self.cfg["engine"], self.cfg["piper_voice"], self.cfg["silero_speaker"], self.cfg["silero"]["cpu_threads"])
        deep_merge(self.cfg, patch or {})
        self.log("настройки изменены: %s" % json.dumps(patch, ensure_ascii=False)[:200])
        self.save_cfg()
        new_e = (self.cfg["engine"], self.cfg["piper_voice"], self.cfg["silero_speaker"], self.cfg["silero"]["cpu_threads"])
        if old_e[0] != new_e[0]:
            self.unload()          # переключили режим — старый движок освобождает память
        self.emit("status", self.status())

    def replacements(self):
        if not self.dict_path.exists():
            self.dict_path.write_text(json.dumps(DEFAULT_REPLACEMENTS, ensure_ascii=False, indent=2), encoding="utf-8")
        try:
            d = json.loads(self.dict_path.read_text(encoding="utf-8"))
            return {str(k): str(v) for k, v in d.items() if str(k).strip()}
        except Exception:
            return dict(DEFAULT_REPLACEMENTS)

    # ---- состояние
    def piper_installed(self, vid):
        m = self.models / "piper" / (vid + ".onnx")
        return m.exists() and m.stat().st_size > 1024 and Path(str(m) + ".json").exists()

    def silero_path(self):
        return self.models / "v5_ru.pt"

    def silero_installed(self):
        p = self.silero_path()
        return p.exists() and p.stat().st_size > 1024 * 1024

    def status(self):
        return {
            "port": self.port, "cfg": self.cfg, "task": self.task,
            "speaking": self.speaker.speaking, "queue": self.speaker.jobs.qsize(),
            "listening": self.listener.on, "loaded": {"piper": self._piper is not None, "silero": self._silero is not None},
            "deps": {k: have(v) for k, v in PIP_MODULES.items()},
            "voices": {
                "piper": [{"id": k, "label": v[0], "sex": v[1], "installed": self.piper_installed(k)} for k, v in PIPER_VOICES.items()],
                "silero": [{"id": k, "label": v} for k, v in SILERO_VOICES.items()],
                "silero_model": self.silero_installed(),
            },
        }

    # ---- загрузка/выгрузка моделей
    def touch(self):
        if self._idle:
            self._idle.cancel()
        sec = int(self.cfg.get("idle_unload_sec") or 0)
        if sec > 0 and (self._piper or self._silero):
            self._idle = threading.Timer(sec, self._idle_fire)
            self._idle.daemon = True
            self._idle.start()

    def _idle_fire(self):
        if self.speaker.speaking or self.speaker.jobs.qsize():
            return self.touch()
        self.unload()
        self.log("модель выгружена из памяти (простой)")

    def unload(self):
        with self.tts_lock:
            self._piper = None
            self._silero = None
        gc.collect()
        self.emit("status", self.status())

    def piper_voice(self):
        vid = self.cfg["piper_voice"]
        if self._piper and self._piper[0] == vid:
            return self._piper[1]
        if not self.piper_installed(vid):
            raise RuntimeError("Голос Piper не скачан: нажмите «Скачать голос».")
        imp("piper")
        from piper import PiperVoice
        m = self.models / "piper" / (vid + ".onnx")
        self.log("загружаю Piper: %s" % vid)
        v = PiperVoice.load(str(m), config_path=str(m) + ".json")
        self._piper = (vid, v)
        self.emit("status", self.status())
        return v

    def silero_model(self):
        if self._silero:
            return self._silero
        if not self.silero_installed():
            raise RuntimeError("Модель Silero v5 не скачана: нажмите «Скачать модель».")
        torch = imp("torch")
        imp("torch.package")
        torch.set_num_threads(int(self.cfg["silero"].get("cpu_threads", 4)))
        self.log("загружаю Silero v5 (CPU)…")
        imp = torch.package.PackageImporter(str(self.silero_path()))
        model = imp.load_pickle("tts_models", "model")
        model.to(torch.device("cpu"))
        self._silero = model
        self.log("Silero v5 загружен, голос «%s»" % self.cfg["silero_speaker"])
        self.emit("status", self.status())
        return model

    # ---- синтез одного предложения -> (float32 массив, частота)
    def synth(self, sentence, engine):
        t0 = time.time()
        arr, sr = self._synth(sentence, engine)
        peak = float(abs(arr).max()) if arr.size else 0.0
        self.log("  синтез: %.2f с звука за %.2f с, частота %d, пик %.3f%s" % (arr.size / float(sr or 1), time.time() - t0, sr, peak,
                                                                           "  <-- ТИШИНА (пик 0)" if peak < 1e-4 else ""))
        return arr, sr

    def _synth(self, sentence, engine):
        np = imp("numpy")
        with self.tts_lock:
            if engine == "piper":
                c = self.cfg["piper"]
                imp("piper")
                from piper import SynthesisConfig
                v = self.piper_voice()
                sc = SynthesisConfig(length_scale=PIPER_BASE_LENGTH / max(0.5, float(c["speed"])),
                                     noise_scale=float(c["noise_scale"]), noise_w_scale=float(c["noise_w"]),
                                     volume=float(c["volume"]), normalize_audio=True)
                parts = [np.frombuffer(ch.audio_int16_bytes, dtype=np.int16) for ch in v.synthesize(sentence, syn_config=sc)]
                arr = (np.concatenate(parts).astype(np.float32) / 32768.0) if parts else np.zeros(0, np.float32)
                return arr, int(v.config.sample_rate)
            c = self.cfg["silero"]
            model = self.silero_model()
            if sentence[-1] not in ".!?,":
                sentence += "."
            kw = dict(speaker=self.cfg["silero_speaker"], sample_rate=int(c["sample_rate"]), put_accent=c["put_accent"],
                      put_yo=c["put_yo"], put_stress_homo=c["put_stress_homo"], put_yo_homo=c["put_yo_homo"])
            speed, comma = float(c["speed"]), int(c.get("comma_pause_ms", 0))
            if abs(speed - 1.0) >= 0.01 or comma > 0:
                s = html.escape(sentence)
                if comma > 0:
                    s = re.sub(r",\s+", ',<break time="%dms"/> ' % comma, s)
                ssml = '<speak><prosody rate="%d%%">%s</prosody></speak>' % (round(speed * 100), s)
                audio = model.apply_tts(ssml_text=ssml, **kw)
            else:
                audio = model.apply_tts(text=sentence, **kw)
            return np.clip(audio.numpy() * float(c["volume"]), -1.0, 1.0).astype(np.float32), int(c["sample_rate"])

    def pause_for(self, engine):
        return float(self.cfg["piper" if engine == "piper" else "silero"].get("pause", 0.12))

    def prepare(self, text, engine):
        text = (text or "").strip()[: int(self.cfg.get("max_chars", 400))]
        out = prepare_text(text, self.replacements(), engine)
        return out

    # ---- установка библиотек и скачивание моделей
    def run_task(self, name, fn):
        with self.task_lock:
            if self.task:
                return False
            self.set_task(name, "Запускаю…")
        def go():
            try:
                fn()
                self.log("готово: %s" % name)
            except Exception as e:
                self.exc("задача " + name)
                self.emit("fail", {"msg": "%s: %s" % (name, e)})
            finally:
                importlib.invalidate_caches()
                self.set_task(None)
        threading.Thread(target=go, daemon=True).start()
        return True

    def pip_install(self, what):
        pk = PIP_PACKS[what]
        cmd = [sys.executable, "-m", "pip", "install", "--disable-pip-version-check", "--no-input"] + pk
        self.log("pip: " + " ".join(pk))
        flags = 0x08000000 if os.name == "nt" else 0
        p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8",
                             errors="replace", creationflags=flags, stdin=subprocess.DEVNULL)
        last = ""
        for line in p.stdout:
            line = line.strip()
            if line:
                last = line[:140]
                self.set_task("install:" + what, last)
        if p.wait() != 0:
            raise RuntimeError("pip завершился с ошибкой: " + last)

    def download(self, url, dest, label):
        dest = Path(dest)
        tmp = dest.with_suffix(dest.suffix + ".part")
        req = urllib.request.Request(url, headers={"User-Agent": UA})
        with urllib.request.urlopen(req, timeout=30) as r, open(tmp, "wb") as f:
            total = int(r.headers.get("Content-Length") or 0)
            got, last = 0, 0
            while True:
                b = r.read(256 * 1024)
                if not b:
                    break
                f.write(b)
                got += len(b)
                if time.time() - last > 0.4:
                    last = time.time()
                    self.set_task("download:" + label, "%s: %d МБ%s" % (label, got // 1048576, " из %d" % (total // 1048576) if total else ""),
                                  int(got * 100 / total) if total else None)
        os.replace(tmp, dest)

    def dl_piper(self, vid):
        v = PIPER_VOICES[vid]
        for ext in (".onnx.json", ".onnx"):
            self.download(PIPER_BASE + v[2] + "/" + vid + ext, self.models / "piper" / (vid + ext), "голос " + v[0])

    def dl_silero(self):
        self.download(SILERO_URL, self.silero_path(), "Silero v5")

    # ---- картинки
    def find_image(self, q, nxt=False):
        st = self.img
        if not nxt or st["q"] != q or not st["items"]:
            items = []
            for fn in (ddg_images, commons_images):
                try:
                    items = fn(q)
                except Exception as e:
                    self.log("поиск картинок (%s): %s" % (fn.__name__, e))
                if items:
                    break
            st.update(q=q, items=items, idx=-1)
        n = len(st["items"])
        for step in range(1, n + 1):
            i = st["idx"] + step
            if i >= n:
                break
            it = st["items"][i]
            try:
                data, ctype = http_get(it["url"], {"Referer": "https://duckduckgo.com/"}, timeout=8, limit=12 * 1048576)
            except Exception:
                continue
            ext = EXT.get(ctype)
            if not ext or len(data) < 2048:
                continue
            name = "img_%s.%s" % (hashlib.sha1(it["url"].encode()).hexdigest()[:12], ext)
            (self.cache / name).write_bytes(data)
            st["idx"] = i
            self.trim_cache()
            return {"ok": True, "path": str(self.cache / name), "title": it["title"], "source": it["src"], "n": n, "idx": i, "kind": "gif" if ext == "gif" else "image"}
        return {"ok": False, "error": "Не нашёл подходящих картинок по запросу «%s»." % q}

    def trim_cache(self, keep=24):
        files = sorted((p for p in self.cache.glob("img_*")), key=lambda p: p.stat().st_mtime, reverse=True)
        for p in files[keep:]:
            try:
                p.unlink()
            except OSError:
                pass

    # ---- устройства звука
    def devices(self):
        try:
            sd = imp("sounddevice")
            out, inp, seen = [], [], set()
            for i, d in enumerate(sd.query_devices()):
                key = d["name"]
                if key in seen:
                    continue
                seen.add(key)
                if d["max_output_channels"] > 0:
                    out.append({"id": i, "name": key})
                if d["max_input_channels"] > 0:
                    inp.append({"id": i, "name": key})
            return {"out": out, "in": inp}
        except Exception:
            return {"out": [], "in": []}


class Speaker:
    """Очередь озвучки: один рабочий поток. cancel() обрывает текущую фразу и очищает очередь."""

    def __init__(self, ag):
        self.ag = ag
        self.jobs = queue.Queue()
        self.gen = 0
        self.speaking = False
        threading.Thread(target=self.run, daemon=True).start()

    def submit(self, text, user="", interrupt=False):
        self.ag.log("озвучка: принято «%s» (режим %s, interrupt=%s, в очереди %d)" % (text[:80], self.ag.cfg["engine"], interrupt, self.jobs.qsize()))
        if interrupt:
            self.cancel()
        if self.jobs.qsize() >= int(self.ag.cfg.get("max_queue", 5)):
            self.ag.log("озвучка: очередь полна, фраза пропущена")
            return False
        self.jobs.put((self.gen, text, user))
        self.ag.emit("status", self.ag.status())
        return True

    def cancel(self):
        self.gen += 1
        try:
            while True:
                self.jobs.get_nowait()
        except queue.Empty:
            pass

    def run(self):
        while True:
            g, text, user = self.jobs.get()
            if g != self.gen:
                self.ag.log("озвучка: фраза отменена до начала")
                continue
            try:
                self.say(g, text, user)
            except Exception as e:
                self.ag.exc("озвучка")
                self.ag.emit("fail", {"msg": str(e)})
            finally:
                self.speaking = False
                self.ag.emit("speaking", {"on": False})
                self.ag.emit("status", self.ag.status())
                self.ag.touch()

    def say(self, g, text, user):
        np = imp("numpy")
        sd = imp("sounddevice")
        ag = self.ag
        eng = ag.cfg["engine"]
        raw = text
        try:
            text = ag.prepare(text, eng)
        except Exception:
            ag.exc("подготовка текста (num2words/transliterate)")
            raise
        ag.log("озвучка: текст после подготовки: «%s»" % text[:120])
        if not text:
            ag.log("озвучка: после подготовки текст пуст (в исходном «%s» не нашлось русских слов) — говорить нечего" % raw[:60])
            return
        self.speaking = True
        ag.emit("speaking", {"on": True, "user": user, "text": text})
        sentences = split_sentences(text)
        q = queue.Queue(maxsize=2)

        def produce():
            try:
                for s in sentences:
                    if self.gen != g:
                        break
                    ag.log("озвучка: синтезирую предложение «%s»" % s[:80])
                    q.put(ag.synth(s, eng))
            except Exception as e:
                ag.exc("синтез")
                q.put(e)
            finally:
                q.put(None)

        threading.Thread(target=produce, daemon=True).start()
        out, out_sr, gap = None, None, ag.pause_for(eng)
        try:
            while True:
                item = q.get()
                if item is None:
                    break
                if isinstance(item, Exception):
                    raise item
                arr, sr = item
                if self.gen != g or arr.size == 0:
                    ag.log("озвучка: фрагмент пропущен (отменён=%s, пустой=%s)" % (self.gen != g, arr.size == 0))
                    continue
                if out is None or out_sr != sr:
                    if out is not None:
                        out.stop(); out.close()
                    dev = ag.cfg.get("device")
                    ag.log("озвучка: открываю звуковое устройство (%s, %d Гц)" % ("по умолчанию" if dev is None else dev, sr))
                    out = sd.OutputStream(samplerate=sr, channels=1, dtype="float32", device=dev)
                    out.start()
                    out_sr = sr
                if gap > 0:
                    arr = np.concatenate([arr, np.zeros(int(sr * gap), np.float32)])
                for i in range(0, arr.size, 4096):
                    if self.gen != g:
                        break
                    out.write(arr[i:i + 4096].reshape(-1, 1))
                ag.log("озвучка: фрагмент проигран")
            ag.log("озвучка: фраза закончена")
        finally:
            if out is not None:
                try:
                    out.stop(); out.close()
                except Exception:
                    pass


class Listener:
    """Микрофон -> Whisper. Включается кнопкой; пока агент говорит сам, звук не слушает."""

    def __init__(self, ag):
        self.ag = ag
        self.on = False
        self.stopf = threading.Event()

    def start(self):
        if self.on:
            return True
        if not have(PIP_MODULES["stt"]):
            return False
        self.on = True
        self.stopf.clear()
        threading.Thread(target=self.loop, daemon=True).start()
        self.ag.emit("status", self.ag.status())
        return True

    def stop(self):
        self.stopf.set()

    def loop(self):
        ag = self.ag
        model = None
        try:
            np = imp("numpy")
            sd = imp("sounddevice")
            WhisperModel = imp("faster_whisper").WhisperModel
            ag.set_task("whisper", "Загружаю модель распознавания (первый раз — скачивание)…")
            ag.log("микрофон: загружаю Whisper «%s»…" % ag.cfg.get("whisper", "small"))
            t0 = time.time()
            model = WhisperModel(ag.cfg.get("whisper", "small"), device="cpu", compute_type="int8",
                                 download_root=str(ag.models / "whisper"))
            ag.set_task(None)
            ag.log("микрофон: Whisper загружен за %.1f с" % (time.time() - t0))
            sr, blk = 16000, 480
            stat_t, stat_max, stat_n, skipped = time.time(), 0.0, 0, 0
            pre = collections.deque(maxlen=18)
            buf, speech, quiet, floor = [], False, 0, 0.004
            with sd.InputStream(samplerate=sr, channels=1, dtype="float32", blocksize=blk, device=ag.cfg.get("mic")) as st:
                ag.log("микрофон включён: устройство %s" % (ag.cfg.get("mic") if ag.cfg.get("mic") is not None else "по умолчанию"))
                while not self.stopf.is_set():
                    data, _ = st.read(blk)
                    x = data[:, 0]
                    if ag.speaker.speaking:
                        skipped += 1
                        pre.clear(); buf, speech, quiet = [], False, 0
                        continue
                    rms = float(np.sqrt(np.mean(x * x)))
                    thr = max(0.010, floor * 3.0)
                    stat_max, stat_n = max(stat_max, rms), stat_n + 1
                    if time.time() - stat_t >= 5:      # раз в 5 секунд: слышит ли микрофон вообще
                        ag.log("микрофон: уровень макс %.4f, порог %.4f, фон %.4f%s%s" % (
                            stat_max, thr, floor, "  <-- ТИШИНА, микрофон ничего не слышит" if stat_max < 0.0005 else "",
                            " (агент говорил, звук пропущен)" if skipped else ""))
                        stat_t, stat_max, stat_n, skipped = time.time(), 0.0, 0, 0
                    if not speech:
                        if rms > thr:
                            ag.log("микрофон: услышал речь (уровень %.4f > порог %.4f)" % (rms, thr))
                            speech, buf, quiet = True, list(pre) + [x], 0
                        else:
                            pre.append(x)
                            floor = 0.95 * floor + 0.05 * rms
                        continue
                    buf.append(x)
                    quiet = 0 if rms > thr else quiet + 1
                    if quiet * 0.03 >= 1.1 or len(buf) * 0.03 >= 15:
                        audio, buf, speech, quiet = np.concatenate(buf), [], False, 0
                        if audio.size < sr * 0.45:
                            ag.log("микрофон: фраза слишком короткая (%.2f с), пропущена" % (audio.size / float(sr)))
                            continue
                        t1 = time.time()
                        segs, _ = model.transcribe(audio, language="ru", beam_size=1, condition_on_previous_text=False,
                                                   initial_prompt=WHISPER_PROMPT)
                        segs, good = list(segs), []
                        for s in segs:
                            ok = s.no_speech_prob < 0.6 and s.avg_logprob > -1.2
                            ag.log("микрофон: фрагмент «%s» (не речь %.2f, уверенность %.2f) -> %s" % (s.text.strip(), s.no_speech_prob, s.avg_logprob, "принят" if ok else "ОТБРОШЕН"))
                            if ok:
                                good.append(s.text.strip())
                        text = " ".join(good).strip()
                        ag.log("микрофон: распознано за %.1f с (%.1f с записи): «%s»" % (time.time() - t1, audio.size / float(sr), text))
                        if text:
                            ag.emit("heard", {"text": text})
        except Exception as e:
            ag.exc("микрофон")
            ag.emit("fail", {"msg": "Микрофон: %s" % e})
        finally:
            model = None
            gc.collect()
            self.on = False
            ag.set_task(None)
            ag.log("микрофон выключен")
            ag.emit("status", ag.status())


# ---------------------------------------------------------------- HTTP

class Handler(BaseHTTPRequestHandler):
    server_version = "FoxFireAgent/1"

    def log_message(self, *a):
        pass

    def _cors(self):
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Headers", "Content-Type, X-Agent-Token")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Private-Network", "true")

    def _send(self, code, obj):
        body = json.dumps(obj, ensure_ascii=False).encode("utf-8")
        self.send_response(code)
        self._cors()
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _ok(self):
        ag = self.server.ag
        host = (self.headers.get("Host") or "").lower()
        if host not in ("127.0.0.1:%d" % ag.port, "localhost:%d" % ag.port):
            return False
        q = urllib.parse.urlparse(self.path).query
        tok = self.headers.get("X-Agent-Token") or (urllib.parse.parse_qs(q).get("t") or [""])[0]
        return secrets.compare_digest(tok, ag.token)

    def do_OPTIONS(self):
        self.send_response(204)
        self._cors()
        self.end_headers()

    def do_GET(self):
        self.handle_any("GET")

    def do_POST(self):
        self.handle_any("POST")

    def handle_any(self, method):
        ag = self.server.ag
        if not self._ok():
            ag.log("ОТКАЗ: запрос %s %s без верного токена/Host (Host=%s)" % (method, self.path[:40], self.headers.get("Host")))
            return self._send(403, {"ok": False, "error": "forbidden"})
        path = urllib.parse.urlparse(self.path).path
        if method == "GET" and path == "/events":
            ag.log("интерфейс подключился к потоку событий")
            return self.sse()
        body = {}
        if method == "POST":
            try:
                n = int(self.headers.get("Content-Length") or 0)
                body = json.loads(self.rfile.read(n).decode("utf-8")) if n else {}
            except Exception:
                return self._send(400, {"ok": False, "error": "bad json"})
        quiet = path in ("/status", "/devices")
        if not quiet:
            ag.log("запрос %s %s %s" % (method, path, json.dumps(body, ensure_ascii=False)[:200]))
        try:
            res = route(ag, method, path, body)
            if not quiet:
                ag.log("ответ %s: %s" % (path, json.dumps(res, ensure_ascii=False)[:200]))
            self._send(200, res)
        except Exception as e:
            ag.exc("%s %s" % (method, path))
            self._send(200, {"ok": False, "error": str(e)})

    def sse(self):
        ag = self.server.ag
        q = queue.Queue(maxsize=200)
        with ag.subs_lock:
            ag.subs.append(q)
        try:
            self.send_response(200)
            self._cors()
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.end_headers()
            self.wfile.write(("event: status\ndata: %s\n\n" % json.dumps(ag.status(), ensure_ascii=False)).encode("utf-8"))
            self.wfile.flush()
            while True:
                try:
                    msg = q.get(timeout=15)
                except queue.Empty:
                    msg = ": ping\n\n"
                self.wfile.write(msg.encode("utf-8"))
                self.wfile.flush()
        except Exception:
            pass
        finally:
            with ag.subs_lock:
                if q in ag.subs:
                    ag.subs.remove(q)


def route(ag, method, path, b):
    if method == "GET":
        if path == "/status":
            return ag.status()
        if path == "/devices":
            return ag.devices()
        if path == "/dict":
            return {"items": ag.replacements()}
        return {"ok": False, "error": "not found"}
    if path == "/config":
        ag.set_cfg(b)
        return {"ok": True}
    if path == "/speak":
        if not have(PIP_MODULES["piper" if ag.cfg["engine"] == "piper" else "silero"]):
            return {"ok": False, "error": "Для выбранного режима не установлены библиотеки: нажмите «Установить»."}
        return {"ok": ag.speaker.submit(str(b.get("text", "")), str(b.get("user", "")), bool(b.get("interrupt")))}
    if path == "/stop":
        ag.speaker.cancel()
        return {"ok": True}
    if path == "/install":
        what = b.get("what")
        if what not in PIP_PACKS:
            return {"ok": False, "error": "unknown"}
        return {"ok": ag.run_task("install:" + what, lambda: ag.pip_install(what))}
    if path == "/download":
        what = b.get("what")
        if what == "piper" and b.get("id") in PIPER_VOICES:
            return {"ok": ag.run_task("download:piper", lambda: ag.dl_piper(b["id"]))}
        if what == "silero":
            return {"ok": ag.run_task("download:silero", ag.dl_silero)}
        return {"ok": False, "error": "unknown"}
    if path == "/unload":
        ag.unload()
        return {"ok": True}
    if path == "/listen":
        if b.get("on"):
            return {"ok": ag.listener.start()}
        ag.listener.stop()
        return {"ok": True}
    if path == "/image":
        q = str(b.get("query", "")).strip()
        if not q:
            return {"ok": False, "error": "Пустой запрос."}
        return ag.find_image(q, bool(b.get("next")))
    if path == "/grab":
        text, src = grab_text()
        text = clean_overview(text) if b.get("overview", True) else text.strip()
        return {"ok": bool(text), "text": text[: int(b.get("max", 1500))], "source": src}
    if path == "/dict":
        items = b.get("items") or {}
        ag.dict_path.write_text(json.dumps({str(k): str(v) for k, v in items.items() if str(k).strip()}, ensure_ascii=False, indent=2), encoding="utf-8")
        return {"ok": True}
    if path == "/shutdown":
        threading.Thread(target=lambda: (time.sleep(0.2), os._exit(0)), daemon=True).start()
        return {"ok": True}
    return {"ok": False, "error": "not found"}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", required=True)
    args = ap.parse_args()
    ag = Agent(args.data)
    srv = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    srv.daemon_threads = True
    srv.ag = ag
    ag.port = srv.server_address[1]
    print("AGENT_READY " + json.dumps({"port": ag.port, "token": ag.token}), flush=True)
    ag.log("агент запущен, порт %d" % ag.port)

    def warmup():                       # лёгкие библиотеки — заранее, по одной; тяжёлые (torch) — при первой озвучке
        for m in ("numpy", "sounddevice"):
            if importlib.util.find_spec(m) is not None:
                try:
                    imp(m)
                except Exception:
                    pass
        ag.diag()
    threading.Thread(target=warmup, daemon=True).start()

    if not sys.stdin.isatty():
        def watch():           # программа закрылась -> stdin закрыт -> выходим
            try:
                while sys.stdin.buffer.read(1024):
                    pass
            except Exception:
                pass
            os._exit(0)
        threading.Thread(target=watch, daemon=True).start()
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
