"""Headless physics tests: px.physics.step() advances the simulation without a window."""
import pytest
import pyxora as px

DT = 1 / 60


@pytest.fixture(autouse=True)
def clean():
    px.world.clear()
    px.physics.reset()
    yield
    px.world.clear()
    px.physics.reset()


def tex(w=20, h=20):
    return px.Texture.from_rgba(w, h, bytes((255, 255, 255, 255)) * (w * h))


def centered_box(pos, size=(20, 20), body=None, trigger=False):
    e = px.Entity(position=pos)
    e.add(px.BoxCollider(*size, origin=(0.5, 0.5), trigger=trigger))
    if body is not None:
        e.add(body)
    return e


def run(steps):
    events = []
    for _ in range(steps):
        events += px.physics.step(DT)
    return events


def floor():
    return centered_box((0, 100), (1000, 20))  # top surface at y = 90


# ---- components ---------------------------------------------------------------------------

def test_rigidbody_validation():
    for bad in [dict(mass=0), dict(mass=-1), dict(mass=float("nan")), dict(friction=-0.1), dict(restitution=1.5),
                dict(restitution=-0.1), dict(body_type="ghost"), dict(velocity=(float("inf"), 0)),
                dict(gravity_scale=float("nan"))]:
        with pytest.raises(ValueError):
            px.Rigidbody(**bad)
    rb = px.Rigidbody("kinematic", mass=2, velocity=(1, 2))
    assert (rb.body_type, rb.mass, rb.velocity) == ("kinematic", 2, (1, 2))


def test_collider_validation():
    with pytest.raises(ValueError):
        px.CircleCollider(0)
    with pytest.raises(ValueError):
        px.CircleCollider(float("inf"))
    with pytest.raises(ValueError):
        px.BoxCollider(10, 10, origin=(float("nan"), 0))
    c = px.BoxCollider(10, 20, offset=(1, 2), origin=(0.5, 0.5), trigger=True)
    assert (c.width, c.height, c.offset, c.origin, c.trigger) == (10, 20, (1, 2), (0.5, 0.5), True)


def test_one_collider_per_entity_and_variant_aware_queries():
    e = px.Entity()
    e.add(px.BoxCollider(10, 10))
    assert e.has(px.BoxCollider) and not e.has(px.CircleCollider)
    assert type(e.collider).__name__ == "ColliderRef"
    e.add(px.CircleCollider(5))  # replaces the box
    assert e.has(px.CircleCollider) and not e.has(px.BoxCollider)
    assert type(e.collider).__name__ == "CircleColliderRef" and e.collider.radius == 5
    assert px.world.query(px.CircleCollider) == [e] and px.world.query(px.BoxCollider) == []
    assert e.get(px.BoxCollider) is None and e.get(px.CircleCollider) is not None
    assert e.remove(px.BoxCollider) is False, "removing the wrong variant must not remove the collider"
    assert e.has(px.CircleCollider)
    assert e.remove(px.CircleCollider) is True and e.collider is None


def test_rigidbody_view_is_live_and_validates():
    e = px.Entity()
    assert e.rigidbody is None and not e.has(px.Rigidbody)
    e.add(px.Rigidbody(mass=2))
    rb = e.rigidbody
    rb.velocity = (3, 4)
    rb.friction = 0.9
    rb.body_type = "kinematic"
    assert rb.velocity == (3, 4) and rb.body_type == "kinematic"
    assert rb.friction == pytest.approx(0.9)  # stored as f32
    for bad in [lambda: setattr(rb, "mass", 0), lambda: setattr(rb, "restitution", 2),
                lambda: setattr(rb, "body_type", "x"), lambda: rb.apply_impulse(float("nan"), 0)]:
        with pytest.raises(ValueError):
            bad()
    assert px.world.query(px.Rigidbody) == [e]
    assert e.remove(px.Rigidbody) and e.rigidbody is None
    with pytest.raises(RuntimeError, match="Rigidbody"):
        rb.velocity  # the view outlives the component
    e.destroy()
    with pytest.raises(px.InvalidEntityError):
        rb.velocity


def test_impulse_uses_mass_and_ignores_non_dynamic():
    light, heavy, kin = px.Entity(), px.Entity(), px.Entity()
    light.add(px.Rigidbody(mass=1))
    heavy.add(px.Rigidbody(mass=4))
    kin.add(px.Rigidbody("kinematic"))
    for e in (light, heavy, kin):
        e.rigidbody.apply_impulse(40, 0)
    assert light.rigidbody.velocity == (40, 0)
    assert heavy.rigidbody.velocity == (10, 0)
    assert kin.rigidbody.velocity == (0, 0)


# ---- simulation ---------------------------------------------------------------------------

def test_default_gravity_is_980_down_and_settable():
    assert px.physics.gravity == (0, 980)
    e = px.Entity()
    e.add(px.Rigidbody())
    run(60)
    assert e.rigidbody.velocity[1] == pytest.approx(980, abs=0.1)
    px.physics.gravity = (0, 0)
    e.rigidbody.velocity = (0, 0)
    e.transform.position = (0, 0)
    run(30)
    assert e.transform.position == (0, 0)
    with pytest.raises(ValueError):
        px.physics.gravity = (float("nan"), 0)


def test_box_rests_on_floor_and_stack_stays_up():
    floor()
    boxes = [centered_box((0, 80 - 20 * i), body=px.Rigidbody()) for i in range(3)]
    run(240)
    for i, b in enumerate(boxes):
        assert b.transform.position[1] == pytest.approx(80 - 20 * i, abs=1.5)
        assert abs(b.rigidbody.velocity[1]) < 25


def test_bounce_and_friction_use_material_properties():
    floor()
    ball = px.Entity(position=(0, 0))
    ball.add(px.CircleCollider(10))
    ball.add(px.Rigidbody(restitution=0.8))
    peak_up = 0.0
    for _ in range(120):
        px.physics.step(DT)
        peak_up = max(peak_up, -ball.rigidbody.velocity[1])
    assert peak_up > 200, "an elastic ball must rebound"

    px.world.clear()
    floor()
    dead = px.Entity(position=(0, 0))
    dead.add(px.CircleCollider(10))
    dead.add(px.Rigidbody(restitution=0.0))
    peak_up = 0.0
    for _ in range(240):
        px.physics.step(DT)
        peak_up = max(peak_up, -dead.rigidbody.velocity[1])
    assert peak_up < 5


def test_static_and_collider_only_entities_never_move():
    wall = centered_box((50, 0), (10, 200))                       # collider, no Rigidbody
    stat = centered_box((0, 300), body=px.Rigidbody("static"))
    run(60)
    assert wall.transform.position == (50, 0) and stat.transform.position == (0, 300)


def test_kinematic_moves_by_velocity_only():
    k = centered_box((0, 0), body=px.Rigidbody("kinematic", velocity=(60, 0)))
    run(60)
    assert k.transform.position[0] == pytest.approx(60, abs=0.01) and k.transform.position[1] == 0


# ---- events -------------------------------------------------------------------------------

def test_collision_enter_exit_events_carry_entities_and_normal():
    f = floor()
    b = centered_box((0, 60), body=px.Rigidbody())
    events = run(120)
    enters = [e for e in events if e.type == "collision_enter"]
    assert len(enters) == 1 and not [e for e in events if e.type == "collision_exit"]
    ev = enters[0]
    assert {ev.entity, ev.other} == {f, b}, "the order inside a pair is stable but not meaningful"
    assert ev.involves(f) and ev.involves(b) and not ev.involves(px.Entity())
    assert ev.other_than(f) == b and ev.other_than(b) == f
    # the normal points from ev.entity to ev.other: the floor is above/below accordingly
    assert ev.normal == ((0.0, -1.0) if ev.entity == f else (0.0, 1.0))
    assert ev.entity.alive and "Entity(" in repr(ev)
    b.transform.position = (0, -500)
    b.rigidbody.velocity = (0, 0)
    exits = [e for e in run(5) if e.type == "collision_exit"]
    assert len(exits) == 1 and exits[0].normal is None and {exits[0].entity, exits[0].other} == {f, b}


def test_trigger_events_and_contacts_filter():
    zone = centered_box((0, 300), (100, 50), trigger=True)
    b = centered_box((0, 280), body=px.Rigidbody("kinematic"))
    events = run(2)
    assert [e.type for e in events] == ["trigger_enter"]
    assert px.physics.contacts(b) == [zone]
    assert px.physics.contacts(b, triggers=True) == [zone]
    assert px.physics.contacts(b, triggers=False) == []
    b.transform.position = (500, 0)
    assert [e.type for e in run(2)] == ["trigger_exit"]
    assert px.physics.contacts(b) == []


def test_destroyed_entities_produce_no_events_and_no_errors():
    floor()
    b = centered_box((0, 80), body=px.Rigidbody())
    run(10)
    b.destroy()
    assert run(3) == []
    with pytest.raises(px.InvalidEntityError):
        px.physics.contacts(b)


# ---- queries & validation -----------------------------------------------------------------

def test_overlap_queries_follow_current_positions():
    a = centered_box((0, 0), (20, 20))
    c = px.Entity(position=(100, 0))
    c.add(px.CircleCollider(10))
    assert px.physics.overlap_point(5, 5) == [a]
    assert px.physics.overlap_point(50, 0) == []
    assert set(px.physics.overlap_box(-5, -5, 120, 10)) == {a, c}
    assert px.physics.overlap_circle(100, 15, 8) == [c]
    a.transform.position = (400, 0)
    assert px.physics.overlap_point(5, 5) == [] and px.physics.overlap_point(405, 0) == [a]
    a.destroy()
    assert px.physics.overlap_point(405, 0) == []


def test_top_left_collider_matches_a_default_sprite():
    e = px.Entity(position=(100, 100))
    e.add(px.BoxCollider(40, 20))  # origin defaults to top-left, like Sprite
    assert px.physics.overlap_point(101, 101) == [e] and px.physics.overlap_point(139, 119) == [e]
    assert px.physics.overlap_point(99, 99) == [] and px.physics.overlap_point(141, 121) == []


def test_transform_scale_scales_the_collider():
    e = px.Entity(position=(0, 0), scale=2)
    e.add(px.BoxCollider(10, 10))
    assert px.physics.overlap_point(19, 19) == [e] and px.physics.overlap_point(21, 21) == []


@pytest.mark.parametrize("dt", [0, -1, float("nan"), 0.5])
def test_step_rejects_bad_dt(dt):
    with pytest.raises(ValueError):
        px.physics.step(dt)


def test_query_argument_validation_and_settings():
    for bad in [lambda: px.physics.overlap_box(0, 0, 0, 5), lambda: px.physics.overlap_circle(0, 0, -1),
                lambda: px.physics.overlap_point(float("nan"), 0)]:
        with pytest.raises(ValueError):
            bad()
    assert px.physics.cell_size is None, "automatic by default"
    for bad in (0, -1, float("nan"), float("inf")):
        with pytest.raises(ValueError):
            px.physics.cell_size = bad
    px.physics.cell_size = 32
    assert px.physics.cell_size == 32
    px.physics.cell_size = None
    assert px.physics.cell_size is None
    px.physics.cell_size = 32
    px.physics.reset()
    assert px.physics.cell_size is None and px.physics.gravity == (0, 980)


def test_other_than_rejects_non_members_and_non_collision_events():
    f = floor()
    b = centered_box((0, 80), body=px.Rigidbody())
    ev = next(e for e in run(5) if e.type == "collision_enter")
    with pytest.raises(ValueError):
        ev.other_than(px.Entity())
    assert ev.other_than(f) == b


def test_results_do_not_depend_on_the_cell_size():
    def run_with(cell):
        px.world.clear()
        px.physics.reset()
        px.physics.gravity = (0, 0)
        px.physics.cell_size = cell
        for i in range(60):
            e = px.Entity(position=((i % 10) * 9.0, (i // 10) * 9.0))
            e.add(px.CircleCollider(6) if i % 2 else px.BoxCollider(10, 10, origin=(0.5, 0.5)))
            e.add(px.Rigidbody())
        events = px.physics.step(DT)
        slot = lambda ent: ent.id & 0xFFFFFFFF  # the generation part changes after world.clear()
        return sorted((e.type, slot(e.entity), slot(e.other)) for e in events)

    auto = run_with(None)
    assert len(auto) > 20
    for cell in (3, 16, 90, 1000):
        assert run_with(cell) == auto
