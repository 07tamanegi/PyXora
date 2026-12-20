import os
import shutil
import subprocess
import sys

import pytest

SCRIPT = os.path.join(os.path.dirname(__file__), "..", "graphics", "render_check.py")


@pytest.mark.skipif(
    not (shutil.which("xvfb-run") and shutil.which("import")),
    reason="needs xvfb-run and ImageMagick `import`",
)
def test_pixels_on_screen():
    r = subprocess.run(
        ["xvfb-run", "-a", "-s", "-screen 0 1280x720x24", sys.executable, SCRIPT],
        capture_output=True, text=True, timeout=120,
    )
    assert r.returncode == 0 and "OK" in r.stdout, r.stdout + r.stderr


@pytest.mark.skipif(
    not (shutil.which("xvfb-run") and shutil.which("import")),
    reason="needs xvfb-run and ImageMagick `import`",
)
def test_ecs_entities_on_screen():
    script = os.path.join(os.path.dirname(__file__), "..", "graphics", "ecs_render_check.py")
    r = subprocess.run(
        ["xvfb-run", "-a", "-s", "-screen 0 1280x720x24", sys.executable, script],
        capture_output=True, text=True, timeout=120,
    )
    assert r.returncode == 0 and "OK ecs render" in r.stdout, r.stdout + r.stderr
