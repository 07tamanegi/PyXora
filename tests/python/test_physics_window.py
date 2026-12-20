import os
import shutil
import subprocess
import sys

import pytest

SCRIPT = os.path.join(os.path.dirname(__file__), "..", "graphics", "physics_check.py")


@pytest.mark.skipif(
    not (shutil.which("xvfb-run") and shutil.which("import")),
    reason="needs xvfb-run and ImageMagick `import`",
)
def test_physics_runs_in_the_game_loop_with_events_and_interpolation():
    r = subprocess.run(
        ["xvfb-run", "-a", "-s", "-screen 0 1280x720x24", sys.executable, SCRIPT],
        capture_output=True, text=True, timeout=180,
    )
    assert r.returncode == 0 and "OK physics window" in r.stdout, r.stdout + r.stderr
