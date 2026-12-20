use std::sync::{Arc, LazyLock};

use glam::Vec2;
use pyo3::exceptions::{PyFileNotFoundError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;

use crate::assets::{Filter, TextureAsset};
use crate::renderer::queue::{self, SpriteCommand};
use crate::text::{Align, Font, LayoutOptions, TextError};

fn text_err(e: TextError) -> PyErr {
    match e {
        TextError::NotFound(_) => PyFileNotFoundError::new_err(e.to_string()),
        TextError::Read { .. } | TextError::Parse(_) => PyValueError::new_err(e.to_string()),
        TextError::AtlasFull => PyRuntimeError::new_err(e.to_string()),
    }
}

fn size_check(size: f32) -> PyResult<f32> {
    if size.is_finite() && size > 0.0 { Ok(size) } else { Err(PyValueError::new_err("size must be finite and greater than 0")) }
}

fn color_of(c: &[f32]) -> PyResult<[f32; 4]> {
    match c {
        [r, g, b] => Ok([*r, *g, *b, 1.0]),
        [r, g, b, a] => Ok([*r, *g, *b, *a]),
        _ => Err(PyValueError::new_err("color must have 3 or 4 components (r, g, b[, a]) in 0.0..=1.0")),
    }
}

fn options(align: &str, max_width: Option<f32>, line_spacing: f32) -> PyResult<LayoutOptions> {
    let align = match align {
        "left" => Align::Left,
        "center" => Align::Center,
        "right" => Align::Right,
        other => return Err(PyValueError::new_err(format!("align must be 'left', 'center' or 'right', got {other:?}"))),
    };
    if let Some(w) = max_width {
        if !(w.is_finite() && w > 0.0) {
            return Err(PyValueError::new_err("max_width must be finite and greater than 0"));
        }
    }
    if !(line_spacing.is_finite() && line_spacing > 0.0) {
        return Err(PyValueError::new_err("line_spacing must be finite and greater than 0"));
    }
    Ok(LayoutOptions { max_width, align, line_spacing })
}

/// A font. `Font(path)` loads a TrueType / OpenType file (rasterised on demand, no shaping);
/// `Font.default()` is the built-in 8x8 pixel font (ASCII, Latin-1, Greek, box drawing, Hiragana).
#[pyclass(name = "Font", module = "pyxora._native")]
#[derive(Clone)]
pub struct PyFont {
    pub font: Arc<Font>,
}

#[pymethods]
impl PyFont {
    #[new]
    fn new(path: &str) -> PyResult<Self> {
        Ok(Self { font: Font::from_file(path).map_err(text_err)? })
    }

    /// The built-in pixel font (shared; needs no file).
    #[staticmethod]
    fn default() -> Self {
        Self { font: Font::bitmap() }
    }

    #[getter]
    fn is_pixel_font(&self) -> bool { self.font.is_bitmap() }

    /// `(width, height)` of the text as `draw_text` would lay it out.
    #[pyo3(signature = (text, size=16.0, max_width=None, line_spacing=1.0))]
    fn measure(&self, text: &str, size: f32, max_width: Option<f32>, line_spacing: f32) -> PyResult<(f32, f32)> {
        Ok(self.font.measure(text, size_check(size)?, &options("left", max_width, line_spacing)?))
    }

    #[pyo3(signature = (size=16.0))]
    fn line_height(&self, size: f32) -> PyResult<f32> {
        Ok(self.font.line_height(size_check(size)?))
    }

    /// Whether the font has a glyph for this single character.
    fn has_glyph(&self, ch: &str) -> PyResult<bool> {
        let mut it = ch.chars();
        match (it.next(), it.next()) {
            (Some(c), None) => Ok(self.font.has_glyph(c)),
            _ => Err(PyValueError::new_err("has_glyph() takes exactly one character")),
        }
    }
}

static WHITE: LazyLock<Arc<TextureAsset>> =
    LazyLock::new(|| TextureAsset::from_rgba(1, 1, vec![255; 4], Filter::Nearest).expect("valid 1x1 texture"));

fn not_drawing(what: &str) -> PyErr {
    PyRuntimeError::new_err(format!("{what} can only be called inside an on_draw callback"))
}

fn push(cmds: Vec<SpriteCommand>, screen: bool) -> bool {
    if screen { queue::push_ui_sprites(cmds) } else { queue::push_sprites(cmds) }
}

fn rect_command(x: f32, y: f32, w: f32, h: f32, color: [f32; 4], z_index: i32) -> SpriteCommand {
    let t = WHITE.clone();
    SpriteCommand {
        uv: t.uv(None),
        texture: t,
        position: Vec2::new(x, y),
        size: Vec2::new(w, h),
        origin: Vec2::ZERO,
        rotation: 0.0,
        color,
        z_index,
    }
}

fn all_finite(v: &[f32]) -> bool {
    v.iter().all(|x| x.is_finite())
}

/// Draw text and return its `(width, height)`. Only valid inside `on_draw`.
///
/// `screen=True` (default) puts it in window pixels on top of the world, unaffected by the camera
/// (positions are rounded to whole pixels so text stays crisp); `screen=False` draws it in the world.
/// `size` is the line height in pixels; `max_width` wraps at spaces; text may contain `\n`.
#[pyfunction]
#[pyo3(signature = (text, position, size=16.0, color=None, font=None, align="left", max_width=None, line_spacing=1.0, screen=true, z_index=0))]
#[allow(clippy::too_many_arguments)]
pub fn draw_text(
    text: &str,
    position: (f32, f32),
    size: f32,
    color: Option<Vec<f32>>,
    font: Option<PyRef<'_, PyFont>>,
    align: &str,
    max_width: Option<f32>,
    line_spacing: f32,
    screen: bool,
    z_index: i32,
) -> PyResult<(f32, f32)> {
    let size = size_check(size)?;
    let color = match color {
        Some(c) => color_of(&c)?,
        None => [1.0; 4],
    };
    let opts = options(align, max_width, line_spacing)?;
    if !position.0.is_finite() || !position.1.is_finite() {
        return Err(PyValueError::new_err("position must be finite"));
    }
    let font = font.map_or_else(Font::bitmap, |f| f.font.clone());
    let (layout, atlas) = font.layout(text, size, &opts).map_err(text_err)?;
    let origin = if screen { Vec2::new(position.0.round(), position.1.round()) } else { Vec2::new(position.0, position.1) };
    let cmds: Vec<SpriteCommand> = layout
        .glyphs
        .iter()
        .map(|g| SpriteCommand {
            texture: atlas.clone(),
            position: origin + Vec2::new(g.x, g.y),
            size: Vec2::new(g.w, g.h),
            origin: Vec2::ZERO,
            rotation: 0.0,
            color,
            uv: atlas.uv(Some(g.region)),
            z_index,
        })
        .collect();
    if !push(cmds, screen) {
        return Err(not_drawing("draw_text()"));
    }
    Ok((layout.width, layout.height))
}

/// Fill a rectangle (top-left `x, y`, size `w, h`). Only valid inside `on_draw`.
#[pyfunction]
#[pyo3(signature = (x, y, width, height, color, screen=true, z_index=0))]
pub fn draw_rect(x: f32, y: f32, width: f32, height: f32, color: Vec<f32>, screen: bool, z_index: i32) -> PyResult<()> {
    let color = color_of(&color)?;
    if !all_finite(&[x, y, width, height]) || width < 0.0 || height < 0.0 {
        return Err(PyValueError::new_err("x, y must be finite and width, height finite and >= 0"));
    }
    if push(vec![rect_command(x, y, width, height, color, z_index)], screen) {
        Ok(())
    } else {
        Err(not_drawing("draw_rect()"))
    }
}

/// Draw a rectangle outline of the given `thickness` inside the rectangle's bounds. The four
/// edges do not overlap, so translucent colours stay uniform at the corners.
#[pyfunction]
#[pyo3(signature = (x, y, width, height, color, thickness=1.0, screen=true, z_index=0))]
pub fn draw_rect_outline(x: f32, y: f32, width: f32, height: f32, color: Vec<f32>, thickness: f32, screen: bool, z_index: i32) -> PyResult<()> {
    let color = color_of(&color)?;
    if !all_finite(&[x, y, width, height, thickness]) || width < 0.0 || height < 0.0 || thickness <= 0.0 {
        return Err(PyValueError::new_err("x, y must be finite, width/height >= 0 and thickness > 0"));
    }
    let t = thickness.min(width / 2.0).min(height / 2.0).max(0.0);
    let inner_h = (height - 2.0 * t).max(0.0);
    let cmds = vec![
        rect_command(x, y, width, t, color, z_index),                          // top
        rect_command(x, y + height - t, width, t, color, z_index),             // bottom
        rect_command(x, y + t, t, inner_h, color, z_index),                    // left
        rect_command(x + width - t, y + t, t, inner_h, color, z_index),        // right
    ];
    if push(cmds, screen) {
        Ok(())
    } else {
        Err(not_drawing("draw_rect_outline()"))
    }
}
