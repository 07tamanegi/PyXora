use std::sync::Arc;

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;

use super::ecs::stale;
use super::texture::PyTexture;
use crate::assets::{Region, TextureAsset};
use crate::ecs::animation::{Animator, Clip, PlayMode};
use crate::ecs::entity::Entity;

fn parse_mode(s: &str) -> PyResult<PlayMode> {
    match s {
        "loop" => Ok(PlayMode::Loop),
        "once" => Ok(PlayMode::Once),
        "ping_pong" => Ok(PlayMode::PingPong),
        other => Err(PyValueError::new_err(format!("mode must be 'loop', 'once' or 'ping_pong', got {other:?}"))),
    }
}

fn mode_name(m: PlayMode) -> &'static str {
    match m {
        PlayMode::Loop => "loop",
        PlayMode::Once => "once",
        PlayMode::PingPong => "ping_pong",
    }
}

fn positive(what: &str, v: f64) -> PyResult<f64> {
    if v.is_finite() && v > 0.0 { Ok(v) } else { Err(PyValueError::new_err(format!("{what} must be finite and greater than 0"))) }
}

fn non_negative(what: &str, v: f64) -> PyResult<f64> {
    if v.is_finite() && v >= 0.0 { Ok(v) } else { Err(PyValueError::new_err(format!("{what} must be finite and >= 0"))) }
}

/// A grid of equally sized frames in one texture. Frames are numbered row by row.
#[pyclass(name = "SpriteSheet", module = "pyxora._native")]
pub struct PySpriteSheet {
    texture: Arc<TextureAsset>,
    frame: (f32, f32),
    margin: f32,
    spacing: f32,
    columns: usize,
    rows: usize,
}

impl PySpriteSheet {
    pub fn texture_asset(&self) -> Arc<TextureAsset> {
        self.texture.clone()
    }

    pub fn frame_size_px(&self) -> (f32, f32) {
        self.frame
    }

    /// Every frame's region, row-major (frame index = tile id).
    pub fn all_regions(&self) -> Vec<Region> {
        (0..self.columns * self.rows).map(|i| self.region(i % self.columns, i / self.columns)).collect()
    }

    fn region(&self, col: usize, row: usize) -> Region {
        (
            self.margin + col as f32 * (self.frame.0 + self.spacing),
            self.margin + row as f32 * (self.frame.1 + self.spacing),
            self.frame.0,
            self.frame.1,
        )
    }
}

#[pymethods]
impl PySpriteSheet {
    /// `margin` is the border around the whole grid, `spacing` the gap between frames (pixels).
    #[new]
    #[pyo3(signature = (texture, frame_width, frame_height, margin=0.0, spacing=0.0))]
    fn new(texture: PyRef<'_, PyTexture>, frame_width: f32, frame_height: f32, margin: f32, spacing: f32) -> PyResult<Self> {
        positive("frame_width", frame_width as f64)?;
        positive("frame_height", frame_height as f64)?;
        non_negative("margin", margin as f64)?;
        non_negative("spacing", spacing as f64)?;
        let tex = texture.asset.clone();
        let fit = |total: u32, frame: f32| -> usize {
            let usable = total as f32 - 2.0 * margin + spacing;
            if usable <= 0.0 { 0 } else { ((usable + 1e-4) / (frame + spacing)).floor() as usize }
        };
        let (columns, rows) = (fit(tex.width, frame_width), fit(tex.height, frame_height));
        if columns == 0 || rows == 0 {
            return Err(PyValueError::new_err(format!(
                "a {frame_width}x{frame_height} frame does not fit in the {}x{} texture (margin {margin}, spacing {spacing})",
                tex.width, tex.height
            )));
        }
        Ok(Self { texture: tex, frame: (frame_width, frame_height), margin, spacing, columns, rows })
    }

    #[getter]
    fn columns(&self) -> usize { self.columns }
    #[getter]
    fn rows(&self) -> usize { self.rows }
    #[getter]
    fn frame_size(&self) -> (f32, f32) { self.frame }
    #[getter]
    fn texture(&self) -> PyTexture { PyTexture { asset: self.texture.clone() } }
    fn __len__(&self) -> usize { self.columns * self.rows }

    /// Region of frame `index` (row-major; negative counts from the end).
    fn __getitem__(&self, index: isize) -> PyResult<Region> {
        let n = self.columns * self.rows;
        let i = if index < 0 { index + n as isize } else { index };
        if i < 0 || i as usize >= n {
            return Err(pyo3::exceptions::PyIndexError::new_err(format!("frame {index} out of range for {n} frames")));
        }
        Ok(self.region(i as usize % self.columns, i as usize / self.columns))
    }

    /// The frame in column `col` of row `row`.
    fn frame(&self, col: usize, row: usize) -> PyResult<Region> {
        if col >= self.columns || row >= self.rows {
            return Err(pyo3::exceptions::PyIndexError::new_err(format!(
                "frame ({col}, {row}) is outside the {}x{} grid", self.columns, self.rows
            )));
        }
        Ok(self.region(col, row))
    }

    /// All frames of one row, left to right.
    fn row(&self, row: usize) -> PyResult<Vec<Region>> {
        if row >= self.rows {
            return Err(pyo3::exceptions::PyIndexError::new_err(format!("row {row} out of range for {} rows", self.rows)));
        }
        Ok((0..self.columns).map(|c| self.region(c, row)).collect())
    }

    /// Frames `start .. start + count` (row-major); `count=None` means up to the end.
    #[pyo3(signature = (start=0, count=None))]
    fn frames(&self, start: usize, count: Option<usize>) -> PyResult<Vec<Region>> {
        let n = self.columns * self.rows;
        let end = match count { Some(c) => start.checked_add(c).filter(|e| *e <= n), None => Some(n) };
        match end {
            Some(end) if start <= end => Ok((start..end).map(|i| self.region(i % self.columns, i / self.columns)).collect()),
            _ => Err(pyo3::exceptions::PyIndexError::new_err(format!("frames {start}.. with count {count:?} exceed the {n} frames"))),
        }
    }
}

/// A sequence of texture regions played at `fps`. `mode`: "loop", "once" (holds the last frame and
/// reports `animation_finished`) or "ping_pong" (0,1,2,1,0,...).
#[pyclass(name = "Clip", module = "pyxora._native")]
#[derive(Clone)]
pub struct PyClip {
    frames: Vec<Region>,
    fps: f64,
    mode: PlayMode,
}

#[pymethods]
impl PyClip {
    #[new]
    #[pyo3(signature = (frames, fps=12.0, mode="loop"))]
    fn new(frames: Vec<Region>, fps: f64, mode: &str) -> PyResult<Self> {
        if frames.is_empty() {
            return Err(PyValueError::new_err("a clip needs at least one frame"));
        }
        for (i, f) in frames.iter().enumerate() {
            if !(f.0.is_finite() && f.1.is_finite() && f.2.is_finite() && f.3.is_finite() && f.2 > 0.0 && f.3 > 0.0 && f.0 >= 0.0 && f.1 >= 0.0) {
                return Err(PyValueError::new_err(format!("frame {i} {f:?} must be (x, y, width, height) with x, y >= 0 and width, height > 0")));
            }
        }
        Ok(Self { frames, fps: positive("fps", fps)?, mode: parse_mode(mode)? })
    }
    #[getter]
    fn frames(&self) -> Vec<Region> { self.frames.clone() }
    #[getter]
    fn fps(&self) -> f64 { self.fps }
    #[getter]
    fn mode(&self) -> &'static str { mode_name(self.mode) }
    /// Length of one pass in seconds.
    #[getter]
    fn duration(&self) -> f64 { self.frames.len() as f64 / self.fps }
    fn __len__(&self) -> usize { self.frames.len() }
}

impl PyClip {
    fn to_clip(&self) -> Clip {
        Clip { frames: self.frames.clone(), fps: self.fps, mode: self.mode }
    }
}

/// Plays clips on the entity's Sprite by changing its `region` (and, with `resize=True`, its size
/// to the frame size). `entity.add(px.Animator({...}))`.
#[pyclass(name = "Animator", module = "pyxora._native")]
#[derive(Clone)]
pub struct PyAnimator {
    clips: Vec<(String, PyClip)>,
    start: Option<String>,
    autoplay: bool,
    speed: f64,
    resize: bool,
}

#[pymethods]
impl PyAnimator {
    /// `clips` maps names to Clips. With `autoplay` (default) it starts `start`, or the first clip.
    #[new]
    #[pyo3(signature = (clips, start=None, autoplay=true, speed=1.0, resize=true))]
    fn new(clips: &Bound<'_, PyDict>, start: Option<String>, autoplay: bool, speed: f64, resize: bool) -> PyResult<Self> {
        let mut list = Vec::with_capacity(clips.len());
        for (k, v) in clips.iter() {
            let name: String = k.extract().map_err(|_| PyValueError::new_err("clip names must be strings"))?;
            let clip: PyClip = v.extract().map_err(|_| PyValueError::new_err(format!("clip {name:?} must be a pyxora.Clip")))?;
            list.push((name, clip));
        }
        if let Some(s) = &start {
            if !list.iter().any(|(n, _)| n == s) {
                let names: Vec<_> = list.iter().map(|(n, _)| n.as_str()).collect();
                return Err(PyValueError::new_err(format!("start clip {s:?} is not in clips {names:?}")));
            }
        }
        Ok(Self { clips: list, start, autoplay, speed: non_negative("speed", speed)?, resize })
    }
}

impl PyAnimator {
    pub fn to_component(&self) -> Animator {
        let mut a = Animator::new(self.clips.iter().map(|(n, c)| (n.clone(), c.to_clip())).collect());
        a.speed = self.speed;
        a.resize = self.resize;
        if self.autoplay {
            if let Some(name) = self.start.clone().or_else(|| self.clips.first().map(|(n, _)| n.clone())) {
                a.play(&name, true).expect("the name was validated");
            }
        }
        a
    }
}

/// Live view of an entity's Animator.
#[pyclass(name = "AnimatorRef", module = "pyxora._native", frozen)]
pub struct PyAnimatorRef {
    pub id: Entity,
}

fn no_animator() -> PyErr {
    PyRuntimeError::new_err("entity no longer has an Animator component")
}

impl PyAnimatorRef {
    fn with<R>(&self, f: impl FnOnce(&mut Animator) -> PyResult<R>) -> PyResult<R> {
        let mut w = crate::ecs::world();
        match w.animator_mut(self.id).map_err(stale)? {
            Some(a) => f(a),
            None => Err(no_animator()),
        }
    }
}

#[pymethods]
impl PyAnimatorRef {
    /// Name of the current clip, or `None` if nothing was ever played.
    #[getter]
    fn current(&self) -> PyResult<Option<String>> { self.with(|a| Ok(a.current_name().map(str::to_owned))) }
    /// Index of the frame being shown within the current clip.
    #[getter]
    fn frame(&self) -> PyResult<Option<usize>> { self.with(|a| Ok(a.frame())) }
    #[getter]
    fn playing(&self) -> PyResult<bool> { self.with(|a| Ok(a.playing)) }
    /// Pause (False) or resume (True) the current clip.
    #[setter]
    fn set_playing(&self, v: bool) -> PyResult<()> {
        self.with(|a| {
            if v && a.current.is_none() {
                return Err(PyValueError::new_err("no clip selected yet; call play(name) first"));
            }
            a.playing = v && !a.finished;
            Ok(())
        })
    }
    /// A `once` clip has run to its end (cleared by `play`).
    #[getter]
    fn finished(&self) -> PyResult<bool> { self.with(|a| Ok(a.finished)) }
    #[getter]
    fn speed(&self) -> PyResult<f64> { self.with(|a| Ok(a.speed)) }
    #[setter]
    fn set_speed(&self, s: f64) -> PyResult<()> {
        let s = non_negative("speed", s)?;
        self.with(|a| { a.speed = s; Ok(()) })
    }
    #[getter]
    fn resize(&self) -> PyResult<bool> { self.with(|a| Ok(a.resize)) }
    #[setter]
    fn set_resize(&self, v: bool) -> PyResult<()> { self.with(|a| { a.resize = v; Ok(()) }) }

    fn clips(&self) -> PyResult<Vec<String>> { self.with(|a| Ok(a.clips.iter().map(|(n, _)| n.clone()).collect())) }

    /// Add a clip, or replace the one with that name.
    fn add_clip(&self, name: String, clip: PyRef<'_, PyClip>) -> PyResult<()> {
        let c = clip.to_clip();
        self.with(|a| { a.add_clip(name, c); Ok(()) })
    }

    /// Start a clip from its first frame. Playing the clip that is already running does nothing
    /// unless `restart=True`; a finished `once` clip always starts over.
    #[pyo3(signature = (name, restart=false))]
    fn play(&self, name: &str, restart: bool) -> PyResult<()> {
        self.with(|a| a.play(name, restart).map_err(PyValueError::new_err))
    }

    /// Stop on the current frame.
    fn stop(&self) -> PyResult<()> { self.with(|a| { a.stop(); Ok(()) }) }
}
