"""Entities: spawn many, move them in bulk, click to add one, Escape to quit."""
import random

import pyxora as px

game = px.Game(width=1280, height=720, title="Pyxora entities", fps=144)
game.clear_color = (0.06, 0.07, 0.1)

rng = random.Random(1)
tex = px.Texture.from_rgba(16, 16, bytes((90, 200, 120, 255)) * 256, filter="nearest")
tex_hot = px.Texture.from_rgba(16, 16, bytes((240, 100, 80, 255)) * 256, filter="nearest")

entities = px.world.spawn_many(
    [(rng.uniform(0, 1264), rng.uniform(0, 704)) for _ in range(500)], sprite=px.Sprite(tex)
)
velocity = {e: (rng.uniform(-80, 80), rng.uniform(-80, 80)) for e in entities}


@game.on_update
def update(dt):
    # Entities that were destroyed elsewhere would raise InvalidEntityError, so keep the list clean.
    alive = [e for e in entities if e.alive]
    entities[:] = alive
    pos = px.world.positions(alive)               # one call for all positions...
    moved = []
    for (x, y), e in zip(pos, alive):
        vx, vy = velocity[e]
        x, y = x + vx * dt, y + vy * dt
        if not 0 <= x <= 1264:
            vx = -vx
        if not 0 <= y <= 704:
            vy = -vy
        velocity[e] = (vx, vy)
        moved.append((x, y))
    px.world.set_positions(alive, moved)          # ...and one call to write them back


@game.on("mouse_pressed")
def on_click(event):
    e = px.Entity(position=(event.x, event.y))
    e.add(px.Sprite(tex_hot, z_index=1))          # drawn above the green ones
    e.add(px.BoxCollider(16, 16))                 # data only until physics (v0.6)
    entities.append(e)
    velocity[e] = (rng.uniform(-80, 80), rng.uniform(-80, 80))


@game.on("key_pressed")
def on_key(event):
    if event.key == "Escape":
        raise SystemExit


@game.on_draw
def draw():
    px.world.draw()


game.run()
