"""Physics: click to drop boxes (left) or balls (right). Balls that touch the blue zone turn red.
Escape quits."""
import math
import random

import pyxora as px

W, H = 1000, 640
game = px.Game(width=W, height=H, title="Pyxora physics", fps=144)
game.clear_color = (0.06, 0.07, 0.1)
rng = random.Random(4)


def rect_texture(w, h, rgba):
    return px.Texture.from_rgba(w, h, bytes(rgba) * (w * h), filter="nearest")


def disc_texture(r, rgba):
    d, px_data = 2 * r, bytearray()
    for y in range(d):
        for x in range(d):
            inside = (x + 0.5 - r) ** 2 + (y + 0.5 - r) ** 2 <= r * r
            px_data += bytes(rgba) if inside else b"\x00\x00\x00\x00"
    return px.Texture.from_rgba(d, d, bytes(px_data))


def static_box(center, size, color):
    e = px.Entity(position=center)
    e.add(px.Sprite(rect_texture(*size, color), origin=(0.5, 0.5)))
    e.add(px.BoxCollider(*size, origin=(0.5, 0.5)))
    return e


static_box((W / 2, H - 10), (W, 20), (70, 80, 100, 255))            # floor
static_box((10, H / 2), (20, H), (70, 80, 100, 255))                # walls
static_box((W - 10, H / 2), (20, H), (70, 80, 100, 255))
static_box((300, 420), (260, 16), (90, 110, 140, 255))              # shelf

zone = px.Entity(position=(700, 520))                               # a trigger: reports, never blocks
zone.add(px.Sprite(rect_texture(160, 90, (40, 90, 200, 90)), origin=(0.5, 0.5)))
zone.add(px.BoxCollider(160, 90, origin=(0.5, 0.5), trigger=True))

BALL_TEX = disc_texture(12, (90, 200, 120, 255))
box_tex = rect_texture(24, 24, (230, 170, 60, 255))


def drop(position, ball):
    e = px.Entity(position=position)
    if ball:
        e.add(px.Sprite(BALL_TEX, origin=(0.5, 0.5)))
        e.add(px.CircleCollider(12))
        e.add(px.Rigidbody(restitution=0.6))
    else:
        e.add(px.Sprite(box_tex, origin=(0.5, 0.5)))
        e.add(px.BoxCollider(24, 24, origin=(0.5, 0.5)))
        e.add(px.Rigidbody(restitution=0.1, friction=0.6))
    e.rigidbody.velocity = (rng.uniform(-120, 120), 0)
    return e


for i in range(12):
    drop((rng.uniform(100, 900), rng.uniform(-300, 0)), ball=i % 2 == 0)


@game.on("mouse_pressed")
def on_click(e):
    drop((e.x, e.y), ball=e.button == "right")


@game.on("trigger_enter", "trigger_exit")
def on_zone(e):
    if not e.involves(zone):
        return
    other = e.other_than(zone)           # the order inside a pair is not meaningful
    if other.alive and other.has(px.Sprite):
        other.sprite.color = (1.0, 0.35, 0.35, 1.0) if e.type == "trigger_enter" else (1.0, 1.0, 1.0, 1.0)


@game.on("key_pressed")
def on_key(e):
    if e.key == "Escape":
        raise SystemExit


@game.on_draw
def draw():
    px.world.draw()


game.run()
