"""Gera app/src-tauri/icons/icon.png (512x512) e icon.ico (256x256)
só com a stdlib.

O ícone binário não vai no repositório; o workflow de build roda
este script antes de compilar. O .ico é obrigatório no Windows:
o tauri-build gera o Windows Resource a partir de icons/icon.ico.
"""
import struct
import zlib
from pathlib import Path

BG = (26, 23, 18, 255)
FG = (232, 213, 174, 255)
DARK = (36, 29, 18, 255)


def pixel(x, y, size):
    # quadrado arredondado bege sobre fundo escuro (coords em 512)
    x = x * 512 / size
    y = y * 512 / size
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


def make_png(size):
    raw = b"".join(
        b"\x00" + b"".join(bytes(pixel(x, y, size)) for x in range(size))
        for y in range(size)
    )
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )


def make_ico(png256):
    # ICO com uma imagem PNG embutida (suportado desde o Windows Vista).
    # Largura/altura 0 no cabeçalho significa 256.
    header = struct.pack("<HHH", 0, 1, 1)
    entry = struct.pack(
        "<BBBBHHII", 0, 0, 0, 0, 1, 32, len(png256), len(header) + 16
    )
    return header + entry + png256


icons = Path(__file__).resolve().parent.parent / "app/src-tauri/icons"
icons.mkdir(parents=True, exist_ok=True)
png = make_png(512)
(icons / "icon.png").write_bytes(png)
ico = make_ico(make_png(256))
(icons / "icon.ico").write_bytes(ico)
print("icon.png:", len(png), "bytes; icon.ico:", len(ico), "bytes")
