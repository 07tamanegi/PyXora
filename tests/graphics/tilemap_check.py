"""TileMap in a real window: correct tiles under camera moves, culling, and no seams."""
import subprocess
import sys

import pyxora as px

PALETTE = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 0)]
W, H = 640, 360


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


def count_black(img):
    w, data = img
    n = 0
    for y in range(H):
        row = data[y * w * 3:(y * w + W) * 3]
        n += sum(1 for i in range(0, len(row), 3) if row[i] == 0 and row[i + 1] == 0 and row[i + 2] == 0)
    return n


# 4 flat-colour tiles in a 32x8 tileset
pixels = b"".join(bytes(PALETTE[x // 8] + (255,)) for _ in range(8) for x in range(32))
sheet = px.SpriteSheet(px.Texture.from_rgba(32, 8, pixels, filter="nearest"), 8, 8)
N = 300
rows = [[(x + 2 * y) % 4 for x in range(N)] for y in range(N)]

game = px.Game(width=W, height=H, fps=144, vsync=False)
game.clear_color = (0, 0, 0, 1)
tm = px.TileMap.from_rows(sheet, rows, tile_size=(10, 10))            # 3000 x 3000 px, 90 000 tiles
state = {"map": tm, "n": 0}


class Done(Exception):
    pass


def check_tiles(label, map_, tx0, tx1, ty0, ty1):
    img = grab()
    checked = 0
    for ty in range(ty0, ty1):
        for tx in range(tx0, tx1):
            cx, cy = map_.tile_to_world(tx, ty)
            ts = map_.tile_size
            sx, sy = game.camera.world_to_screen(cx + ts[0] / 2, cy + ts[1] / 2)
            if 2 <= sx < W - 2 and 2 <= sy < H - 2:
                got, want = at(img, int(sx), int(sy)), PALETTE[map_[tx, ty]]
                if got != want:
                    fail(f"[{label}] tile ({tx},{ty}) at screen ({sx:.0f},{sy:.0f}) is {got}, want {want}")
                checked += 1
    if checked < 20:
        fail(f"[{label}] only {checked} tiles were checkable")
    return checked


@game.on_draw
def draw():
    state["n"] += 1
    n = state["n"]
    state["map"].draw()

    if n == 10:
        c = check_tiles("identity camera", state["map"], 0, 60, 0, 40)
        if not 0 < tm.last_drawn < 2500:
            fail(f"culling: drew {tm.last_drawn} of 90000 tiles")
        print(f"identity ok ({c} tiles), drew {tm.last_drawn} of {N * N}")
        game.camera.position = (1500, 1500)
        game.camera.zoom = 2.0
    elif n == 18:
        c = check_tiles("moved + zoomed camera", state["map"], 130, 170, 140, 160)
        if not 0 < tm.last_drawn < 1500:
            fail(f"culling at zoom 2: drew {tm.last_drawn}")
        print(f"camera ok ({c} tiles), drew {tm.last_drawn}")
        # fractional tile size + fractional camera + fractional zoom: any black pixel is a seam
        state["map"] = px.TileMap.from_rows(sheet, rows, tile_size=(10.3, 10.3))
        game.camera.position = (1234.567, 987.654)
        game.camera.zoom = 1.37
    elif n == 26:
        black = count_black(grab())
        if black:
            fail(f"{black} background pixels showed through between tiles (fractional sizes)")
        print("no seams with fractional size/camera/zoom")
        game.camera.rotation = 17.0
    elif n == 34:
        black = count_black(grab())
        if black:
            fail(f"{black} background pixels showed through between tiles (rotated camera)")
        print("no seams with a rotated camera")
        raise Done()


try:
    game.run()
except Done:
    print("OK tilemap window")
