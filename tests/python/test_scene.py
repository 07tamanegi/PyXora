import pytest
import pyxora as px


@pytest.fixture(autouse=True)
def clean():
    px.world.clear()
    px.scenes.switch(None)
    yield
    px.scenes.switch(None)
    px.world.clear()


def tex():
    return px.Texture.from_rgba(4, 4, bytes((255, 0, 0, 255)) * 16)


def test_load_builds_and_unload_destroys():
    built = []

    def build(scene):
        built.append(scene.name)
        scene.create((10, 20), px.Sprite(tex()), px.Rigidbody())
        scene.create((30, 40))

    s = px.Scene("level1", build)
    assert not s.loaded and len(s) == 0
    s.load()
    assert s.loaded and built == ["level1"] and len(s) == 2 and px.world.count == 2
    a, b = s.entities
    assert a.transform.position == (10, 20) and a.has(px.Sprite) and a.has(px.Rigidbody) and not b.has(px.Sprite)
    assert a in s and "repr" and "Scene('level1', loaded, 2 entities)" == repr(s)
    s.unload()
    assert not s.loaded and px.world.count == 0 and not a.alive and not b.alive
    s.unload()  # idempotent


def test_unload_only_destroys_its_own_entities_and_runs_on_unload():
    log = []
    outsider = px.Entity()
    s = px.Scene("a", lambda sc: sc.create(), on_unload=lambda sc: log.append(sc.name)).load()
    mine = s.entities[0]
    s.unload()
    assert outsider.alive and not mine.alive and log == ["a"]


def test_entities_destroyed_elsewhere_are_forgotten():
    s = px.Scene("a", lambda sc: [sc.create(), sc.create(), sc.create()]).load()
    first = s.entities[0]
    first.destroy()
    assert len(s) == 2 and first not in s
    s.unload()
    assert px.world.count == 0


def test_add_and_remove_existing_entities():
    s = px.Scene("a").load()
    e = px.Entity()
    s.add(e)
    s.add(e)  # no duplicates
    assert len(s) == 1
    s.remove(e)
    s.unload()
    assert e.alive, "removed entities are not destroyed with the scene"
    dead = px.Entity()
    dead.destroy()
    with pytest.raises(ValueError):
        s.add(dead)


def test_a_failing_build_leaves_nothing_behind():
    def build(scene):
        scene.create((1, 1))
        scene.create((2, 2))
        raise RuntimeError("level data is corrupt")

    s = px.Scene("broken", build)
    with pytest.raises(RuntimeError, match="corrupt"):
        s.load()
    assert not s.loaded and px.world.count == 0 and len(s) == 0


def test_create_rolls_back_a_half_built_entity():
    s = px.Scene("a").load()
    with pytest.raises(TypeError):
        s.create((0, 0), px.Sprite(tex()), "not a component")
    assert px.world.count == 0 and len(s) == 0


def test_loading_twice_is_an_error_and_names_are_validated():
    s = px.Scene("a").load()
    with pytest.raises(RuntimeError, match="already loaded"):
        s.load()
    with pytest.raises(ValueError):
        px.Scene("")
    with pytest.raises(TypeError):
        px.Scene("x", build=42)
    with pytest.raises(TypeError):
        px.Scene("x", on_unload="nope")


def test_manager_switches_scenes():
    order = []
    a = px.Scene("a", lambda s: (order.append("load a"), s.create())[1], on_unload=lambda s: order.append("unload a"))
    b = px.Scene("b", lambda s: (order.append("load b"), s.create(), s.create())[2], on_unload=lambda s: order.append("unload b"))
    assert px.scenes.current is None
    px.scenes.switch(a)
    assert px.scenes.current is a and px.world.count == 1
    px.scenes.switch(b)
    assert order == ["load a", "unload a", "load b"], "the old scene goes before the new one loads"
    assert px.scenes.current is b and px.world.count == 2 and not a.loaded
    px.scenes.switch(b)  # switching to the active scene reloads it
    assert order[-2:] == ["unload b", "load b"] and px.world.count == 2
    px.scenes.switch(None)
    assert px.scenes.current is None and px.world.count == 0


def test_switch_to_a_broken_scene_leaves_no_active_scene():
    good = px.Scene("good", lambda s: s.create())
    bad = px.Scene("bad", lambda s: 1 / 0)
    px.scenes.switch(good)
    with pytest.raises(ZeroDivisionError):
        px.scenes.switch(bad)
    assert px.scenes.current is None and px.world.count == 0 and not good.loaded


def test_scene_draw_only_outside_on_draw_raises_with_a_clear_message():
    s = px.Scene("a", lambda sc: sc.create((0, 0), px.Sprite(tex()))).load()
    with pytest.raises(RuntimeError, match="on_draw"):
        s.draw()
    plain = px.Scene("b", lambda sc: sc.create()).load()
    plain.draw()  # nothing to draw is fine anywhere
