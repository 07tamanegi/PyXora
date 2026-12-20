//! 2D physics (spec §9). Pure Rust, no PyO3: the Python layer wraps `PhysicsState` and `step`.
//!
//! Implemented: AABB and circle colliders, spatial-hash broad phase, rigidbodies (gravity,
//! velocity, forces, mass, friction, restitution), static / kinematic / dynamic bodies, trigger
//! colliders, enter / exit events, overlap queries.
//! Not implemented yet: SAT (rotated / convex shapes), rotation, continuous collision detection.

pub mod fast;
pub mod hash;
pub mod shapes;
pub mod step;

use std::sync::{LazyLock, Mutex, MutexGuard};

use step::PhysicsState;

static STATE: LazyLock<Mutex<PhysicsState>> = LazyLock::new(|| Mutex::new(PhysicsState::default()));

pub fn state() -> MutexGuard<'static, PhysicsState> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Step the default world once (called by the game loop after each fixed update) and convert the
/// collision events into queueable event kinds.
pub fn fixed_step(dt: f32) -> Vec<crate::input::events::EventKind> {
    let events = {
        let mut world = crate::ecs::world();
        step::step(&mut world, &mut state(), dt)
    };
    events.into_iter().map(event_kind).collect()
}

pub fn event_kind(e: step::CollisionEvent) -> crate::input::events::EventKind {
    use crate::input::events::EventKind;
    match e.kind {
        step::CollisionKind::Enter { normal } => EventKind::CollisionEnter {
            entity: e.a.to_bits(),
            other: e.b.to_bits(),
            normal: (normal.x, normal.y),
            trigger: e.trigger,
        },
        step::CollisionKind::Exit => {
            EventKind::CollisionExit { entity: e.a.to_bits(), other: e.b.to_bits(), trigger: e.trigger }
        }
    }
}
