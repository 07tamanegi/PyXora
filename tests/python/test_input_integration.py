"""Real-window input tests: synthetic X11 input via xdotool inside Xvfb (Linux only)."""
import os
import shutil
import subprocess
import sys

import pytest

GRAPHICS = os.path.join(os.path.dirname(__file__), "..", "graphics")

pytestmark = pytest.mark.skipif(
    not (shutil.which("xvfb-run") and shutil.which("xdotool")),
    reason="needs xvfb-run and xdotool",
)


def run_script(name, *args):
    return subprocess.run(
        ["xvfb-run", "-a", "-s", "-screen 0 1280x720x24", sys.executable, os.path.join(GRAPHICS, name), *args],
        capture_output=True, text=True, timeout=180,
    )


# 30 fps: several fixed steps per frame; 60: ~1; 240: most frames run no fixed step.
@pytest.mark.parametrize("fps", ["30", "60", "240"])
def test_keyboard_mouse_and_events(fps):
    r = run_script("input_check.py", fps)
    assert r.returncode == 0 and f"OK fps={fps}" in r.stdout, r.stdout + r.stderr


def test_event_handler_exception_is_not_swallowed():
    r = run_script("input_check.py", "60", "raise")
    assert r.returncode == 0 and "OK raised" in r.stdout, r.stdout + r.stderr


def test_spec_example_runs_unchanged():
    r = run_script("spec_example_check.py")
    assert r.returncode == 0 and "OK spec example" in r.stdout, r.stdout + r.stderr
