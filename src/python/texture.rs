use std::sync::Arc;

use pyo3::exceptions::{PyFileNotFoundError, PyValueError};
use pyo3::prelude::*;

use crate::assets::{AssetError, Filter, TextureAsset};

pub fn parse_filter(s: &str) -> PyResult<Filter> {
    match s {
        "linear" => Ok(Filter::Linear),
        "nearest" => Ok(Filter::Nearest),
        other => Err(PyValueError::new_err(format!("filter must be 'linear' or 'nearest', got {other:?}"))),
    }
}

pub fn asset_err(e: AssetError) -> PyErr {
    match e {
        AssetError::NotFound(_) => PyFileNotFoundError::new_err(e.to_string()),
        other => PyValueError::new_err(other.to_string()),
    }
}

/// CPU-side image. The GPU copy is created lazily by the renderer on first use,
/// so textures can be created before the window exists.
#[pyclass(name = "Texture", module = "pyxora._native")]
pub struct PyTexture {
    pub asset: Arc<TextureAsset>,
}

#[pymethods]
impl PyTexture {
    #[new]
    #[pyo3(signature = (path, filter="linear"))]
    fn new(path: &str, filter: &str) -> PyResult<Self> {
        let asset = TextureAsset::load(path, parse_filter(filter)?).map_err(asset_err)?;
        Ok(Self { asset })
    }

    /// Create a texture from raw RGBA8 bytes (`width * height * 4`).
    #[staticmethod]
    #[pyo3(signature = (width, height, data, filter="linear"))]
    fn from_rgba(width: u32, height: u32, data: Vec<u8>, filter: &str) -> PyResult<Self> {
        let asset = TextureAsset::from_rgba(width, height, data, parse_filter(filter)?).map_err(asset_err)?;
        Ok(Self { asset })
    }

    /// Identifies the decoded image: two textures with the same id share one GPU texture (and
    /// therefore batch together).
    #[getter]
    fn id(&self) -> u64 { self.asset.id }
    #[getter]
    fn width(&self) -> u32 { self.asset.width }
    #[getter]
    fn height(&self) -> u32 { self.asset.height }
    #[getter]
    fn size(&self) -> (u32, u32) { (self.asset.width, self.asset.height) }

    fn __repr__(&self) -> String {
        format!("Texture({}x{})", self.asset.width, self.asset.height)
    }
}
