#!/usr/bin/env python3
"""Генерация иконок RusTube Music Desktop App из одного PNG 1024x1024.

Рисует тёмный скруглённый квадрат, красную кнопку Play и звуковые волны.
Запуск:  python3 scripts/make_icons.py
Нужен Pillow: pip install pillow
"""
import struct
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src-tauri" / "icons"
OUT.mkdir(parents=True, exist_ok=True)
SIZE = 1024


def draw_master() -> Image.Image:
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    # Фон с закруглением
    d.rounded_rectangle([0, 0, SIZE - 1, SIZE - 1], radius=210, fill=(24, 24, 24, 255))
    # Красный круг
    m = 190
    d.ellipse([m, m, SIZE - m, SIZE - m], fill=(255, 0, 51, 255))
    # Белый треугольник Play
    cx, cy = SIZE // 2, SIZE // 2
    w, h = 210, 300
    d.polygon([(cx - w // 2 + 30, cy - h // 2), (cx - w // 2 + 30, cy + h // 2), (cx + w // 2 + 40, cy)], fill=(255, 255, 255, 255))
    return img


def save_pngs(master: Image.Image):
    for name, size in [("icon.png", 512), ("32x32.png", 32), ("128x128.png", 128), ("128x128@2x.png", 256)]:
        master.resize((size, size), Image.LANCZOS).save(OUT / name)
    # ICO умеет сам Pillow (несколько размеров внутри)
    master.resize((256, 256), Image.LANCZOS).save(OUT / "icon.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])


def save_icns(master: Image.Image):
    """Минимальный валидный .icns из PNG-чанков (типы ic07=128, ic08=256, ic09=512, ic10=1024)."""
    chunks = b""
    for ostype, size in [(b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024)]:
        buf_path = OUT / f"_chunk_{size}.png"
        master.resize((size, size), Image.LANCZOS).save(buf_path)
        data = buf_path.read_bytes()
        buf_path.unlink()
        chunks += ostype + struct.pack(">I", len(data) + 8) + data
    header = b"icns" + struct.pack(">I", len(chunks) + 8)
    (OUT / "icon.icns").write_bytes(header + chunks)


if __name__ == "__main__":
    master = draw_master()
    save_pngs(master)
    save_icns(master)
    print(f"Иконки записаны в {OUT}")
