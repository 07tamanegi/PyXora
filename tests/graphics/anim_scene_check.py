"""Animation frames, animation_finished events and Scene drawing in a real window."""
import subprocess
import sys
import time

import pyxora as px

FRAME_COLORS = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 0)]


def grab():
    out = subprocess.run(["import", "-window", "root", "-depth", "8", "ppm:-"], check=True, capture_output=True).stdout
    parts = out.split(b"\n", 3)
    w, _ = map(int, parts[1].split())
    assert parts[2].strip() == b"255"
    return w, parts[3]


def at(img, x, y):
    w, data = img
    o = (y * w + x) * 3
    return tuple(data[o:o + 3])


def fail(msg):
    print("FAIL:", msg)
    sys.exit(1)


# A 32x8 sheet: four 8x8 frames, one colour each.
pixels = b"".join(bytes(FRAME_COLORS[x // 8] + (255,)) for _ in range(8) for x in range(32))
sheet_tex = px.Texture.from_rgba(32, 8, pixels, filter="nearest")
sheet = px.SpriteSheet(sheet_tex, 8, 8)

game = px.Game(width=800, height=300, fps=144, vsync=False)
game.clear_color = (0, 0, 0, 1)

looper = px.Entity(position=(100, 100), scale=4)                         # shows as 32x32
looper.add(px.Sprite(sheet_tex))
looper.add(px.Animator({"spin": px.Clip(sheet.row(0), fps=20, mode="loop")}))

once = px.Entity(position=(300, 100), scale=4)
once.add(px.Sprite(sheet_tex))
once.add(px.Animator({"hit": px.Clip(sheet.row(0), fps=20, mode="once")}))

magenta = px.Texture.from_rgba(8, 8, bytes((255, 0, 255, 255)) * 64, filter="nearest")
scene = px.Scene("menu", lambda s: s.create((500, 100), px.Sprite(magenta), scale=4))
scene.load()

finished = []


@game.on("animation_finished")
def on_finished(e):
    finished.append(e)


class Done(Exception):
    pass


t0 = None
last = 0.0
pending = None            # frame index shown by the frame that was just drawn
samples = []
unloaded_at = None


@game.on_draw
def draw():
    global t0, last, pending, unloaded_at
    looper.draw()
    once.draw()
    scene.draw()
    now = time.perf_counter()
    t0 = t0 or now
    t = now - t0

    if pending is not None:
        img = grab()                      # shows the frame drawn one call ago
        samples.append((pending, at(img, 116, 116)))
        pending = None
    elif t > 0.3 and t - last >= 0.07 and len(samples) < 14:
        pending = looper.animator.frame
        last = t

    if t > 2.0 and unloaded_at is None:
        # ---- every sampled frame must show its own colour on screen ---------------------------
        if len(samples) < 10:
            fail(f"only {len(samples)} samples")
        for idx, colour in samples:
            if colour != FRAME_COLORS[idx]:
                fail(f"frame {idx} shows {colour}, expected {FRAME_COLORS[idx]} (samples: {samples})")
        if len({i for i, _ in samples}) < 3:
            fail(f"animation did not advance: {samples}")
        # ---- the once clip finished exactly once, with the right entity and clip name ----------
        if len(finished) != 1 or finished[0].entity != once or finished[0].clip != "hit":
            fail(f"animation_finished events: {finished}")
        img = grab()
        if at(img, 316, 116) != FRAME_COLORS[3]:
            fail(f"finished clip should hold its last frame, shows {at(img, 316, 116)}")
        # ---- scene sprite is visible, then gone after unload -----------------------------------
        if at(img, 516, 116) != (255, 0, 255):
            fail(f"scene sprite not drawn: {at(img, 516, 116)}")
        scene.unload()
        unloaded_at = t
    elif unloaded_at is not None and t > unloaded_at + 0.3:
        img = grab()
        if at(img, 516, 116) != (0, 0, 0):
            fail(f"scene sprite still visible after unload: {at(img, 516, 116)}")
        print(f"OK anim+scene: {len(samples)} frame samples over {len({i for i, _ in samples})} distinct frames")
        raise Done()


try:
    game.run()
except Done:
    pass
