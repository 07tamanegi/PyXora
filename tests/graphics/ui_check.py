"""UI, text and screen-space drawing in a real window, driven with synthetic mouse input."""
import os
import subprocess
import sys

import pyxora as px
from pyxora import ui

W, H = 800, 400
FONTS = ["/etc/alternatives/fonts-japanese-gothic.ttf", "/usr/share/fonts/truetype/fonts-japanese-gothic.ttf",
         "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"]


def fail(msg):
    print("FAIL:", msg)
    sys.exit(1)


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


def near(got, want, tol=3):
    return all(abs(g - c) <= tol for g, c in zip(got, want))


def expect(img, x, y, want, label, tol=3):
    got = at(img, x, y)
    if not near(got, want, tol):
        fail(f"{label}: pixel ({x},{y}) is {got}, want {want}")


def xdo(*a):
    subprocess.run(["xdotool", *a], check=True)


game = px.Game(width=W, height=H, title="UI check", fps=144, vsync=False)
game.clear_color = (0, 0, 0, 1)
jp_path = next((p for p in FONTS if os.path.isfile(p)), None)
jp = px.Font(jp_path) if jp_path else None

panel = ui.add(ui.Panel(50, 150, 200, 100, color=(0, 0, 1, 1), border=(1, 0, 0, 1), border_width=2))
bar = ui.add(ui.ProgressBar(50, 270, 200, 16, value=0.5, color=(0, 1, 0, 1), background=(0.2, 0.2, 0.2, 1), border=None))
clicks = []
button = ui.add(ui.Button("Go", 300, 150, 120, 32, on_click=clicks.append))
changes = []
slider = ui.add(ui.Slider(300, 220, 200, 20, on_change=lambda s: changes.append(round(s.value, 3))))
corner = ui.add(ui.Label("BR", -10, -10, size=16, color=(1, 0, 0, 1), anchor="bottom-right"))
wants = []

green_world = px.Sprite(px.Texture.from_rgba(100, 100, bytes((0, 255, 0, 255)) * 10000, filter="nearest"), position=(600, 60), z_index=100)


@game.on("mouse_pressed")
def on_press(e):
    wants.append(ui.wants_mouse())


@game.on_draw
def draw():
    green_world.draw()                                                # world, high z
    px.draw_rect(620, 80, 40, 40, (1, 0, 0, 1), screen=True, z_index=-100)   # UI, low z: still on top
    px.draw_text("-", (100, 100), size=16, color=(1, 1, 1, 1))
    if jp is not None:
        px.draw_text("日本語", (50, 330), size=32, font=jp)
    ui.draw()


class Done(Exception):
    pass


def script():
    win = subprocess.run(["xdotool", "search", "--name", "UI check"], capture_output=True, text=True).stdout.split()[-1]
    yield 25

    # ---- static drawing, pixel exact ------------------------------------------------------------
    img = grab()
    for x in range(100, 112):
        for y in (106, 107):
            expect(img, x, y, (255, 255, 255), "pixel font '-' bar")
    for x, y in [(112, 106), (112, 107), (99, 106), (100, 105), (111, 105), (100, 108), (111, 108)]:
        expect(img, x, y, (0, 0, 0), "pixel font '-' surroundings")
    expect(img, 100, 200, (0, 0, 255), "panel fill")
    expect(img, 50, 200, (255, 0, 0), "panel border (left edge)")
    expect(img, 51, 200, (255, 0, 0), "panel border (2 px wide)")
    expect(img, 52, 200, (0, 0, 255), "panel fill next to the border")
    expect(img, 100, 150, (255, 0, 0), "panel border (top edge)")
    expect(img, 149, 278, (0, 255, 0), "progress bar: last filled pixel")
    expect(img, 150, 278, (51, 51, 51), "progress bar: first empty pixel")
    expect(img, 50, 278, (0, 255, 0), "progress bar: first pixel")
    expect(img, 400, 229, (77, 84, 115), "slider track is visible against the background")
    expect(img, 630, 90, (255, 0, 0), "UI above the world despite a lower z-index")
    expect(img, 610, 70, (0, 255, 0), "world sprite beside it")
    if jp is not None:
        ink = [(x, y) for y in range(330, 366) for x in range(50, 150) if near(at(img, x, y), (255, 255, 255), 40)]
        if len(ink) < 150:
            fail(f"Japanese text drew only {len(ink)} bright pixels")
        stray = [(x, y) for y in range(318, 326) for x in range(50, 150) if at(img, x, y) != (0, 0, 0)]
        if stray:
            fail(f"Japanese text bled above its box: {stray[:3]}")
    base = {"normal": at(img, 303, 153)}
    if not near(base["normal"], (51, 59, 84)):
        fail(f"button normal colour {base['normal']}")

    # ---- button: hover, pressed, click, cancelled click -----------------------------------------
    xdo("mousemove", "330", "165")
    yield 15
    expect(grab(), 303, 153, (71, 84, 122), "button hover colour")
    xdo("mousedown", "1")
    yield 15
    expect(grab(), 303, 153, (36, 43, 66), "button pressed colour")
    if clicks:
        fail("the click fired on press instead of on release")
    xdo("mouseup", "1")
    yield 15
    if len(clicks) != 1 or clicks[0] is not button:
        fail(f"expected one click, got {clicks}")
    expect(grab(), 303, 153, (71, 84, 122), "button back to hover after the click")
    xdo("mousedown", "1")
    yield 10
    xdo("mousemove", "700", "350")
    yield 10
    expect(grab(), 303, 153, (51, 59, 84), "button not pressed while the cursor is away")
    xdo("mouseup", "1")
    yield 10
    if len(clicks) != 1:
        fail("releasing outside the button must cancel the click")

    # ---- slider drag, with capture and clamping ----------------------------------------------------
    xdo("mousemove", "306", "230")
    xdo("mousedown", "1")
    yield 10
    xdo("mousemove", "400", "230")
    yield 12
    if abs(slider.value - (400 - 306) / 188) > 0.02:
        fail(f"slider value {slider.value} after dragging to x=400")
    xdo("mousemove", "1100", "400")   # far outside the widget (and the window): the drag is captured
    yield 12
    if slider.value != 1.0:
        fail(f"slider should clamp to 1.0, is {slider.value}")
    expect(grab(), 494, 230, (230, 238, 255), "slider handle at the right end")
    xdo("mouseup", "1")
    yield 10
    if not changes or changes[-1] != 1.0:
        fail(f"on_change history {changes}")

    # ---- wants_mouse as seen by user handlers -----------------------------------------------------
    xdo("mousemove", "720", "330")
    yield 8
    xdo("mousedown", "1")
    xdo("mouseup", "1")
    yield 10
    if wants != [True, True, False] and wants[-1] is not False:
        fail(f"wants_mouse history {wants}")
    if wants[0] is not True:
        fail(f"the press on the button should have been UI-owned: {wants}")

    # ---- screen-space HUD survives a camera that has moved far away --------------------------------
    game.camera.position = (5000, 5000)
    yield 20
    img = grab()
    expect(img, 610, 70, (0, 0, 0), "the world sprite is gone with the camera far away")
    expect(img, 630, 90, (255, 0, 0), "the HUD rectangle does not depend on the camera")
    expect(img, 100, 200, (0, 0, 255), "UI panel unaffected by the camera")
    game.camera.reset()

    # ---- window resize moves anchored widgets ------------------------------------------------------
    img = grab()
    red_in = lambda im, x0, y0, x1, y1: sum(1 for y in range(y0, y1) for x in range(x0, x1) if near(at(im, x, y), (255, 0, 0), 20))
    if red_in(img, 758, 370, 790, 390) < 20:
        fail("the bottom-right label is not at its anchored position")
    xdo("windowsize", win, "600", "300")
    yield 30
    if ui.screen_size() != (600.0, 300.0):
        fail(f"UI screen size after resize: {ui.screen_size()}")
    img = grab()
    if red_in(img, 558, 270, 590, 290) < 20:
        fail("the anchored label did not follow the window resize")
    if red_in(img, 758, 370, 790, 390) != 0:
        fail("the label is still drawn at its old position")
    print(f"OK ui window: text, widgets, interaction, HUD and resize ({len(wants)} presses seen)")
    raise Done()


gen = script()
wait = 0


@game.on_update
def update(dt):
    global wait
    if wait > 0:
        wait -= 1
        return
    try:
        wait = next(gen)
    except StopIteration:
        pass


try:
    game.run()
except Done:
    pass
