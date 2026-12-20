//! Python wrappers for the ECS (spec §5.5). The wrappers hold only an `Entity` id: the
//! world owns the entity and its components (spec §5.3), so dropping a wrapper does not
//! destroy anything and a stale wrapper raises `InvalidEntityError`.

// pyo3 0.22's `create_exception!` expands to a `cfg(feature = "gil-refs")` that newer rustc flags.
#![allow(unexpected_cfgs)]

use glam::Vec2;
use pyo3::create_exception;
use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;

use super::animation::{PyAnimator, PyAnimatorRef};
use super::audio::{to_py as audio_err, PyAudioSource, PySound};
use super::sprite::{PySprite, Scale};
use super::texture::PyTexture;
use crate::audio::{self, PlayOptions, PlayState};
use crate::ecs::component::{AudioSource, BodyType, BoxCollider, CircleCollider, Collider, Rigidbody, Transform};
use crate::ecs::entity::Entity;
use crate::ecs::world::{Stale, World};
use crate::ecs::{self, system};
use crate::renderer::queue;

create_exception!(
    _native,
    InvalidEntityError,
    PyRuntimeError,
    "Raised when an Entity handle is used after the entity was destroyed."
);

pub fn stale(e: Stale) -> PyErr {
    InvalidEntityError::new_err(e.to_string())
}

pub fn with_world<R>(f: impl FnOnce(&mut World) -> Result<R, Stale>) -> PyResult<R> {
    f(&mut ecs::world()).map_err(stale)
}

fn finite_pair(what: &str, v: (f32, f32)) -> PyResult<Vec2> {
    if v.0.is_finite() && v.1.is_finite() {
        Ok(Vec2::new(v.0, v.1))
    } else {
        Err(PyValueError::new_err(format!("{what} must be finite")))
    }
}

fn positive_pair(what: &str, v: (f32, f32)) -> PyResult<Vec2> {
    if v.0.is_finite() && v.1.is_finite() && v.0 > 0.0 && v.1 > 0.0 {
        Ok(Vec2::new(v.0, v.1))
    } else {
        Err(PyValueError::new_err(format!("{what} must be finite and greater than 0")))
    }
}

fn positive(what: &str, v: f32) -> PyResult<f32> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(PyValueError::new_err(format!("{what} must be finite and greater than 0")))
    }
}

// ---- component value classes (used with `entity.add(...)`) -----------------------------------

/// Position, rotation (degrees, clockwise) and scale. Every entity has one.
#[pyclass(name = "Transform", module = "pyxora._native")]
#[derive(Clone)]
pub struct PyTransform {
    #[pyo3(get, set)]
    position: (f32, f32),
    #[pyo3(get, set)]
    rotation: f32,
    scale: (f32, f32),
}

#[pymethods]
impl PyTransform {
    #[new]
    #[pyo3(signature = (position=(0.0, 0.0), rotation=0.0, scale=None))]
    fn new(position: (f32, f32), rotation: f32, scale: Option<Scale>) -> Self {
        Self { position, rotation, scale: scale.map(Scale::pair).unwrap_or((1.0, 1.0)) }
    }
    #[getter]
    fn scale(&self) -> (f32, f32) { self.scale }
    #[setter]
    fn set_scale(&mut self, s: Scale) { self.scale = s.pair(); }
}

impl PyTransform {
    fn to_component(&self) -> Transform {
        Transform {
            position: Vec2::new(self.position.0, self.position.1),
            rotation: self.rotation,
            scale: Vec2::new(self.scale.0, self.scale.1),
        }
    }
}

/// Axis-aligned collision box. Its top-left corner is `position + offset - origin * size`, so
/// passing the same `origin` as the Sprite makes the box cover the sprite. Rotation is ignored.
/// A trigger reports overlaps as events but never pushes bodies apart.
#[pyclass(name = "BoxCollider", module = "pyxora._native")]
#[derive(Clone)]
pub struct PyBoxCollider {
    size: (f32, f32),
    #[pyo3(get, set)]
    offset: (f32, f32),
    #[pyo3(get, set)]
    origin: (f32, f32),
    #[pyo3(get, set)]
    trigger: bool,
}

#[pymethods]
impl PyBoxCollider {
    #[new]
    #[pyo3(signature = (width, height, offset=(0.0, 0.0), origin=(0.0, 0.0), trigger=false))]
    fn new(width: f32, height: f32, offset: (f32, f32), origin: (f32, f32), trigger: bool) -> PyResult<Self> {
        positive_pair("collider size", (width, height))?;
        finite_pair("offset", offset)?;
        finite_pair("origin", origin)?;
        Ok(Self { size: (width, height), offset, origin, trigger })
    }
    #[getter]
    fn width(&self) -> f32 { self.size.0 }
    #[getter]
    fn height(&self) -> f32 { self.size.1 }
}

/// Collision circle centred at `position + offset`.
#[pyclass(name = "CircleCollider", module = "pyxora._native")]
#[derive(Clone)]
pub struct PyCircleCollider {
    #[pyo3(get)]
    radius: f32,
    #[pyo3(get, set)]
    offset: (f32, f32),
    #[pyo3(get, set)]
    trigger: bool,
}

#[pymethods]
impl PyCircleCollider {
    #[new]
    #[pyo3(signature = (radius, offset=(0.0, 0.0), trigger=false))]
    fn new(radius: f32, offset: (f32, f32), trigger: bool) -> PyResult<Self> {
        positive("radius", radius)?;
        finite_pair("offset", offset)?;
        Ok(Self { radius, offset, trigger })
    }
}

fn parse_body_type(s: &str) -> PyResult<BodyType> {
    match s {
        "dynamic" => Ok(BodyType::Dynamic),
        "kinematic" => Ok(BodyType::Kinematic),
        "static" => Ok(BodyType::Static),
        other => Err(PyValueError::new_err(format!(
            "body_type must be 'dynamic', 'kinematic' or 'static', got {other:?}"
        ))),
    }
}

fn body_type_name(b: BodyType) -> &'static str {
    match b {
        BodyType::Dynamic => "dynamic",
        BodyType::Kinematic => "kinematic",
        BodyType::Static => "static",
    }
}

fn check_friction(v: f32) -> PyResult<f32> {
    if v.is_finite() && v >= 0.0 { Ok(v) } else { Err(PyValueError::new_err("friction must be finite and >= 0")) }
}

fn check_restitution(v: f32) -> PyResult<f32> {
    if (0.0..=1.0).contains(&v) { Ok(v) } else { Err(PyValueError::new_err("restitution must be between 0 and 1")) }
}

/// Physics body: `dynamic` (gravity, forces, collisions), `kinematic` (moves by velocity only) or
/// `static` (never moves). A collider without a Rigidbody behaves like a static body.
#[pyclass(name = "Rigidbody", module = "pyxora._native")]
#[derive(Clone)]
pub struct PyRigidbody {
    body_type: BodyType,
    mass: f32,
    #[pyo3(get, set)]
    gravity_scale: f32,
    friction: f32,
    restitution: f32,
    #[pyo3(get, set)]
    velocity: (f32, f32),
}

#[pymethods]
impl PyRigidbody {
    #[new]
    #[pyo3(signature = (body_type="dynamic", mass=1.0, gravity_scale=1.0, friction=0.4, restitution=0.0, velocity=(0.0, 0.0)))]
    fn new(body_type: &str, mass: f32, gravity_scale: f32, friction: f32, restitution: f32, velocity: (f32, f32)) -> PyResult<Self> {
        finite_pair("velocity", velocity)?;
        if !gravity_scale.is_finite() {
            return Err(PyValueError::new_err("gravity_scale must be finite"));
        }
        Ok(Self {
            body_type: parse_body_type(body_type)?,
            mass: positive("mass", mass)?,
            gravity_scale,
            friction: check_friction(friction)?,
            restitution: check_restitution(restitution)?,
            velocity,
        })
    }
    #[getter]
    fn body_type(&self) -> &'static str { body_type_name(self.body_type) }
    #[getter]
    fn mass(&self) -> f32 { self.mass }
    #[getter]
    fn friction(&self) -> f32 { self.friction }
    #[getter]
    fn restitution(&self) -> f32 { self.restitution }
}

impl PyRigidbody {
    fn to_component(&self) -> Rigidbody {
        Rigidbody {
            body_type: self.body_type,
            mass: self.mass,
            gravity_scale: self.gravity_scale,
            friction: self.friction,
            restitution: self.restitution,
            velocity: Vec2::new(self.velocity.0, self.velocity.1),
            ..Rigidbody::default()
        }
    }
}

// ---- live views (read/write the world's data) -----------------------------------------------

/// Live view of an entity's Transform. Every access re-checks that the entity is alive.
/// Assigning a position is a teleport: render interpolation restarts from the new position.
#[pyclass(name = "TransformRef", module = "pyxora._native", frozen)]
pub struct PyTransformRef {
    id: Entity,
}

#[pymethods]
impl PyTransformRef {
    #[getter]
    fn position(&self) -> PyResult<(f32, f32)> {
        with_world(|w| w.transform(self.id).map(|t| (t.position.x, t.position.y)))
    }
    #[setter]
    fn set_position(&self, p: (f32, f32)) -> PyResult<()> {
        with_world(|w| w.set_position(self.id, Vec2::new(p.0, p.1)))
    }
    #[getter]
    fn x(&self) -> PyResult<f32> { with_world(|w| w.transform(self.id).map(|t| t.position.x)) }
    #[setter]
    fn set_x(&self, v: f32) -> PyResult<()> {
        with_world(|w| {
            let y = w.transform(self.id)?.position.y;
            w.set_position(self.id, Vec2::new(v, y))
        })
    }
    #[getter]
    fn y(&self) -> PyResult<f32> { with_world(|w| w.transform(self.id).map(|t| t.position.y)) }
    #[setter]
    fn set_y(&self, v: f32) -> PyResult<()> {
        with_world(|w| {
            let x = w.transform(self.id)?.position.x;
            w.set_position(self.id, Vec2::new(x, v))
        })
    }
    #[getter]
    fn rotation(&self) -> PyResult<f32> { with_world(|w| w.transform(self.id).map(|t| t.rotation)) }
    #[setter]
    fn set_rotation(&self, v: f32) -> PyResult<()> { with_world(|w| w.transform_mut(self.id).map(|t| t.rotation = v)) }
    #[getter]
    fn scale(&self) -> PyResult<(f32, f32)> {
        with_world(|w| w.transform(self.id).map(|t| (t.scale.x, t.scale.y)))
    }
    #[setter]
    fn set_scale(&self, s: Scale) -> PyResult<()> {
        let (x, y) = s.pair();
        with_world(|w| w.transform_mut(self.id).map(|t| t.scale = Vec2::new(x, y)))
    }
}

/// Live view of an entity's Sprite component.
#[pyclass(name = "SpriteRef", module = "pyxora._native", frozen)]
pub struct PySpriteRef {
    id: Entity,
}

fn no_sprite() -> PyErr {
    PyRuntimeError::new_err("entity no longer has a Sprite component")
}

impl PySpriteRef {
    fn read<R>(&self, f: impl FnOnce(&crate::ecs::component::SpriteData) -> R) -> PyResult<R> {
        let w = ecs::world();
        match w.sprite(self.id).map_err(stale)? {
            Some(s) => Ok(f(s)),
            None => Err(no_sprite()),
        }
    }
    fn write<R>(&self, f: impl FnOnce(&mut crate::ecs::component::SpriteData) -> PyResult<R>) -> PyResult<R> {
        let mut w = ecs::world();
        match w.sprite_mut(self.id).map_err(stale)? {
            Some(s) => f(s),
            None => Err(no_sprite()),
        }
    }
}

#[pymethods]
impl PySpriteRef {
    #[getter]
    fn color(&self) -> PyResult<(f32, f32, f32, f32)> { self.read(|s| (s.color[0], s.color[1], s.color[2], s.color[3])) }
    #[setter]
    fn set_color(&self, c: Vec<f32>) -> PyResult<()> {
        let v = match c.as_slice() {
            [r, g, b] => [*r, *g, *b, 1.0],
            [r, g, b, a] => [*r, *g, *b, *a],
            _ => return Err(PyValueError::new_err("color must have 3 or 4 components (r, g, b[, a])")),
        };
        self.write(|s| { s.color = v; Ok(()) })
    }
    #[getter]
    fn alpha(&self) -> PyResult<f32> { self.read(|s| s.color[3]) }
    #[setter]
    fn set_alpha(&self, a: f32) -> PyResult<()> { self.write(|s| { s.color[3] = a; Ok(()) }) }
    #[getter]
    fn z_index(&self) -> PyResult<i32> { self.read(|s| s.z_index) }
    #[setter]
    fn set_z_index(&self, z: i32) -> PyResult<()> { self.write(|s| { s.z_index = z; Ok(()) }) }
    #[getter]
    fn visible(&self) -> PyResult<bool> { self.read(|s| s.visible) }
    #[setter]
    fn set_visible(&self, v: bool) -> PyResult<()> { self.write(|s| { s.visible = v; Ok(()) }) }
    /// Unscaled size in pixels (the Transform's scale multiplies it).
    #[getter]
    fn size(&self) -> PyResult<(f32, f32)> { self.read(|s| (s.size.x, s.size.y)) }
    #[setter]
    fn set_size(&self, v: (f32, f32)) -> PyResult<()> { self.write(|s| { s.size = Vec2::new(v.0, v.1); Ok(()) }) }
    #[getter]
    fn origin(&self) -> PyResult<(f32, f32)> { self.read(|s| (s.origin.x, s.origin.y)) }
    #[setter]
    fn set_origin(&self, v: (f32, f32)) -> PyResult<()> { self.write(|s| { s.origin = Vec2::new(v.0, v.1); Ok(()) }) }
    #[getter]
    fn region(&self) -> PyResult<Option<(f32, f32, f32, f32)>> { self.read(|s| s.region) }
    #[setter]
    fn set_region(&self, r: Option<(f32, f32, f32, f32)>) -> PyResult<()> {
        self.write(|s| {
            if let Some(r) = r {
                s.texture.check_region(r).map_err(PyValueError::new_err)?;
            }
            s.region = r;
            Ok(())
        })
    }
    #[getter]
    fn texture(&self) -> PyResult<PyTexture> { self.read(|s| PyTexture { asset: s.texture.clone() }) }
    #[setter]
    fn set_texture(&self, t: PyRef<'_, PyTexture>) -> PyResult<()> {
        self.write(|s| {
            if let Some(r) = s.region {
                t.asset.check_region(r).map_err(PyValueError::new_err)?;
            }
            s.texture = t.asset.clone();
            Ok(())
        })
    }
}

/// Live view of an entity's BoxCollider.
#[pyclass(name = "ColliderRef", module = "pyxora._native", frozen)]
pub struct PyColliderRef {
    id: Entity,
}

impl PyColliderRef {
    fn with<R>(&self, f: impl FnOnce(&mut BoxCollider) -> PyResult<R>) -> PyResult<R> {
        let mut w = ecs::world();
        match w.collider_mut(self.id).map_err(stale)? {
            Some(Collider::Box(c)) => f(c),
            _ => Err(PyRuntimeError::new_err("entity no longer has a BoxCollider component")),
        }
    }
}

#[pymethods]
impl PyColliderRef {
    #[getter]
    fn size(&self) -> PyResult<(f32, f32)> { self.with(|c| Ok((c.size.x, c.size.y))) }
    #[setter]
    fn set_size(&self, v: (f32, f32)) -> PyResult<()> {
        let s = positive_pair("collider size", v)?;
        self.with(|c| { c.size = s; Ok(()) })
    }
    #[getter]
    fn offset(&self) -> PyResult<(f32, f32)> { self.with(|c| Ok((c.offset.x, c.offset.y))) }
    #[setter]
    fn set_offset(&self, v: (f32, f32)) -> PyResult<()> {
        let o = finite_pair("offset", v)?;
        self.with(|c| { c.offset = o; Ok(()) })
    }
    #[getter]
    fn origin(&self) -> PyResult<(f32, f32)> { self.with(|c| Ok((c.origin.x, c.origin.y))) }
    #[setter]
    fn set_origin(&self, v: (f32, f32)) -> PyResult<()> {
        let o = finite_pair("origin", v)?;
        self.with(|c| { c.origin = o; Ok(()) })
    }
    #[getter]
    fn trigger(&self) -> PyResult<bool> { self.with(|c| Ok(c.trigger)) }
    #[setter]
    fn set_trigger(&self, t: bool) -> PyResult<()> { self.with(|c| { c.trigger = t; Ok(()) }) }
}

/// Live view of an entity's CircleCollider.
#[pyclass(name = "CircleColliderRef", module = "pyxora._native", frozen)]
pub struct PyCircleColliderRef {
    id: Entity,
}

impl PyCircleColliderRef {
    fn with<R>(&self, f: impl FnOnce(&mut CircleCollider) -> PyResult<R>) -> PyResult<R> {
        let mut w = ecs::world();
        match w.collider_mut(self.id).map_err(stale)? {
            Some(Collider::Circle(c)) => f(c),
            _ => Err(PyRuntimeError::new_err("entity no longer has a CircleCollider component")),
        }
    }
}

#[pymethods]
impl PyCircleColliderRef {
    #[getter]
    fn radius(&self) -> PyResult<f32> { self.with(|c| Ok(c.radius)) }
    #[setter]
    fn set_radius(&self, r: f32) -> PyResult<()> {
        let r = positive("radius", r)?;
        self.with(|c| { c.radius = r; Ok(()) })
    }
    #[getter]
    fn offset(&self) -> PyResult<(f32, f32)> { self.with(|c| Ok((c.offset.x, c.offset.y))) }
    #[setter]
    fn set_offset(&self, v: (f32, f32)) -> PyResult<()> {
        let o = finite_pair("offset", v)?;
        self.with(|c| { c.offset = o; Ok(()) })
    }
    #[getter]
    fn trigger(&self) -> PyResult<bool> { self.with(|c| Ok(c.trigger)) }
    #[setter]
    fn set_trigger(&self, t: bool) -> PyResult<()> { self.with(|c| { c.trigger = t; Ok(()) }) }
}

/// Live view of an entity's Rigidbody.
#[pyclass(name = "RigidbodyRef", module = "pyxora._native", frozen)]
pub struct PyRigidbodyRef {
    id: Entity,
}

impl PyRigidbodyRef {
    fn with<R>(&self, f: impl FnOnce(&mut Rigidbody) -> PyResult<R>) -> PyResult<R> {
        let mut w = ecs::world();
        match w.rigidbody_mut(self.id).map_err(stale)? {
            Some(rb) => f(rb),
            None => Err(PyRuntimeError::new_err("entity no longer has a Rigidbody component")),
        }
    }
}

#[pymethods]
impl PyRigidbodyRef {
    #[getter]
    fn body_type(&self) -> PyResult<&'static str> { self.with(|r| Ok(body_type_name(r.body_type))) }
    #[setter]
    fn set_body_type(&self, s: &str) -> PyResult<()> {
        let b = parse_body_type(s)?;
        self.with(|r| { r.body_type = b; Ok(()) })
    }
    #[getter]
    fn mass(&self) -> PyResult<f32> { self.with(|r| Ok(r.mass)) }
    #[setter]
    fn set_mass(&self, m: f32) -> PyResult<()> {
        let m = positive("mass", m)?;
        self.with(|r| { r.mass = m; Ok(()) })
    }
    #[getter]
    fn gravity_scale(&self) -> PyResult<f32> { self.with(|r| Ok(r.gravity_scale)) }
    #[setter]
    fn set_gravity_scale(&self, g: f32) -> PyResult<()> {
        if !g.is_finite() {
            return Err(PyValueError::new_err("gravity_scale must be finite"));
        }
        self.with(|r| { r.gravity_scale = g; Ok(()) })
    }
    #[getter]
    fn friction(&self) -> PyResult<f32> { self.with(|r| Ok(r.friction)) }
    #[setter]
    fn set_friction(&self, f: f32) -> PyResult<()> {
        let f = check_friction(f)?;
        self.with(|r| { r.friction = f; Ok(()) })
    }
    #[getter]
    fn restitution(&self) -> PyResult<f32> { self.with(|r| Ok(r.restitution)) }
    #[setter]
    fn set_restitution(&self, e: f32) -> PyResult<()> {
        let e = check_restitution(e)?;
        self.with(|r| { r.restitution = e; Ok(()) })
    }
    /// Pixels per second, +y down.
    #[getter]
    fn velocity(&self) -> PyResult<(f32, f32)> { self.with(|r| Ok((r.velocity.x, r.velocity.y))) }
    #[setter]
    fn set_velocity(&self, v: (f32, f32)) -> PyResult<()> {
        let v = finite_pair("velocity", v)?;
        self.with(|r| { r.velocity = v; Ok(()) })
    }
    /// Instantly change velocity by `impulse / mass`. Only affects dynamic bodies.
    fn apply_impulse(&self, x: f32, y: f32) -> PyResult<()> {
        let i = finite_pair("impulse", (x, y))?;
        self.with(|r| { r.velocity += i * r.inv_mass(); Ok(()) })
    }
    /// Add a force (px·mass/s²) for the next physics step only. Only affects dynamic bodies.
    fn apply_force(&self, x: f32, y: f32) -> PyResult<()> {
        let f = finite_pair("force", (x, y))?;
        self.with(|r| { r.force += f; Ok(()) })
    }
}

/// Live view of an entity's AudioSource.
#[pyclass(name = "AudioSourceRef", module = "pyxora._native", frozen)]
pub struct PyAudioSourceRef {
    id: Entity,
}

fn no_audio_source() -> PyErr {
    PyRuntimeError::new_err("entity no longer has an AudioSource component")
}

impl PyAudioSourceRef {
    fn with<R>(&self, f: impl FnOnce(&mut AudioSource) -> PyResult<R>) -> PyResult<R> {
        let mut w = ecs::world();
        match w.audio_source_mut(self.id).map_err(stale)? {
            Some(a) => f(a),
            None => Err(no_audio_source()),
        }
    }
}

/// Start `source` from the beginning, stopping whatever it was playing.
fn start(source: &mut AudioSource) -> PyResult<()> {
    if let Some(old) = source.playback.take() {
        old.stop(0.0);
    }
    let opts = PlayOptions { volume: source.volume, looping: source.looping, pitch: 1.0 };
    source.playback = Some(audio::audio().play(&source.sound, opts).map_err(audio_err)?);
    Ok(())
}

#[pymethods]
impl PyAudioSourceRef {
    /// Play from the start (restarts if already playing).
    fn play(&self) -> PyResult<()> { self.with(start) }

    #[pyo3(signature = (fade=0.0))]
    fn stop(&self, fade: f64) -> PyResult<()> {
        if !(fade.is_finite() && fade >= 0.0) {
            return Err(PyValueError::new_err("fade must be finite and >= 0 seconds"));
        }
        self.with(|a| { if let Some(p) = &a.playback { p.stop(fade); } Ok(()) })
    }
    fn pause(&self) -> PyResult<()> { self.with(|a| { if let Some(p) = &a.playback { p.pause(0.0); } Ok(()) }) }
    fn resume(&self) -> PyResult<()> { self.with(|a| { if let Some(p) = &a.playback { p.resume(0.0); } Ok(()) }) }

    /// "playing", "paused", "stopped" (also before the first play) or "unavailable".
    #[getter]
    fn state(&self) -> PyResult<&'static str> {
        self.with(|a| Ok(a.playback.as_ref().map_or(PlayState::Stopped, |p| p.state()).name()))
    }
    #[getter]
    fn playing(&self) -> PyResult<bool> { self.with(|a| Ok(a.playback.as_ref().is_some_and(|p| p.state() == PlayState::Playing))) }
    /// Seconds into the current play (0 if it never played).
    #[getter]
    fn position(&self) -> PyResult<f64> { self.with(|a| Ok(a.playback.as_ref().map_or(0.0, |p| p.position()))) }

    #[getter]
    fn volume(&self) -> PyResult<f32> { self.with(|a| Ok(a.volume)) }
    /// Applies immediately to what is playing.
    #[setter]
    fn set_volume(&self, v: f32) -> PyResult<()> {
        if !(v.is_finite() && v >= 0.0) {
            return Err(PyValueError::new_err("volume must be finite and >= 0"));
        }
        self.with(|a| { a.volume = v; if let Some(p) = &a.playback { p.set_volume(v); } Ok(()) })
    }
    /// Whether the next `play()` loops.
    #[getter]
    fn r#loop(&self) -> PyResult<bool> { self.with(|a| Ok(a.looping)) }
    #[setter]
    fn set_loop(&self, v: bool) -> PyResult<()> { self.with(|a| { a.looping = v; Ok(()) }) }
    #[getter]
    fn sound(&self) -> PyResult<PySound> { self.with(|a| Ok(PySound { asset: a.sound.clone() })) }
}

// ---- Entity ------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Kind {
    Transform,
    Sprite,
    Box,
    Circle,
    Rigidbody,
    Animator,
    AudioSource,
}

fn kind_of(py: Python<'_>, t: &Bound<'_, PyAny>) -> PyResult<Kind> {
    if t.is(&py.get_type_bound::<PyTransform>()) {
        Ok(Kind::Transform)
    } else if t.is(&py.get_type_bound::<PySprite>()) {
        Ok(Kind::Sprite)
    } else if t.is(&py.get_type_bound::<PyBoxCollider>()) {
        Ok(Kind::Box)
    } else if t.is(&py.get_type_bound::<PyCircleCollider>()) {
        Ok(Kind::Circle)
    } else if t.is(&py.get_type_bound::<PyRigidbody>()) {
        Ok(Kind::Rigidbody)
    } else if t.is(&py.get_type_bound::<PyAnimator>()) {
        Ok(Kind::Animator)
    } else if t.is(&py.get_type_bound::<PyAudioSource>()) {
        Ok(Kind::AudioSource)
    } else {
        Err(PyTypeError::new_err(
            "expected a component type: Transform, Sprite, BoxCollider, CircleCollider, Rigidbody, Animator or AudioSource",
        ))
    }
}

/// A game object. It is only a handle: the world owns the entity and its components, so
/// letting the Python object go out of scope does *not* remove the entity; call `destroy()`.
#[pyclass(name = "Entity", module = "pyxora._native", frozen, eq, hash)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PyEntity {
    id: Entity,
}

impl PyEntity {
    pub fn from_id(id: Entity) -> Self {
        Self { id }
    }

    pub fn entity_id(&self) -> Entity {
        self.id
    }

    pub fn describe(&self) -> String {
        let dead = if ecs::world().is_alive(self.id) { "" } else { ", destroyed" };
        format!("Entity(index={}, generation={}{dead})", self.id.index, self.id.generation)
    }
}

#[pymethods]
impl PyEntity {
    #[new]
    #[pyo3(signature = (position=(0.0, 0.0), rotation=0.0, scale=None))]
    fn new(position: (f32, f32), rotation: f32, scale: Option<Scale>) -> Self {
        let t = PyTransform::new(position, rotation, scale).to_component();
        Self { id: ecs::world().spawn(t) }
    }

    /// False once the entity has been destroyed (never raises).
    #[getter]
    fn alive(&self) -> bool { ecs::world().is_alive(self.id) }

    /// Unique while the entity lives; a destroyed entity's id is never reused by another entity.
    #[getter]
    fn id(&self) -> u64 { self.id.to_bits() }

    #[getter]
    fn transform(&self) -> PyResult<PyTransformRef> {
        with_world(|w| w.check(self.id))?;
        Ok(PyTransformRef { id: self.id })
    }

    #[getter]
    fn sprite(&self) -> PyResult<Option<PySpriteRef>> {
        Ok(with_world(|w| w.sprite(self.id).map(|s| s.is_some()))?.then_some(PySpriteRef { id: self.id }))
    }

    /// The BoxCollider or CircleCollider view (an entity has at most one), or `None`.
    #[getter]
    fn collider(&self, py: Python<'_>) -> PyResult<PyObject> {
        let kind = with_world(|w| w.collider(self.id).map(|c| c.copied()))?;
        Ok(match kind {
            Some(Collider::Box(_)) => PyColliderRef { id: self.id }.into_py(py),
            Some(Collider::Circle(_)) => PyCircleColliderRef { id: self.id }.into_py(py),
            None => py.None(),
        })
    }

    #[getter]
    fn rigidbody(&self) -> PyResult<Option<PyRigidbodyRef>> {
        Ok(with_world(|w| w.rigidbody(self.id).map(|r| r.is_some()))?.then_some(PyRigidbodyRef { id: self.id }))
    }

    #[getter]
    fn animator(&self) -> PyResult<Option<PyAnimatorRef>> {
        Ok(with_world(|w| w.animator(self.id).map(|a| a.is_some()))?.then_some(PyAnimatorRef { id: self.id }))
    }

    #[getter]
    fn audio_source(&self) -> PyResult<Option<PyAudioSourceRef>> {
        Ok(with_world(|w| w.audio_source(self.id).map(|a| a.is_some()))?.then_some(PyAudioSourceRef { id: self.id }))
    }

    /// Attach a component. A `Sprite` is copied: its appearance is used, its own position and
    /// rotation are not (the entity's Transform decides), and later edits to the original
    /// object do not affect the entity. Adding a component of a type the entity already has
    /// replaces it; an entity has one collider, so a box replaces a circle and vice versa.
    fn add(&self, component: &Bound<'_, PyAny>) -> PyResult<()> {
        if let Ok(s) = component.downcast::<PySprite>() {
            let data = s.borrow().to_component();
            with_world(|w| w.set_sprite(self.id, data))?;
        } else if let Ok(c) = component.downcast::<PyBoxCollider>() {
            let c = c.borrow();
            let bc = BoxCollider {
                size: Vec2::new(c.size.0, c.size.1),
                offset: Vec2::new(c.offset.0, c.offset.1),
                origin: Vec2::new(c.origin.0, c.origin.1),
                trigger: c.trigger,
            };
            with_world(|w| w.set_collider(self.id, Collider::Box(bc)))?;
        } else if let Ok(c) = component.downcast::<PyCircleCollider>() {
            let c = c.borrow();
            let cc = CircleCollider { radius: c.radius, offset: Vec2::new(c.offset.0, c.offset.1), trigger: c.trigger };
            with_world(|w| w.set_collider(self.id, Collider::Circle(cc)))?;
        } else if let Ok(r) = component.downcast::<PyRigidbody>() {
            let rb = r.borrow().to_component();
            with_world(|w| w.set_rigidbody(self.id, rb))?;
        } else if let Ok(t) = component.downcast::<PyTransform>() {
            let t = t.borrow().to_component();
            with_world(|w| w.set_transform(self.id, t))?;
        } else if let Ok(a) = component.downcast::<PyAnimator>() {
            let animator = a.borrow().to_component();
            with_world(|w| w.set_animator(self.id, animator))?;
        } else if let Ok(a) = component.downcast::<PyAudioSource>() {
            let src = a.borrow();
            let mut source = AudioSource { sound: src.sound.clone(), volume: src.volume, looping: src.looping, playback: None };
            if src.autoplay {
                start(&mut source)?;
            }
            with_world(|w| w.set_audio_source(self.id, source))?;
        } else {
            let name = component.get_type().name()?;
            return Err(PyTypeError::new_err(format!(
                "cannot add {name} to an entity; expected Transform, Sprite, BoxCollider, CircleCollider, Rigidbody, Animator or AudioSource"
            )));
        }
        Ok(())
    }

    /// Remove a component type. Returns whether the entity had it. Transform cannot be removed.
    fn remove(&self, py: Python<'_>, kind: &Bound<'_, PyAny>) -> PyResult<bool> {
        match kind_of(py, kind)? {
            Kind::Transform => Err(PyValueError::new_err("an entity always has a Transform; it cannot be removed")),
            Kind::Sprite => with_world(|w| w.remove_sprite(self.id)),
            Kind::Rigidbody => with_world(|w| w.remove_rigidbody(self.id)),
            Kind::Animator => with_world(|w| w.remove_animator(self.id)),
            Kind::AudioSource => with_world(|w| w.remove_audio_source(self.id)),
            Kind::Box => with_world(|w| match w.collider(self.id)? {
                Some(Collider::Box(_)) => w.remove_collider(self.id),
                _ => Ok(false),
            }),
            Kind::Circle => with_world(|w| match w.collider(self.id)? {
                Some(Collider::Circle(_)) => w.remove_collider(self.id),
                _ => Ok(false),
            }),
        }
    }

    fn has(&self, py: Python<'_>, kind: &Bound<'_, PyAny>) -> PyResult<bool> {
        match kind_of(py, kind)? {
            Kind::Transform => with_world(|w| w.check(self.id)).map(|_| true),
            Kind::Sprite => with_world(|w| w.sprite(self.id).map(|s| s.is_some())),
            Kind::Rigidbody => with_world(|w| w.rigidbody(self.id).map(|r| r.is_some())),
            Kind::Animator => with_world(|w| w.animator(self.id).map(|a| a.is_some())),
            Kind::AudioSource => with_world(|w| w.audio_source(self.id).map(|a| a.is_some())),
            Kind::Box => with_world(|w| w.collider(self.id).map(|c| matches!(c, Some(Collider::Box(_))))),
            Kind::Circle => with_world(|w| w.collider(self.id).map(|c| matches!(c, Some(Collider::Circle(_))))),
        }
    }

    /// The live view for a component type, or `None` if the entity does not have it.
    fn get(&self, py: Python<'_>, kind: &Bound<'_, PyAny>) -> PyResult<PyObject> {
        Ok(match kind_of(py, kind)? {
            Kind::Transform => self.transform()?.into_py(py),
            Kind::Sprite => self.sprite()?.into_py(py),
            Kind::Rigidbody => self.rigidbody()?.into_py(py),
            Kind::Animator => self.animator()?.into_py(py),
            Kind::AudioSource => self.audio_source()?.into_py(py),
            Kind::Box => {
                if self.has(py, kind)? { PyColliderRef { id: self.id }.into_py(py) } else { py.None() }
            }
            Kind::Circle => {
                if self.has(py, kind)? { PyCircleColliderRef { id: self.id }.into_py(py) } else { py.None() }
            }
        })
    }

    /// Draw this entity's sprite (only valid inside `on_draw`).
    fn draw(&self) -> PyResult<()> {
        let cmd = {
            let w = ecs::world();
            let t = *w.transform(self.id).map_err(stale)?;
            let s = w
                .sprite(self.id)
                .map_err(stale)?
                .ok_or_else(|| PyRuntimeError::new_err("entity has no Sprite component"))?;
            system::sprite_command_for(&w, self.id.index, s, &t, ecs::frame_alpha())
        };
        if queue::push_sprite(cmd) {
            Ok(())
        } else {
            Err(PyRuntimeError::new_err("Entity.draw() can only be called inside an on_draw callback"))
        }
    }

    /// Destroy the entity and all its components. Destroying twice raises InvalidEntityError.
    fn destroy(&self) -> PyResult<()> {
        with_world(|w| w.destroy(self.id))
    }

    fn __repr__(&self) -> String {
        self.describe()
    }
}

// ---- World ---------------------------------------------------------------------------------------

/// The default world holding every entity. `px.world`.
#[pyclass(name = "World", module = "pyxora._native", frozen)]
pub struct PyWorld;

fn ids(es: &[PyRef<'_, PyEntity>]) -> Vec<Entity> {
    es.iter().map(|e| e.id).collect()
}

#[pymethods]
impl PyWorld {
    /// Number of live entities.
    #[getter]
    fn count(&self) -> usize { ecs::world().len() }
    fn __len__(&self) -> usize { self.count() }

    /// Submit every visible entity sprite for drawing, in registration order (only valid
    /// inside `on_draw`). The renderer then orders by z-index; equal z-indices keep this order.
    /// Bodies that move under physics are drawn interpolated between their last two physics steps.
    fn draw(&self) -> PyResult<()> {
        let cmds = system::sprite_commands(&ecs::world(), ecs::frame_alpha());
        if queue::push_sprites(cmds) {
            Ok(())
        } else {
            Err(PyRuntimeError::new_err("World.draw() can only be called inside an on_draw callback"))
        }
    }

    /// Advance all Animators by `dt` seconds and return the `animation_finished` events. Games do
    /// not need this (the loop animates every frame); it is for tools and headless tests. Raises
    /// ValueError if a clip frame lies outside its sprite's texture (that animation is stopped).
    fn update_animations(&self, dt: f64) -> PyResult<Vec<super::input::PyEvent>> {
        if !(dt.is_finite() && dt >= 0.0) {
            return Err(PyValueError::new_err("dt must be finite and >= 0"));
        }
        let report = ecs::animate_default(dt);
        if let Some((_, why)) = report.errors.first() {
            return Err(PyValueError::new_err(why.clone()));
        }
        Ok(report
            .events
            .into_iter()
            .map(|e| {
                super::input::PyEvent::from_event(&crate::input::events::Event {
                    time: 0.0,
                    kind: crate::input::events::EventKind::AnimationFinished { entity: e.entity.to_bits(), clip: e.clip },
                })
            })
            .collect())
    }

    /// Destroy every entity; all existing Entity handles become invalid.
    fn clear(&self) { ecs::world().clear() }

    fn entities(&self) -> Vec<PyEntity> {
        ecs::world().entities().into_iter().map(|id| PyEntity { id }).collect()
    }

    /// Entities that have a component type (`Transform` matches all).
    fn query(&self, py: Python<'_>, kind: &Bound<'_, PyAny>) -> PyResult<Vec<PyEntity>> {
        let w = ecs::world();
        let list = match kind_of(py, kind)? {
            Kind::Transform => w.entities(),
            Kind::Sprite => w.entities_with_sprite(),
            Kind::Rigidbody => w.entities_with_rigidbody(),
            Kind::Animator => w.entities_with_animator(),
            Kind::AudioSource => w.entities_with_audio_source(),
            Kind::Box => w.entities_with_collider(|c| matches!(c, Collider::Box(_))),
            Kind::Circle => w.entities_with_collider(|c| matches!(c, Collider::Circle(_))),
        };
        Ok(list.into_iter().map(|id| PyEntity { id }).collect())
    }

    /// Create many entities in one call, optionally each with a copy of `sprite`.
    #[pyo3(signature = (positions, sprite=None))]
    fn spawn_many(&self, positions: Vec<(f32, f32)>, sprite: Option<PyRef<'_, PySprite>>) -> PyResult<Vec<PyEntity>> {
        let data = sprite.map(|s| s.to_component());
        let mut w = ecs::world();
        let mut out = Vec::with_capacity(positions.len());
        for p in positions {
            let id = w.spawn(Transform { position: Vec2::new(p.0, p.1), ..Default::default() });
            if let Some(d) = &data {
                w.set_sprite(id, d.clone()).map_err(stale)?;
            }
            out.push(PyEntity { id });
        }
        Ok(out)
    }

    /// Positions of many entities with a single call.
    fn positions(&self, entities: Vec<PyRef<'_, PyEntity>>) -> PyResult<Vec<(f32, f32)>> {
        let ps = with_world(|w| w.positions(&ids(&entities)))?;
        Ok(ps.into_iter().map(|p| (p.x, p.y)).collect())
    }

    /// Set the positions of many entities with a single call (a teleport: render interpolation
    /// restarts). All-or-nothing: if any entity has been destroyed, nothing is changed and
    /// `InvalidEntityError` is raised.
    fn set_positions(&self, entities: Vec<PyRef<'_, PyEntity>>, positions: Vec<(f32, f32)>) -> PyResult<()> {
        if entities.len() != positions.len() {
            return Err(PyValueError::new_err(format!(
                "got {} entities but {} positions",
                entities.len(),
                positions.len()
            )));
        }
        let ps: Vec<Vec2> = positions.iter().map(|p| Vec2::new(p.0, p.1)).collect();
        with_world(|w| w.set_positions(&ids(&entities), &ps))
    }
}
