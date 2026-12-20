import pytest
import pyxora as px


@pytest.fixture(autouse=True)
def clean():
    px.world.clear()
    yield
    px.world.clear()


def sheet_texture(w=32, h=16):
    return px.Texture.from_rgba(w, h, bytes((255, 255, 255, 255)) * (w * h))


# ---- SpriteSheet --------------------------------------------------------------------------

def test_sheet_grid_indexing_and_rows():
    s = px.SpriteSheet(sheet_texture(32, 16), 8, 8)
    assert (s.columns, s.rows, len(s), s.frame_size) == (4, 2, 8, (8, 8))
    assert s[0] == (0, 0, 8, 8) and s[5] == (8, 8, 8, 8) and s[-1] == (24, 8, 8, 8)
    assert s.frame(2, 1) == (16, 8, 8, 8)
    assert s.row(1) == [(0, 8, 8, 8), (8, 8, 8, 8), (16, 8, 8, 8), (24, 8, 8, 8)]
    assert s.frames(2, 3) == [(16, 0, 8, 8), (24, 0, 8, 8), (0, 8, 8, 8)]
    assert len(s.frames()) == 8 and s.texture.size == (32, 16)


def test_sheet_margin_and_spacing():
    # 2 margin, 1 spacing, 6x6 frames: columns (34 - 4 + 1) // 7 = 4, rows (17 - 4 + 1) // 7 = 2
    s = px.SpriteSheet(sheet_texture(34, 17), 6, 6, margin=2, spacing=1)
    assert (s.columns, s.rows) == (4, 2)
    assert s[0] == (2, 2, 6, 6) and s[1] == (9, 2, 6, 6) and s[4] == (2, 9, 6, 6)


@pytest.mark.parametrize("args", [(0, 8), (8, 0), (64, 8), (8, 64), (-1, 8)])
def test_sheet_rejects_bad_frame_sizes(args):
    with pytest.raises(ValueError):
        px.SpriteSheet(sheet_texture(32, 16), *args)


def test_sheet_index_errors():
    s = px.SpriteSheet(sheet_texture(32, 16), 8, 8)
    for bad in [lambda: s[8], lambda: s[-9], lambda: s.frame(4, 0), lambda: s.frame(0, 2),
                lambda: s.row(2), lambda: s.frames(7, 5), lambda: s.frames(9)]:
        with pytest.raises(IndexError):
            bad()


# ---- Clip -----------------------------------------------------------------------------------

def test_clip_validation_and_properties():
    c = px.Clip([(0, 0, 8, 8), (8, 0, 8, 8)], fps=4, mode="once")
    assert (len(c), c.fps, c.mode, c.duration) == (2, 4, "once", 0.5)
    for args, kw in [(([],), {}), (([(0, 0, 0, 8)],), {}), (([(-1, 0, 8, 8)],), {}),
                     (([(0, 0, float("nan"), 8)],), {}), (([(0, 0, 8, 8)],), dict(fps=0)),
                     (([(0, 0, 8, 8)],), dict(mode="spin"))]:
        with pytest.raises(ValueError):
            px.Clip(*args, **kw)


# ---- Animator ------------------------------------------------------------------------------

def animated(clips, **kw):
    e = px.Entity()
    e.add(px.Sprite(sheet_texture(32, 16)))
    e.add(px.Animator(clips, **kw))
    return e


def walk(mode="loop", fps=10.0):
    s = px.SpriteSheet(sheet_texture(32, 16), 8, 8)
    return px.Clip(s.row(0), fps=fps, mode=mode)


def test_autoplay_applies_frames_and_resizes_the_sprite():
    e = animated({"walk": walk()})
    assert (e.animator.current, e.animator.playing, e.animator.frame) == ("walk", True, 0)
    px.world.update_animations(0.0)
    assert e.sprite.region == (0, 0, 8, 8) and e.sprite.size == (8, 8)
    px.world.update_animations(0.1)
    assert e.sprite.region == (8, 0, 8, 8)
    px.world.update_animations(0.25)
    assert e.sprite.region == (24, 0, 8, 8) and e.animator.frame == 3
    px.world.update_animations(0.1)
    assert e.animator.frame == 0, "loops"


def test_resize_can_be_disabled_and_autoplay_off_starts_idle():
    e = animated({"walk": walk()}, autoplay=False, resize=False)
    px.world.update_animations(1.0)
    assert e.animator.current is None and e.animator.playing is False and e.sprite.region is None
    e.animator.play("walk")
    px.world.update_animations(0.0)
    assert e.sprite.region == (0, 0, 8, 8) and e.sprite.size == (32, 16), "size left alone"
    with pytest.raises(ValueError, match="no clip selected"):
        animated({"a": walk()}, autoplay=False).animator.__setattr__("playing", True)


def test_start_clip_selection_and_validation():
    e = animated({"idle": walk(), "run": walk()}, start="run")
    assert e.animator.current == "run" and e.animator.clips() == ["idle", "run"]
    with pytest.raises(ValueError, match="not in clips"):
        px.Animator({"idle": walk()}, start="fly")
    with pytest.raises(ValueError):
        px.Animator({"idle": "not a clip"})
    with pytest.raises(ValueError):
        px.Animator({"idle": walk()}, speed=-1)


def test_once_clip_reports_animation_finished_once():
    e = animated({"hit": walk("once")})
    events = []
    for _ in range(20):
        events += px.world.update_animations(0.05)
    assert [(ev.type, ev.clip, ev.entity) for ev in events] == [("animation_finished", "hit", e)]
    assert e.animator.finished and not e.animator.playing and e.sprite.region == (24, 0, 8, 8)
    e.animator.play("hit")  # a finished clip always starts over
    assert not e.animator.finished and e.animator.playing
    events = []
    for _ in range(20):
        events += px.world.update_animations(0.05)
    assert len(events) == 1


def test_ping_pong_and_speed():
    e = animated({"bounce": walk("ping_pong", fps=1.0)}, speed=2.0)
    seen = []
    for _ in range(8):
        px.world.update_animations(0.5)  # 1 s of clip time per step at speed 2
        seen.append(e.animator.frame)
    assert seen == [1, 2, 3, 2, 1, 0, 1, 2]
    e.animator.speed = 0
    px.world.update_animations(10)
    assert e.animator.frame == seen[-1]


def test_play_same_clip_continues_unless_restart():
    e = animated({"a": walk(), "b": walk()})
    px.world.update_animations(0.25)
    e.animator.play("a")
    assert e.animator.frame == 2
    e.animator.play("a", restart=True)
    assert e.animator.frame == 0
    px.world.update_animations(0.15)
    e.animator.play("b")
    assert (e.animator.current, e.animator.frame) == ("b", 0)


def test_unknown_clip_lists_the_available_names():
    e = animated({"idle": walk(), "run": walk()})
    with pytest.raises(ValueError) as err:
        e.animator.play("fly")
    assert "fly" in str(err.value) and "idle" in str(err.value) and "run" in str(err.value)


def test_stop_pause_and_add_clip():
    e = animated({"a": walk()})
    px.world.update_animations(0.15)
    e.animator.stop()
    px.world.update_animations(5)
    assert e.animator.frame == 1 and not e.animator.playing
    e.animator.add_clip("b", px.Clip([(0, 8, 8, 8)], fps=1))
    e.animator.play("b")
    px.world.update_animations(0)
    assert e.sprite.region == (0, 8, 8, 8) and e.animator.clips() == ["a", "b"]


def test_out_of_bounds_frames_raise_instead_of_being_ignored():
    bad = px.Clip([(0, 0, 8, 8), (100, 0, 8, 8)], fps=10)
    e = animated({"bad": bad})
    px.world.update_animations(0.0)
    with pytest.raises(ValueError, match="frame 1"):
        px.world.update_animations(0.1)
    assert not e.animator.playing, "the broken animation is stopped, not retried every frame"
    px.world.update_animations(0.1)  # no repeated error


def test_animator_component_management():
    e = px.Entity()
    assert e.animator is None and not e.has(px.Animator)
    e.add(px.Animator({"a": walk()}))
    assert e.has(px.Animator) and px.world.query(px.Animator) == [e] and e.get(px.Animator) is not None
    view = e.animator
    assert e.remove(px.Animator) is True and e.remove(px.Animator) is False
    with pytest.raises(RuntimeError, match="Animator"):
        view.current
    e.add(px.Animator({"a": walk()}))
    e.destroy()
    with pytest.raises(px.InvalidEntityError):
        view.current
    assert px.world.query(px.Animator) == []


def test_animator_without_a_sprite_still_runs_and_reports():
    e = px.Entity()
    e.add(px.Animator({"hit": walk("once")}))
    events = [ev for _ in range(10) for ev in px.world.update_animations(0.05)]
    assert len(events) == 1 and events[0].entity == e


def test_update_animations_validates_dt():
    for bad in (-1, float("nan"), float("inf")):
        with pytest.raises(ValueError):
            px.world.update_animations(bad)


def test_game_accepts_the_animation_event_type():
    g = px.Game()

    @g.on("animation_finished")
    def handler(e):
        pass

    assert callable(handler)
