from __future__ import annotations

from typing import Callable, Literal, TypeVar

from . import _native, ui
from ._native import Camera, Event

_F = TypeVar("_F", bound=Callable[..., object])

EVENT_TYPES = frozenset({
    "key_pressed", "key_released", "mouse_pressed", "mouse_released",
    "mouse_moved", "mouse_wheel", "window_resized", "focus_changed",
    "collision_enter", "collision_exit", "trigger_enter", "trigger_exit", "animation_finished",
})


class Game:
    """Game window and main loop.

    Callbacks run on the main thread. ``on_update(dt)`` is called once per
    frame, ``on_fixed_update(dt)`` at a fixed 60 Hz, and ``on_draw()`` once
    per frame. Each ``on_*`` method can also be used as a decorator.

    ``fps=0`` removes the frame-rate cap. ``on_error`` controls what happens
    when a callback raises: ``"stop"`` ends the loop and re-raises the
    exception from :meth:`run`; ``"continue"`` prints it and keeps running.
    """

    def __init__(
        self,
        width: int = 1280,
        height: int = 720,
        title: str = "Pyxora",
        fps: int = 60,
        vsync: bool = True,
        on_error: Literal["stop", "continue"] = "stop",
    ) -> None:
        self._native = _native.Game(width, height, title, fps, vsync, on_error)
        # None = every event; otherwise handlers for one event type.
        self._event_handlers: dict[str | None, list[Callable[[Event], object]]] = {}
        # The UI always listens (mouse input, window size); user handlers run after it.
        ui.set_screen_size(width, height)
        self._native.on_event(self._dispatch_event)

    @property
    def width(self) -> int:
        return self._native.width

    @property
    def height(self) -> int:
        return self._native.height

    @property
    def title(self) -> str:
        return self._native.title

    @property
    def fps(self) -> int:
        return self._native.fps

    @property
    def vsync(self) -> bool:
        return self._native.vsync

    @property
    def running(self) -> bool:
        return self._native.running

    @property
    def camera(self) -> Camera:
        """The game camera (shared with the renderer)."""
        return self._native.camera

    @property
    def stats(self) -> dict[str, float]:
        """Measurements of the last rendered frame: draw_calls, sprites_submitted,
        sprites_drawn, sprites_culled, cpu_ms (callbacks + render, excluding the
        buffer-swap wait), frame_ms (time since the previous frame) and alpha (the
        fixed-step interpolation factor the frame was drawn with)."""
        return self._native.stats

    @property
    def clear_color(self) -> tuple[float, float, float, float]:
        """Background colour as (r, g, b, a) in 0.0..=1.0."""
        return self._native.clear_color

    @clear_color.setter
    def clear_color(self, value: tuple[float, ...]) -> None:
        self._native.clear_color = list(value)

    def on_event(self, callback: _F) -> _F:
        """Call ``callback(event)`` for every input/window event (once per frame,
        before fixed updates, in the order the OS reported them)."""
        return self._add_event_handler(None, callback)

    def on(self, *event_types: str) -> Callable[[_F], _F]:
        """Decorator: ``@game.on("key_pressed", "key_released")``.

        With no arguments it receives every event. Valid types: ``key_pressed``,
        ``key_released``, ``mouse_pressed``, ``mouse_released``, ``mouse_moved``,
        ``mouse_wheel``, ``window_resized``, ``focus_changed``, ``collision_enter``,
        ``collision_exit``, ``trigger_enter``, ``trigger_exit``, ``animation_finished``.
        """
        unknown = [t for t in event_types if t not in EVENT_TYPES]
        if unknown:
            raise ValueError(f"unknown event type(s) {unknown}; valid types: {sorted(EVENT_TYPES)}")

        def decorator(callback: _F) -> _F:
            if not callable(callback):
                raise TypeError("callback must be callable")
            for t in event_types or (None,):
                self._add_event_handler(t, callback)
            return callback

        return decorator

    def _add_event_handler(self, event_type: str | None, callback: _F) -> _F:
        if not callable(callback):
            raise TypeError("callback must be callable")
        self._event_handlers.setdefault(event_type, []).append(callback)
        return callback

    def _dispatch_event(self, event: Event) -> None:
        ui.handle_event(event)
        for handler in (*self._event_handlers.get(None, ()), *self._event_handlers.get(event.type, ())):
            handler(event)

    def on_update(self, callback: _F) -> _F:
        return self._native.on_update(callback)

    def on_fixed_update(self, callback: _F) -> _F:
        return self._native.on_fixed_update(callback)

    def on_draw(self, callback: _F) -> _F:
        return self._native.on_draw(callback)

    def run(self) -> None:
        """Open the window and block until it is closed."""
        self._native.run()
