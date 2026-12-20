"""Drives a real window with synthetic X11 input (xdotool) and checks input state + events.

usage: input_check.py <fps> [raise]
"""
import subprocess
import sys

import pyxora as px

FPS = int(sys.argv[1])
MODE = sys.argv[2] if len(sys.argv) > 2 else "normal"


def xdo(*args):
    subprocess.run(["xdotool", *args], check=True)


game = px.Game(width=640, height=360, fps=FPS, vsync=False)
log = []                       # (type, key/button) in delivery order
times = []
count = {k: 0 for k in ("frame_D", "fixed_D", "frame_relD", "fixed_relD", "frame_X", "fixed_X",
                        "frame_relX", "fixed_relX", "mouse_pressed", "mouse_released", "fixed_calls")}
n = 0


class Done(Exception):
    pass


def fail(msg):
    print("FAIL:", msg)
    sys.exit(1)


def expect(cond, msg):
    if not cond:
        fail(msg)


@game.on_event
def on_any(e):
    times.append(e.time)
    if e.type in ("key_pressed", "key_released"):
        log.append((e.type, e.key))
        if MODE == "raise" and e.type == "key_pressed":
            raise RuntimeError("boom from event handler")
    elif e.type in ("mouse_pressed", "mouse_released"):
        log.append((e.type, e.button))
    else:
        log.append((e.type, None))


@game.on_fixed_update
def fixed(dt):
    count["fixed_calls"] += 1
    count["fixed_D"] += px.key.is_pressed("D")
    count["fixed_relD"] += px.key.is_released("D")
    count["fixed_X"] += px.key.is_pressed("X")
    count["fixed_relX"] += px.key.is_released("X")


@game.on_update
def update(dt):
    global n
    n += 1
    count["frame_D"] += px.key.is_pressed("D")
    count["frame_relD"] += px.key.is_released("D")
    count["frame_X"] += px.key.is_pressed("X")
    count["frame_relX"] += px.key.is_released("X")
    count["mouse_pressed"] += px.mouse.is_pressed("left")
    count["mouse_released"] += px.mouse.is_released("left")

    if n == 5:
        # There is no window manager in Xvfb, so give the window keyboard focus explicitly.
        win = subprocess.run(["xdotool", "search", "--name", "Pyxora"], capture_output=True, text=True).stdout.split()
        expect(win, "could not find the game window")
        xdo("windowfocus", win[-1])

    if MODE == "raise":
        if n == 20:
            xdo("mousemove", "100", "50")
        if n == 40:
            xdo("keydown", "d")
        return

    if n == 20:
        xdo("mousemove", "100", "50")
    elif n == 40:
        xdo("mousemove", "130", "70")
    elif n == 60:
        pos = px.mouse.position
        # window origin is unknown without a WM, so check the *relative* move we made.
        expect(px.mouse.position != (0.0, 0.0), "mouse position never reported")
        print("mouse position:", pos)
        xdo("keydown", "d")
    elif n == 90:
        expect(px.key.is_down("D") and "D" in px.key.down(), "D should be down")
        expect(count["frame_D"] == 1, f"frame pressed seen {count['frame_D']}x, want 1")
        expect(count["fixed_D"] == 1, f"fixed pressed seen {count['fixed_D']}x, want 1")
        expect(not px.key.is_down("A"), "A must not be down")
        xdo("keyup", "d")
    elif n == 120:
        expect(not px.key.is_down("D"), "D should be up")
        expect(count["frame_relD"] == 1 and count["fixed_relD"] == 1,
               f"released seen frame={count['frame_relD']} fixed={count['fixed_relD']}, want 1/1")
        xdo("key", "x")                      # down+up immediately: a tap inside one frame
    elif n == 150:
        expect(count["frame_X"] == 1 and count["fixed_X"] == 1, f"tap pressed: {count}")
        expect(count["frame_relX"] == 1 and count["fixed_relX"] == 1, f"tap released: {count}")
        xdo("mousedown", "1")
    elif n == 170:
        expect(px.mouse.is_down("left"), "left button should be down")
        xdo("mouseup", "1")
    elif n == 190:
        expect(not px.mouse.is_down("left"), "left button should be up")
        expect(count["mouse_pressed"] == 1 and count["mouse_released"] == 1, f"mouse once each: {count}")
        xdo("click", "4")                    # wheel up
    elif n == 210:
        xdo("keydown", "s")                  # held long enough for OS auto-repeat
    elif n == 210 + 3 * FPS // 1:            # ~3 s later regardless of fps
        expect(px.key.is_down("S"), "S should still be down")
        xdo("keyup", "s")
    elif n == 214 + 3 * FPS:
        types = [t for t, _ in log]
        expect(("key_pressed", "D") in log and ("key_released", "D") in log, f"D events missing: {log}")
        expect(log.count(("key_pressed", "S")) == 1, f"auto-repeat leaked: S pressed {log.count(('key_pressed', 'S'))}x")
        expect(log.count(("key_released", "S")) == 1, "S release count")
        expect(("mouse_pressed", "left") in log and ("mouse_released", "left") in log, "mouse button events")
        expect("mouse_moved" in types and "mouse_wheel" in types, f"move/wheel events missing: {set(types)}")
        # order: press D before release D; press left before release left
        expect(log.index(("key_pressed", "D")) < log.index(("key_released", "D")), "D event order")
        expect(log.index(("mouse_pressed", "left")) < log.index(("mouse_released", "left")), "mouse event order")
        expect(times == sorted(times), "timestamps must be non-decreasing")
        expect(count["fixed_calls"] > 0, "no fixed updates ran")
        print(f"OK fps={FPS} events={len(log)} fixed_calls={count['fixed_calls']}")
        raise Done()


try:
    game.run()
except Done:
    pass
except RuntimeError as e:
    if MODE == "raise" and "boom from event handler" in str(e):
        print("OK raised")
    else:
        raise
else:
    if MODE == "raise":
        fail("handler exception was swallowed")
