"""User interface widgets drawn in screen space (spec §12.2 UI).

Widgets are positioned with an *anchor*: ``anchor="bottom-right", x=-10, y=-10`` puts the widget's
bottom-right corner 10 px inside the bottom-right corner of its parent (the window for top-level
widgets), and keeps it there when the window is resized.

Usage::

    panel = px.ui.Panel(20, 20, 220, 120, layout="vertical", padding=10, spacing=8)
    panel.add(px.ui.Label("Score: 0"))
    panel.add(px.ui.Button("Start", width=120, height=32, on_click=lambda b: print("go")))
    px.ui.add(panel)

    @game.on_draw
    def draw():
        px.ui.draw()

Mouse input reaches the widgets automatically through ``Game``. ``px.ui.wants_mouse`` tells your own
mouse handlers that the cursor is over the UI. Not implemented: keyboard focus / tab navigation,
text input fields, scrolling containers, drag and drop.
"""
from __future__ import annotations

import math
from typing import Callable, Sequence

from ._native import Font, draw_rect, draw_rect_outline, draw_text

__all__ = [
    "Button", "Checkbox", "Label", "Panel", "ProgressBar", "Slider", "Widget",
    "add", "clear", "draw", "handle_event", "hovered", "mouse_down", "mouse_move", "mouse_up",
    "remove", "reset", "screen_size", "set_screen_size", "wants_mouse", "widgets",
]

Color = Sequence[float]
Rect = tuple[float, float, float, float]

_ANCHORS: dict[str, tuple[float, float]] = {
    "top-left": (0.0, 0.0), "top": (0.5, 0.0), "top-right": (1.0, 0.0),
    "left": (0.0, 0.5), "center": (0.5, 0.5), "right": (1.0, 0.5),
    "bottom-left": (0.0, 1.0), "bottom": (0.5, 1.0), "bottom-right": (1.0, 1.0),
}

_screen: tuple[float, float] = (800.0, 600.0)
_default_font: Font | None = None


def _font(font: Font | None) -> Font:
    global _default_font
    if font is not None:
        return font
    if _default_font is None:
        _default_font = Font.default()
    return _default_font


def set_screen_size(width: float, height: float) -> None:
    """Tell the UI the window size (``Game`` does this at start-up and on every resize)."""
    global _screen
    if not (math.isfinite(width) and math.isfinite(height) and width > 0 and height > 0):
        raise ValueError("screen size must be finite and greater than 0")
    _screen = (float(width), float(height))


def screen_size() -> tuple[float, float]:
    return _screen


def _check_number(name: str, v: float, *, positive: bool = False, non_negative: bool = False) -> float:
    if not isinstance(v, (int, float)) or isinstance(v, bool) or not math.isfinite(v):
        raise ValueError(f"{name} must be a finite number")
    if positive and v <= 0:
        raise ValueError(f"{name} must be greater than 0")
    if non_negative and v < 0:
        raise ValueError(f"{name} must be >= 0")
    return float(v)


def _check_color(name: str, c: Color) -> tuple[float, ...]:
    if len(c) not in (3, 4) or not all(isinstance(v, (int, float)) and math.isfinite(v) for v in c):
        raise ValueError(f"{name} must be (r, g, b) or (r, g, b, a) with numbers in 0.0..=1.0")
    return tuple(float(v) for v in c)


# ---- widgets --------------------------------------------------------------------------------------

class Widget:
    """Base class. ``x, y`` are offsets from the anchor; ``width, height`` the size in pixels."""

    blocks_mouse = True  # whether the mouse is "over the UI" when it is above this widget

    def __init__(
        self, x: float = 0.0, y: float = 0.0, width: float = 0.0, height: float = 0.0, *,
        anchor: str = "top-left", visible: bool = True, enabled: bool = True,
    ) -> None:
        if anchor not in _ANCHORS:
            raise ValueError(f"anchor must be one of {sorted(_ANCHORS)}, got {anchor!r}")
        self.x = _check_number("x", x)
        self.y = _check_number("y", y)
        self.width = _check_number("width", width, non_negative=True)
        self.height = _check_number("height", height, non_negative=True)
        self.anchor = anchor
        self.visible = visible
        self.enabled = enabled
        self.parent: Panel | None = None

    @property
    def size(self) -> tuple[float, float]:
        return (self.width, self.height)

    @property
    def rect(self) -> Rect:
        """Absolute ``(x, y, width, height)`` in window pixels (computed from the anchor)."""
        if self.parent is not None and self.parent.layout is not None:
            return self.parent._laid_out_rect(self)
        ref = self.parent.content_rect if self.parent is not None else (0.0, 0.0, *_screen)
        fx, fy = _ANCHORS[self.anchor]
        w, h = self.size
        return (ref[0] + fx * ref[2] + self.x - fx * w, ref[1] + fy * ref[3] + self.y - fy * h, w, h)

    def contains(self, px: float, py: float) -> bool:
        x, y, w, h = self.rect
        return x <= px < x + w and y <= py < y + h

    # -- to be overridden ----------------------------------------------------------------------
    def draw(self) -> None:
        raise NotImplementedError

    def _hit(self, px: float, py: float) -> "Widget | None":
        return self if self.visible and self.blocks_mouse and self.contains(px, py) else None

    def _on_press(self, px: float, py: float) -> None: ...
    def _on_drag(self, px: float, py: float) -> None: ...
    def _on_release(self, px: float, py: float, inside: bool) -> None: ...

    @property
    def is_hovered(self) -> bool:
        return _manager.hovered is self

    @property
    def is_pressed(self) -> bool:
        return _manager.pressed is self


class Panel(Widget):
    """A rectangle that contains other widgets. Child positions are relative to the panel's content
    area. With ``layout="vertical"`` / ``"horizontal"`` the children are stacked in order (their own
    ``x, y`` are ignored) with ``spacing`` between them and ``padding`` around them."""

    def __init__(
        self, x: float = 0.0, y: float = 0.0, width: float = 100.0, height: float = 100.0, *,
        color: Color | None = (0.08, 0.09, 0.13, 0.92), border: Color | None = (0.35, 0.38, 0.5, 1.0),
        border_width: float = 1.0, layout: str | None = None, padding: float = 0.0, spacing: float = 0.0, **kw,
    ) -> None:
        super().__init__(x, y, width, height, **kw)
        if layout not in (None, "vertical", "horizontal"):
            raise ValueError("layout must be None, 'vertical' or 'horizontal'")
        self.color = None if color is None else _check_color("color", color)
        self.border = None if border is None else _check_color("border", border)
        self.border_width = _check_number("border_width", border_width, non_negative=True)
        self.layout = layout
        self.padding = _check_number("padding", padding, non_negative=True)
        self.spacing = _check_number("spacing", spacing, non_negative=True)
        self.children: list[Widget] = []

    @property
    def content_rect(self) -> Rect:
        x, y, w, h = self.rect
        p = self.padding
        return (x + p, y + p, max(w - 2 * p, 0.0), max(h - 2 * p, 0.0))

    def add(self, child: Widget) -> Widget:
        if not isinstance(child, Widget):
            raise TypeError("only Widget objects can be added to a Panel")
        if child is self or self._is_inside(child):
            raise ValueError("a panel cannot contain itself")
        if child.parent is not None:
            child.parent.remove(child)
        else:
            _manager._detach(child)
        child.parent = self
        self.children.append(child)
        return child

    def _is_inside(self, other: Widget) -> bool:
        p = self.parent
        while p is not None:
            if p is other:
                return True
            p = p.parent
        return False

    def remove(self, child: Widget) -> None:
        self.children.remove(child)
        child.parent = None
        _manager._forget(child)

    def clear(self) -> None:
        for c in list(self.children):
            self.remove(c)

    def _laid_out_rect(self, child: Widget) -> Rect:
        x, y, _, _ = self.content_rect
        cursor = 0.0
        for c in self.children:
            if not c.visible:
                continue
            w, h = c.size
            if c is child:
                return (x + cursor, y, w, h) if self.layout == "horizontal" else (x, y + cursor, w, h)
            cursor += (w if self.layout == "horizontal" else h) + self.spacing
        return (x, y, *child.size)  # not (yet) a visible child: a harmless fallback

    def draw(self) -> None:
        if not self.visible:
            return
        x, y, w, h = self.rect
        if self.color is not None:
            draw_rect(x, y, w, h, self.color)
        if self.border is not None and self.border_width > 0:
            draw_rect_outline(x, y, w, h, self.border, self.border_width)
        for c in self.children:
            c.draw()

    def _hit(self, px: float, py: float) -> Widget | None:
        if not self.visible:
            return None
        for c in reversed(self.children):
            hit = c._hit(px, py)
            if hit is not None:
                return hit
        return self if self.blocks_mouse and self.contains(px, py) else None


class Label(Widget):
    """Text. Its size is measured from the text, so ``width``/``height`` are read-only here."""

    blocks_mouse = False

    def __init__(
        self, text: str = "", x: float = 0.0, y: float = 0.0, *, size: float = 16.0,
        color: Color = (1.0, 1.0, 1.0, 1.0), font: Font | None = None, align: str = "left",
        max_width: float | None = None, **kw,
    ) -> None:
        super().__init__(x, y, **kw)
        self.text = str(text)
        self.size_px = _check_number("size", size, positive=True)
        self.color = _check_color("color", color)
        self.font = font
        if align not in ("left", "center", "right"):
            raise ValueError("align must be 'left', 'center' or 'right'")
        self.align = align
        self.max_width = None if max_width is None else _check_number("max_width", max_width, positive=True)

    @property
    def size(self) -> tuple[float, float]:  # type: ignore[override]
        w, h = _font(self.font).measure(self.text, self.size_px, self.max_width)
        return (w, h)

    def draw(self) -> None:
        if self.visible and self.text:
            x, y, _, _ = self.rect
            draw_text(self.text, (x, y), self.size_px, self.color, _font(self.font), self.align, self.max_width)


_BUTTON_COLORS = {
    "normal": (0.20, 0.23, 0.33, 1.0), "hover": (0.28, 0.33, 0.48, 1.0), "pressed": (0.14, 0.17, 0.26, 1.0),
    "disabled": (0.15, 0.15, 0.17, 1.0), "border": (0.45, 0.5, 0.65, 1.0), "text": (1.0, 1.0, 1.0, 1.0),
    "text_disabled": (0.5, 0.5, 0.55, 1.0),
}


class Button(Widget):
    """A push button. ``on_click(button)`` runs when the left mouse button is pressed *and* released
    over it (releasing elsewhere cancels the click). Disabled buttons ignore the mouse."""

    def __init__(
        self, text: str = "", x: float = 0.0, y: float = 0.0, width: float = 120.0, height: float = 32.0, *,
        on_click: Callable[["Button"], object] | None = None, size: float = 16.0,
        font: Font | None = None, colors: dict[str, Color] | None = None, **kw,
    ) -> None:
        super().__init__(x, y, width, height, **kw)
        if on_click is not None and not callable(on_click):
            raise TypeError("on_click must be callable")
        self.text = str(text)
        self.on_click = on_click
        self.size_px = _check_number("size", size, positive=True)
        self.font = font
        self.colors = dict(_BUTTON_COLORS)
        for k, v in (colors or {}).items():
            if k not in _BUTTON_COLORS:
                raise ValueError(f"unknown button colour {k!r}; valid: {sorted(_BUTTON_COLORS)}")
            self.colors[k] = _check_color(k, v)

    @property
    def state(self) -> str:
        if not self.enabled:
            return "disabled"
        if self.is_pressed and self.is_hovered:
            return "pressed"
        return "hover" if self.is_hovered else "normal"

    def draw(self) -> None:
        if not self.visible:
            return
        x, y, w, h = self.rect
        c = self.colors
        draw_rect(x, y, w, h, c[self.state])
        draw_rect_outline(x, y, w, h, c["border"], 1.0)
        if self.text:
            font = _font(self.font)
            tw, th = font.measure(self.text, self.size_px)
            draw_text(self.text, (x + (w - tw) / 2, y + (h - th) / 2), self.size_px,
                      c["text"] if self.enabled else c["text_disabled"], font)

    def _on_release(self, px: float, py: float, inside: bool) -> None:
        if inside and self.enabled and self.on_click is not None:
            self.on_click(self)


class ProgressBar(Widget):
    """A horizontal bar filled to ``value`` (0.0 .. 1.0)."""

    blocks_mouse = False

    def __init__(
        self, x: float = 0.0, y: float = 0.0, width: float = 200.0, height: float = 16.0, *, value: float = 0.0,
        color: Color = (0.3, 0.75, 0.4, 1.0), background: Color = (0.1, 0.1, 0.13, 1.0),
        border: Color | None = (0.45, 0.5, 0.65, 1.0), **kw,
    ) -> None:
        super().__init__(x, y, width, height, **kw)
        self.value = value
        self.color = _check_color("color", color)
        self.background = _check_color("background", background)
        self.border = None if border is None else _check_color("border", border)

    @property
    def value(self) -> float:
        return self._value

    @value.setter
    def value(self, v: float) -> None:
        self._value = min(max(_check_number("value", v), 0.0), 1.0)

    def draw(self) -> None:
        if not self.visible:
            return
        x, y, w, h = self.rect
        draw_rect(x, y, w, h, self.background)
        fill = round(w * self._value)
        if fill > 0:
            draw_rect(x, y, fill, h, self.color)
        if self.border is not None:
            draw_rect_outline(x, y, w, h, self.border, 1.0)


class Slider(Widget):
    """A horizontal slider. Dragging it sets ``value`` (in ``minimum .. maximum``, rounded to ``step``
    if given) and calls ``on_change(slider)`` when the user changes it."""

    HANDLE = 12.0

    def __init__(
        self, x: float = 0.0, y: float = 0.0, width: float = 200.0, height: float = 20.0, *,
        minimum: float = 0.0, maximum: float = 1.0, value: float = 0.0, step: float | None = None,
        on_change: Callable[["Slider"], object] | None = None, **kw,
    ) -> None:
        super().__init__(x, y, width, height, **kw)
        minimum, maximum = _check_number("minimum", minimum), _check_number("maximum", maximum)
        if maximum <= minimum:
            raise ValueError("maximum must be greater than minimum")
        if step is not None:
            _check_number("step", step, positive=True)
        if on_change is not None and not callable(on_change):
            raise TypeError("on_change must be callable")
        self.minimum, self.maximum, self.step, self.on_change = minimum, maximum, step, on_change
        self.value = value

    @property
    def value(self) -> float:
        return self._value

    @value.setter
    def value(self, v: float) -> None:
        v = min(max(_check_number("value", v), self.minimum), self.maximum)
        if self.step:
            v = min(self.minimum + round((v - self.minimum) / self.step) * self.step, self.maximum)
        self._value = v

    def _set_from_x(self, px: float) -> None:
        x, _, w, _ = self.rect
        usable = max(w - self.HANDLE, 1.0)
        t = min(max((px - x - self.HANDLE / 2) / usable, 0.0), 1.0)
        old = self._value
        self.value = self.minimum + t * (self.maximum - self.minimum)
        if self._value != old and self.on_change is not None:
            self.on_change(self)

    def _on_press(self, px: float, py: float) -> None:
        if self.enabled:
            self._set_from_x(px)

    def _on_drag(self, px: float, py: float) -> None:
        if self.enabled:
            self._set_from_x(px)

    def draw(self) -> None:
        if not self.visible:
            return
        x, y, w, h = self.rect
        draw_rect(x, y + h / 2 - 2, w, 4, (0.3, 0.33, 0.45, 1.0))  # visible on the default dark panel
        t = (self._value - self.minimum) / (self.maximum - self.minimum)
        hx = x + t * max(w - self.HANDLE, 0.0)
        shade = (0.6, 0.65, 0.8, 1.0) if self.enabled else (0.35, 0.35, 0.4, 1.0)
        draw_rect(hx, y, self.HANDLE, h, (0.9, 0.93, 1.0, 1.0) if self.is_pressed or self.is_hovered else shade)


class Checkbox(Widget):
    """A box with a label. Clicking toggles ``checked`` and calls ``on_change(checkbox)``."""

    BOX = 16.0

    def __init__(
        self, text: str = "", x: float = 0.0, y: float = 0.0, *, checked: bool = False, size: float = 16.0,
        font: Font | None = None, on_change: Callable[["Checkbox"], object] | None = None, **kw,
    ) -> None:
        super().__init__(x, y, **kw)
        if on_change is not None and not callable(on_change):
            raise TypeError("on_change must be callable")
        self.text, self.checked, self.on_change, self.font = str(text), bool(checked), on_change, font
        self.size_px = _check_number("size", size, positive=True)

    @property
    def size(self) -> tuple[float, float]:  # type: ignore[override]
        tw, th = _font(self.font).measure(self.text, self.size_px) if self.text else (0.0, 0.0)
        return (self.BOX + (8.0 + tw if self.text else 0.0), max(self.BOX, th))

    def draw(self) -> None:
        if not self.visible:
            return
        x, y, w, h = self.rect
        by = y + (h - self.BOX) / 2
        draw_rect(x, by, self.BOX, self.BOX, (0.12, 0.13, 0.18, 1.0))
        draw_rect_outline(x, by, self.BOX, self.BOX, (0.7, 0.75, 0.9, 1.0) if self.is_hovered else (0.45, 0.5, 0.65, 1.0), 1.0)
        if self.checked:
            draw_rect(x + 4, by + 4, self.BOX - 8, self.BOX - 8, (0.4, 0.85, 0.5, 1.0))
        if self.text:
            draw_text(self.text, (x + self.BOX + 8, y + (h - _font(self.font).measure(self.text, self.size_px)[1]) / 2),
                      self.size_px, (1.0, 1.0, 1.0, 1.0) if self.enabled else (0.5, 0.5, 0.55, 1.0), _font(self.font))

    def _on_release(self, px: float, py: float, inside: bool) -> None:
        if inside and self.enabled:
            self.checked = not self.checked
            if self.on_change is not None:
                self.on_change(self)


# ---- manager -------------------------------------------------------------------------------------

class _Manager:
    def __init__(self) -> None:
        self.widgets: list[Widget] = []
        self.hovered: Widget | None = None
        self.pressed: Widget | None = None

    def _detach(self, w: Widget) -> None:
        if w in self.widgets:
            self.widgets.remove(w)

    def _forget(self, w: Widget) -> None:
        """Drop interaction state for a widget (and its descendants) that left the UI."""
        stack = [w]
        while stack:
            n = stack.pop()
            if self.hovered is n:
                self.hovered = None
            if self.pressed is n:
                self.pressed = None
            stack.extend(getattr(n, "children", ()))

    def hit_test(self, px: float, py: float) -> Widget | None:
        for w in reversed(self.widgets):
            hit = w._hit(px, py)
            if hit is not None:
                return hit
        return None


_manager = _Manager()


def add(widget: Widget) -> Widget:
    """Show a top-level widget (positioned relative to the window). Later widgets are on top."""
    if not isinstance(widget, Widget):
        raise TypeError("only Widget objects can be added to the UI")
    if widget.parent is not None:
        widget.parent.remove(widget)
    if widget not in _manager.widgets:
        _manager.widgets.append(widget)
    return widget


def remove(widget: Widget) -> None:
    _manager.widgets.remove(widget)
    _manager._forget(widget)


def clear() -> None:
    for w in list(_manager.widgets):
        remove(w)


def widgets() -> list[Widget]:
    return list(_manager.widgets)


def draw() -> None:
    """Draw every top-level widget (call from ``on_draw``)."""
    for w in _manager.widgets:
        w.draw()


def hovered() -> Widget | None:
    """The widget under the cursor, as of the last mouse move."""
    return _manager.hovered


def wants_mouse() -> bool:
    """True while the cursor is over a mouse-blocking widget or a widget is being pressed. Check it in
    your own ``mouse_pressed`` handler to ignore clicks that belong to the UI."""
    return _manager.hovered is not None or _manager.pressed is not None


def mouse_move(x: float, y: float) -> bool:
    """Feed a cursor position. Returns whether the UI consumes it."""
    _manager.hovered = _manager.hit_test(x, y)
    p = _manager.pressed
    if p is not None:
        p._on_drag(x, y)
    return _manager.hovered is not None or p is not None


def mouse_down(x: float, y: float, button: str = "left") -> bool:
    """Feed a button press. Returns whether the UI consumes it (it was over a blocking widget)."""
    _manager.hovered = _manager.hit_test(x, y)
    w = _manager.hovered
    if w is None:
        return False
    if button == "left" and w.enabled:
        _manager.pressed = w
        w._on_press(x, y)
    return True


def mouse_up(x: float, y: float, button: str = "left") -> bool:
    """Feed a button release (this is where a Button click fires)."""
    _manager.hovered = _manager.hit_test(x, y)
    if button != "left":
        return _manager.hovered is not None
    p, _manager.pressed = _manager.pressed, None
    if p is None:
        return _manager.hovered is not None
    p._on_release(x, y, _manager.hovered is p)
    return True


def handle_event(event) -> bool:
    """Route a ``pyxora.Event`` to the UI (``Game`` does this for you). Returns whether it was consumed."""
    t = event.type
    if t == "mouse_moved":
        return mouse_move(event.x, event.y)
    if t == "mouse_pressed":
        return mouse_down(event.x, event.y, event.button)
    if t == "mouse_released":
        return mouse_up(event.x, event.y, event.button)
    if t == "window_resized":
        set_screen_size(event.width, event.height)
    return False


def reset() -> None:
    """Remove all widgets and interaction state (useful in tests)."""
    clear()
    _manager.hovered = _manager.pressed = None

