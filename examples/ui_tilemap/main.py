"""TileMap + physics + UI.

  Left / Right   push the ball          Space   jump (only while it touches the floor)
  Slider         camera zoom            Button  put the ball back          Escape  quit
The map is 200x40 tiles; only the tiles on screen are drawn.
"""
import random

import pyxora as px
from pyxora import ui

game = px.Game(width=960, height=540, title="Pyxora UI + TileMap", fps=144)
game.clear_color = (0.45, 0.7, 0.95)
TILE = 32


def make_tileset():
    """4 tiles: 0 = grass, 1 = dirt, 2 = stone, 3 = sky decoration (not solid)."""
    colors = [((70, 160, 70), (50, 120, 50)), ((130, 90, 50), (110, 75, 40)), ((120, 120, 130), (95, 95, 105)), ((255, 255, 255), (235, 245, 255))]
    data = bytearray()
    for y in range(16):
        for tile in range(4):
            for x in range(16):
                a, b = colors[tile]
                data += bytes((a if (x // 4 + y // 4) % 2 == 0 else b) + (255,))
    return px.Texture.from_rgba(64, 16, bytes(data), filter="nearest")


sheet = px.SpriteSheet(make_tileset(), 16, 16)
rng = random.Random(7)
COLS, ROWS = 200, 40
terrain = []
height = 28
for x in range(COLS):
    height = min(max(height + rng.choice([-1, 0, 0, 0, 1]), 22), 33)
    terrain.append(height)

world_map = px.TileMap(sheet, COLS, ROWS, tile_size=(TILE, TILE), z_index=-10)
for x, top in enumerate(terrain):
    world_map.set(x, top, 0)
    world_map.fill_rect(x, top + 1, 1, 3, 1)
    world_map.fill_rect(x, top + 4, 1, ROWS - top - 4, 2)
world_map.solid = [0, 1, 2]
colliders = world_map.build_colliders()
print(f"{COLS * ROWS} tiles -> {len(colliders)} merged static colliders")

ball_tex = px.Texture.from_rgba(24, 24, bytes(b"".join(
    bytes((230, 70, 70, 255)) if (x - 12) ** 2 + (y - 12) ** 2 <= 121 else b"\x00\x00\x00\x00" for y in range(24) for x in range(24))))
START = (TILE * 5, TILE * 10)
ball = px.Entity(position=START)
ball.add(px.Sprite(ball_tex, origin=(0.5, 0.5)))
ball.add(px.CircleCollider(12))
ball.add(px.Rigidbody(restitution=0.2, friction=0.8))

# ---- UI ------------------------------------------------------------------------------------------
panel = ui.add(ui.Panel(10, 10, 230, 140, layout="vertical", padding=10, spacing=8))
stats = panel.add(ui.Label("", size=12, max_width=210))  # wraps instead of overflowing the panel
zoom_label = panel.add(ui.Label("Zoom 1.0x", size=12))
zoom = panel.add(ui.Slider(width=210, height=20, minimum=0.5, maximum=2.0, value=1.0, step=0.1,
                           on_change=lambda s: setattr(zoom_label, "text", f"Zoom {s.value:.1f}x")))
panel.add(ui.Button("Reset ball", width=210, height=28, on_click=lambda b: reset_ball()))
ui.add(ui.Label("arrows: move   space: jump", -10, -10, size=16, anchor="bottom-right", color=(0, 0, 0, 1)))


def reset_ball():
    ball.transform.position = START
    ball.rigidbody.velocity = (0, 0)


@game.on_fixed_update
def control(dt):
    dx = px.key.is_down("Right") - px.key.is_down("Left")
    ball.rigidbody.apply_force(dx * 2400, 0)
    if px.key.is_pressed("Space") and px.physics.contacts(ball, triggers=False):
        ball.rigidbody.apply_impulse(0, -520)


@game.on_update
def follow(dt):
    game.camera.zoom = zoom.value
    x, y = ball.transform.position
    game.camera.position = (x, y)
    shown = world_map.last_drawn
    stats.text = f"{shown} of {COLS * ROWS} tiles drawn, ball x={x:.0f}"


@game.on("key_pressed")
def quit_on_escape(e):
    if e.key == "Escape":
        raise SystemExit


@game.on_draw
def draw():
    world_map.draw()
    px.world.draw()
    ui.draw()


game.run()
