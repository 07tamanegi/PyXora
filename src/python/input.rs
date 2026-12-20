use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use winit::keyboard::KeyCode;

use super::ecs::PyEntity;
use crate::ecs::entity::Entity;
use crate::input::{self, events::{Event, EventKind}, gamepad, keys, state::Phase, MOUSE_BUTTON_NAMES};

fn resolve_key(name: &str) -> PyResult<&'static [KeyCode]> {
    keys::resolve(name).ok_or_else(|| {
        PyValueError::new_err(format!("unknown key {name:?}; call px.key.names() for the valid names"))
    })
}

fn check_button(name: &str) -> PyResult<&'static str> {
    let n = name.to_ascii_lowercase();
    MOUSE_BUTTON_NAMES
        .iter()
        .find(|b| **b == n)
        .copied()
        .ok_or_else(|| PyValueError::new_err(format!("unknown mouse button {name:?}; expected one of {MOUSE_BUTTON_NAMES:?}")))
}

fn check_pad_button(name: &str) -> PyResult<&'static str> {
    let n = name.to_ascii_lowercase();
    gamepad::BUTTON_NAMES
        .iter()
        .find(|b| **b == n)
        .copied()
        .ok_or_else(|| PyValueError::new_err(format!("unknown gamepad button {name:?}; expected one of {:?}", gamepad::BUTTON_NAMES)))
}

fn check_pad_axis(name: &str) -> PyResult<&'static str> {
    let n = name.to_ascii_lowercase();
    gamepad::AXIS_NAMES
        .iter()
        .find(|b| **b == n)
        .copied()
        .ok_or_else(|| PyValueError::new_err(format!("unknown gamepad axis {name:?}; expected one of {:?}", gamepad::AXIS_NAMES)))
}

/// Keyboard state. Inside `on_fixed_update`, `is_pressed`/`is_released` use fixed-step
/// semantics (reported exactly once per press); everywhere else they refer to the current frame.
#[pyclass(name = "Keyboard", module = "pyxora._native", frozen)]
pub struct PyKeyboard;

#[pymethods]
impl PyKeyboard {
    /// True while the key is held. `"Shift"`, `"Ctrl"` and `"Alt"` match either side.
    fn is_down(&self, key: &str) -> PyResult<bool> {
        let codes = resolve_key(key)?;
        let st = input::input();
        Ok(codes.iter().any(|c| st.keys.is_down(*c)))
    }

    /// True on the frame (or fixed step) in which the key went down.
    fn is_pressed(&self, key: &str) -> PyResult<bool> {
        let codes = resolve_key(key)?;
        let st = input::input();
        Ok(codes.iter().any(|c| st.keys.is_pressed(*c, st.phase)))
    }

    /// True on the frame (or fixed step) in which the key was released.
    fn is_released(&self, key: &str) -> PyResult<bool> {
        let codes = resolve_key(key)?;
        let st = input::input();
        Ok(codes.iter().any(|c| st.keys.is_released(*c, st.phase)))
    }

    /// Names of all keys currently held, sorted.
    fn down(&self) -> Vec<&'static str> {
        let st = input::input();
        let mut v: Vec<_> = st.keys.down_items().filter_map(|c| keys::name_of(*c)).collect();
        v.sort_unstable();
        v
    }

    /// All valid key names.
    fn names(&self) -> Vec<&'static str> {
        keys::KEY_TABLE.iter().map(|(n, _)| *n).collect()
    }
}

/// Mouse state. Position is in logical window pixels, origin top-left.
#[pyclass(name = "Mouse", module = "pyxora._native", frozen)]
pub struct PyMouse;

#[pymethods]
impl PyMouse {
    #[pyo3(signature = (button="left"))]
    fn is_down(&self, button: &str) -> PyResult<bool> {
        let b = check_button(button)?;
        Ok(input::input().mouse.is_down(b))
    }

    #[pyo3(signature = (button="left"))]
    fn is_pressed(&self, button: &str) -> PyResult<bool> {
        let b = check_button(button)?;
        let st = input::input();
        Ok(st.mouse.is_pressed(b, st.phase))
    }

    #[pyo3(signature = (button="left"))]
    fn is_released(&self, button: &str) -> PyResult<bool> {
        let b = check_button(button)?;
        let st = input::input();
        Ok(st.mouse.is_released(b, st.phase))
    }

    /// Cursor position; `(0.0, 0.0)` until the cursor has been over the window.
    #[getter]
    fn position(&self) -> (f32, f32) {
        input::input().mouse_pos.unwrap_or((0.0, 0.0))
    }

    #[getter]
    fn x(&self) -> f32 { self.position().0 }
    #[getter]
    fn y(&self) -> f32 { self.position().1 }

    /// Cursor movement during the current frame.
    #[getter]
    fn delta(&self) -> (f32, f32) {
        input::input().mouse_delta
    }

    /// Scroll during the current frame, in lines. Positive y = scrolled up.
    #[getter]
    fn wheel(&self) -> (f32, f32) {
        input::input().wheel
    }
}

/// Gamepads, addressed by the ids returned from `connected()`. Disconnected or unknown
/// pads read as "nothing pressed" / 0.0 rather than raising, since pads come and go.
/// Stick Y is positive downwards (like screen coordinates).
#[pyclass(name = "Gamepads", module = "pyxora._native", frozen)]
pub struct PyGamepads;

#[pymethods]
impl PyGamepads {
    fn connected(&self) -> Vec<usize> {
        input::input().pads.keys().copied().collect()
    }

    #[pyo3(signature = (index=0))]
    fn name(&self, index: usize) -> Option<String> {
        input::input().pads.get(&index).map(|p| p.name.clone())
    }

    #[pyo3(signature = (button, index=0))]
    fn is_down(&self, button: &str, index: usize) -> PyResult<bool> {
        let b = check_pad_button(button)?;
        Ok(input::input().pads.get(&index).is_some_and(|p| p.buttons.is_down(b)))
    }

    #[pyo3(signature = (button, index=0))]
    fn is_pressed(&self, button: &str, index: usize) -> PyResult<bool> {
        let b = check_pad_button(button)?;
        let st = input::input();
        Ok(st.pads.get(&index).is_some_and(|p| p.buttons.is_pressed(b, st.phase)))
    }

    #[pyo3(signature = (button, index=0))]
    fn is_released(&self, button: &str, index: usize) -> PyResult<bool> {
        let b = check_pad_button(button)?;
        let st = input::input();
        Ok(st.pads.get(&index).is_some_and(|p| p.buttons.is_released(b, st.phase)))
    }

    #[pyo3(signature = (axis, index=0))]
    fn axis(&self, axis: &str, index: usize) -> PyResult<f32> {
        let a = check_pad_axis(axis)?;
        Ok(input::input().pads.get(&index).and_then(|p| p.axes.get(a).copied()).unwrap_or(0.0))
    }

    fn button_names(&self) -> Vec<&'static str> { gamepad::BUTTON_NAMES.to_vec() }
    fn axis_names(&self) -> Vec<&'static str> { gamepad::AXIS_NAMES.to_vec() }
}

/// An input or window event. Fields that do not apply to an event type are `None`.
///
/// `type` is one of: key_pressed, key_released, mouse_pressed, mouse_released,
/// mouse_moved, mouse_wheel, window_resized, focus_changed, collision_enter, collision_exit,
/// trigger_enter, trigger_exit, animation_finished.
#[pyclass(name = "Event", module = "pyxora._native", frozen)]
pub struct PyEvent {
    #[pyo3(get, name = "type")]
    kind: &'static str,
    /// Seconds since the game loop started, taken when the OS reported the event.
    #[pyo3(get)]
    time: f64,
    #[pyo3(get)]
    key: Option<String>,
    #[pyo3(get)]
    button: Option<&'static str>,
    #[pyo3(get)]
    x: Option<f32>,
    #[pyo3(get)]
    y: Option<f32>,
    #[pyo3(get)]
    dx: Option<f32>,
    #[pyo3(get)]
    dy: Option<f32>,
    #[pyo3(get)]
    width: Option<f32>,
    #[pyo3(get)]
    height: Option<f32>,
    #[pyo3(get)]
    focused: Option<bool>,
    /// Collision events: the two entities involved (stable order, not meaningful; see `involves`).
    #[pyo3(get)]
    entity: Option<PyEntity>,
    #[pyo3(get)]
    other: Option<PyEntity>,
    /// `collision_enter` / `trigger_enter`: unit vector pointing from `entity` to `other`.
    #[pyo3(get)]
    normal: Option<(f32, f32)>,
    /// `animation_finished`: the name of the clip that ended (`entity` is the animated entity).
    #[pyo3(get)]
    clip: Option<String>,
}

impl PyEvent {
    pub fn from_event(e: &Event) -> Self {
        let mut ev = PyEvent {
            kind: e.kind.type_name(),
            time: e.time,
            key: None, button: None, x: None, y: None, dx: None, dy: None,
            width: None, height: None, focused: None, entity: None, other: None, normal: None, clip: None,
        };
        match &e.kind {
            EventKind::KeyPressed { key } | EventKind::KeyReleased { key } => ev.key = Some(key.clone()),
            EventKind::MousePressed { button, x, y } | EventKind::MouseReleased { button, x, y } => {
                ev.button = Some(button);
                ev.x = Some(*x);
                ev.y = Some(*y);
            }
            EventKind::MouseMoved { x, y, dx, dy } => {
                ev.x = Some(*x);
                ev.y = Some(*y);
                ev.dx = Some(*dx);
                ev.dy = Some(*dy);
            }
            EventKind::MouseWheel { dx, dy } => {
                ev.dx = Some(*dx);
                ev.dy = Some(*dy);
            }
            EventKind::WindowResized { width, height } => {
                ev.width = Some(*width);
                ev.height = Some(*height);
            }
            EventKind::FocusChanged { focused } => ev.focused = Some(*focused),
            EventKind::CollisionEnter { entity, other, normal, .. } => {
                ev.entity = Some(PyEntity::from_id(Entity::from_bits(*entity)));
                ev.other = Some(PyEntity::from_id(Entity::from_bits(*other)));
                ev.normal = Some(*normal);
            }
            EventKind::AnimationFinished { entity, clip } => {
                ev.entity = Some(PyEntity::from_id(Entity::from_bits(*entity)));
                ev.clip = Some(clip.clone());
            }
            EventKind::CollisionExit { entity, other, .. } => {
                ev.entity = Some(PyEntity::from_id(Entity::from_bits(*entity)));
                ev.other = Some(PyEntity::from_id(Entity::from_bits(*other)));
            }
        }
        ev
    }
}

#[pymethods]
impl PyEvent {
    /// Collision events: whether `entity` is one of the two entities involved.
    fn involves(&self, entity: PyRef<'_, PyEntity>) -> bool {
        self.entity.as_ref().is_some_and(|a| a == &*entity) || self.other.as_ref().is_some_and(|b| b == &*entity)
    }

    /// Collision events: the partner of `entity`. Raises ValueError if `entity` is not part of the
    /// event (or the event is not a collision event).
    fn other_than(&self, entity: PyRef<'_, PyEntity>) -> PyResult<PyEntity> {
        match (&self.entity, &self.other) {
            (Some(a), Some(b)) if a == &*entity => Ok(*b),
            (Some(a), Some(b)) if b == &*entity => Ok(*a),
            _ => Err(pyo3::exceptions::PyValueError::new_err("entity is not involved in this event")),
        }
    }

    fn __repr__(&self) -> String {
        let mut s = format!("Event(type={:?}, time={:.3}", self.kind, self.time);
        if let Some(k) = &self.key { s += &format!(", key={k:?}"); }
        if let Some(b) = self.button { s += &format!(", button={b:?}"); }
        if let (Some(x), Some(y)) = (self.x, self.y) { s += &format!(", x={x}, y={y}"); }
        if let (Some(x), Some(y)) = (self.dx, self.dy) { s += &format!(", dx={x}, dy={y}"); }
        if let (Some(w), Some(h)) = (self.width, self.height) { s += &format!(", width={w}, height={h}"); }
        if let Some(c) = &self.clip { s += &format!(", clip={c:?}"); }
        if let Some(f) = self.focused { s += &format!(", focused={f}"); }
        if let (Some(a), Some(b)) = (&self.entity, &self.other) { s += &format!(", entity={}, other={}", a.describe(), b.describe()); }
        s + ")"
    }
}

/// Phase is exposed for tests and diagnostics.
#[allow(dead_code)]
pub fn current_phase() -> Phase {
    input::input().phase
}
