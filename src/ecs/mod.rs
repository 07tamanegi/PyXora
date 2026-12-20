//! Entity-component storage and systems (spec §5). Python never sees these types
//! directly (spec §4.2 principle 1): `python/ecs.rs` wraps them.

pub mod animation;
pub mod component;
pub mod entity;
pub mod storage;
pub mod system;
pub mod world;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};

static WORLD: LazyLock<Mutex<world::World>> = LazyLock::new(|| Mutex::new(world::World::new()));

/// The default world used by `px.Entity()` and `px.world`.
pub fn world() -> MutexGuard<'static, world::World> {
    WORLD.lock().unwrap_or_else(|e| e.into_inner())
}

static FRAME_ALPHA: AtomicU32 = AtomicU32::new(0);

/// Fraction of the next fixed step that has elapsed, set by the game loop before `on_draw`
/// (spec §6.3 "Interpolation"). Outside a running game it is whatever it was last set to.
pub fn set_frame_alpha(alpha: f32) {
    FRAME_ALPHA.store(alpha.to_bits(), Ordering::Relaxed);
}

pub fn frame_alpha() -> f32 {
    f32::from_bits(FRAME_ALPHA.load(Ordering::Relaxed))
}

/// Advance all animations of the default world (called by the game loop once per frame).
pub fn animate_default(dt: f64) -> animation::AnimationReport {
    animation::animate(&mut world(), dt)
}
