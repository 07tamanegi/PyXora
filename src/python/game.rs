use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use std::sync::Mutex;

use pyo3::prelude::*;
use pyo3::types::PyDict;

use super::camera::PyCamera;
use super::input::PyEvent;
use crate::core::game::{self, GameConfig, GameHandler, RenderState, SharedRenderState};
use crate::input::events::Event;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ErrorPolicy {
    Stop,
    Continue,
}

/// Bridges engine callbacks to Python callables.
///
/// The GIL is released while the event loop waits for OS events and is
/// acquired only around each Python call (spec §24.2).
struct PyHandler {
    on_event: Option<Py<PyAny>>,
    on_fixed_update: Option<Py<PyAny>>,
    on_update: Option<Py<PyAny>>,
    on_draw: Option<Py<PyAny>>,
    policy: ErrorPolicy,
}

fn call(cb: &Option<Py<PyAny>>, args: impl IntoPy<Py<pyo3::types::PyTuple>>) -> PyResult<()> {
    if let Some(cb) = cb {
        Python::with_gil(|py| cb.call1(py, args).map(|_| ()))?;
    }
    Ok(())
}

impl GameHandler for PyHandler {
    type Error = PyErr;

    fn event(&mut self, event: &Event) -> PyResult<()> {
        if let Some(cb) = &self.on_event {
            Python::with_gil(|py| {
                let ev = Py::new(py, PyEvent::from_event(event))?;
                cb.call1(py, (ev,)).map(|_| ())
            })?;
        }
        Ok(())
    }

    fn fixed_update(&mut self, dt: f64) -> PyResult<()> {
        call(&self.on_fixed_update, (dt,))
    }
    fn update(&mut self, dt: f64) -> PyResult<()> {
        call(&self.on_update, (dt,))
    }
    fn draw(&mut self, _alpha: f64) -> PyResult<()> {
        call(&self.on_draw, ())
    }
    fn handle_error(&mut self, err: PyErr) -> Option<PyErr> {
        match self.policy {
            ErrorPolicy::Stop => Some(err),
            ErrorPolicy::Continue => {
                // Never swallow silently (spec §14.2): log and keep running.
                Python::with_gil(|py| err.print(py));
                None
            }
        }
    }
}

fn check_callable(py: Python<'_>, cb: &Py<PyAny>) -> PyResult<()> {
    if cb.bind(py).is_callable() {
        Ok(())
    } else {
        Err(PyTypeError::new_err("callback must be callable"))
    }
}

#[pyclass(name = "Game", module = "pyxora._native")]
pub struct PyGame {
    config: GameConfig,
    policy: ErrorPolicy,
    on_event: Option<Py<PyAny>>,
    on_fixed_update: Option<Py<PyAny>>,
    on_update: Option<Py<PyAny>>,
    on_draw: Option<Py<PyAny>>,
    running: bool,
}

#[pymethods]
impl PyGame {
    #[new]
    #[pyo3(signature = (width=1280, height=720, title="Pyxora", fps=60, vsync=true, on_error="stop"))]
    fn new(
        width: u32,
        height: u32,
        title: &str,
        fps: u32,
        vsync: bool,
        on_error: &str,
    ) -> PyResult<Self> {
        if width == 0 || height == 0 {
            return Err(PyValueError::new_err("width and height must be greater than 0"));
        }
        let policy = match on_error {
            "stop" => ErrorPolicy::Stop,
            "continue" => ErrorPolicy::Continue,
            other => {
                return Err(PyValueError::new_err(format!(
                    "on_error must be 'stop' or 'continue', got {other:?}"
                )))
            }
        };
        Ok(Self {
            config: GameConfig {
                width,
                height,
                title: title.to_owned(),
                fps,
                vsync,
                render: SharedRenderState::new(Mutex::new(RenderState {
                    window_size: glam::Vec2::new(width as f32, height as f32),
                    ..RenderState::default()
                })),
            },
            policy,
            on_event: None,
            on_fixed_update: None,
            on_update: None,
            on_draw: None,
            running: false,
        })
    }

    #[getter]
    fn width(&self) -> u32 { self.config.width }
    #[getter]
    fn height(&self) -> u32 { self.config.height }
    #[getter]
    fn title(&self) -> &str { &self.config.title }
    #[getter]
    fn fps(&self) -> u32 { self.config.fps }
    #[getter]
    fn vsync(&self) -> bool { self.config.vsync }
    #[getter]
    fn running(&self) -> bool { self.running }

    #[getter]
    fn camera(&self) -> PyCamera { PyCamera { state: self.config.render.clone() } }

    /// Measurements of the last rendered frame as a dict.
    #[getter]
    fn stats<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let st = self.config.render.lock().unwrap_or_else(|e| e.into_inner()).stats;
        let d = PyDict::new_bound(py);
        d.set_item("draw_calls", st.draw_calls)?;
        d.set_item("sprites_submitted", st.sprites_submitted)?;
        d.set_item("sprites_drawn", st.sprites_drawn)?;
        d.set_item("sprites_culled", st.sprites_culled)?;
        d.set_item("cpu_ms", st.cpu_ms)?;
        d.set_item("frame_ms", st.frame_ms)?;
        d.set_item("alpha", st.alpha)?;
        Ok(d)
    }

    #[getter]
    fn clear_color(&self) -> (f32, f32, f32, f32) {
        let c = self.config.render.lock().unwrap_or_else(|e| e.into_inner()).clear_color;
        (c[0], c[1], c[2], c[3])
    }
    #[setter]
    fn set_clear_color(&self, c: Vec<f32>) -> PyResult<()> {
        let v = match c.as_slice() {
            [r, g, b] => [*r, *g, *b, 1.0],
            [r, g, b, a] => [*r, *g, *b, *a],
            _ => return Err(PyValueError::new_err("clear_color must be (r, g, b[, a]) in 0.0..=1.0")),
        };
        self.config.render.lock().unwrap_or_else(|e| e.into_inner()).clear_color = v;
        Ok(())
    }

    fn on_event(&mut self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<Py<PyAny>> {
        check_callable(py, &callback)?;
        self.on_event = Some(callback.clone_ref(py));
        Ok(callback)
    }
    fn on_update(&mut self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<Py<PyAny>> {
        check_callable(py, &callback)?;
        self.on_update = Some(callback.clone_ref(py));
        Ok(callback)
    }
    fn on_fixed_update(&mut self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<Py<PyAny>> {
        check_callable(py, &callback)?;
        self.on_fixed_update = Some(callback.clone_ref(py));
        Ok(callback)
    }
    fn on_draw(&mut self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<Py<PyAny>> {
        check_callable(py, &callback)?;
        self.on_draw = Some(callback.clone_ref(py));
        Ok(callback)
    }

    /// Open the window and run until it is closed. Blocks the calling thread,
    /// which must be the process main thread.
    ///
    /// The object is only borrowed briefly (not for the whole loop) so that
    /// callbacks can use `game.camera`, `game.running`, etc. while it runs.
    fn run(slf: &Bound<'_, Self>) -> PyResult<()> {
        let py = slf.py();
        let (config, handler) = {
            let mut this = slf.borrow_mut();
            if this.running {
                return Err(PyRuntimeError::new_err("Game is already running"));
            }
            this.running = true;
            let handler = PyHandler {
                on_event: this.on_event.as_ref().map(|c| c.clone_ref(py)),
                on_fixed_update: this.on_fixed_update.as_ref().map(|c| c.clone_ref(py)),
                on_update: this.on_update.as_ref().map(|c| c.clone_ref(py)),
                on_draw: this.on_draw.as_ref().map(|c| c.clone_ref(py)),
                policy: this.policy,
            };
            (this.config.clone(), handler)
        };

        // Release the GIL for the whole loop; callbacks re-acquire it.
        // The event loop is created inside the closure, on this same thread.
        let result = py.allow_threads(move || game::run(&config, handler));
        slf.borrow_mut().running = false;

        match result {
            Err(e) => Err(PyRuntimeError::new_err(e.to_string())),
            Ok(Some(py_err)) => Err(py_err),
            Ok(None) => Ok(()),
        }
    }
}
