//! Entity ids and their allocator (spec §5.2).
//!
//! An id is `(index, generation)`. When an entity is destroyed its slot's generation is
//! bumped, so a stale id that still points at the (possibly reused) slot no longer
//! matches and is detected instead of silently touching a different entity.

/// Ordered by `(index, generation)`: stable and deterministic, but only creation order in a fresh
/// world (slots are reused after destruction).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Entity {
    pub index: u32,
    pub generation: u32,
}

impl Entity {
    pub fn to_bits(self) -> u64 {
        ((self.generation as u64) << 32) | self.index as u64
    }

    pub fn from_bits(bits: u64) -> Self {
        Self { index: bits as u32, generation: (bits >> 32) as u32 }
    }
}

#[derive(Debug, Default)]
pub struct EntityAllocator {
    generations: Vec<u32>,
    alive: Vec<bool>,
    free: Vec<u32>,
    alive_count: usize,
}

impl EntityAllocator {
    pub fn alloc(&mut self) -> Entity {
        self.alive_count += 1;
        if let Some(index) = self.free.pop() {
            self.alive[index as usize] = true;
            Entity { index, generation: self.generations[index as usize] }
        } else {
            let index = self.generations.len() as u32;
            self.generations.push(0);
            self.alive.push(true);
            Entity { index, generation: 0 }
        }
    }

    /// Returns `false` if `e` was not alive (already destroyed or never existed).
    pub fn free(&mut self, e: Entity) -> bool {
        if !self.is_alive(e) {
            return false;
        }
        let i = e.index as usize;
        self.alive[i] = false;
        // Wraps after 2^32 reuses of one slot; a stale id could then alias again.
        self.generations[i] = self.generations[i].wrapping_add(1);
        self.free.push(e.index);
        self.alive_count -= 1;
        true
    }

    pub fn is_alive(&self, e: Entity) -> bool {
        let i = e.index as usize;
        i < self.generations.len() && self.alive[i] && self.generations[i] == e.generation
    }

    /// The live entity occupying slot `index`, if any.
    pub fn entity_at(&self, index: u32) -> Option<Entity> {
        let i = index as usize;
        (i < self.alive.len() && self.alive[i]).then(|| Entity { index, generation: self.generations[i] })
    }

    pub fn len(&self) -> usize {
        self.alive_count
    }

    pub fn is_empty(&self) -> bool {
        self.alive_count == 0
    }

    /// All live entities, in slot order.
    pub fn iter_alive(&self) -> impl Iterator<Item = Entity> + '_ {
        self.alive
            .iter()
            .enumerate()
            .filter(|(_, a)| **a)
            .map(|(i, _)| Entity { index: i as u32, generation: self.generations[i] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloc_gives_distinct_live_ids() {
        let mut a = EntityAllocator::default();
        let (x, y) = (a.alloc(), a.alloc());
        assert_ne!(x, y);
        assert!(a.is_alive(x) && a.is_alive(y));
        assert_eq!(a.len(), 2);
    }

    #[test]
    fn freed_slot_is_reused_with_a_new_generation() {
        let mut a = EntityAllocator::default();
        let old = a.alloc();
        assert!(a.free(old));
        let new = a.alloc();
        assert_eq!(new.index, old.index, "slot reused");
        assert_ne!(new.generation, old.generation);
        assert!(!a.is_alive(old), "stale id must not match the reused slot");
        assert!(a.is_alive(new));
    }

    #[test]
    fn double_free_is_rejected_and_does_not_corrupt_the_free_list() {
        let mut a = EntityAllocator::default();
        let e = a.alloc();
        assert!(a.free(e));
        assert!(!a.free(e));
        let (p, q) = (a.alloc(), a.alloc());
        assert_ne!(p.index, q.index, "slot must not be handed out twice");
        assert_eq!(a.len(), 2);
    }

    #[test]
    fn unknown_ids_are_not_alive() {
        let a = EntityAllocator::default();
        assert!(!a.is_alive(Entity { index: 5, generation: 0 }));
    }

    #[test]
    fn bits_round_trip() {
        let e = Entity { index: 123, generation: 4_000_000_000 };
        assert_eq!(Entity::from_bits(e.to_bits()), e);
    }

    #[test]
    fn iter_alive_skips_destroyed() {
        let mut a = EntityAllocator::default();
        let (x, y, z) = (a.alloc(), a.alloc(), a.alloc());
        a.free(y);
        assert_eq!(a.iter_alive().collect::<Vec<_>>(), vec![x, z]);
    }

    #[test]
    fn ordering_is_by_index_then_generation() {
        let a = Entity { index: 1, generation: 9 };
        let b = Entity { index: 2, generation: 0 };
        let c = Entity { index: 2, generation: 3 };
        assert!(a < b && b < c);
    }
}
