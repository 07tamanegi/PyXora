//! The ECS world: entity allocator plus one sparse set per component type (spec §5).
//!
//! Every accessor takes an `Entity` and checks its generation first, so a stale handle
//! yields `Stale` instead of touching whatever now occupies its slot (spec §25.3).

use glam::Vec2;
use thiserror::Error;

use super::animation::Animator;
use super::component::{AudioSource, Collider, Rigidbody, SpriteData, Transform};
use super::entity::{Entity, EntityAllocator};
use super::storage::SparseSet;

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
#[error("entity (index {}, generation {}) no longer exists", .0.index, .0.generation)]
pub struct Stale(pub Entity);

#[derive(Debug, Default)]
pub struct World {
    entities: EntityAllocator,
    transforms: SparseSet<Transform>,
    sprites: SparseSet<SpriteData>,
    colliders: SparseSet<Collider>,
    rigidbodies: SparseSet<Rigidbody>,
    animators: SparseSet<Animator>,
    audio_sources: SparseSet<AudioSource>,
    /// Bumped by every mutation that can change collision results; lets caches (the physics
    /// spatial hash) know when they are out of date.
    version: u64,
    /// Entity indices that have a sprite, sorted by `SpriteData::seq` (registration order).
    /// Kept sorted incrementally so drawing never has to sort.
    sprite_order: Vec<u32>,
    next_seq: u64,
}

impl World {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    fn touch(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    // ---- entities ------------------------------------------------------------------------

    /// Every entity has a `Transform` for its whole life.
    pub fn spawn(&mut self, transform: Transform) -> Entity {
        let e = self.entities.alloc();
        self.transforms.insert(e.index, transform);
        self.touch();
        e
    }

    pub fn is_alive(&self, e: Entity) -> bool {
        self.entities.is_alive(e)
    }

    pub fn check(&self, e: Entity) -> Result<(), Stale> {
        if self.entities.is_alive(e) { Ok(()) } else { Err(Stale(e)) }
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Destroy an entity and all of its components. `Err` if it was already gone.
    pub fn destroy(&mut self, e: Entity) -> Result<(), Stale> {
        self.check(e)?;
        self.remove_sprite_unchecked(e.index);
        self.colliders.remove(e.index);
        self.rigidbodies.remove(e.index);
        self.animators.remove(e.index);
        self.audio_sources.remove(e.index); // dropping the component stops its sound
        self.transforms.remove(e.index);
        self.entities.free(e);
        self.touch();
        Ok(())
    }

    /// Destroy every entity. All existing handles become stale.
    pub fn clear(&mut self) {
        // Free in descending order so the allocator hands out the lowest indices first again.
        let all: Vec<Entity> = self.entities.iter_alive().collect();
        for e in all.into_iter().rev() {
            let _ = self.destroy(e);
        }
    }

    pub fn entities(&self) -> Vec<Entity> {
        self.entities.iter_alive().collect()
    }

    // ---- transform -----------------------------------------------------------------------

    pub fn transform(&self, e: Entity) -> Result<&Transform, Stale> {
        self.check(e)?;
        Ok(self.transforms.get(e.index).expect("live entity always has a Transform"))
    }

    pub fn transform_mut(&mut self, e: Entity) -> Result<&mut Transform, Stale> {
        self.check(e)?;
        self.touch();
        Ok(self.transforms.get_mut(e.index).expect("live entity always has a Transform"))
    }

    /// Teleport: sets the position and resets the interpolation history so the body does not
    /// visibly slide from its old position.
    pub fn set_position(&mut self, e: Entity, p: Vec2) -> Result<(), Stale> {
        self.check(e)?;
        self.transforms.get_mut(e.index).expect("live entity always has a Transform").position = p;
        if let Some(rb) = self.rigidbodies.get_mut(e.index) {
            rb.prev_position = p;
        }
        self.touch();
        Ok(())
    }

    /// Replace the whole transform (also resets the interpolation history).
    pub fn set_transform(&mut self, e: Entity, t: Transform) -> Result<(), Stale> {
        self.check(e)?;
        *self.transforms.get_mut(e.index).expect("live entity always has a Transform") = t;
        if let Some(rb) = self.rigidbodies.get_mut(e.index) {
            rb.prev_position = t.position;
        }
        self.touch();
        Ok(())
    }

    // ---- sprite --------------------------------------------------------------------------

    /// Attach (or replace) the sprite. A replaced sprite counts as newly registered, so it
    /// moves to the end of the draw order among equal z-indices. Returns whether one existed.
    pub fn set_sprite(&mut self, e: Entity, mut data: SpriteData) -> Result<bool, Stale> {
        self.check(e)?;
        let existed = self.remove_sprite_unchecked(e.index);
        data.seq = self.next_seq;
        self.next_seq += 1;
        self.sprites.insert(e.index, data);
        self.sprite_order.push(e.index); // newest seq is the largest: order stays sorted
        Ok(existed)
    }

    pub fn remove_sprite(&mut self, e: Entity) -> Result<bool, Stale> {
        self.check(e)?;
        Ok(self.remove_sprite_unchecked(e.index))
    }

    fn remove_sprite_unchecked(&mut self, index: u32) -> bool {
        let Some(seq) = self.sprites.get(index).map(|s| s.seq) else { return false };
        let sprites = &self.sprites;
        let pos = self
            .sprite_order
            .binary_search_by_key(&seq, |i| sprites.get(*i).expect("ordered sprite exists").seq)
            .expect("sprite is in the draw order");
        self.sprite_order.remove(pos);
        self.sprites.remove(index);
        true
    }

    pub fn sprite(&self, e: Entity) -> Result<Option<&SpriteData>, Stale> {
        self.check(e)?;
        Ok(self.sprites.get(e.index))
    }

    pub fn sprite_mut(&mut self, e: Entity) -> Result<Option<&mut SpriteData>, Stale> {
        self.check(e)?;
        Ok(self.sprites.get_mut(e.index))
    }

    /// `(entity index, sprite, transform)` in registration order.
    pub fn sprites_in_draw_order(&self) -> impl Iterator<Item = (u32, &SpriteData, &Transform)> + '_ {
        self.sprite_order.iter().map(move |&i| {
            (
                i,
                self.sprites.get(i).expect("ordered sprite exists"),
                self.transforms.get(i).expect("sprite owner has a Transform"),
            )
        })
    }

    /// The rigidbody of the entity in slot `index` (the caller guarantees it is alive).
    pub fn rigidbody_at(&self, index: u32) -> Option<&Rigidbody> {
        self.rigidbodies.get(index)
    }

    pub fn entities_with_sprite(&self) -> Vec<Entity> {
        self.sprite_order.iter().filter_map(|&i| self.entities.entity_at(i)).collect()
    }

    // ---- collider ------------------------------------------------------------------------

    /// Attach (or replace) the collider. An entity has one collider, box or circle.
    pub fn set_collider(&mut self, e: Entity, c: Collider) -> Result<bool, Stale> {
        self.check(e)?;
        self.touch();
        Ok(self.colliders.insert(e.index, c).is_some())
    }

    pub fn remove_collider(&mut self, e: Entity) -> Result<bool, Stale> {
        self.check(e)?;
        self.touch();
        Ok(self.colliders.remove(e.index).is_some())
    }

    pub fn collider(&self, e: Entity) -> Result<Option<&Collider>, Stale> {
        self.check(e)?;
        Ok(self.colliders.get(e.index))
    }

    pub fn collider_mut(&mut self, e: Entity) -> Result<Option<&mut Collider>, Stale> {
        self.check(e)?;
        self.touch();
        Ok(self.colliders.get_mut(e.index))
    }

    pub fn entities_with_collider(&self, keep: impl Fn(&Collider) -> bool) -> Vec<Entity> {
        self.colliders
            .iter()
            .filter(|(_, c)| keep(c))
            .filter_map(|(i, _)| self.entities.entity_at(i))
            .collect()
    }

    // ---- rigidbody -----------------------------------------------------------------------

    /// Attach (or replace) the rigidbody; its interpolation history starts at the current position.
    pub fn set_rigidbody(&mut self, e: Entity, mut rb: Rigidbody) -> Result<bool, Stale> {
        self.check(e)?;
        rb.prev_position = self.transforms.get(e.index).expect("live entity always has a Transform").position;
        self.touch();
        Ok(self.rigidbodies.insert(e.index, rb).is_some())
    }

    pub fn remove_rigidbody(&mut self, e: Entity) -> Result<bool, Stale> {
        self.check(e)?;
        self.touch();
        Ok(self.rigidbodies.remove(e.index).is_some())
    }

    pub fn rigidbody(&self, e: Entity) -> Result<Option<&Rigidbody>, Stale> {
        self.check(e)?;
        Ok(self.rigidbodies.get(e.index))
    }

    pub fn rigidbody_mut(&mut self, e: Entity) -> Result<Option<&mut Rigidbody>, Stale> {
        self.check(e)?;
        self.touch();
        Ok(self.rigidbodies.get_mut(e.index))
    }

    pub fn entities_with_rigidbody(&self) -> Vec<Entity> {
        self.rigidbodies.iter().filter_map(|(i, _)| self.entities.entity_at(i)).collect()
    }

    // ---- audio source ---------------------------------------------------------------------

    pub fn set_audio_source(&mut self, e: Entity, a: AudioSource) -> Result<bool, Stale> {
        self.check(e)?;
        Ok(self.audio_sources.insert(e.index, a).is_some()) // the replaced one is dropped, which stops it
    }

    pub fn remove_audio_source(&mut self, e: Entity) -> Result<bool, Stale> {
        self.check(e)?;
        Ok(self.audio_sources.remove(e.index).is_some())
    }

    pub fn audio_source(&self, e: Entity) -> Result<Option<&AudioSource>, Stale> {
        self.check(e)?;
        Ok(self.audio_sources.get(e.index))
    }

    pub fn audio_source_mut(&mut self, e: Entity) -> Result<Option<&mut AudioSource>, Stale> {
        self.check(e)?;
        Ok(self.audio_sources.get_mut(e.index))
    }

    pub fn entities_with_audio_source(&self) -> Vec<Entity> {
        self.audio_sources.iter().filter_map(|(i, _)| self.entities.entity_at(i)).collect()
    }

    // ---- animator ------------------------------------------------------------------------

    pub fn set_animator(&mut self, e: Entity, a: Animator) -> Result<bool, Stale> {
        self.check(e)?;
        Ok(self.animators.insert(e.index, a).is_some())
    }

    pub fn remove_animator(&mut self, e: Entity) -> Result<bool, Stale> {
        self.check(e)?;
        Ok(self.animators.remove(e.index).is_some())
    }

    pub fn animator(&self, e: Entity) -> Result<Option<&Animator>, Stale> {
        self.check(e)?;
        Ok(self.animators.get(e.index))
    }

    pub fn animator_mut(&mut self, e: Entity) -> Result<Option<&mut Animator>, Stale> {
        self.check(e)?;
        Ok(self.animators.get_mut(e.index))
    }

    pub fn entities_with_animator(&self) -> Vec<Entity> {
        self.animators.iter().filter_map(|(i, _)| self.entities.entity_at(i)).collect()
    }

    /// Disjoint borrows for the animation system. Sprite edits do not affect collision, so the
    /// physics version is not bumped.
    pub fn animation_parts(&mut self) -> (&EntityAllocator, &mut SparseSet<Animator>, &mut SparseSet<SpriteData>) {
        (&self.entities, &mut self.animators, &mut self.sprites)
    }

    /// Disjoint borrows for the physics step.
    #[allow(clippy::type_complexity)]
    pub fn physics_parts(
        &mut self,
    ) -> (&EntityAllocator, &mut SparseSet<Transform>, &mut SparseSet<Rigidbody>, &SparseSet<Collider>) {
        self.version = self.version.wrapping_add(1);
        (&self.entities, &mut self.transforms, &mut self.rigidbodies, &self.colliders)
    }

    /// Read-only view for queries.
    pub fn physics_view(&self) -> (&EntityAllocator, &SparseSet<Transform>, &SparseSet<Rigidbody>, &SparseSet<Collider>) {
        (&self.entities, &self.transforms, &self.rigidbodies, &self.colliders)
    }

    // ---- bulk operations (one pass, one lock; spec §5.6) -----------------------------------

    pub fn positions(&self, es: &[Entity]) -> Result<Vec<Vec2>, Stale> {
        es.iter().map(|&e| self.transform(e).map(|t| t.position)).collect()
    }

    /// All-or-nothing: if any entity is stale nothing is modified.
    pub fn set_positions(&mut self, es: &[Entity], ps: &[Vec2]) -> Result<(), Stale> {
        assert_eq!(es.len(), ps.len());
        for &e in es {
            self.check(e)?;
        }
        for (&e, &p) in es.iter().zip(ps) {
            self.transforms.get_mut(e.index).expect("checked").position = p;
            if let Some(rb) = self.rigidbodies.get_mut(e.index) {
                rb.prev_position = p;
            }
        }
        self.touch();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{Filter, TextureAsset};
    use crate::ecs::component::BoxCollider;
    use std::sync::Arc;

    fn tex() -> Arc<TextureAsset> {
        TextureAsset::from_rgba(2, 2, vec![255; 16], Filter::Nearest).unwrap()
    }

    fn sprite(t: &Arc<TextureAsset>, z: i32) -> SpriteData {
        SpriteData {
            texture: t.clone(), size: Vec2::new(2.0, 2.0), origin: Vec2::ZERO, color: [1.0; 4],
            region: None, z_index: z, visible: true, seq: 0,
        }
    }

    fn boxc(side: f32) -> Collider {
        Collider::Box(BoxCollider { size: Vec2::splat(side), offset: Vec2::ZERO, origin: Vec2::ZERO, trigger: false })
    }

    fn at(w: &mut World, x: f32) -> Entity {
        w.spawn(Transform { position: Vec2::new(x, 0.0), ..Default::default() })
    }

    /// Draw order as the x positions of the drawn sprites.
    fn drawn_xs(w: &World) -> Vec<f32> {
        w.sprites_in_draw_order().map(|(_, _, t)| t.position.x).collect()
    }

    #[test]
    fn spawn_gives_a_transform_and_counts() {
        let mut w = World::new();
        let e = at(&mut w, 7.0);
        assert!(w.is_alive(e) && w.len() == 1);
        assert_eq!(w.transform(e).unwrap().position, Vec2::new(7.0, 0.0));
        assert_eq!(w.transform(e).unwrap().scale, Vec2::ONE);
    }

    #[test]
    fn destroy_removes_every_component_and_invalidates_the_handle() {
        let mut w = World::new();
        let t = tex();
        let e = at(&mut w, 1.0);
        w.set_sprite(e, sprite(&t, 0)).unwrap();
        w.set_collider(e, boxc(1.0)).unwrap();
        w.destroy(e).unwrap();
        assert!(!w.is_alive(e) && w.is_empty());
        assert_eq!(w.sprites_in_draw_order().count(), 0);
        assert!(w.entities_with_collider(|_| true).is_empty());
        assert_eq!(w.transform(e), Err(Stale(e)));
        assert_eq!(w.sprite(e).unwrap_err(), Stale(e));
        assert_eq!(w.destroy(e), Err(Stale(e)), "double destroy is an error");
    }

    #[test]
    fn stale_handle_never_touches_the_entity_that_reuses_its_slot() {
        let mut w = World::new();
        let old = at(&mut w, 1.0);
        w.destroy(old).unwrap();
        let new = at(&mut w, 2.0);
        assert_eq!(new.index, old.index);
        assert_eq!(w.transform_mut(old).unwrap_err(), Stale(old));
        assert_eq!(w.destroy(old), Err(Stale(old)));
        assert!(w.is_alive(new), "the new entity must survive");
        assert_eq!(w.transform(new).unwrap().position.x, 2.0);
    }

    #[test]
    fn components_do_not_leak_into_a_reused_slot() {
        let mut w = World::new();
        let t = tex();
        let old = at(&mut w, 1.0);
        w.set_sprite(old, sprite(&t, 0)).unwrap();
        w.set_collider(old, boxc(1.0)).unwrap();
        w.destroy(old).unwrap();
        let new = at(&mut w, 2.0);
        assert!(w.sprite(new).unwrap().is_none());
        assert!(w.collider(new).unwrap().is_none());
    }

    #[test]
    fn same_z_draws_in_registration_order_even_after_removals() {
        let mut w = World::new();
        let t = tex();
        let es: Vec<_> = (0..5).map(|i| at(&mut w, i as f32)).collect();
        for &e in &es {
            w.set_sprite(e, sprite(&t, 0)).unwrap();
        }
        assert_eq!(drawn_xs(&w), vec![0.0, 1.0, 2.0, 3.0, 4.0]);
        // swap-remove reshuffles the dense storage; the draw order must not change.
        w.destroy(es[1]).unwrap();
        assert_eq!(drawn_xs(&w), vec![0.0, 2.0, 3.0, 4.0]);
        w.remove_sprite(es[0]).unwrap();
        assert_eq!(drawn_xs(&w), vec![2.0, 3.0, 4.0]);
        let late = at(&mut w, 9.0);
        w.set_sprite(late, sprite(&t, 0)).unwrap();
        assert_eq!(drawn_xs(&w), vec![2.0, 3.0, 4.0, 9.0]);
    }

    #[test]
    fn replacing_a_sprite_re_registers_it() {
        let mut w = World::new();
        let t = tex();
        let (a, b) = (at(&mut w, 1.0), at(&mut w, 2.0));
        w.set_sprite(a, sprite(&t, 0)).unwrap();
        w.set_sprite(b, sprite(&t, 0)).unwrap();
        assert!(w.set_sprite(a, sprite(&t, 0)).unwrap(), "reports that one existed");
        assert_eq!(drawn_xs(&w), vec![2.0, 1.0]);
    }

    #[test]
    fn clear_invalidates_all_handles() {
        let mut w = World::new();
        let t = tex();
        let es: Vec<_> = (0..10).map(|i| at(&mut w, i as f32)).collect();
        for &e in &es {
            w.set_sprite(e, sprite(&t, 0)).unwrap();
        }
        w.clear();
        assert!(w.is_empty() && w.sprites_in_draw_order().count() == 0);
        assert!(es.iter().all(|&e| !w.is_alive(e)));
    }

    #[test]
    fn bulk_set_positions_is_all_or_nothing() {
        let mut w = World::new();
        let (a, b, c) = (at(&mut w, 0.0), at(&mut w, 0.0), at(&mut w, 0.0));
        w.destroy(b).unwrap();
        let ps = [Vec2::new(1.0, 1.0); 3];
        assert_eq!(w.set_positions(&[a, b, c], &ps), Err(Stale(b)));
        assert_eq!(w.transform(a).unwrap().position.x, 0.0, "nothing may have been applied");
        w.set_positions(&[a, c], &ps[..2]).unwrap();
        assert_eq!(w.positions(&[a, c]).unwrap(), vec![Vec2::new(1.0, 1.0); 2]);
    }

    #[test]
    fn collider_add_replace_remove() {
        let mut w = World::new();
        let e = at(&mut w, 0.0);
        let c = boxc(32.0);
        assert!(!w.set_collider(e, c).unwrap());
        assert!(w.set_collider(e, c).unwrap());
        assert_eq!(w.entities_with_collider(|_| true), vec![e]);
        assert!(w.remove_collider(e).unwrap() && !w.remove_collider(e).unwrap());
    }

    /// Random create / attach / detach / destroy, checking the invariants after every step.
    #[test]
    fn random_operations_keep_all_invariants() {
        let mut state = 0x9E3779B97F4A7C15u64;
        let mut next = move || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) as usize
        };
        let t = tex();
        let mut w = World::new();
        let mut handles: Vec<Entity> = Vec::new(); // may contain stale ones on purpose
        let mut live: std::collections::HashSet<Entity> = Default::default();
        for step in 0..8000 {
            match next() % 5 {
                0 | 1 => {
                    let e = at(&mut w, step as f32);
                    handles.push(e);
                    live.insert(e);
                }
                2 if !handles.is_empty() => {
                    let e = handles[next() % handles.len()];
                    let r = w.set_sprite(e, sprite(&t, (next() % 3) as i32));
                    assert_eq!(r.is_ok(), live.contains(&e));
                }
                3 if !handles.is_empty() => {
                    let e = handles[next() % handles.len()];
                    assert_eq!(w.remove_sprite(e).is_ok(), live.contains(&e));
                }
                _ if !handles.is_empty() => {
                    let e = handles[next() % handles.len()];
                    assert_eq!(w.destroy(e).is_ok(), live.remove(&e));
                }
                _ => {}
            }
            assert_eq!(w.len(), live.len());
            // draw order sorted by seq and equal to the set of sprite owners
            let seqs: Vec<u64> = w.sprites_in_draw_order().map(|(_, s, _)| s.seq).collect();
            assert!(seqs.windows(2).all(|p| p[0] < p[1]), "order not strictly increasing at step {step}");
            assert_eq!(seqs.len(), w.entities_with_sprite().len());
            assert!(w.entities_with_sprite().iter().all(|e| live.contains(e)));
        }
    }

    #[test]
    fn rigidbody_lifecycle_and_prev_position() {
        let mut w = World::new();
        let e = at(&mut w, 5.0);
        let rb = Rigidbody::default();
        assert!(!w.set_rigidbody(e, rb).unwrap());
        assert_eq!(w.rigidbody(e).unwrap().unwrap().prev_position.x, 5.0, "history starts at the current position");
        w.set_position(e, Vec2::new(50.0, 0.0)).unwrap();
        assert_eq!(w.rigidbody(e).unwrap().unwrap().prev_position.x, 50.0, "teleport resets interpolation");
        assert_eq!(w.entities_with_rigidbody(), vec![e]);
        assert!(w.remove_rigidbody(e).unwrap() && !w.remove_rigidbody(e).unwrap());
        w.set_rigidbody(e, rb).unwrap();
        w.destroy(e).unwrap();
        assert!(w.entities_with_rigidbody().is_empty());
    }

    #[test]
    fn rigidbody_does_not_leak_into_a_reused_slot() {
        let mut w = World::new();
        let old = at(&mut w, 0.0);
        w.set_rigidbody(old, Rigidbody::default()).unwrap();
        w.destroy(old).unwrap();
        let new = at(&mut w, 0.0);
        assert!(w.rigidbody(new).unwrap().is_none());
    }

    #[test]
    fn version_changes_on_mutation() {
        let mut w = World::new();
        let v0 = w.version();
        let e = at(&mut w, 0.0);
        let v1 = w.version();
        w.set_position(e, Vec2::ONE).unwrap();
        let v2 = w.version();
        w.set_collider(e, boxc(1.0)).unwrap();
        let v3 = w.version();
        assert!(v0 != v1 && v1 != v2 && v2 != v3);
        let _ = w.transform(e).unwrap(); // reads do not bump
        assert_eq!(w.version(), v3);
    }

    #[test]
    fn after_clear_new_entities_reuse_the_lowest_indices_first() {
        let mut w = World::new();
        for i in 0..5 {
            at(&mut w, i as f32);
        }
        w.clear();
        let fresh: Vec<u32> = (0..5).map(|i| at(&mut w, i as f32).index).collect();
        assert_eq!(fresh, vec![0, 1, 2, 3, 4]);
    }
}
