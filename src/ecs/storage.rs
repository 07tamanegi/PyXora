//! Sparse-set component storage (spec §5.1, §5.6).
//!
//! * `sparse[entity_index]` -> position in the dense arrays (or `NONE`)
//! * `data` is contiguous, so iteration is cache friendly
//! * removal is `swap_remove`: O(1), and the moved element's sparse slot is fixed up

const NONE: u32 = u32::MAX;

#[derive(Debug)]
pub struct SparseSet<T> {
    sparse: Vec<u32>,
    /// Entity index owning `data[i]`.
    owners: Vec<u32>,
    data: Vec<T>,
}

impl<T> Default for SparseSet<T> {
    fn default() -> Self {
        Self { sparse: Vec::new(), owners: Vec::new(), data: Vec::new() }
    }
}

impl<T> SparseSet<T> {
    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn contains(&self, entity_index: u32) -> bool {
        self.sparse.get(entity_index as usize).is_some_and(|&d| d != NONE)
    }

    /// Insert or replace. Returns the previous value if there was one.
    pub fn insert(&mut self, entity_index: u32, value: T) -> Option<T> {
        let i = entity_index as usize;
        if i >= self.sparse.len() {
            self.sparse.resize(i + 1, NONE);
        }
        match self.sparse[i] {
            NONE => {
                self.sparse[i] = self.data.len() as u32;
                self.owners.push(entity_index);
                self.data.push(value);
                None
            }
            d => Some(std::mem::replace(&mut self.data[d as usize], value)),
        }
    }

    pub fn remove(&mut self, entity_index: u32) -> Option<T> {
        let d = *self.sparse.get(entity_index as usize)?;
        if d == NONE {
            return None;
        }
        let d = d as usize;
        self.sparse[entity_index as usize] = NONE;
        self.owners.swap_remove(d);
        let value = self.data.swap_remove(d);
        if let Some(&moved) = self.owners.get(d) {
            // The former last element now lives at `d`.
            self.sparse[moved as usize] = d as u32;
        }
        Some(value)
    }

    pub fn get(&self, entity_index: u32) -> Option<&T> {
        match *self.sparse.get(entity_index as usize)? {
            NONE => None,
            d => Some(&self.data[d as usize]),
        }
    }

    pub fn get_mut(&mut self, entity_index: u32) -> Option<&mut T> {
        match *self.sparse.get(entity_index as usize)? {
            NONE => None,
            d => Some(&mut self.data[d as usize]),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.owners.iter().copied().zip(self.data.iter())
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (u32, &mut T)> {
        self.owners.iter().copied().zip(self.data.iter_mut())
    }

    pub fn clear(&mut self) {
        self.sparse.clear();
        self.owners.clear();
        self.data.clear();
    }

    /// The densely packed values (no ordering guarantee).
    pub fn values(&self) -> &[T] {
        &self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn insert_get_replace() {
        let mut s = SparseSet::default();
        assert_eq!(s.insert(5, "a"), None);
        assert_eq!(s.get(5), Some(&"a"));
        assert_eq!(s.insert(5, "b"), Some("a"));
        assert_eq!(s.len(), 1);
        assert!(s.contains(5) && !s.contains(4) && !s.contains(999));
    }

    #[test]
    fn remove_swaps_last_into_the_hole_and_fixes_its_index() {
        let mut s = SparseSet::default();
        for (i, v) in [(10, 'a'), (20, 'b'), (30, 'c')] {
            s.insert(i, v);
        }
        assert_eq!(s.remove(10), Some('a')); // 'c' moves into slot 0
        assert_eq!(s.get(30), Some(&'c'));
        assert_eq!(s.get(20), Some(&'b'));
        assert_eq!(s.remove(10), None);
        assert_eq!(s.len(), 2);
        assert_eq!(s.remove(30), Some('c'));
        assert_eq!(s.remove(20), Some('b'));
        assert!(s.is_empty());
    }

    #[test]
    fn remove_last_and_only_element() {
        let mut s = SparseSet::default();
        s.insert(0, 1);
        assert_eq!(s.remove(0), Some(1));
        assert!(!s.contains(0));
        s.insert(0, 2);
        assert_eq!(s.get(0), Some(&2));
    }

    #[test]
    fn iteration_is_dense_and_consistent() {
        let mut s = SparseSet::default();
        for i in 0..100u32 {
            s.insert(i * 3, i);
        }
        for i in (0..100u32).step_by(2) {
            s.remove(i * 3);
        }
        let mut seen: Vec<_> = s.iter().map(|(e, v)| (e, *v)).collect();
        seen.sort();
        let want: Vec<_> = (1..100u32).step_by(2).map(|i| (i * 3, i)).collect();
        assert_eq!(seen, want);
        assert_eq!(s.values().len(), 50);
    }

    #[test]
    fn iter_mut_modifies_in_place() {
        let mut s = SparseSet::default();
        s.insert(1, 10);
        s.insert(2, 20);
        for (_, v) in s.iter_mut() {
            *v += 1;
        }
        assert_eq!((s.get(1), s.get(2)), (Some(&11), Some(&21)));
    }

    /// Randomised check against a HashMap model (deterministic LCG, no extra dev-dependencies).
    #[test]
    fn matches_a_hashmap_model_under_random_operations() {
        let mut state = 0x2545F4914F6CDD1Du64;
        let mut next = move || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) as u32
        };
        let mut set = SparseSet::default();
        let mut model: HashMap<u32, u32> = HashMap::new();
        for step in 0..20_000u32 {
            let key = next() % 200;
            match next() % 3 {
                0 | 1 => assert_eq!(set.insert(key, step), model.insert(key, step)),
                _ => assert_eq!(set.remove(key), model.remove(&key)),
            }
            assert_eq!(set.len(), model.len());
            if step % 500 == 0 {
                for k in 0..200 {
                    assert_eq!(set.get(k), model.get(&k), "key {k} at step {step}");
                }
                let mut a: Vec<_> = set.iter().map(|(k, v)| (k, *v)).collect();
                let mut b: Vec<_> = model.iter().map(|(k, v)| (*k, *v)).collect();
                a.sort();
                b.sort();
                assert_eq!(a, b);
            }
        }
    }
}
