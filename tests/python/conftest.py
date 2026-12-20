import struct
import zlib

import pytest


def write_png(path, width, height, rgba=(255, 0, 0, 255)):
    """Minimal PNG writer (no Pillow needed)."""
    raw = b"".join(b"\x00" + bytes(rgba) * width for _ in range(height))

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    with open(path, "wb") as f:
        f.write(
            b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw))
            + chunk(b"IEND", b"")
        )
    return str(path)


def write_wav(path, seconds=1.0, rate=44100):
    import math
    import wave

    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        n = int(rate * seconds)
        w.writeframes(b"".join(struct.pack("<h", int(12000 * math.sin(2 * math.pi * 440 * i / rate))) for i in range(n)))
    return str(path)


@pytest.fixture
def png(tmp_path):
    def make(name="img.png", width=8, height=8, rgba=(255, 0, 0, 255)):
        return write_png(tmp_path / name, width, height, rgba)

    return make


@pytest.fixture
def wav(tmp_path):
    def make(name="snd.wav", seconds=1.0):
        return write_wav(tmp_path / name, seconds)

    return make
