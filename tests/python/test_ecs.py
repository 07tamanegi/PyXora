import pytest
import pyxora as px


@pytest.fixture(autouse=True)
def clean_world():
    px.world.clear()
    yield
    px.world.clear()


def tex(w=4, h=4, rgba=(255, 0, 0, 255)):
    return px.Texture.from_rgba(w, h, bytes(rgba) * (w * h))


# ---- lifecycle & handles -------------------------------------------------------------------

def test_entity_defaults_and_count():
    e = px.Entity()
    assert e.alive and px.world.count == 1 and len(px.world) == 1
    assert e.transform.position == (0.0, 0.0) and e.transform.rotation == 0.0 and e.transform.scale == (1.0, 1.0)


def test_spec_example_5_5():
    player = px.Entity()
    player.transform.position = (100, 100)
    player.add(px.Sprite(tex()))
    player.add(px.BoxCollider(32, 32))
    assert player.transform.position == (100, 100)
    assert player.has(px.Sprite) and player.has(px.BoxCollider)
    assert player.collider.size == (32, 32)


def test_destroy_invalidates_the_handle_and_raises_a_specific_exception():
    e = px.Entity(position=(5, 6))
    e.destroy()
    assert not e.alive and px.world.count == 0
    with pytest.raises(px.InvalidEntityError):
        e.transform
    with pytest.raises(px.InvalidEntityError):
        e.add(px.BoxCollider(1, 1))
    with pytest.raises(px.InvalidEntityError):
        e.destroy()
    assert issubclass(px.InvalidEntityError, RuntimeError)
    assert "destroyed" in repr(e)


def test_stale_wrapper_never_reaches_the_entity_that_reuses_its_slot():
    old = px.Entity(position=(1, 1))
    old.destroy()
    new = px.Entity(position=(2, 2))
    assert new.alive and not old.alive
    assert old != new and old.id != new.id
    with pytest.raises(px.InvalidEntityError):
        old.transform.position = (99, 99)
    assert new.transform.position == (2, 2)


def test_views_obtained_before_destroy_also_raise_afterwards():
    e = px.Entity()
    e.add(px.Sprite(tex()))
    t, s = e.transform, e.sprite
    e.destroy()
    with pytest.raises(px.InvalidEntityError):
        t.x
    with pytest.raises(px.InvalidEntityError):
        s.alpha = 0.5


def test_equality_and_hash():
    a = px.Entity()
    a2 = next(x for x in px.world.entities() if x == a)
    assert a == a2 and hash(a) == hash(a2)
    assert len({a, a2, px.Entity()}) == 2


def test_dropping_a_wrapper_does_not_destroy_the_entity():
    px.Entity()  # wrapper discarded immediately
    assert px.world.count == 1


def test_world_clear_invalidates_everything():
    es = [px.Entity() for _ in range(5)]
    px.world.clear()
    assert px.world.count == 0 and not any(e.alive for e in es)


# ---- components ---------------------------------------------------------------------------

def test_add_sprite_copies_appearance_but_not_position():
    s = px.Sprite(tex(8, 4), position=(500, 500), scale=2, color=(1, 0.5, 0.25, 0.75), z_index=3, origin=(0.5, 0.5))
    e = px.Entity(position=(10, 20))
    e.add(s)
    assert e.transform.position == (10, 20), "the Sprite's own position must not move the entity"
    ref = e.sprite
    assert ref.size == (16, 8)  # sprite scale is baked into the component size
    assert (ref.z_index, ref.origin, ref.color) == (3, (0.5, 0.5), (1, 0.5, 0.25, 0.75))
    # value semantics: editing the original afterwards does not change the entity
    s.z_index = 99
    s.color = (0, 0, 0, 0)
    assert e.sprite.z_index == 3 and e.sprite.color == (1, 0.5, 0.25, 0.75)


def test_sprite_ref_is_live_and_validates():
    e = px.Entity()
    e.add(px.Sprite(tex(10, 10)))
    e.sprite.alpha = 0.25
    e.sprite.visible = False
    e.sprite.region = (2, 2, 4, 4)
    assert (e.sprite.alpha, e.sprite.visible, e.sprite.region) == (0.25, False, (2, 2, 4, 4))
    with pytest.raises(ValueError):
        e.sprite.region = (8, 8, 5, 5)
    with pytest.raises(ValueError):
        e.sprite.color = (1, 2)
    e.sprite.texture = tex(20, 20)
    assert e.sprite.texture.size == (20, 20)
    e.sprite.region = (0, 0, 20, 20)
    with pytest.raises(ValueError):
        e.sprite.texture = tex(4, 4)  # smaller than the current region


def test_remove_has_get_and_transform_rules():
    e = px.Entity()
    assert e.sprite is None and e.collider is None
    assert e.get(px.Sprite) is None and e.has(px.Transform)
    e.add(px.Sprite(tex()))
    assert e.has(px.Sprite) and e.get(px.Sprite) is not None
    assert e.remove(px.Sprite) is True and e.remove(px.Sprite) is False
    assert not e.has(px.Sprite)
    with pytest.raises(ValueError, match="Transform"):
        e.remove(px.Transform)
    with pytest.raises(TypeError):
        e.has(int)
    with pytest.raises(TypeError, match="cannot add"):
        e.add("nope")


def test_add_transform_replaces_and_collider_validation():
    e = px.Entity(position=(1, 1))
    e.add(px.Transform(position=(7, 8), rotation=45, scale=(2, 3)))
    t = e.transform
    assert (t.position, t.rotation, t.scale) == ((7, 8), 45, (2, 3))
    t.scale = 4
    assert t.scale == (4, 4)
    with pytest.raises(ValueError):
        px.BoxCollider(0, 10)
    with pytest.raises(ValueError):
        px.BoxCollider(float("nan"), 10)
    e.add(px.BoxCollider(10, 20, offset=(1, 2)))
    e.collider.size = (30, 40)
    assert (e.collider.size, e.collider.offset) == ((30, 40), (1, 2))
    with pytest.raises(ValueError):
        e.collider.size = (-1, 5)


def test_transform_axis_properties():
    e = px.Entity()
    e.transform.x += 5
    e.transform.y -= 2
    e.transform.rotation = 30
    assert e.transform.position == (5, -2) and e.transform.rotation == 30


# ---- world queries & bulk ------------------------------------------------------------------

def test_query_and_entities():
    a, b, c = px.Entity(), px.Entity(), px.Entity()
    a.add(px.Sprite(tex()))
    b.add(px.Sprite(tex()))
    b.add(px.BoxCollider(1, 1))
    assert px.world.query(px.Sprite) == [a, b]
    assert px.world.query(px.BoxCollider) == [b]
    assert set(px.world.query(px.Transform)) == {a, b, c} == set(px.world.entities())
    a.destroy()
    assert px.world.query(px.Sprite) == [b]


def test_spawn_many_and_bulk_positions():
    es = px.world.spawn_many([(i, i * 2) for i in range(100)], sprite=px.Sprite(tex()))
    assert len(es) == 100 and px.world.count == 100 and all(e.has(px.Sprite) for e in es)
    assert px.world.positions(es)[7] == (7, 14)
    px.world.set_positions(es, [(1.5, 2.5)] * 100)
    assert all(e.transform.position == (1.5, 2.5) for e in es)


def test_bulk_set_positions_is_atomic_and_validates_lengths():
    a, b, c = px.Entity(), px.Entity(), px.Entity()
    b.destroy()
    with pytest.raises(px.InvalidEntityError):
        px.world.set_positions([a, b, c], [(9, 9)] * 3)
    assert a.transform.position == (0, 0) and c.transform.position == (0, 0), "nothing may be applied"
    with pytest.raises(ValueError, match="2 entities but 1 positions"):
        px.world.set_positions([a, c], [(1, 1)])
    with pytest.raises(px.InvalidEntityError):
        px.world.positions([a, b])


# ---- drawing --------------------------------------------------------------------------------

def test_draw_outside_on_draw_raises():
    e = px.Entity()
    with pytest.raises(RuntimeError, match="no Sprite"):
        e.draw()
    e.add(px.Sprite(tex()))
    with pytest.raises(RuntimeError, match="on_draw"):
        e.draw()
    with pytest.raises(RuntimeError, match="on_draw"):
        px.world.draw()
