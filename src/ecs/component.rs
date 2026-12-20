//! Component data (spec §5.4). Pure data, no behaviour.
//!
//! Implemented now: `Transform`, `Sprite`, `BoxCollider` (data only until physics in v0.6).
//! `Rigidbody`, `Camera`, `Animation` and `AudioSource` arrive with their own versions.

use std::sync::Arc;

use glam::Vec2;

use crate::assets::{Region, TextureAsset};
use crate::audio::{Playback, SoundAsset};
use crate::renderer::queue::SpriteCommand;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub position: Vec2,
    /// Degrees, clockwise on screen (spec §8).
    pub rotation: f32,
    pub scale: Vec2,
}

impl Default for Transform {
    fn default() -> Self {
        Self { position: Vec2::ZERO, rotation: 0.0, scale: Vec2::ONE }
    }
}

#[derive(Debug, Clone)]
pub struct SpriteData {
    pub texture: Arc<TextureAsset>,
    /// Unscaled size in pixels.
    pub size: Vec2,
    /// Normalised pivot: (0,0) top-left, (0.5,0.5) centre.
    pub origin: Vec2,
    pub color: [f32; 4],
    pub region: Option<Region>,
    pub z_index: i32,
    pub visible: bool,
    /// Registration order, used to keep draw order stable among equal z-indices (spec §7.3).
    pub seq: u64,
}

impl SpriteData {
    pub fn command(&self, t: &Transform) -> SpriteCommand {
        SpriteCommand {
            texture: self.texture.clone(),
            position: t.position,
            size: self.size * t.scale,
            origin: self.origin,
            rotation: t.rotation.to_radians(),
            color: self.color,
            uv: self.texture.uv(self.region),
            z_index: self.z_index,
        }
    }
}

/// Axis-aligned box. Its top-left corner is `position + offset - origin * size` (all scaled by the
/// Transform's scale), so `origin` works like `Sprite.origin`: pass the same value to both and
/// the box covers the sprite. Rotation is ignored (rotated shapes need SAT, which is not done yet).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxCollider {
    pub size: Vec2,
    pub offset: Vec2,
    /// Normalised pivot, (0,0) = top-left like the default `Sprite`.
    pub origin: Vec2,
    /// Triggers report overlaps as events but never push bodies apart.
    pub trigger: bool,
}

/// Circle centred at `position + offset`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CircleCollider {
    pub radius: f32,
    pub offset: Vec2,
    pub trigger: bool,
}

/// An entity has at most one collider.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Collider {
    Box(BoxCollider),
    Circle(CircleCollider),
}

impl Collider {
    pub fn trigger(&self) -> bool {
        match self {
            Collider::Box(b) => b.trigger,
            Collider::Circle(c) => c.trigger,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyType {
    /// Never moves. (A collider without a Rigidbody behaves the same.)
    Static,
    /// Moves by its velocity only; never pushed by collisions or gravity.
    Kinematic,
    /// Affected by gravity, forces and collisions.
    Dynamic,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rigidbody {
    pub body_type: BodyType,
    pub mass: f32,
    pub gravity_scale: f32,
    /// Surface friction coefficient; two bodies combine as sqrt(a * b).
    pub friction: f32,
    /// Bounciness 0..=1; two bodies combine as max(a, b).
    pub restitution: f32,
    /// Pixels per second.
    pub velocity: Vec2,
    /// Accumulated by `apply_force`, consumed (and cleared) by the next physics step.
    pub force: Vec2,
    /// Position at the start of the last physics step, for render interpolation.
    pub prev_position: Vec2,
}

impl Rigidbody {
    pub fn inv_mass(&self) -> f32 {
        if self.body_type == BodyType::Dynamic { 1.0 / self.mass } else { 0.0 }
    }

    /// Dynamic and kinematic bodies are integrated and interpolated for rendering.
    pub fn moves(&self) -> bool {
        self.body_type != BodyType::Static
    }
}

impl Default for Rigidbody {
    fn default() -> Self {
        Self {
            body_type: BodyType::Dynamic,
            mass: 1.0,
            gravity_scale: 1.0,
            friction: 0.4,
            restitution: 0.0,
            velocity: Vec2::ZERO,
            force: Vec2::ZERO,
            prev_position: Vec2::ZERO,
        }
    }
}

/// A sound attached to an entity. The entity owns the playback it started: destroying the entity,
/// removing the component or replacing it stops the sound (a few milliseconds of fade-out avoid a
/// click). There is no positional audio yet: volume does not depend on where the entity is.
pub struct AudioSource {
    pub sound: Arc<SoundAsset>,
    pub volume: f32,
    pub looping: bool,
    pub playback: Option<Playback>,
}

impl std::fmt::Debug for AudioSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioSource")
            .field("sound", &self.sound.path)
            .field("volume", &self.volume)
            .field("looping", &self.looping)
            .field("playing", &self.playback.is_some())
            .finish()
    }
}

impl Drop for AudioSource {
    fn drop(&mut self) {
        if let Some(p) = &self.playback {
            p.stop(0.02);
        }
    }
}
