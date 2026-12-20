use glam::Vec2;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use super::ecs::{with_world, PyEntity};
use super::input::PyEvent;
use crate::ecs;
use crate::input::events::Event;
use crate::physics::{self, shapes::Shape, step};

fn finite(what: &str, v: f32) -> PyResult<f32> {
    if v.is_finite() { Ok(v) } else { Err(PyValueError::new_err(format!("{what} must be finite"))) }
}

/// 2D physics settings, manual stepping and overlap queries (`px.physics`).
///
/// In a running game the simulation steps automatically at 60 Hz, right after `on_fixed_update`.
/// Coordinates are pixels with +y down, so the default gravity is `(0, 980)`.
#[pyclass(name = "Physics", module = "pyxora._native", frozen)]
pub struct PyPhysics;

#[pymethods]
impl PyPhysics {
    /// Pixels per second squared, scaled per body by `Rigidbody.gravity_scale`.
    #[getter]
    fn gravity(&self) -> (f32, f32) {
        let g = physics::state().settings.gravity;
        (g.x, g.y)
    }
    #[setter]
    fn set_gravity(&self, g: (f32, f32)) -> PyResult<()> {
        let g = Vec2::new(finite("gravity", g.0)?, finite("gravity", g.1)?);
        physics::state().settings.gravity = g;
        Ok(())
    }

    /// Broad-phase grid cell size in pixels, or `None` (the default) to choose it automatically from
    /// the size of the bodies. Set a number to override it; set `None` to go back to automatic.
    #[getter]
    fn cell_size(&self) -> Option<f32> {
        physics::state().settings.cell_size
    }
    #[setter]
    fn set_cell_size(&self, c: Option<f32>) -> PyResult<()> {
        if let Some(c) = c {
            if !(c.is_finite() && c > 0.0) {
                return Err(PyValueError::new_err("cell_size must be finite and greater than 0 (or None for automatic)"));
            }
        }
        physics::state().settings.cell_size = c;
        Ok(())
    }

    /// Advance the simulation by `dt` seconds and return the collision events it produced
    /// (`Event.time` is 0 for these). Games do not need this: the loop steps physics itself.
    /// It exists for tools and for deterministic tests that run without a window.
    #[pyo3(signature = (dt=1.0/60.0))]
    fn step(&self, dt: f32) -> PyResult<Vec<PyEvent>> {
        if !(dt.is_finite() && dt > 0.0 && dt <= 0.25) {
            return Err(PyValueError::new_err("dt must be in (0, 0.25] seconds"));
        }
        let events = {
            let mut world = ecs::world();
            step::step(&mut world, &mut physics::state(), dt)
        };
        Ok(events
            .into_iter()
            .map(|e| PyEvent::from_event(&Event { time: 0.0, kind: physics::event_kind(e) }))
            .collect())
    }

    /// Restore default settings and forget contact history (existing overlaps will raise
    /// enter events again on the next step).
    fn reset(&self) {
        let mut st = physics::state();
        st.settings = Default::default();
        st.reset();
    }

    /// Entities whose collider contains the point.
    fn overlap_point(&self, x: f32, y: f32) -> PyResult<Vec<PyEntity>> {
        let p = Vec2::new(finite("x", x)?, finite("y", y)?);
        let world = ecs::world();
        let found = physics::state().overlap_point(&world, p);
        Ok(found.into_iter().map(PyEntity::from_id).collect())
    }

    /// Entities whose collider overlaps the box with top-left `(x, y)` and size `(w, h)`.
    fn overlap_box(&self, x: f32, y: f32, w: f32, h: f32) -> PyResult<Vec<PyEntity>> {
        if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
            return Err(PyValueError::new_err("width and height must be finite and greater than 0"));
        }
        let center = Vec2::new(finite("x", x)? + w / 2.0, finite("y", y)? + h / 2.0);
        let world = ecs::world();
        let found = physics::state().overlap(&world, &Shape::Box { half: Vec2::new(w / 2.0, h / 2.0) }, center);
        Ok(found.into_iter().map(PyEntity::from_id).collect())
    }

    /// Entities whose collider overlaps the circle.
    fn overlap_circle(&self, x: f32, y: f32, radius: f32) -> PyResult<Vec<PyEntity>> {
        if !(radius.is_finite() && radius > 0.0) {
            return Err(PyValueError::new_err("radius must be finite and greater than 0"));
        }
        let center = Vec2::new(finite("x", x)?, finite("y", y)?);
        let world = ecs::world();
        let found = physics::state().overlap(&world, &Shape::Circle { radius }, center);
        Ok(found.into_iter().map(PyEntity::from_id).collect())
    }

    /// Entities overlapping `entity` as of the last physics step. `triggers=None` returns all of
    /// them, `True` only trigger overlaps, `False` only solid contacts.
    #[pyo3(signature = (entity, triggers=None))]
    fn contacts(&self, entity: PyRef<'_, PyEntity>, triggers: Option<bool>) -> PyResult<Vec<PyEntity>> {
        let id = entity.entity_id();
        with_world(|w| w.check(id))?;
        Ok(physics::state()
            .contacts_of(id)
            .into_iter()
            .filter(|(_, is_trigger)| triggers.is_none_or(|want| want == *is_trigger))
            .map(|(e, _)| PyEntity::from_id(e))
            .collect())
    }
}
