import pytest
import pyxora as px


def test_version():
    assert px.__version__ == "0.8.0"


def test_defaults_and_properties():
    g = px.Game(width=800, height=600, title="T", fps=144)
    assert (g.width, g.height, g.title, g.fps) == (800, 600, "T", 144)
    assert g.vsync is True and g.running is False


@pytest.mark.parametrize("w,h", [(0, 10), (10, 0)])
def test_invalid_size(w, h):
    with pytest.raises(ValueError):
        px.Game(width=w, height=h)


def test_invalid_error_policy():
    with pytest.raises(ValueError):
        px.Game(on_error="ignore")


def test_callback_must_be_callable():
    g = px.Game()
    with pytest.raises(TypeError):
        g.on_update(123)


def test_decorator_returns_function():
    g = px.Game()

    @g.on_update
    def update(dt):
        pass

    assert callable(update)
