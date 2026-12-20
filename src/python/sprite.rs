use std::sync::Arc;

use glam::Vec2;
use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;

use super::texture::{asset_err, PyTexture};
use crate::assets::{Filter, TextureAsset};
use crate::ecs::component::SpriteData;
use crate::renderer::queue::{self, SpriteCommand};

#[derive(FromPyObject)]
pub enum Scale {
    Uniform(f32),
    Pair((f32, f32)),
}

impl Scale {
    pub fn pair(self) -> (f32, f32) {
        match self {
            Scale::Uniform(s) => (s, s),
            Scale::Pair(p) => p,
        }
    }
}

fn parse_color(c: Vec<f32>) -> PyResult<[f32; 4]> {
    match c.as_slice() {
        [r, g, b] => Ok([*r, *g, *b, 1.0]),
        [r, g, b, a] => Ok([*r, *g, *b, *a]),
        _ => Err(PyValueError::new_err("color must have 3 or 4 components (r, g, b[, a]) in 0.0..=1.0")),
    }
}

/// A textured quad. Position is where the `origin` point of the sprite sits;
/// `origin` is normalised (0,0 = top-left, 0.5,0.5 = centre). `rotation` is in
/// degrees, clockwise on screen. Call `draw()` inside the `on_draw` callback.
#[pyclass(name = "Sprite", module = "pyxora._native")]
pub struct PySprite {
    texture: Arc<TextureAsset>,
    #[pyo3(get, set)]
    x: f32,
    #[pyo3(get, set)]
    y: f32,
    #[pyo3(get, set)]
    rotation: f32,
    #[pyo3(get, set)]
    z_index: i32,
    width: f32,
    height: f32,
    scale: (f32, f32),
    origin: (f32, f32),
    color: [f32; 4],
    /// Sub-rectangle of the texture in pixels (x, y, w, h); `None` = whole texture.
    region: Option<(f32, f32, f32, f32)>,
}

fn check_region(tex: &TextureAsset, r: (f32, f32, f32, f32)) -> PyResult<()> {
    tex.check_region(r).map_err(PyValueError::new_err)
}

impl PySprite {
    /// Appearance as an ECS component. The sprite's own position and rotation are *not*
    /// used (the entity's Transform decides); its scale is baked into the component size.
    pub fn to_component(&self) -> SpriteData {
        SpriteData {
            texture: self.texture.clone(),
            size: Vec2::new(self.width * self.scale.0, self.height * self.scale.1),
            origin: Vec2::new(self.origin.0, self.origin.1),
            color: self.color,
            region: self.region,
            z_index: self.z_index,
            visible: true,
            seq: 0,
        }
    }

    fn command(&self) -> SpriteCommand {
        let uv = self.texture.uv(self.region);
        SpriteCommand {
            texture: self.texture.clone(),
            position: Vec2::new(self.x, self.y),
            size: Vec2::new(self.width * self.scale.0, self.height * self.scale.1),
            origin: Vec2::new(self.origin.0, self.origin.1),
            rotation: self.rotation.to_radians(),
            color: self.color,
            uv,
            z_index: self.z_index,
        }
    }
}

const NOT_DRAWING: &str = "sprites can only be drawn inside an on_draw callback";

/// Draw many sprites with a single call (one lock, one Python->Rust crossing).
/// Equivalent to calling `draw()` on each sprite in order.
#[pyfunction]
pub fn draw_sprites(sprites: Vec<PyRef<'_, PySprite>>) -> PyResult<()> {
    if queue::push_sprites(sprites.iter().map(|s| s.command())) {
        Ok(())
    } else {
        Err(PyRuntimeError::new_err(NOT_DRAWING))
    }
}

#[pymethods]
impl PySprite {
    #[new]
    #[pyo3(signature = (texture, position=(0.0, 0.0), size=None, rotation=0.0, scale=None, origin=(0.0, 0.0), color=None, z_index=0, region=None))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        texture: &Bound<'_, PyAny>,
        position: (f32, f32),
        size: Option<(f32, f32)>,
        rotation: f32,
        scale: Option<Scale>,
        origin: (f32, f32),
        color: Option<Vec<f32>>,
        z_index: i32,
        region: Option<(f32, f32, f32, f32)>,
    ) -> PyResult<Self> {
        let asset = if let Ok(t) = texture.downcast::<PyTexture>() {
            t.borrow().asset.clone()
        } else if let Ok(path) = texture.extract::<String>() {
            TextureAsset::load(&path, Filter::Linear).map_err(asset_err)?
        } else {
            return Err(PyTypeError::new_err("texture must be a pyxora.Texture or an image path"));
        };
        if let Some(r) = region {
            check_region(&asset, r)?;
        }
        let default_size = region.map(|r| (r.2, r.3)).unwrap_or((asset.width as f32, asset.height as f32));
        let (width, height) = size.unwrap_or(default_size);
        Ok(Self {
            texture: asset,
            x: position.0,
            y: position.1,
            rotation,
            z_index,
            width,
            height,
            scale: scale.map(Scale::pair).unwrap_or((1.0, 1.0)),
            origin,
            color: color.map(parse_color).transpose()?.unwrap_or([1.0; 4]),
            region,
        })
    }

    #[getter]
    fn position(&self) -> (f32, f32) { (self.x, self.y) }
    #[setter]
    fn set_position(&mut self, p: (f32, f32)) { self.x = p.0; self.y = p.1; }

    #[getter]
    fn scale(&self) -> (f32, f32) { self.scale }
    #[setter]
    fn set_scale(&mut self, s: Scale) { self.scale = s.pair(); }

    #[getter]
    fn origin(&self) -> (f32, f32) { self.origin }
    #[setter]
    fn set_origin(&mut self, o: (f32, f32)) { self.origin = o; }

    #[getter]
    fn color(&self) -> (f32, f32, f32, f32) {
        (self.color[0], self.color[1], self.color[2], self.color[3])
    }
    #[setter]
    fn set_color(&mut self, c: Vec<f32>) -> PyResult<()> { self.color = parse_color(c)?; Ok(()) }

    #[getter]
    fn alpha(&self) -> f32 { self.color[3] }
    #[setter]
    fn set_alpha(&mut self, a: f32) { self.color[3] = a; }

    /// Unscaled size in pixels.
    #[getter]
    fn size(&self) -> (f32, f32) { (self.width, self.height) }
    #[setter]
    fn set_size(&mut self, s: (f32, f32)) { self.width = s.0; self.height = s.1; }

    /// Texture sub-rectangle in pixels `(x, y, w, h)`, or `None` for the whole texture.
    /// Use it to draw from a texture atlas; keep `filter="nearest"` or add padding
    /// between atlas cells to avoid bleeding with linear filtering.
    #[getter]
    fn region(&self) -> Option<(f32, f32, f32, f32)> { self.region }
    #[setter]
    fn set_region(&mut self, r: Option<(f32, f32, f32, f32)>) -> PyResult<()> {
        if let Some(r) = r {
            check_region(&self.texture, r)?;
        }
        self.region = r;
        Ok(())
    }

    /// Queue the sprite for drawing (only valid inside `on_draw`). With `screen=True` the position
    /// is in window pixels, the camera is ignored and the sprite is drawn on top of the world (HUD).
    #[pyo3(signature = (screen=false))]
    fn draw(&self, screen: bool) -> PyResult<()> {
        let pushed = if screen { queue::push_ui_sprites([self.command()]) } else { queue::push_sprite(self.command()) };
        if pushed {
            Ok(())
        } else {
            Err(PyRuntimeError::new_err("Sprite.draw() can only be called inside an on_draw callback"))
        }
    }
}
