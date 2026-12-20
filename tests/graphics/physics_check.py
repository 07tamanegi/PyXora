"""Physics inside a real game loop: automatic stepping, collision events delivered to handlers, and
render interpolation verified against on-screen pixels. Run via tests/python/test_physics_window.py."""
import subprocess
import sys
import time

import pyxora as px


def solid(rgba, w=20, h=20):
    return px.Texture.from_rgba(w, h, bytes(rgba) * (w * h), filter="nearest")


def grab():
    out = subprocess.run(["import", "-window", "root", "-depth", "8", "ppm:-"], check=True, capture_output=True).stdout
    parts = out.split(b"\n", 3)
    w, _ = map(int, parts[1].split())
    assert parts[2].strip() == b"255"
    return w, parts[3]


def px_at(img, x, y):
    w, data = img
    o = (y * w + x) * 3
    return tuple(data[o:o + 3])


def fail(msg):
    print("FAIL:", msg)
    sys.exit(1)


GRAY, RED, GREEN, WHITE = (128, 128, 128, 255), (255, 0, 0, 255), (0, 255, 0, 255), (255, 255, 255, 255)
game = px.Game(width=1200, height=360, fps=144, vsync=False)
game.clear_color = (0, 0, 0, 1)

floor = px.Entity(position=(320, 300))                       # 600x20, top surface y = 290
floor.add(px.Sprite(solid(GRAY, 600, 20), origin=(0.5, 0.5)))
floor.add(px.BoxCollider(600, 20, origin=(0.5, 0.5)))

box_a = px.Entity(position=(100, 100))                       # falls and rests on the floor
box_a.add(px.Sprite(solid(RED), origin=(0.5, 0.5)))
box_a.add(px.BoxCollider(20, 20, origin=(0.5, 0.5)))
box_a.add(px.Rigidbody())

zone = px.Entity(position=(300, 200))                        # invisible trigger zone
zone.add(px.BoxCollider(60, 40, origin=(0.5, 0.5), trigger=True))
box_b = px.Entity(position=(300, 0))                         # falls through the zone, then lands
box_b.add(px.Sprite(solid(GREEN), origin=(0.5, 0.5)))
box_b.add(px.BoxCollider(20, 20, origin=(0.5, 0.5)))
box_b.add(px.Rigidbody())

bar = px.Entity(position=(20, 340))                          # kinematic, 600 px/s = 10 px per physics step (crosses the 1200 px window in ~2 s)
bar.add(px.Sprite(solid(WHITE, 4, 20), origin=(0, 0.5)))
bar.add(px.Rigidbody("kinematic", velocity=(600, 0)))

events = []


@game.on("collision_enter", "collision_exit", "trigger_enter", "trigger_exit")
def on_collision(e):
    events.append(e)


class Done(Exception):
    pass


t0 = None
pending = None            # (x at the time of that draw) waiting for its on-screen check
last_capture = 0.0
samples = []              # (observed, expected, uninterpolated, alpha)


@game.on_draw
def draw():
    global t0, pending, last_capture
    px.world.draw()
    now = time.perf_counter()
    if t0 is None:
        t0 = now
    t = now - t0

    if pending is not None:
        # The screen shows the previous frame; game.stats holds the alpha that frame was drawn with.
        alpha = game.stats["alpha"]
        img = grab()
        row = [x for x in range(0, 1200) if px_at(img, x, 340) == WHITE[:3]]
        if row:
            cur = pending
            samples.append((row[0], cur - 10 + 10 * alpha, cur, alpha))
        pending = None
    elif 0.5 <= t <= 1.7 and t - last_capture >= 0.06 and len(samples) < 20:
        pending = bar.transform.x
        last_capture = t

    if t >= 3.0:
        # ---- automatic stepping: boxes fell and came to rest on the floor --------------------
        ax, ay = box_a.transform.position
        if not (279 <= ay <= 281 and ax == 100):
            fail(f"box A did not come to rest on the floor: {box_a.transform.position}")
        if not (279 <= box_b.transform.y <= 281):
            fail(f"box B did not come to rest: {box_b.transform.position}")
        # ---- events delivered to handlers with real Entity objects ---------------------------
        enters = [frozenset((e.entity, e.other)) for e in events if e.type == "collision_enter"]
        if enters.count(frozenset((floor, box_a))) != 1 or enters.count(frozenset((floor, box_b))) != 1:
            fail(f"expected one enter per landing, got {[sorted(x.id for x in pair) for pair in enters]}")
        if [e.type for e in events if e.type.startswith("trigger")] != ["trigger_enter", "trigger_exit"]:
            fail(f"trigger events: {[e.type for e in events]}")
        trig = [e for e in events if e.type == "trigger_enter"][0]
        if {trig.entity, trig.other} != {zone, box_b} or trig.other_than(zone) != box_b:
            fail("trigger event carried the wrong entities")
        if any(e.type == "collision_exit" for e in events):
            fail("a resting body must not report an exit")
        # ---- on-screen result -----------------------------------------------------------------
        img = grab()
        for (x, y), want in {(100, 275): RED[:3], (100, 295): GRAY[:3], (300, 275): GREEN[:3], (200, 150): (0, 0, 0)}.items():
            if px_at(img, x, y) != want:
                fail(f"pixel {(x, y)} = {px_at(img, x, y)}, want {want}")
        # ---- render interpolation --------------------------------------------------------------
        if len(samples) < 8:
            fail(f"only {len(samples)} interpolation samples")
        for observed, expected, cur, alpha in samples:
            if abs(observed - expected) > 1.5:
                fail(f"drawn x={observed}, expected {expected:.1f} (step pos {cur:.1f}, alpha {alpha:.2f})")
        moved = [s for s in samples if 0.25 < s[3] < 0.75 and abs(s[0] - s[2]) >= 3]
        if not moved:
            fail(f"no sample proves interpolation (alphas: {[round(s[3], 2) for s in samples]})")
        print(f"OK physics window: {len(samples)} interpolation samples, "
              f"max error {max(abs(o - e) for o, e, _, _ in samples):.2f}px, "
              f"{len(moved)} clearly interpolated; {len(events)} events")
        raise Done()


try:
    game.run()
except Done:
    pass
