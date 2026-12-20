use glam::Vec2;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use crate::core::game::SharedRenderState;

/// View onto the game's camera. `position` is the world point at the screen
/// centre (`None` = window centre, i.e. no scrolling).
#[pyclass(name = "Camera", module = "pyxora._native")]
pub struct PyCamera {
    pub state: SharedRenderState,
}

impl PyCamera {
    fn with<R>(&self, f: impl FnOnce(&mut crate::renderer::camera::Camera) -> R) -> R {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s.camera)
    }
}

#[pymethods]
impl PyCamera {
    #[getter]
    fn position(&self) -> Option<(f32, f32)> { self.with(|c| c.position.map(|p| (p.x, p.y))) }
    #[setter]
    fn set_position(&self, p: Option<(f32, f32)>) { self.with(|c| c.position = p.map(|p| Vec2::new(p.0, p.1))) }

    #[getter]
    fn zoom(&self) -> f32 { self.with(|c| c.zoom) }
    #[setter]
    fn set_zoom(&self, z: f32) -> PyResult<()> {
        if !(z.is_finite() && z > 0.0) {
            return Err(PyValueError::new_err("zoom must be a positive number"));
        }
        self.with(|c| c.zoom = z);
        Ok(())
    }

    /// Degrees, clockwise on screen.
    #[getter]
    fn rotation(&self) -> f32 { self.with(|c| c.rotation) }
    #[setter]
    fn set_rotation(&self, r: f32) { self.with(|c| c.rotation = r) }

    /// Convert a window position (logical pixels) to world coordinates.
    fn screen_to_world(&self, x: f32, y: f32) -> (f32, f32) {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let p = s.camera.screen_to_world(Vec2::new(x, y), s.window_size);
        (p.x, p.y)
    }

    /// Convert world coordinates to a window position (logical pixels).
    fn world_to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let p = s.camera.world_to_screen(Vec2::new(x, y), s.window_size);
        (p.x, p.y)
    }

    fn reset(&self) { self.with(|c| *c = Default::default()) }
}
