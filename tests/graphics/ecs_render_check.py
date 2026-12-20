"""Draws ECS entities in a real window and verifies pixels. Run via tests/python/test_render.py."""
import subprocess
import sys

import pyxora as px


def solid(rgba, w=40, h=40):
    return px.Texture.from_rgba(w, h, bytes(rgba) * (w * h), filter="nearest")


def grab():
    out = subprocess.run(["import", "-window", "root", "-depth", "8", "ppm:-"], check=True, capture_output=True).stdout
    parts = out.split(b"\n", 3)
    w, _ = map(int, parts[1].split())
    assert parts[2].strip() == b"255"
    return w, parts[3]


def check(label, expected):
    w, data = grab()
    for (x, y), want in expected.items():
        o = (y * w + x) * 3
        got = tuple(data[o:o + 3])
        if any(abs(g - c) > 2 for g, c in zip(got, want)):
            print(f"FAIL [{label}] at {(x, y)}: got {got}, want {want}")
            sys.exit(1)


RED, GREEN, BLUE = (255, 0, 0, 255), (0, 255, 0, 255), (0, 0, 255, 255)
game = px.Game(width=640, height=360, fps=60, vsync=False)
game.clear_color = (0, 0, 0, 1)

# Same z-index: registration order decides. red first, green second, blue has the lowest z.
red = px.Entity(position=(100, 100)); red.add(px.Sprite(solid(RED)))
green = px.Entity(position=(120, 120)); green.add(px.Sprite(solid(GREEN)))
blue = px.Entity(position=(110, 110)); blue.add(px.Sprite(solid(BLUE), z_index=-1))

bar = px.Entity(position=(400, 200), rotation=90)            # 40x20 bar rotated about its centre
bar.add(px.Sprite(solid((255, 255, 255, 255), 40, 20), origin=(0.5, 0.5)))
big = px.Entity(position=(500, 100), scale=3)                # 20x20 scaled to 60x60
big.add(px.Sprite(solid((255, 255, 0, 255), 20, 20)))
hidden = px.Entity(position=(300, 300)); hidden.add(px.Sprite(solid(RED)))
hidden.sprite.visible = False
cyan = px.Sprite(solid((0, 255, 255, 255)), position=(20, 300))   # standalone sprite mixes in fine

state = {"n": 0, "late": None}


class Done(Exception):
    pass


@game.on_draw
def draw():
    px.world.draw()
    cyan.draw()
    state["n"] += 1
    n = state["n"]
    if n == 30:
        check("initial", {
            (105, 105): (255, 0, 0),       # red only
            (125, 125): (0, 255, 0),       # green registered after red -> on top
            (112, 145): (0, 0, 255),       # blue (z=-1) shows where nothing else covers it
            (145, 145): (0, 255, 0),       # green above blue
            (400, 185): (255, 255, 255),   # bar rotated 90: tall...
            (385, 200): (0, 0, 0),         # ...and no longer wide
            (555, 155): (255, 255, 0),     # scale 3 -> 60x60
            (565, 155): (0, 0, 0),
            (310, 310): (0, 0, 0),         # invisible sprite is not drawn
            (30, 310): (0, 255, 255),      # standalone sprite
        })
        green.destroy()
    elif n == 60:
        check("after destroy", {
            (125, 125): (255, 0, 0),       # green is gone: red is on top again
            (155, 155): (0, 0, 0),
            (112, 145): (0, 0, 255),
        })
        stale = green
        late = px.Entity(position=(200, 250))                 # reuses green's slot
        late.add(px.Sprite(solid((255, 0, 255, 255))))
        assert late.alive and not stale.alive, "slot reuse must not resurrect the old handle"
        try:
            stale.transform.position = (0, 0)
        except px.InvalidEntityError:
            pass
        else:
            print("FAIL: stale handle accepted"); sys.exit(1)
        state["late"] = late
    elif n == 90:
        check("slot reuse", {(210, 260): (255, 0, 255), (125, 125): (255, 0, 0)})
        px.world.set_positions([red], [(300, 50)])            # bulk API
    elif n == 120:
        check("bulk move", {(310, 60): (255, 0, 0), (105, 105): (0, 0, 0)})
        px.world.clear()
    elif n == 150:
        check("cleared", {(310, 60): (0, 0, 0), (210, 260): (0, 0, 0), (30, 310): (0, 255, 255)})
        raise Done()


try:
    game.run()
except Done:
    print("OK ecs render")
