import os

import pytest
import pyxora as px

FONT_CANDIDATES = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/etc/alternatives/fonts-japanese-gothic.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
]


def system_font():
    return next((p for p in FONT_CANDIDATES if os.path.isfile(p)), None)


def test_default_font_measures_monospace():
    f = px.Font.default()
    assert f.is_pixel_font
    assert f.measure("Hello", 16) == (80, 20)
    assert f.measure("Hello\nWorld!", 8) == (48, 20)
    assert f.line_height(8) == 10
    assert f.measure("aaa bbb ccc", 8, max_width=48) == (48, 30), "aaa / bbb / ccc"
    assert f.measure("aaa bbb", 8, max_width=56) == (56, 10), "a line that fits exactly is not wrapped"
    assert f.measure("", 16) == (0, 0)
    assert f.measure("a\nb", 8, line_spacing=2.0) == (8, 40)


def test_has_glyph():
    f = px.Font.default()
    assert f.has_glyph("A") and f.has_glyph("あ") and f.has_glyph("é") and f.has_glyph(" ")
    assert not f.has_glyph("漢")
    for bad in ("", "ab"):
        with pytest.raises(ValueError):
            f.has_glyph(bad)


def test_font_errors(tmp_path):
    with pytest.raises(FileNotFoundError):
        px.Font(str(tmp_path / "nope.ttf"))
    bad = tmp_path / "bad.ttf"
    bad.write_bytes(b"not a font")
    with pytest.raises(ValueError, match="invalid font"):
        px.Font(str(bad))
    with pytest.raises(ValueError):
        px.Font(str(tmp_path))  # a directory


@pytest.mark.parametrize("kw", [dict(size=0), dict(size=-3), dict(size=float("nan")), dict(max_width=0),
                                dict(max_width=-1), dict(line_spacing=0)])
def test_measure_validates(kw):
    with pytest.raises(ValueError):
        px.Font.default().measure("x", **kw)


@pytest.mark.skipif(system_font() is None, reason="no TrueType font installed")
def test_truetype_font_measures_proportionally():
    f = px.Font(system_font())
    assert not f.is_pixel_font
    assert f.measure("iiii", 24)[0] < f.measure("WWWW", 24)[0]
    assert f.has_glyph("A")
    assert f.line_height(20) > 15


def test_drawing_functions_need_on_draw():
    with pytest.raises(RuntimeError, match="on_draw"):
        px.draw_text("x", (0, 0))
    with pytest.raises(RuntimeError, match="on_draw"):
        px.draw_rect(0, 0, 10, 10, (1, 1, 1))
    with pytest.raises(RuntimeError, match="on_draw"):
        px.draw_rect_outline(0, 0, 10, 10, (1, 1, 1))
    with pytest.raises(RuntimeError, match="on_draw"):
        px.Sprite(px.Texture.from_rgba(1, 1, b"\xff" * 4)).draw(screen=True)


@pytest.mark.parametrize("call", [
    lambda: px.draw_text("x", (0, 0), size=0),
    lambda: px.draw_text("x", (0, 0), color=(1, 2)),
    lambda: px.draw_text("x", (0, 0), align="justify"),
    lambda: px.draw_text("x", (0, 0), max_width=-1),
    lambda: px.draw_text("x", (float("nan"), 0)),
    lambda: px.draw_rect(0, 0, -1, 5, (1, 1, 1)),
    lambda: px.draw_rect(float("inf"), 0, 5, 5, (1, 1, 1)),
    lambda: px.draw_rect(0, 0, 5, 5, (1, 1)),
    lambda: px.draw_rect_outline(0, 0, 5, 5, (1, 1, 1), thickness=0),
])
def test_drawing_arguments_are_validated_before_the_draw_check(call):
    with pytest.raises(ValueError):
        call()
