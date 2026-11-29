#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Собирает текст для страницы «Лицензионное соглашение» установщика NSIS.

Берёт TERMS.md, LICENSE и PRIVACY.md из корня проекта и пишет src-tauri/windows/license.txt
(UTF-16 LE с BOM: так NSIS правильно показывает кириллицу). Запускать после правок этих файлов, до `npm run tauri build`:

    python tools/gen_installer_license.py
"""
import re
import sys
from pathlib import Path

# Консоль Windows на CI может быть не в UTF-8: без этого print с русским текстом падает.
if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src-tauri" / "windows" / "license.txt"


def plain(md: str) -> str:
    """Markdown -> простой текст: заголовки заглавными, без **, `, таблиц и ссылок."""
    out = []
    for line in md.replace("\r\n", "\n").split("\n"):
        m = re.match(r"^(#{1,6})\s+(.*)$", line)
        if m:
            out += ["", m.group(2).upper(), ""]
            continue
        if re.match(r"^\|\s*-+", line):          # разделитель таблицы
            continue
        if line.startswith("|"):                  # строка таблицы -> «— колонка1: колонка2»
            cells = [c.strip() for c in line.strip("|").split("|")]
            if cells and cells[0] not in ("Файл",):
                line = "- " + " : ".join(cells)
            else:
                continue
        line = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r"\1 (\2)", line)
        line = line.replace("**", "").replace("`", "")
        out.append(line)
    return re.sub(r"\n{3,}", "\n\n", "\n".join(out)).strip()


def main() -> None:
    sep = "\n\n" + "=" * 70 + "\n\n"
    parts = [
        plain((ROOT / "TERMS.md").read_text(encoding="utf-8")),
        "ЛИЦЕНЗИЯ НА ПРОГРАММУ (MIT)\n\n" + (ROOT / "LICENSE").read_text(encoding="utf-8").strip(),
        plain((ROOT / "PRIVACY.md").read_text(encoding="utf-8")),
    ]
    text = sep.join(parts).replace("\n", "\r\n") + "\r\n"
    OUT.write_bytes(b"\xff\xfe" + text.encode("utf-16-le"))
    print("записано:", OUT, len(text), "символов")


if __name__ == "__main__":
    main()
