"""Gera app/src-tauri/icons/icon.png (512x512) só com a stdlib.

O ícone binário não vai no repositório; o workflow de build roda
este script antes de compilar.
"""
import struct
import zlib
from pathlib import Path

W = H = 512
BG = (26, 23, 18, 255)
FG = (232, 213, 174, 255)
DARK = (36, 29, 18, 255)


def pixel(x, y):
    # quadrado arredondado bege sobre fundo escuro
    if 56 <= x < 456 and 56 <= y < 456:
        # triângulo de "play" escuro no centro
        if 205 <= x < 360 and abs(y - 256) < (360 - x) * 0.62:
            return DARK
        return FG
    return BG


def chunk(tag, data):
    return (
        struct.pack(">I", len(data))
        + tag
        + data
        + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    )


raw = b"".join(
    b"\x00" + b"".join(bytes(pixel(x, y)) for x in range(W)) for y in range(H)
)
png = (
    b"\x89PNG\r\n\x1a\n"
    + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 6, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(raw))
    + chunk(b"IEND", b"")
)
out = Path(__file__).resolve().parent.parent / "app/src-tauri/icons/icon.png"
out.parent.mkdir(parents=True, exist_ok=True)
out.write_bytes(png)
print("icon:", out, len(png), "bytes")
