//! The physics step (spec §9, run after the fixed update, §6.3).
//!
//! 1. integrate dynamic / kinematic bodies (gravity, forces, velocity)
//! 2. broad phase: spatial hash over collider bounds
//! 3. narrow phase: AABB / circle contacts
//! 4. collision events: enter / exit from the difference between this and the previous step
//! 5. solve: sequential impulses (restitution, friction) + positional correction
//! 6. write the results back to Transform / Rigidbody
//!
//! Limitations: no rotation or torque, no continuous collision detection (a body moving more
//! than its own size in one step can tunnel through a thin wall), no sleeping, no layers.


use glam::Vec2;

use super::fast::FastMap;
use super::hash::SpatialHash;
use super::shapes::{bounds, collide, contains_point, Shape};
use crate::ecs::component::{BodyType, Collider};
use crate::ecs::entity::Entity;
use crate::ecs::world::World;

/// Approach speed (px/s) below which restitution is ignored, so resting bodies do not jitter.
pub const REST_THRESHOLD: f32 = 30.0;
/// Overlap (px) tolerated before positional correction starts.
pub const SLOP: f32 = 0.05;
/// Fraction of the remaining overlap corrected per iteration.
pub const CORRECTION: f32 = 0.8;

#[derive(Debug, Clone)]
pub struct Settings {
    /// Pixels per second squared; +y is down (spec §8).
    pub gravity: Vec2,
    /// Broad-phase grid cell size in pixels; `None` (the default) picks one from the bodies each step.
    pub cell_size: Option<f32>,
    pub velocity_iterations: u32,
    pub position_iterations: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { gravity: Vec2::new(0.0, 980.0), cell_size: None, velocity_iterations: 6, position_iterations: 3 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CollisionKind {
    /// `normal` points from `a` to `b`.
    Enter { normal: Vec2 },
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CollisionEvent {
    pub kind: CollisionKind,
    /// The pair is always reported in the same order (`a < b` by index, then generation).
    pub a: Entity,
    pub b: Entity,
    /// True if either collider is a trigger (a trigger never pushes anything).
    pub trigger: bool,
}

/// A collider flattened into world space.
#[derive(Debug, Clone)]
pub struct Body {
    pub entity: Entity,
    pub index: u32,
    pub shape: Shape,
    pub center: Vec2,
    /// `center - transform.position`, constant for a given body.
    pub offset: Vec2,
    pub vel: Vec2,
    pub inv_mass: f32,
    pub kind: BodyType,
    pub trigger: bool,
    pub friction: f32,
    pub restitution: f32,
}

struct Cache {
    version: u64,
    /// The `Settings::cell_size` this cache was built for.
    cell_setting: Option<f32>,
    bodies: Vec<Body>,
    hash: SpatialHash,
}

#[derive(Default)]
pub struct PhysicsState {
    pub settings: Settings,
    /// Pairs overlapping after the previous step, keyed by (a bits, b bits).
    pairs: FastMap<(u64, u64), Pair>,
    cache: Option<Cache>,
}

/// Flatten every collider into world space. Box and offset sizes use |scale|; circles use the
/// larger axis scale. Rotation is ignored.
pub fn gather(world: &World) -> Vec<Body> {
    let (alloc, transforms, rigidbodies, colliders) = world.physics_view();
    let mut out = Vec::with_capacity(colliders.len());
    for (index, collider) in colliders.iter() {
        let (Some(entity), Some(t)) = (alloc.entity_at(index), transforms.get(index)) else { continue };
        let scale = t.scale.abs();
        let (shape, center) = match collider {
            Collider::Box(b) => {
                let size = b.size * scale;
                let top_left = t.position + b.offset * scale - b.origin * size;
                (Shape::Box { half: size * 0.5 }, top_left + size * 0.5)
            }
            Collider::Circle(c) => {
                (Shape::Circle { radius: c.radius * scale.max_element() }, t.position + c.offset * scale)
            }
        };
        let rb = rigidbodies.get(index);
        out.push(Body {
            entity,
            index,
            shape,
            center,
            offset: center - t.position,
            vel: rb.map_or(Vec2::ZERO, |r| r.velocity),
            inv_mass: rb.map_or(0.0, |r| r.inv_mass()),
            kind: rb.map_or(BodyType::Static, |r| r.body_type),
            trigger: collider.trigger(),
            friction: rb.map_or(0.4, |r| r.friction),
            restitution: rb.map_or(0.0, |r| r.restitution),
        });
    }
    out
}

#[derive(Debug, Clone, Copy)]
struct Pair {
    trigger: bool,
    /// From the first to the second entity of the key.
    normal: Vec2,
}

#[derive(Debug, Clone, Copy)]
struct Contact {
    a: usize,
    b: usize,
    normal: Vec2,
    friction: f32,
    restitution: f32,
    trigger: bool,
}

/// Grid cell size for these bodies. Automatic mode uses 3x the *median* long side of the bounding
/// boxes, and a few huge bodies (a floor) cannot skew it the way a mean would. The factor was chosen by
/// measurement (benchmarks/physics.py): a dense pile is about equally fast from 1x to 3x object size and
/// 2x faster than the old fixed 64 px, while sparse scenes keep improving with larger cells because
/// every body then lands in fewer cells.
pub fn effective_cell_size(setting: Option<f32>, bodies: &[Body]) -> f32 {
    if let Some(c) = setting {
        return c;
    }
    if bodies.is_empty() {
        return 64.0;
    }
    let mut sides: Vec<f32> = bodies
        .iter()
        .map(|b| {
            let (min, max) = bounds(&b.shape, b.center);
            (max - min).max_element()
        })
        .collect();
    let mid = sides.len() / 2;
    let (_, median, _) = sides.select_nth_unstable_by(mid, |a, b| a.total_cmp(b));
    (*median * 3.0).clamp(2.0, 4096.0)
}

fn build_hash(bodies: &[Body], cell: f32) -> SpatialHash {
    let mut h = SpatialHash::with_capacity(cell, bodies.len());
    for (i, b) in bodies.iter().enumerate() {
        let (min, max) = bounds(&b.shape, b.center);
        h.insert(i as u32, min, max);
    }
    h
}

fn integrate(world: &mut World, gravity: Vec2, dt: f32) {
    let (_, transforms, rigidbodies, _) = world.physics_parts();
    for (index, rb) in rigidbodies.iter_mut() {
        let Some(t) = transforms.get_mut(index) else { continue };
        rb.prev_position = t.position;
        match rb.body_type {
            BodyType::Dynamic => {
                rb.velocity += (gravity * rb.gravity_scale + rb.force * rb.inv_mass()) * dt;
                t.position += rb.velocity * dt;
            }
            BodyType::Kinematic => t.position += rb.velocity * dt,
            BodyType::Static => {}
        }
        rb.force = Vec2::ZERO;
    }
}

fn pair_key(a: Entity, b: Entity) -> (u64, u64) {
    (a.to_bits(), b.to_bits())
}

/// Advance the simulation by `dt` seconds and return the collision events it produced.
pub fn step(world: &mut World, state: &mut PhysicsState, dt: f32) -> Vec<CollisionEvent> {
    integrate(world, state.settings.gravity, dt);

    let mut bodies = gather(world);
    let cell = effective_cell_size(state.settings.cell_size, &bodies);
    let hash = build_hash(&bodies, cell);

    // ---- narrow phase -----------------------------------------------------------------------
    let mut contacts: Vec<Contact> = Vec::new();
    for (i, j) in hash.pairs() {
        let (mut i, mut j) = (i as usize, j as usize);
        if bodies[i].kind == BodyType::Static && bodies[j].kind == BodyType::Static {
            continue;
        }
        // Order the pair by entity (index, generation) so events and normals are consistent.
        if bodies[i].entity > bodies[j].entity {
            std::mem::swap(&mut i, &mut j);
        }
        let (a, b) = (&bodies[i], &bodies[j]);
        let Some(c) = collide(&a.shape, a.center, &b.shape, b.center) else { continue };
        contacts.push(Contact {
            a: i,
            b: j,
            normal: c.normal,
            friction: (a.friction * b.friction).sqrt(),
            restitution: a.restitution.max(b.restitution),
            trigger: a.trigger || b.trigger,
        });
    }

    // ---- events ---------------------------------------------------------------------------
    let mut current: FastMap<(u64, u64), Pair> = FastMap::default();
    current.reserve(contacts.len());
    for c in &contacts {
        current.insert(pair_key(bodies[c.a].entity, bodies[c.b].entity), Pair { trigger: c.trigger, normal: c.normal });
    }
    let previous = std::mem::take(&mut state.pairs);
    let mut events = Vec::new();
    for (&key, pair) in &current {
        if !previous.contains_key(&key) {
            events.push(CollisionEvent {
                kind: CollisionKind::Enter { normal: pair.normal },
                a: Entity::from_bits(key.0),
                b: Entity::from_bits(key.1),
                trigger: pair.trigger,
            });
        }
    }
    {
        let (alloc, ..) = world.physics_view();
        for (&key, pair) in &previous {
            if current.contains_key(&key) {
                continue;
            }
            let (a, b) = (Entity::from_bits(key.0), Entity::from_bits(key.1));
            // A destroyed entity cannot be handed to the game, so its pairs just vanish.
            if alloc.is_alive(a) && alloc.is_alive(b) {
                events.push(CollisionEvent { kind: CollisionKind::Exit, a, b, trigger: pair.trigger });
            }
        }
    }
    events.sort_by_key(|e| (e.a, e.b, matches!(e.kind, CollisionKind::Enter { .. })));
    state.pairs = current;

    // ---- solve ----------------------------------------------------------------------------
    let solid: Vec<Contact> = contacts
        .into_iter()
        .filter(|c| !c.trigger && bodies[c.a].inv_mass + bodies[c.b].inv_mass > 0.0)
        .collect();
    solve(&mut bodies, &solid, &state.settings);

    // ---- write back -----------------------------------------------------------------------
    {
        let (_, transforms, rigidbodies, _) = world.physics_parts();
        for b in bodies.iter().filter(|b| b.kind == BodyType::Dynamic) {
            if let Some(t) = transforms.get_mut(b.index) {
                t.position = b.center - b.offset;
            }
            if let Some(rb) = rigidbodies.get_mut(b.index) {
                rb.velocity = b.vel;
            }
        }
    }
    state.cache = None; // the world just changed
    events
}

fn solve(bodies: &mut [Body], contacts: &[Contact], settings: &Settings) {
    for _ in 0..settings.velocity_iterations {
        for c in contacts {
            let (ia, ib) = (bodies[c.a].inv_mass, bodies[c.b].inv_mass);
            let k = ia + ib;
            let n = c.normal;
            let rv = bodies[c.b].vel - bodies[c.a].vel;
            let vn = rv.dot(n);
            if vn > 0.0 {
                continue; // already separating
            }
            let e = if -vn > REST_THRESHOLD { c.restitution } else { 0.0 };
            let j = -(1.0 + e) * vn / k;
            bodies[c.a].vel -= n * (j * ia);
            bodies[c.b].vel += n * (j * ib);

            // Coulomb friction, limited by the normal impulse of this contact.
            let rv = bodies[c.b].vel - bodies[c.a].vel;
            let tangent = rv - n * rv.dot(n);
            let len = tangent.length();
            if len > 1e-6 {
                let t = tangent / len;
                let jt = (-rv.dot(t) / k).clamp(-c.friction * j, c.friction * j);
                bodies[c.a].vel -= t * (jt * ia);
                bodies[c.b].vel += t * (jt * ib);
            }
        }
    }
    for _ in 0..settings.position_iterations {
        for c in contacts {
            let (ia, ib) = (bodies[c.a].inv_mass, bodies[c.b].inv_mass);
            let (a, b) = (&bodies[c.a], &bodies[c.b]);
            let Some(ct) = collide(&a.shape, a.center, &b.shape, b.center) else { continue };
            let corr = (ct.penetration - SLOP).max(0.0) * CORRECTION / (ia + ib);
            bodies[c.a].center -= ct.normal * (corr * ia);
            bodies[c.b].center += ct.normal * (corr * ib);
        }
    }
}

impl PhysicsState {
    /// Forget contact history (events for existing overlaps will fire again).
    pub fn reset(&mut self) {
        self.pairs.clear();
        self.cache = None;
    }

    /// Entities currently overlapping `e` as of the last step, with the trigger flag.
    pub fn contacts_of(&self, e: Entity) -> Vec<(Entity, bool)> {
        let bits = e.to_bits();
        let mut v: Vec<(Entity, bool)> = self
            .pairs
            .iter()
            .filter_map(|(&(a, b), p)| {
                let t = p.trigger;
                if a == bits { Some((Entity::from_bits(b), t)) } else if b == bits { Some((Entity::from_bits(a), t)) } else { None }
            })
            .collect();
        v.sort_by_key(|(e, _)| *e);
        v
    }

    fn ensure_cache(&mut self, world: &World) -> &Cache {
        let stale = self
            .cache
            .as_ref()
            .is_none_or(|c| c.version != world.version() || c.cell_setting != self.settings.cell_size);
        if stale {
            let bodies = gather(world);
            let cell = effective_cell_size(self.settings.cell_size, &bodies);
            let hash = build_hash(&bodies, cell);
            self.cache = Some(Cache { version: world.version(), cell_setting: self.settings.cell_size, bodies, hash });
        }
        self.cache.as_ref().expect("cache was just built")
    }

    /// Entities whose collider overlaps `shape` at `center`, sorted by id. Uses a spatial hash that is
    /// rebuilt only when the world changed since the last query.
    pub fn overlap(&mut self, world: &World, shape: &Shape, center: Vec2) -> Vec<Entity> {
        let cache = self.ensure_cache(world);
        let (min, max) = bounds(shape, center);
        let mut out: Vec<Entity> = cache
            .hash
            .query(min, max)
            .into_iter()
            .map(|i| &cache.bodies[i as usize])
            .filter(|b| collide(shape, center, &b.shape, b.center).is_some())
            .map(|b| b.entity)
            .collect();
        out.sort();
        out
    }

    pub fn overlap_point(&mut self, world: &World, p: Vec2) -> Vec<Entity> {
        let cache = self.ensure_cache(world);
        let mut out: Vec<Entity> = cache
            .hash
            .query(p, p)
            .into_iter()
            .map(|i| &cache.bodies[i as usize])
            .filter(|b| contains_point(&b.shape, b.center, p))
            .map(|b| b.entity)
            .collect();
        out.sort();
        out
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::component::{BoxCollider, CircleCollider, Rigidbody, Transform};

    const DT: f32 = 1.0 / 60.0;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    /// Box whose position is its centre.
    fn boxc(w: f32, h: f32) -> Collider {
        Collider::Box(BoxCollider { size: v(w, h), offset: Vec2::ZERO, origin: v(0.5, 0.5), trigger: false })
    }

    fn trigger_box(w: f32, h: f32) -> Collider {
        Collider::Box(BoxCollider { size: v(w, h), offset: Vec2::ZERO, origin: v(0.5, 0.5), trigger: true })
    }

    fn circle(r: f32) -> Collider {
        Collider::Circle(CircleCollider { radius: r, offset: Vec2::ZERO, trigger: false })
    }

    fn rb(body_type: BodyType) -> Rigidbody {
        Rigidbody { body_type, ..Default::default() }
    }

    fn spawn(w: &mut World, pos: Vec2, c: Option<Collider>, r: Option<Rigidbody>) -> Entity {
        let e = w.spawn(Transform { position: pos, ..Default::default() });
        if let Some(c) = c {
            w.set_collider(e, c).unwrap();
        }
        if let Some(r) = r {
            w.set_rigidbody(e, r).unwrap();
        }
        e
    }

    fn floor(w: &mut World) -> Entity {
        // 1000x20 slab whose top surface is y = 90
        spawn(w, v(0.0, 100.0), Some(boxc(1000.0, 20.0)), None)
    }

    fn run(w: &mut World, st: &mut PhysicsState, steps: usize) -> Vec<CollisionEvent> {
        (0..steps).flat_map(|_| step(w, st, DT)).collect()
    }

    fn pos(w: &World, e: Entity) -> Vec2 {
        w.transform(e).unwrap().position
    }

    fn vel(w: &World, e: Entity) -> Vec2 {
        w.rigidbody(e).unwrap().unwrap().velocity
    }

    fn zero_gravity() -> PhysicsState {
        let mut st = PhysicsState::default();
        st.settings.gravity = Vec2::ZERO;
        st
    }

    // ---- integration -----------------------------------------------------------------------

    #[test]
    fn free_fall_follows_semi_implicit_euler() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        let e = spawn(&mut w, Vec2::ZERO, None, Some(rb(BodyType::Dynamic)));
        run(&mut w, &mut st, 60);
        assert!((vel(&w, e).y - 980.0).abs() < 0.01, "v = g*t");
        // sum over n steps of g*dt*k*dt = g*dt^2*n(n+1)/2
        let expected = 980.0 * DT * DT * 60.0 * 61.0 / 2.0;
        assert!((pos(&w, e).y - expected).abs() < 0.05, "{} vs {expected}", pos(&w, e).y);
        assert_eq!(pos(&w, e).x, 0.0);
    }

    #[test]
    fn gravity_scale_static_and_kinematic() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        let half = spawn(&mut w, Vec2::ZERO, None, Some(Rigidbody { gravity_scale: 0.5, ..Default::default() }));
        let none = spawn(&mut w, Vec2::ZERO, None, Some(Rigidbody { gravity_scale: 0.0, ..Default::default() }));
        let stat = spawn(&mut w, Vec2::ZERO, None, Some(rb(BodyType::Static)));
        let kin = spawn(&mut w, Vec2::ZERO, None, Some(Rigidbody { velocity: v(60.0, 0.0), ..rb(BodyType::Kinematic) }));
        run(&mut w, &mut st, 60);
        assert!((vel(&w, half).y - 490.0).abs() < 0.01);
        assert_eq!(pos(&w, none), Vec2::ZERO);
        assert_eq!(pos(&w, stat), Vec2::ZERO);
        assert!((pos(&w, kin) - v(60.0, 0.0)).length() < 1e-3, "kinematic moves by velocity, ignores gravity");
    }

    #[test]
    fn forces_are_one_step_and_scaled_by_mass() {
        let mut w = World::new();
        let mut st = zero_gravity();
        let e = spawn(&mut w, Vec2::ZERO, None, Some(Rigidbody { mass: 2.0, ..Default::default() }));
        w.rigidbody_mut(e).unwrap().unwrap().force = v(120.0, 0.0);
        step(&mut w, &mut st, DT);
        assert!((vel(&w, e).x - 60.0 * DT).abs() < 1e-4, "a = F/m = 60 px/s^2");
        step(&mut w, &mut st, DT);
        assert!((vel(&w, e).x - 60.0 * DT).abs() < 1e-4, "force must not persist");
    }

    // ---- resting contact -------------------------------------------------------------------

    #[test]
    fn box_comes_to_rest_on_the_floor() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        floor(&mut w);
        let b = spawn(&mut w, v(0.0, 60.0), Some(boxc(20.0, 20.0)), Some(rb(BodyType::Dynamic)));
        run(&mut w, &mut st, 120);
        // rests with its bottom (y + 10) on the floor top (90)
        assert!((pos(&w, b).y - 80.0).abs() < 0.5, "y = {}", pos(&w, b).y);
        assert!(vel(&w, b).y.abs() < 20.0, "vy = {}", vel(&w, b).y);
        assert_eq!(pos(&w, b).x, 0.0, "no sideways drift");
    }

    #[test]
    fn circle_comes_to_rest_on_the_floor() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        floor(&mut w);
        let c = spawn(&mut w, v(10.0, 50.0), Some(circle(10.0)), Some(rb(BodyType::Dynamic)));
        run(&mut w, &mut st, 150);
        assert!((pos(&w, c).y - 80.0).abs() < 0.5, "y = {}", pos(&w, c).y);
        assert!(vel(&w, c).y.abs() < 20.0);
        assert!((pos(&w, c).x - 10.0).abs() < 0.01);
    }

    #[test]
    fn three_boxes_stack_stably() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        floor(&mut w);
        let boxes: Vec<_> = (0..3)
            .map(|i| spawn(&mut w, v(0.0, 80.0 - 20.0 * i as f32 - 0.0), Some(boxc(20.0, 20.0)), Some(rb(BodyType::Dynamic))))
            .collect();
        let mut max_step_move = 0.0f32;
        for _ in 0..240 {
            let before: Vec<_> = boxes.iter().map(|&b| pos(&w, b)).collect();
            step(&mut w, &mut st, DT);
            for (b, p0) in boxes.iter().zip(before) {
                max_step_move = max_step_move.max((pos(&w, *b) - p0).length());
            }
        }
        for (i, &b) in boxes.iter().enumerate() {
            let want = 80.0 - 20.0 * i as f32;
            assert!((pos(&w, b).y - want).abs() < 1.5, "box {i}: y = {} want ~{want}", pos(&w, b).y);
            assert!(vel(&w, b).length() < 25.0, "box {i} still moving: {:?}", vel(&w, b));
            assert!(pos(&w, b).x.abs() < 0.5);
        }
        assert!(max_step_move < 2.0, "stack jitters: moved {max_step_move} px in one step");
        // no visible interpenetration between neighbours
        for pair in boxes.windows(2) {
            let gap = pos(&w, pair[0]).y - pos(&w, pair[1]).y;
            assert!(gap > 19.0, "boxes overlap by {}", 20.0 - gap);
        }
    }

    // ---- restitution, friction, momentum ---------------------------------------------------

    fn drop_ball(restitution: f32, height: f32) -> (f32, f32) {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        floor(&mut w);
        let b = spawn(
            &mut w,
            v(0.0, 90.0 - 10.0 - height),
            Some(circle(10.0)),
            Some(Rigidbody { restitution, ..Default::default() }),
        );
        let mut prev_vy = 0.0;
        for _ in 0..600 {
            step(&mut w, &mut st, DT);
            let vy = vel(&w, b).y;
            if prev_vy > 0.0 && vy < 0.0 {
                // approach speed at the contact = the velocity after this step's gravity
                return (-vy, prev_vy + 980.0 * DT);
            }
            prev_vy = vy;
        }
        (0.0, prev_vy + 980.0 * DT)
    }

    #[test]
    fn restitution_scales_the_rebound_speed() {
        for e in [0.3, 0.5, 0.8] {
            let (rebound, approach) = drop_ball(e, 100.0);
            assert!((rebound - e * approach).abs() < 0.05 * approach, "e={e}: rebound {rebound}, approach {approach}");
        }
    }

    #[test]
    fn zero_restitution_does_not_bounce() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        floor(&mut w);
        let b = spawn(&mut w, v(0.0, 0.0), Some(circle(10.0)), Some(rb(BodyType::Dynamic)));
        let mut max_up = 0.0f32;
        for _ in 0..240 {
            step(&mut w, &mut st, DT);
            max_up = max_up.max(-vel(&w, b).y);
        }
        assert!(max_up < 5.0, "bounced upward at {max_up}");
    }

    #[test]
    fn slow_impacts_do_not_bounce_even_with_restitution() {
        let (rebound, _) = drop_ball(0.9, 0.2); // approach ~ 20 px/s, below REST_THRESHOLD
        assert_eq!(rebound, 0.0);
    }

    fn slide(friction: f32) -> f32 {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        spawn(&mut w, v(0.0, 100.0), Some(boxc(2000.0, 20.0)), Some(Rigidbody { friction, ..rb(BodyType::Static) }));
        let b = spawn(
            &mut w,
            v(0.0, 79.9),
            Some(boxc(20.0, 20.0)),
            Some(Rigidbody { friction, velocity: v(300.0, 0.0), ..Default::default() }),
        );
        run(&mut w, &mut st, 24); // 0.4 s
        vel(&w, b).x
    }

    #[test]
    fn friction_decelerates_by_mu_times_g() {
        let vx = slide(0.5); // sqrt(0.5*0.5) = 0.5 -> a = 490 px/s^2 -> 300 - 196
        assert!((vx - 104.0).abs() < 0.15 * 104.0, "vx = {vx}");
        assert!((slide(0.0) - 300.0).abs() < 1.0, "frictionless keeps its speed");
        assert!(slide(1.0) < slide(0.5), "more friction slows more");
    }

    #[test]
    fn inelastic_head_on_collision_conserves_momentum() {
        let mut w = World::new();
        let mut st = zero_gravity();
        let a = spawn(&mut w, v(-30.0, 0.0), Some(boxc(20.0, 20.0)), Some(Rigidbody { velocity: v(100.0, 0.0), ..Default::default() }));
        let b = spawn(&mut w, v(0.0, 0.0), Some(boxc(20.0, 20.0)), Some(Rigidbody { mass: 3.0, ..Default::default() }));
        run(&mut w, &mut st, 30);
        let common = 100.0 * 1.0 / 4.0; // (m1 v1) / (m1 + m2)
        assert!((vel(&w, a).x - common).abs() < 1.0, "a: {}", vel(&w, a).x);
        assert!((vel(&w, b).x - common).abs() < 1.0, "b: {}", vel(&w, b).x);
        let momentum = vel(&w, a).x * 1.0 + vel(&w, b).x * 3.0;
        assert!((momentum - 100.0).abs() < 1.0);
    }

    #[test]
    fn elastic_collision_exchanges_velocity_by_mass() {
        let mut w = World::new();
        let mut st = zero_gravity();
        let m = Rigidbody { restitution: 1.0, ..Default::default() };
        let a = spawn(&mut w, v(-30.0, 0.0), Some(circle(10.0)), Some(Rigidbody { velocity: v(100.0, 0.0), ..m }));
        let b = spawn(&mut w, v(0.0, 0.0), Some(circle(10.0)), Some(Rigidbody { mass: 3.0, ..m }));
        run(&mut w, &mut st, 30);
        assert!((vel(&w, a).x + 50.0).abs() < 3.0, "a: {}", vel(&w, a).x); // (m1-m2)/(m1+m2) * v
        assert!((vel(&w, b).x - 50.0).abs() < 3.0, "b: {}", vel(&w, b).x); // 2 m1/(m1+m2) * v
    }

    #[test]
    fn kinematic_body_pushes_dynamic_bodies_and_is_not_pushed_back() {
        let mut w = World::new();
        let mut st = zero_gravity();
        let wall = spawn(&mut w, v(-50.0, 0.0), Some(boxc(20.0, 100.0)), Some(Rigidbody { velocity: v(100.0, 0.0), ..rb(BodyType::Kinematic) }));
        let b = spawn(&mut w, v(0.0, 0.0), Some(boxc(20.0, 20.0)), Some(rb(BodyType::Dynamic)));
        run(&mut w, &mut st, 90);
        assert_eq!(vel(&w, wall), v(100.0, 0.0), "kinematic velocity is untouched");
        assert!((vel(&w, b).x - 100.0).abs() < 2.0, "pushed along: {}", vel(&w, b).x);
        // the dynamic box stays in front of the wall instead of passing through it
        assert!(pos(&w, b).x - pos(&w, wall).x > 19.0, "box was pushed into the wall");
    }

    #[test]
    fn dynamic_body_is_stopped_by_a_static_wall_without_tunnelling_at_moderate_speed() {
        let mut w = World::new();
        let mut st = zero_gravity();
        spawn(&mut w, v(100.0, 0.0), Some(boxc(20.0, 200.0)), None);
        let b = spawn(&mut w, v(0.0, 0.0), Some(boxc(20.0, 20.0)), Some(Rigidbody { velocity: v(400.0, 0.0), ..Default::default() }));
        run(&mut w, &mut st, 60);
        assert!(pos(&w, b).x < 80.5, "x = {}", pos(&w, b).x);
        assert!(vel(&w, b).x.abs() < 1.0);
    }

    // ---- events ----------------------------------------------------------------------------

    #[test]
    fn landing_reports_one_enter_and_no_exit_while_resting() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        let f = floor(&mut w);
        let b = spawn(&mut w, v(0.0, 60.0), Some(boxc(20.0, 20.0)), Some(rb(BodyType::Dynamic)));
        let events = run(&mut w, &mut st, 180);
        let enters: Vec<_> = events.iter().filter(|e| matches!(e.kind, CollisionKind::Enter { .. })).collect();
        assert_eq!(enters.len(), 1, "{events:?}");
        assert!(events.iter().all(|e| !matches!(e.kind, CollisionKind::Exit)), "resting contact must not flicker");
        let e0 = enters[0];
        assert_eq!((e0.a, e0.b), (f, b), "pair ordered by entity id");
        assert!(!e0.trigger);
        let CollisionKind::Enter { normal } = e0.kind else { unreachable!() };
        assert_eq!(normal, v(0.0, -1.0), "points from the floor (a) up to the box (b)");
        assert_eq!(st.contacts_of(b), vec![(f, false)]);
        assert_eq!(st.contacts_of(f), vec![(b, false)]);
    }

    #[test]
    fn leaving_reports_exit_once() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        floor(&mut w);
        let b = spawn(&mut w, v(0.0, 80.0), Some(boxc(20.0, 20.0)), Some(rb(BodyType::Dynamic)));
        run(&mut w, &mut st, 30);
        w.set_position(b, v(0.0, -500.0)).unwrap();
        w.rigidbody_mut(b).unwrap().unwrap().velocity = Vec2::ZERO;
        let events = run(&mut w, &mut st, 5);
        assert_eq!(events.iter().filter(|e| e.kind == CollisionKind::Exit).count(), 1, "{events:?}");
        assert!(st.contacts_of(b).is_empty());
    }

    #[test]
    fn trigger_reports_enter_and_exit_but_never_changes_motion() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        let zone = spawn(&mut w, v(0.0, 300.0), Some(trigger_box(100.0, 50.0)), None);
        let b = spawn(&mut w, v(0.0, 0.0), Some(boxc(20.0, 20.0)), Some(rb(BodyType::Dynamic)));
        let events = run(&mut w, &mut st, 90); // falls through the zone
        // identical to free fall
        let expected = 980.0 * DT * DT * 90.0 * 91.0 / 2.0;
        assert!((pos(&w, b).y - expected).abs() < 0.1, "trigger altered the fall: {} vs {expected}", pos(&w, b).y);
        let enters = events.iter().filter(|e| matches!(e.kind, CollisionKind::Enter { .. })).count();
        let exits = events.iter().filter(|e| e.kind == CollisionKind::Exit).count();
        assert_eq!((enters, exits), (1, 1), "{events:?}");
        assert!(events.iter().all(|e| e.trigger && e.a == zone && e.b == b));
        let order: Vec<_> = events.iter().map(|e| matches!(e.kind, CollisionKind::Enter { .. })).collect();
        assert_eq!(order, vec![true, false], "enter comes before exit");
    }

    #[test]
    fn destroying_an_entity_mid_contact_is_safe_and_silent() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        let f = floor(&mut w);
        let b = spawn(&mut w, v(0.0, 80.0), Some(boxc(20.0, 20.0)), Some(rb(BodyType::Dynamic)));
        run(&mut w, &mut st, 10);
        assert_eq!(st.contacts_of(f).len(), 1);
        w.destroy(b).unwrap();
        let events = run(&mut w, &mut st, 3);
        assert!(events.is_empty(), "a destroyed entity cannot be reported: {events:?}");
        assert!(st.contacts_of(f).is_empty());
    }

    #[test]
    fn two_static_bodies_never_interact() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        spawn(&mut w, v(0.0, 0.0), Some(boxc(20.0, 20.0)), None);
        spawn(&mut w, v(5.0, 0.0), Some(boxc(20.0, 20.0)), None);
        assert!(run(&mut w, &mut st, 5).is_empty());
    }

    #[test]
    fn kinematic_moving_through_a_static_trigger_reports_events() {
        let mut w = World::new();
        let mut st = zero_gravity();
        spawn(&mut w, v(0.0, 0.0), Some(trigger_box(40.0, 40.0)), None);
        spawn(&mut w, v(-100.0, 0.0), Some(boxc(10.0, 10.0)), Some(Rigidbody { velocity: v(100.0, 0.0), ..rb(BodyType::Kinematic) }));
        let events = run(&mut w, &mut st, 150);
        assert_eq!(events.len(), 2, "{events:?}");
    }

    // ---- shapes in the world ---------------------------------------------------------------

    #[test]
    fn collider_placement_uses_origin_offset_and_scale() {
        let mut w = World::new();
        let e = w.spawn(Transform { position: v(100.0, 100.0), rotation: 45.0, scale: v(2.0, 2.0) });
        w.set_collider(e, Collider::Box(BoxCollider { size: v(10.0, 20.0), offset: v(5.0, 0.0), origin: v(0.0, 0.0), trigger: false })).unwrap();
        let b = &gather(&w)[0];
        // size 10x20 scaled -> 20x40; top-left = pos + offset*scale = (110, 100); centre = (120, 120)
        assert_eq!(b.shape, Shape::Box { half: v(10.0, 20.0) });
        assert_eq!(b.center, v(120.0, 120.0));
        assert_eq!(b.offset, v(20.0, 20.0));

        let e2 = w.spawn(Transform { position: v(0.0, 0.0), scale: v(3.0, 2.0), ..Default::default() });
        w.set_collider(e2, Collider::Circle(CircleCollider { radius: 4.0, offset: v(1.0, 1.0), trigger: false })).unwrap();
        let c = gather(&w).into_iter().find(|b| b.entity == e2).unwrap();
        assert_eq!(c.shape, Shape::Circle { radius: 12.0 }, "larger axis scale");
        assert_eq!(c.center, v(3.0, 2.0));
    }

    #[test]
    fn rotation_is_ignored_by_colliders() {
        let mut w = World::new();
        let e = w.spawn(Transform { position: v(0.0, 0.0), rotation: 90.0, ..Default::default() });
        w.set_collider(e, boxc(10.0, 40.0)).unwrap();
        assert_eq!(gather(&w)[0].shape, Shape::Box { half: v(5.0, 20.0) });
    }

    // ---- queries ---------------------------------------------------------------------------

    #[test]
    fn overlap_queries_and_cache_invalidation() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        let a = spawn(&mut w, v(0.0, 0.0), Some(boxc(20.0, 20.0)), None);
        let b = spawn(&mut w, v(100.0, 0.0), Some(circle(10.0)), None);
        let _no_collider = spawn(&mut w, v(0.0, 0.0), None, None);

        assert_eq!(st.overlap_point(&w, v(5.0, 5.0)), vec![a]);
        assert_eq!(st.overlap_point(&w, v(105.0, 0.0)), vec![b]);
        assert!(st.overlap_point(&w, v(50.0, 0.0)).is_empty());
        assert_eq!(st.overlap(&w, &Shape::Box { half: v(60.0, 5.0) }, v(50.0, 0.0)), vec![a, b]);
        assert_eq!(st.overlap(&w, &Shape::Circle { radius: 15.0 }, v(100.0, 20.0)), vec![b]);

        // moving an entity must be visible to the next query (the cached hash is rebuilt)
        w.set_position(a, v(300.0, 0.0)).unwrap();
        assert!(st.overlap_point(&w, v(5.0, 5.0)).is_empty());
        assert_eq!(st.overlap_point(&w, v(305.0, 0.0)), vec![a]);
        w.destroy(a).unwrap();
        assert!(st.overlap_point(&w, v(305.0, 0.0)).is_empty());
    }

    #[test]
    fn simulation_is_deterministic() {
        fn scenario() -> Vec<Vec2> {
            let mut w = World::new();
            let mut st = PhysicsState::default();
            floor(&mut w);
            let es: Vec<_> = (0..12)
                .map(|i| {
                    let c = if i % 2 == 0 { boxc(18.0, 18.0) } else { circle(9.0) };
                    spawn(&mut w, v((i as f32 - 6.0) * 7.0, -20.0 * i as f32), Some(c), Some(Rigidbody { restitution: 0.3, ..Default::default() }))
                })
                .collect();
            run(&mut w, &mut st, 300);
            es.iter().map(|&e| pos(&w, e)).collect()
        }
        let (a, b) = (scenario(), scenario());
        assert_eq!(a, b, "same inputs must give bit-identical results");
        assert!(a.iter().all(|p| p.is_finite()));
    }

    // ---- broad phase must not change what collides ----------------------------------------------

    fn random_world(seed: u64, n: usize, spread: f32) -> World {
        let mut state = seed;
        let mut rnd = move |m: f32| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((state >> 33) as f32 / (1u64 << 31) as f32) * m
        };
        let mut w = World::new();
        for i in 0..n {
            let c = match i % 3 {
                0 => circle(2.0 + rnd(10.0)),
                1 => boxc(3.0 + rnd(20.0), 3.0 + rnd(20.0)),
                _ => boxc(2.0 + rnd(6.0), 2.0 + rnd(6.0)),
            };
            spawn(&mut w, v(rnd(spread), rnd(spread)), Some(c), Some(rb(BodyType::Dynamic)));
        }
        // a huge static floor, to exercise the oversized path
        spawn(&mut w, v(spread / 2.0, spread + 5.0), Some(boxc(spread * 4.0, 10.0)), None);
        w
    }

    fn hits_via_hash(bodies: &[Body], cell: f32) -> std::collections::BTreeSet<(usize, usize)> {
        build_hash(bodies, cell)
            .pairs()
            .into_iter()
            .map(|(i, j)| (i as usize, j as usize))
            .filter(|&(i, j)| collide(&bodies[i].shape, bodies[i].center, &bodies[j].shape, bodies[j].center).is_some())
            .collect()
    }

    #[test]
    fn the_broad_phase_finds_exactly_the_brute_force_collisions_for_any_cell_size() {
        for seed in [1u64, 2, 3] {
            let world = random_world(seed, 400, 300.0);
            let bodies = gather(&world);
            let mut brute = std::collections::BTreeSet::new();
            for i in 0..bodies.len() {
                for j in i + 1..bodies.len() {
                    if collide(&bodies[i].shape, bodies[i].center, &bodies[j].shape, bodies[j].center).is_some() {
                        brute.insert((i, j));
                    }
                }
            }
            assert!(brute.len() > 50, "the scene should contain plenty of overlaps, got {}", brute.len());
            for cell in [2.0, 5.0, 20.0, 100.0, 2000.0, effective_cell_size(None, &bodies)] {
                assert_eq!(hits_via_hash(&bodies, cell), brute, "seed {seed}, cell size {cell}");
            }
        }
    }

    #[test]
    fn the_cell_size_never_changes_which_collisions_are_reported() {
        let events_for = |setting: Option<f32>| {
            let mut w = random_world(9, 250, 200.0);
            let mut st = PhysicsState::default();
            st.settings.gravity = Vec2::ZERO;
            st.settings.cell_size = setting;
            let ev = step(&mut w, &mut st, DT);
            ev.iter().map(|e| (e.a, e.b)).collect::<std::collections::BTreeSet<_>>()
        };
        let auto = events_for(None);
        assert!(auto.len() > 20);
        for cell in [3.0, 17.0, 64.0, 500.0] {
            assert_eq!(events_for(Some(cell)), auto, "cell size {cell}");
        }
    }

    #[test]
    fn automatic_cell_size_follows_the_median_body_and_ignores_giants() {
        let mut w = World::new();
        for i in 0..99 {
            spawn(&mut w, v(i as f32 * 50.0, 0.0), Some(boxc(10.0, 8.0)), None);
        }
        spawn(&mut w, v(0.0, 500.0), Some(boxc(100_000.0, 20.0)), None); // one giant
        let bodies = gather(&w);
        assert_eq!(effective_cell_size(None, &bodies), 30.0, "3 x the median long side (10)");
        assert_eq!(effective_cell_size(Some(33.0), &bodies), 33.0, "an explicit setting wins");
        assert_eq!(effective_cell_size(None, &[]), 64.0);
        let mut tiny = World::new();
        spawn(&mut tiny, v(0.0, 0.0), Some(circle(0.1)), None);
        assert_eq!(effective_cell_size(None, &gather(&tiny)), 2.0, "never degenerate");
    }

    #[test]
    fn overlap_queries_follow_the_automatic_cell_size_too() {
        let mut w = World::new();
        let mut st = PhysicsState::default();
        let big = spawn(&mut w, v(0.0, 0.0), Some(boxc(400.0, 400.0)), None);
        let small: Vec<_> = (0..20).map(|i| spawn(&mut w, v(1000.0 + i as f32 * 30.0, 0.0), Some(circle(4.0)), None)).collect();
        assert_eq!(st.overlap_point(&w, v(10.0, 10.0)), vec![big]);
        assert_eq!(st.overlap_point(&w, v(1000.0 + 30.0 * 7.0, 1.0)), vec![small[7]]);
        st.settings.cell_size = Some(8.0); // a different setting must not serve a stale cache
        assert_eq!(st.overlap_point(&w, v(1000.0 + 30.0 * 7.0, 1.0)), vec![small[7]]);
    }
}
