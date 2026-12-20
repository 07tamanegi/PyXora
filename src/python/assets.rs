// pyo3 0.22's `create_exception!` expands to a `cfg(feature = "gil-refs")` that newer rustc flags.
#![allow(unexpected_cfgs)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use pyo3::create_exception;
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;

use super::texture::{asset_err, parse_filter, PyTexture};
use crate::assets::loader::{Handle, LoadState};
use crate::assets::{self, TextureAsset};
use crate::audio::{self, SoundAsset};

create_exception!(_native, AssetError, PyRuntimeError, "A background asset load failed or has not finished.");

trait Waitable: Send + Sync {
    fn wait(&self, timeout: Option<Duration>) -> bool;
}

impl<T: Send + Sync> Waitable for Handle<T> {
    fn wait(&self, timeout: Option<Duration>) -> bool {
        Handle::wait(self, timeout)
    }
}

fn timeout_of(t: Option<f64>) -> PyResult<Option<Duration>> {
    match t {
        None => Ok(None),
        Some(s) if s.is_finite() && s >= 0.0 => Ok(Some(Duration::from_secs_f64(s))),
        Some(_) => Err(PyValueError::new_err("timeout must be finite and >= 0 seconds (or None to wait forever)")),
    }
}

fn result_of<T>(h: &Handle<T>) -> PyResult<Arc<T>> {
    match h.state() {
        LoadState::Ready(a) => Ok(a),
        LoadState::Pending => Err(AssetError::new_err("still loading: check `.ready` or call `.wait()` first")),
        LoadState::Failed(m) => Err(AssetError::new_err(m)),
    }
}

/// Result of `px.assets.load_texture_async`.
#[pyclass(name = "TextureHandle", module = "pyxora._native", frozen)]
pub struct PyTextureHandle {
    h: Arc<Handle<TextureAsset>>,
}

/// Result of `px.assets.load_sound_async`.
#[pyclass(name = "SoundHandle", module = "pyxora._native", frozen)]
pub struct PySoundHandle {
    h: Arc<Handle<SoundAsset>>,
}

macro_rules! handle_methods {
    ($t:ty, { $($extra:tt)* }) => {
        #[pymethods]
        impl $t {
            $($extra)*

            /// Finished successfully.
            #[getter]
            fn ready(&self) -> bool { matches!(self.h.state(), LoadState::Ready(_)) }
            #[getter]
            fn failed(&self) -> bool { matches!(self.h.state(), LoadState::Failed(_)) }
            /// Finished, successfully or not.
            #[getter]
            fn done(&self) -> bool { !matches!(self.h.state(), LoadState::Pending) }
            /// Why the load failed, or `None`.
            #[getter]
            fn error(&self) -> Option<String> {
                match self.h.state() { LoadState::Failed(m) => Some(m), _ => None }
            }
            /// Block (without holding the GIL) until done or `timeout` seconds pass; returns `done`.
            #[pyo3(signature = (timeout=None))]
            fn wait(&self, py: Python<'_>, timeout: Option<f64>) -> PyResult<bool> {
                let t = timeout_of(timeout)?;
                let h = self.h.clone();
                Ok(py.allow_threads(move || h.wait(t)))
            }
        }
    };
}
handle_methods!(PyTextureHandle, {
    /// The loaded Texture. Raises AssetError while loading or if loading failed.
    #[getter]
    fn texture(&self) -> PyResult<PyTexture> {
        Ok(PyTexture { asset: result_of(&self.h)? })
    }
});

handle_methods!(PySoundHandle, {
    /// The loaded Sound. Raises AssetError while loading or if loading failed.
    #[getter]
    fn sound(&self) -> PyResult<super::audio::PySound> {
        Ok(super::audio::PySound { asset: result_of(&self.h)? })
    }
});

/// Asset loading and cache control (`px.assets`).
///
/// Loading the same file twice (`Texture(path)`, `load_texture`, or async) returns the same decoded
/// asset while anything still uses it, so sprites from one file share a texture and batch together.
/// The cache never keeps unused assets alive: they are freed with their last user, and their GPU
/// copy is released on the render thread. Editing a file on disk makes the next load read it again.
#[pyclass(name = "Assets", module = "pyxora._native", frozen)]
pub struct PyAssets;

#[pymethods]
impl PyAssets {
    /// Same as `Texture(path, filter)`; provided for symmetry with the async loaders.
    #[pyo3(signature = (path, filter="linear"))]
    fn load_texture(&self, path: &str, filter: &str) -> PyResult<PyTexture> {
        let asset = TextureAsset::load(path, parse_filter(filter)?).map_err(asset_err)?;
        Ok(PyTexture { asset })
    }

    /// Decode an image on a worker thread. Only decoding happens there; the GPU upload happens
    /// later, on the main thread, the first time the texture is drawn.
    #[pyo3(signature = (path, filter="linear"))]
    fn load_texture_async(&self, path: &str, filter: &str) -> PyResult<PyTextureHandle> {
        Ok(PyTextureHandle { h: assets::load_texture_async(path, parse_filter(filter)?) })
    }

    fn load_sound_async(&self, path: &str) -> PySoundHandle {
        PySoundHandle { h: audio::load_sound_async(path) }
    }

    /// Wait for several handles (textures and/or sounds). Returns True if all finished in time.
    #[pyo3(signature = (handles, timeout=None))]
    fn wait_all(&self, py: Python<'_>, handles: Vec<Bound<'_, PyAny>>, timeout: Option<f64>) -> PyResult<bool> {
        let limit = timeout_of(timeout)?;
        let mut waiters: Vec<Arc<dyn Waitable>> = Vec::with_capacity(handles.len());
        for h in &handles {
            if let Ok(t) = h.downcast::<PyTextureHandle>() {
                waiters.push(t.get().h.clone());
            } else if let Ok(s) = h.downcast::<PySoundHandle>() {
                waiters.push(s.get().h.clone());
            } else {
                return Err(PyValueError::new_err("expected TextureHandle or SoundHandle objects"));
            }
        }
        Ok(py.allow_threads(move || {
            let deadline = limit.map(|l| Instant::now() + l);
            waiters.iter().all(|w| {
                let left = deadline.map(|d| d.saturating_duration_since(Instant::now()));
                w.wait(left)
            })
        }))
    }

    /// Cache and loader statistics.
    fn stats<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let (t, s) = (assets::texture_cache_stats(), audio::sound_cache_stats());
        let d = PyDict::new_bound(py);
        d.set_item("textures_alive", t.alive)?;
        d.set_item("texture_hits", t.hits)?;
        d.set_item("texture_misses", t.misses)?;
        d.set_item("sounds_alive", s.alive)?;
        d.set_item("sound_hits", s.hits)?;
        d.set_item("sound_misses", s.misses)?;
        d.set_item("texture_decodes", assets::texture_decodes())?;
        d.set_item("sound_decodes", audio::sound_decodes())?;
        d.set_item("loading", assets::texture_loads_in_flight() + audio::sound_loads_in_flight())?;
        Ok(d)
    }

    /// Forget cached entries. Textures and sounds already in use keep working; the next load of
    /// the same file decodes it again.
    fn clear_cache(&self) {
        assets::clear_texture_cache();
        audio::clear_sound_cache();
    }
}
