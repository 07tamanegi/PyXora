import pytest
import pyxora as px


def solid(w=4, h=4, rgba=(255, 0, 0, 255)):
    return px.Texture.from_rgba(w, h, bytes(rgba) * (w * h))


def test_texture_properties():
    t = solid(8, 2)
    assert t.size == (8, 2) and t.width == 8 and t.height == 2


def test_texture_missing_file_raises():
    with pytest.raises(FileNotFoundError):
        px.Texture("does/not/exist.png")


def test_texture_bad_data_and_filter():
    with pytest.raises(ValueError):
        px.Texture.from_rgba(2, 2, b"\x00" * 3)
    with pytest.raises(ValueError):
        px.Texture.from_rgba(1, 1, b"\x00" * 4, filter="cubic")


def test_sprite_defaults_use_texture_size():
    s = px.Sprite(solid(16, 8), position=(10, 20))
    assert s.position == (10, 20) and s.size == (16, 8) and s.scale == (1, 1)
    s.x += 5
    assert s.position == (15, 20)


def test_sprite_scale_and_color_validation():
    s = px.Sprite(solid(), scale=2)
    assert s.scale == (2, 2)
    s.scale = (1, 3)
    assert s.scale == (1, 3)
    s.color = (1, 0.5, 0.25)
    assert s.color == (1, 0.5, 0.25, 1.0)
    with pytest.raises(ValueError):
        s.color = (1, 2)


def test_sprite_requires_texture_or_path():
    with pytest.raises(TypeError):
        px.Sprite(123)
    with pytest.raises(FileNotFoundError):
        px.Sprite("nope.png")


def test_draw_outside_on_draw_raises():
    with pytest.raises(RuntimeError, match="on_draw"):
        px.Sprite(solid()).draw()


def test_camera_defaults_and_validation():
    g = px.Game()
    c = g.camera
    assert c.position is None and c.zoom == 1.0 and c.rotation == 0.0
    c.zoom = 2.0
    assert g.camera.zoom == 2.0  # shared state
    with pytest.raises(ValueError):
        c.zoom = 0
    c.reset()
    assert g.camera.zoom == 1.0


def test_clear_color():
    g = px.Game()
    g.clear_color = (0, 0.5, 1)
    assert g.clear_color == (0, 0.5, 1, 1)
    with pytest.raises(ValueError):
        g.clear_color = (1, 1)


def test_sprite_region_validation_and_default_size():
    t = solid(80, 40)
    s = px.Sprite(t, region=(40, 0, 40, 40))
    assert s.size == (40, 40) and s.region == (40, 0, 40, 40)
    s.region = None
    assert s.region is None
    for bad in [(0, 0, 0, 10), (-1, 0, 10, 10), (70, 0, 20, 10), (0, 0, 10, 41)]:
        with pytest.raises(ValueError):
            px.Sprite(t, region=bad)
        with pytest.raises(ValueError):
            s.region = bad


def test_draw_sprites_outside_on_draw_raises():
    with pytest.raises(RuntimeError, match="on_draw"):
        px.draw_sprites([px.Sprite(solid())])
    with pytest.raises(TypeError):
        px.draw_sprites([object()])


def test_stats_defaults():
    st = px.Game().stats
    assert set(st) == {"draw_calls", "sprites_submitted", "sprites_drawn", "sprites_culled", "cpu_ms", "frame_ms", "alpha"}
    assert all(v == 0 for v in st.values())
