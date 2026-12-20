"""Sprite animation, audio and scenes.

  1 / 2 / 3   switch the character's clip (idle / run / jump)   Space   play a beep
  Tab         switch between the two scenes                     Escape  quit
"""
import math
import struct
import wave
import tempfile
import os

import pyxora as px

game = px.Game(width=800, height=400, title="Pyxora animation + audio", fps=144)
game.clear_color = (0.07, 0.08, 0.11)


def make_sheet():
    """A procedurally drawn 8x3 sprite sheet (32x32 frames): a bouncing ball in three styles."""
    w, h = 8 * 32, 3 * 32
    data = bytearray(w * h * 4)
    colors = [(90, 200, 120), (240, 180, 60), (220, 90, 120)]
    for row in range(3):
        for col in range(8):
            phase = col / 8 * 2 * math.pi
            cy = 16 + (math.sin(phase) * (3 + 4 * row))
            r = 9 + (1.5 * math.cos(phase) if row == 0 else 0)
            for y in range(32):
                for x in range(32):
                    if (x - 16) ** 2 + (y - cy) ** 2 <= r * r:
                        o = (((row * 32 + y) * w) + col * 32 + x) * 4
                        data[o:o + 4] = bytes(colors[row] + (255,))
    return px.Texture.from_rgba(w, h, bytes(data), filter="nearest")


def make_beep():
    path = os.path.join(tempfile.mkdtemp(), "beep.wav")
    with wave.open(path, "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(44100)
        f.writeframes(b"".join(
            struct.pack("<h", int(9000 * math.sin(2 * math.pi * 660 * i / 44100) * (1 - i / 8820)))
            for i in range(8820)))
    return px.Sound(path)


sheet = px.SpriteSheet(make_sheet(), 32, 32)
beep = make_beep()


def build_stage(scene):
    hero = scene.create((360, 150), px.Sprite(sheet.texture), px.Animator({
        "idle": px.Clip(sheet.row(0), fps=8),
        "run": px.Clip(sheet.row(1), fps=14),
        "jump": px.Clip(sheet.row(2), fps=10, mode="once"),
    }), scale=3)
    scene.hero = hero
    px.audio.play(beep, volume=0.2)


def build_menu(scene):
    for i, row in enumerate(range(3)):
        scene.create((200 + i * 160, 160), px.Sprite(sheet.texture), px.Animator({"a": px.Clip(sheet.row(row), fps=6 + 4 * i, mode="ping_pong")}), scale=3)


stage = px.Scene("stage", build_stage)
menu = px.Scene("menu", build_menu)
px.scenes.switch(stage)


@game.on("key_pressed")
def on_key(e):
    hero = getattr(stage, "hero", None)
    if e.key == "Escape":
        raise SystemExit
    if e.key == "Tab":
        px.scenes.switch(menu if px.scenes.current is stage else stage)
    elif e.key == "Space":
        px.audio.play(beep)
    elif px.scenes.current is stage and hero is not None and hero.alive:
        clip = {"1": "idle", "2": "run", "3": "jump"}.get(e.key)
        if clip:
            hero.animator.play(clip)


@game.on("animation_finished")
def back_to_idle(e):
    if e.clip == "jump" and e.entity.alive:
        e.entity.animator.play("idle")


@game.on_draw
def draw():
    px.scenes.current.draw()


game.run()
