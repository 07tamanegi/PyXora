"""Sprites created from the same file share one texture, so they batch into one draw call."""
import os
import struct
import sys
import tempfile
import zlib

import pyxora as px


def write_png(path, rgba):
    raw = b"".join(b"\x00" + bytes(rgba) * 8 for _ in range(8))
    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 8, 8, 8, 6, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


d = tempfile.mkdtemp()
a_path, b_path = os.path.join(d, "a.png"), os.path.join(d, "b.png")
write_png(a_path, (255, 0, 0, 255))
write_png(b_path, (0, 255, 0, 255))

game = px.Game(width=300, height=100, fps=0, vsync=False)
# three separate Sprite objects from one path, plus one from another file
a1, a2, a3 = (px.Sprite(a_path, position=(10 + 20 * i, 10)) for i in range(3))
b = px.Sprite(b_path, position=(100, 10))
fail_msg = []
n = 0


class Done(Exception):
    pass


@game.on_draw
def draw():
    global n
    n += 1
    if n < 40:
        for s in (a1, a2, a3, b):          # A A A B -> 2 batches
            s.draw()
    else:
        for s in (a1, b, a2):              # A B A: order must be kept -> 3 batches
            s.draw()
    if n == 30:
        st = game.stats
        if (st["draw_calls"], st["sprites_drawn"]) != (2, 4):
            fail_msg.append(f"A A A B: {st}")
    if n == 60:
        st = game.stats
        if (st["draw_calls"], st["sprites_drawn"]) != (3, 3):
            fail_msg.append(f"A B A: {st}")
        raise Done()


try:
    game.run()
except Done:
    pass
if fail_msg:
    print("FAIL:", fail_msg)
    sys.exit(1)
print("OK batching: same-file sprites share one texture; order-preserving batches")
