import pytest
import pyxora as px


def test_key_queries_default_to_false():
    assert px.key.is_down("D") is False
    assert px.key.is_pressed("space") is False
    assert px.key.is_released("LeftShift") is False
    assert px.key.down() == []


@pytest.mark.parametrize("name", ["d", "D", "Space", "left_shift", "Shift", "esc", "ArrowLeft", "F12", "page-up"])
def test_valid_key_names(name):
    assert px.key.is_down(name) is False  # no error


@pytest.mark.parametrize("name", ["", "Banana", "Ctrl+C", "ShiftLeftt"])
def test_unknown_key_name_raises_instead_of_returning_false(name):
    with pytest.raises(ValueError, match="px.key.names"):
        px.key.is_down(name)


def test_key_names_are_listed():
    names = px.key.names()
    assert {"A", "Space", "Left", "Shift", "F1", "0"} <= set(names)
    assert len(names) == len(set(names))


def test_mouse_defaults_and_validation():
    assert px.mouse.position == (0.0, 0.0) and px.mouse.delta == (0.0, 0.0) and px.mouse.wheel == (0.0, 0.0)
    assert px.mouse.is_down() is False and px.mouse.is_pressed("right") is False
    with pytest.raises(ValueError):
        px.mouse.is_down("leftt")


def test_gamepad_with_no_pad_is_inert_but_validates_names():
    assert px.gamepad.connected() == []
    assert px.gamepad.name() is None
    assert px.gamepad.is_down("south") is False and px.gamepad.axis("left_x") == 0.0
    with pytest.raises(ValueError):
        px.gamepad.is_down("banana")
    with pytest.raises(ValueError):
        px.gamepad.axis("left_z")
    assert "south" in px.gamepad.button_names() and "left_x" in px.gamepad.axis_names()


def test_on_decorator_validates_types_and_returns_function():
    g = px.Game()
    with pytest.raises(ValueError, match="key_pressd"):
        g.on("key_pressd")

    @g.on("key_pressed", "key_released")
    def handler(e):
        pass

    assert callable(handler)
    with pytest.raises(TypeError):
        g.on_event(42)
    with pytest.raises(TypeError):
        g.on("key_pressed")(42)


def test_camera_screen_world_roundtrip():
    g = px.Game(width=800, height=600)
    c = g.camera
    assert c.screen_to_world(400, 300) == pytest.approx((400, 300))  # identity by default
    c.position = (100, 100)
    c.zoom = 2
    wx, wy = c.screen_to_world(400, 300)
    assert (wx, wy) == pytest.approx((100, 100))
    sx, sy = c.world_to_screen(wx, wy)
    assert (sx, sy) == pytest.approx((400, 300))
