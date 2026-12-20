from types import SimpleNamespace

import pytest
import pyxora as px
from pyxora import ui


@pytest.fixture(autouse=True)
def clean():
    ui.reset()
    ui.set_screen_size(800, 600)
    yield
    ui.reset()
    ui.set_screen_size(800, 600)


def click(x, y, button="left"):
    ui.mouse_move(x, y)
    ui.mouse_down(x, y, button)
    return ui.mouse_up(x, y, button)


# ---- anchors & layout -----------------------------------------------------------------------------

@pytest.mark.parametrize("anchor,expected", [
    ("top-left", (0, 0)), ("top", (350, 0)), ("top-right", (700, 0)),
    ("left", (0, 275)), ("center", (350, 275)), ("right", (700, 275)),
    ("bottom-left", (0, 550)), ("bottom", (350, 550)), ("bottom-right", (700, 550)),
])
def test_anchors_place_the_matching_edge_of_the_widget(anchor, expected):
    w = ui.Panel(0, 0, 100, 50, anchor=anchor)
    assert w.rect == (*expected, 100, 50)


def test_offsets_and_resize():
    w = ui.Panel(-10, -20, 100, 50, anchor="bottom-right")
    assert w.rect == (690, 530, 100, 50)
    ui.set_screen_size(400, 300)
    assert w.rect == (290, 230, 100, 50), "an anchored widget follows the window size"
    assert ui.screen_size() == (400, 300)


def test_children_are_relative_to_the_panels_content_area():
    p = ui.Panel(100, 100, 300, 200, padding=10)
    c = p.add(ui.Panel(5, 5, 50, 50))
    assert c.rect == (115, 115, 50, 50) and p.content_rect == (110, 110, 280, 180)
    centred = p.add(ui.Panel(0, 0, 100, 40, anchor="center"))
    assert centred.rect == (110 + 140 - 50, 110 + 90 - 20, 100, 40)


def test_vertical_and_horizontal_stacks():
    v = ui.Panel(10, 10, 200, 300, layout="vertical", padding=5, spacing=4)
    a, b, c = (v.add(ui.Panel(width=100, height=h)) for h in (20, 30, 40))
    b.visible = False
    assert a.rect == (15, 15, 100, 20) and c.rect == (15, 15 + 20 + 4, 100, 40), "hidden children take no space"
    h = ui.Panel(0, 0, 400, 50, layout="horizontal", spacing=10)
    x, y = h.add(ui.Panel(width=60, height=20)), h.add(ui.Panel(width=80, height=20))
    assert x.rect[:2] == (0, 0) and y.rect[:2] == (70, 0)


def test_adding_reparents_and_rejects_cycles():
    a, b = ui.Panel(), ui.Panel()
    child = ui.Panel()
    a.add(child)
    b.add(child)
    assert child.parent is b and child not in a.children
    ui.add(child)
    assert child.parent is None and child in ui.widgets() and child not in b.children
    with pytest.raises(ValueError):
        a.add(a)
    a.add(b)
    with pytest.raises(ValueError, match="itself"):
        b.add(a)
    with pytest.raises(TypeError):
        a.add("not a widget")
    with pytest.raises(TypeError):
        ui.add(42)


def test_label_size_comes_from_the_text():
    lab = ui.Label("Hello", size=16)
    assert lab.size == (80, 20)
    lab.text = "Hi"
    assert lab.size == (32, 20)
    wrapped = ui.Label("aaa bbb ccc", size=8, max_width=48)  # 6 characters per line
    assert wrapped.size == (48, 30), "wrapped onto three lines: aaa / bbb / ccc"
    assert ui.Label("a\nb", size=8).size == (8, 20)


# ---- hit testing & input state -------------------------------------------------------------------

def test_topmost_widget_wins_and_labels_do_not_block():
    ui.add(ui.Panel(0, 0, 200, 200))
    top = ui.add(ui.Button("x", 50, 50, 100, 40))
    label = ui.add(ui.Label("over everything", 0, 0))
    ui.mouse_move(60, 60)
    assert ui.hovered() is top
    ui.mouse_move(2, 2)
    assert ui.hovered() is not label, "a Label never captures the mouse"
    assert ui.wants_mouse()
    ui.mouse_move(500, 500)
    assert ui.hovered() is None and not ui.wants_mouse()


def test_invisible_and_removed_widgets_are_not_hit():
    b = ui.add(ui.Button("x", 10, 10, 50, 50))
    b.visible = False
    assert not ui.mouse_move(20, 20)
    b.visible = True
    ui.mouse_move(20, 20)
    assert ui.hovered() is b
    ui.remove(b)
    assert ui.hovered() is None, "removing the hovered widget clears the hover"
    assert not ui.mouse_move(20, 20)


def test_panel_background_blocks_and_children_come_first():
    p = ui.add(ui.Panel(0, 0, 300, 300))
    btn = p.add(ui.Button("x", 10, 10, 50, 50))
    ui.mouse_move(20, 20)
    assert ui.hovered() is btn
    ui.mouse_move(200, 200)
    assert ui.hovered() is p
    ghost = ui.add(ui.Panel(400, 400, 50, 50))
    ghost.blocks_mouse = False
    assert not ui.mouse_move(420, 420)


# ---- button semantics -----------------------------------------------------------------------------

def test_click_needs_press_and_release_on_the_button():
    clicks = []
    b = ui.add(ui.Button("go", 100, 100, 80, 30, on_click=clicks.append))
    assert click(110, 110) is True and clicks == [b]
    # press on the button, release elsewhere: cancelled
    ui.mouse_move(110, 110); ui.mouse_down(110, 110); ui.mouse_move(500, 500); ui.mouse_up(500, 500)
    assert clicks == [b]
    # press elsewhere, release on the button: not a click
    ui.mouse_move(500, 500); ui.mouse_down(500, 500); ui.mouse_move(110, 110); ui.mouse_up(110, 110)
    assert clicks == [b]
    # press, drift out and back in, release inside: still a click
    ui.mouse_move(110, 110); ui.mouse_down(110, 110); ui.mouse_move(900, 900); ui.mouse_move(120, 110); ui.mouse_up(120, 110)
    assert clicks == [b, b]


def test_disabled_and_right_clicks_do_nothing_but_are_consumed():
    clicks = []
    b = ui.add(ui.Button("go", 100, 100, 80, 30, on_click=clicks.append))
    assert click(110, 110, "right") is True and clicks == [], "a right click over the UI belongs to the UI"
    b.enabled = False
    assert click(110, 110) is True and clicks == [], "disabled buttons still block the mouse"
    assert b.state == "disabled"


def test_button_state_follows_the_mouse():
    b = ui.add(ui.Button("go", 100, 100, 80, 30))
    assert b.state == "normal"
    ui.mouse_move(110, 110)
    assert b.state == "hover" and b.is_hovered
    ui.mouse_down(110, 110)
    assert b.state == "pressed" and b.is_pressed
    ui.mouse_move(900, 900)
    assert b.state == "normal", "dragged off: not shown as pressed"
    ui.mouse_up(900, 900)
    assert not b.is_pressed


def test_unhandled_input_is_not_consumed():
    assert ui.mouse_down(10, 10) is False and ui.mouse_up(10, 10) is False and ui.mouse_move(10, 10) is False


def test_an_exception_in_a_callback_propagates_and_leaves_the_ui_usable():
    def boom(_):
        raise RuntimeError("handler failed")

    b = ui.add(ui.Button("x", 0, 0, 50, 50, on_click=boom))
    ui.mouse_move(5, 5); ui.mouse_down(5, 5)
    with pytest.raises(RuntimeError, match="handler failed"):
        ui.mouse_up(5, 5)
    assert not b.is_pressed, "the press was released before the callback ran"


# ---- slider, checkbox, progress bar ---------------------------------------------------------------

def test_slider_maps_x_to_value_and_captures_the_drag():
    seen = []
    s = ui.add(ui.Slider(100, 100, 212, 20, minimum=0, maximum=100, on_change=lambda w: seen.append(round(w.value))))
    # track length is width - handle (12): x 106 .. 306
    ui.mouse_move(106, 110); ui.mouse_down(106, 110)
    assert s.value == 0
    ui.mouse_move(206, 110)
    assert s.value == pytest.approx(50)
    ui.mouse_move(900, 900)            # dragging continues outside the widget, clamped to the end
    assert s.value == 100
    ui.mouse_move(-50, 900)
    assert s.value == 0
    ui.mouse_up(-50, 900)
    assert seen == [50, 100, 0], "on_change only for real changes"
    ui.mouse_move(206, 110)
    assert s.value == 0, "no drag after release"


def test_slider_step_and_validation():
    s = ui.Slider(0, 0, 112, 20, minimum=0, maximum=10, step=2.5)
    for raw, want in [(0.9, 0.0), (1.3, 2.5), (6.1, 5.0), (9.9, 10.0), (99, 10.0), (-5, 0.0)]:
        s.value = raw
        assert s.value == want, (raw, s.value)
    for kw in [dict(minimum=1, maximum=1), dict(step=0), dict(on_change=3)]:
        with pytest.raises((ValueError, TypeError)):
            ui.Slider(0, 0, 100, 20, **kw)
    with pytest.raises(ValueError):
        s.value = float("nan")


def test_checkbox_toggles_on_click():
    changes = []
    c = ui.add(ui.Checkbox("Sound", 10, 10, on_change=lambda w: changes.append(w.checked)))
    assert c.checked is False and c.size[0] == 16 + 8 + 5 * 16
    click(12, 12)
    click(12, 12)
    assert changes == [True, False] and c.checked is False
    c.enabled = False
    click(12, 12)
    assert changes == [True, False]


def test_progress_bar_clamps_and_validates():
    p = ui.ProgressBar(value=2.0)
    assert p.value == 1.0
    p.value = -1
    assert p.value == 0.0
    p.value = 0.25
    assert p.value == 0.25
    with pytest.raises(ValueError):
        p.value = float("inf")
    with pytest.raises(ValueError):
        ui.ProgressBar(value="half")


# ---- validation -----------------------------------------------------------------------------------

@pytest.mark.parametrize("make", [
    lambda: ui.Panel(anchor="middle"),
    lambda: ui.Panel(width=-1),
    lambda: ui.Panel(x=float("nan")),
    lambda: ui.Panel(color=(1, 2)),
    lambda: ui.Panel(layout="grid"),
    lambda: ui.Label("x", size=0),
    lambda: ui.Label("x", align="justify"),
    lambda: ui.Label("x", max_width=-5),
    lambda: ui.Button("x", colors={"banana": (1, 1, 1)}),
    lambda: ui.Button("x", size=-1),
])
def test_bad_arguments_raise_value_errors(make):
    with pytest.raises(ValueError):
        make()


def test_callbacks_must_be_callable():
    with pytest.raises(TypeError):
        ui.Button("x", on_click="nope")
    with pytest.raises(TypeError):
        ui.Checkbox("x", on_change=3)


def test_screen_size_validation():
    for bad in [(0, 10), (10, -1), (float("nan"), 10)]:
        with pytest.raises(ValueError):
            ui.set_screen_size(*bad)


def test_draw_needs_on_draw():
    ui.add(ui.Panel(0, 0, 10, 10))
    with pytest.raises(RuntimeError, match="on_draw"):
        ui.draw()


# ---- events & Game ----------------------------------------------------------------------------------

def ev(type_, **kw):
    return SimpleNamespace(type=type_, x=kw.get("x"), y=kw.get("y"), button=kw.get("button"),
                           width=kw.get("width"), height=kw.get("height"))


def test_handle_event_routes_mouse_and_resize():
    clicks = []
    ui.add(ui.Button("go", 10, 10, 50, 30, on_click=clicks.append))
    assert ui.handle_event(ev("mouse_moved", x=20, y=20)) is True
    assert ui.handle_event(ev("mouse_pressed", x=20, y=20, button="left")) is True
    assert ui.handle_event(ev("mouse_released", x=20, y=20, button="left")) is True
    assert len(clicks) == 1
    assert ui.handle_event(ev("key_pressed")) is False
    assert ui.handle_event(ev("window_resized", width=1024.0, height=768.0)) is False
    assert ui.screen_size() == (1024, 768)


def test_game_feeds_the_ui_before_user_handlers():
    g = px.Game(width=1000, height=500)
    assert ui.screen_size() == (1000, 500)
    order = []
    ui.add(ui.Button("go", 0, 0, 100, 100, on_click=lambda b: order.append("ui click")))

    @g.on("mouse_pressed")
    def user(e):
        order.append(("user", ui.wants_mouse()))

    for e in (ev("mouse_moved", x=5, y=5), ev("mouse_pressed", x=5, y=5, button="left"), ev("mouse_released", x=5, y=5, button="left")):
        g._dispatch_event(e)
    assert order == [("user", True), "ui click"], "the UI saw the press first, so the handler can tell it was a UI click"
    g._dispatch_event(ev("mouse_moved", x=900, y=400))
    g._dispatch_event(ev("mouse_pressed", x=900, y=400, button="left"))
    assert order[-1] == ("user", False)
