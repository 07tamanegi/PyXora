"""Runs the target code from spec §1.4 *verbatim* and checks that holding D moves the player."""
import os
import struct
import subprocess
import sys
import tempfile
import time
import zlib

# --- a real PNG at the path the spec example uses -----------------------------------------------
os.chdir(tempfile.mkdtemp())
os.makedirs("assets")
w = h = 32
raw = b"".join(b"\x00" + bytes((255, 128, 0, 255)) * w for _ in range(h))
def chunk(tag, data):
    c = struct.pack(">I", len(data)) + tag + data
    return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
open("assets/player.png", "wb").write(
    b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))

# --- spec §1.4, unchanged -----------------------------------------------------------------------
import pyxora as px

game = px.Game(
    width=1280,
    height=720,
    title="My Game",
    fps=144
)

player = px.Sprite(
    "assets/player.png",
    position=(100, 100)
)

def update(dt):
    if px.key.is_down("D"):
        player.x += 300 * dt

def draw():
    player.draw()

game.on_update(update)
game.on_draw(draw)

# --- test harness (uses the separate fixed-update slot so the spec callbacks stay untouched) ---
def xdo(*a):
    subprocess.run(["xdotool", *a], check=True)

class Done(Exception):
    pass

st = {"n": 0, "t0": None, "x0": None, "t1": None, "x1": None, "keyup_sent": False}

def monitor(dt):
    st["n"] += 1
    n = st["n"]
    if n == 5:
        win = subprocess.run(["xdotool", "search", "--name", "My Game"], capture_output=True, text=True).stdout.split()
        xdo("windowfocus", win[-1])
        xdo("mousemove", "300", "300")
    elif n == 30:
        xdo("keydown", "d")
    if px.key.is_down("D") and st["t0"] is None:
        st["t0"], st["x0"] = time.perf_counter(), player.x
    if st["t0"] is not None and not st["keyup_sent"] and time.perf_counter() - st["t0"] >= 1.0:
        xdo("keyup", "d")
        st["keyup_sent"] = True
    if st["keyup_sent"] and not px.key.is_down("D") and st["t1"] is None:
        st["t1"], st["x1"] = time.perf_counter(), player.x
        raise Done()
    if n > 2000:
        print("FAIL: D never observed"); sys.exit(1)

game.on_fixed_update(monitor)
try:
    game.run()
except Done:
    pass

moved = st["x1"] - st["x0"]
elapsed = st["t1"] - st["t0"]
expected = 300 * elapsed
print(f"moved {moved:.1f}px in {elapsed:.2f}s (expected ~{expected:.1f})")
if not (0.85 * expected <= moved <= 1.15 * expected + 15) or moved < 200:
    print("FAIL: movement does not match 300 px/s"); sys.exit(1)
print("OK spec example")
