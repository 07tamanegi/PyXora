import os
import shutil
import subprocess
import sys

import pytest

GRAPHICS = os.path.join(os.path.dirname(__file__), "..", "graphics")
needs_display = pytest.mark.skipif(
    not (shutil.which("xvfb-run") and shutil.which("import")),
    reason="needs xvfb-run and ImageMagick `import`",
)


def run(script, expect):
    r = subprocess.run(
        ["xvfb-run", "-a", "-s", "-screen 0 1280x720x24", sys.executable, os.path.join(GRAPHICS, script)],
        capture_output=True, text=True, timeout=180,
    )
    assert r.returncode == 0 and expect in r.stdout, r.stdout + r.stderr


@needs_display
def test_animation_frames_events_and_scene_drawing_on_screen():
    run("anim_scene_check.py", "OK anim+scene")


@needs_display
def test_sprites_from_one_file_share_a_texture_and_batch():
    run("batching_check.py", "OK batching")


@needs_display
def test_audio_runs_inside_the_game_loop():
    run("audio_check.py", "OK audio in loop")


@needs_display
def test_tilemap_tiles_culling_and_no_seams_on_screen():
    run("tilemap_check.py", "OK tilemap window")


@needs_display
def test_ui_text_widgets_and_screen_space_drawing_on_screen():
    import shutil as _sh

    if not _sh.which("xdotool"):
        pytest.skip("needs xdotool")
    run("ui_check.py", "OK ui window")
