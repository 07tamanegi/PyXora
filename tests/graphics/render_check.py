"""Renders sprites in a real window and verifies on-screen pixels.
Run through tests/python/test_render.py (needs xvfb-run + ImageMagick `import`)."""
import subprocess
import sys

import pyxora as px


def solid(rgba, w=40, h=40):
    return px.Texture.from_rgba(w, h, bytes(rgba) * (w * h), filter="nearest")


def grab():
    out = subprocess.run(["import", "-window", "root", "-depth", "8", "ppm:-"], check=True, capture_output=True).stdout
    # P6\n<w> <h>\n255\n<data>
    parts = out.split(b"\n", 3)
    w, h = map(int, parts[1].split())
    assert parts[2].strip() == b"255", "expected 8-bit PPM"
    return w, parts[3]


def pixel(img, x, y):
    w, data = img
    o = (y * w + x) * 3
    return tuple(data[o:o + 3])


game = px.Game(width=640, height=360, fps=60, vsync=False)
game.clear_color = (0, 0, 0, 1)
red, green, blue = solid((255, 0, 0, 255)), solid((0, 255, 0, 255)), solid((0, 0, 255, 255))
# 80x40 atlas: left half red, right half blue.
atlas_px = b"".join((bytes((255, 0, 0, 255)) if x < 40 else bytes((0, 0, 255, 255))) for _ in range(40) for x in range(80))
atlas = px.Texture.from_rgba(80, 40, atlas_px, filter="nearest")
sprites = [
    px.Sprite(atlas, position=(500, 200), region=(40, 0, 40, 40)),   # right half only -> blue, 40x40
    px.Sprite(atlas, position=(560, 200), region=(0, 0, 40, 40)),    # left half only  -> red
    px.Sprite(red, position=(-500, -500)),                           # off-screen: must be culled
    px.Sprite(green, position=(120, 120), z_index=5),
    px.Sprite(red, position=(100, 100)),
    px.Sprite(blue, position=(130, 130), z_index=-1),
    px.Sprite(solid((255, 255, 255, 255), 40, 20), position=(400, 200), origin=(0.5, 0.5), rotation=90),
    px.Sprite(red, position=(500, 100), color=(1, 1, 1, 0.5)),
]
frame = 0


class Done(Exception):
    pass


def check(img, expected):
    for (x, y), want in expected.items():
        got = pixel(img, x, y)
        if any(abs(g - w) > 2 for g, w in zip(got, want)):
            print(f"FAIL at {(x, y)}: got {got}, want {want}")
            sys.exit(1)


@game.on_draw
def draw():
    global frame
    for s in sprites:
        s.draw()
    frame += 1
    # Wait a while: on a fast machine the window may not be mapped by the X server yet.
    if frame == 30:
        check(grab(), {
            (110, 110): (255, 0, 0),      # red only
            (125, 125): (0, 255, 0),      # green (z=5) above red although drawn first
            (165, 165): (0, 0, 255),      # blue only
            (145, 145): (0, 255, 0),      # green above blue (z=-1)
            (400, 185): (255, 255, 255),  # 40x20 bar rotated 90 deg is now tall
            (385, 200): (0, 0, 0),        # ...and no longer wide
            (510, 110): (128, 0, 0),      # 50% alpha over black
            (300, 300): (0, 0, 0),
            (520, 220): (0, 0, 255),      # atlas region (40,0,40,40) = blue half
            (580, 220): (255, 0, 0),      # atlas region (0,0,40,40) = red half
            (539, 220): (0, 0, 255),      # last pixel of the 40px sprite (no bleed from the red half)
            (541, 220): (0, 0, 0),        # gap between the two atlas sprites
        })
        st = game.stats
        assert st["sprites_submitted"] == 8 and st["sprites_culled"] == 1 and st["sprites_drawn"] == 7, st
        assert st["draw_calls"] >= 1 and st["cpu_ms"] > 0, st
        game.camera.position = (120, 120)
        game.camera.zoom = 2.0
    elif frame == 60:
        check(grab(), {
            (290, 150): (255, 0, 0), (330, 190): (0, 255, 0), (390, 250): (0, 255, 0),
            (279, 150): (0, 0, 0), (280, 150): (255, 0, 0),
        })
        # zoomed in: only red, green, blue are in view; the other 5 are culled.
        st = game.stats
        assert st["sprites_drawn"] == 3 and st["sprites_culled"] == 5, st
        raise Done()


try:
    game.run()
except Done:
    print("OK")
