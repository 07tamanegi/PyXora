//! A cheap hasher for the physics maps. The keys are small integers produced by the engine itself
//! (entity bits, grid cells), so the DoS resistance of the standard SipHash buys nothing and costs a
//! lot per lookup. This is the multiply-rotate scheme used by rustc ("FxHash").

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

#[derive(Default, Clone, Copy)]
pub struct FastHasher(u64);

impl FastHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(SEED);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(b));
        }
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(i as u64);
    }

    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.add(i as u32 as u64);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }
}

pub type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::{BuildHasher, Hash};

    fn h<T: Hash>(v: T) -> u64 {
        BuildHasherDefault::<FastHasher>::default().hash_one(v)
    }

    #[test]
    fn deterministic_and_order_sensitive() {
        assert_eq!(h((1u64, 2u64)), h((1u64, 2u64)));
        assert_ne!(h((1u64, 2u64)), h((2u64, 1u64)), "pairs (a,b) and (b,a) are different keys");
        assert_ne!(h((1i32, 2i32)), h((2i32, 1i32)));
        assert_ne!(h((-1i32, 0i32)), h((0i32, -1i32)));
    }

    #[test]
    fn spreads_grid_cells_without_many_collisions() {
        let mut seen = std::collections::HashSet::new();
        for x in -100i32..100 {
            for y in -100i32..100 {
                seen.insert(h((x, y)));
            }
        }
        assert!(seen.len() > 39_900, "{} distinct hashes for 40000 cells", seen.len());
    }

    #[test]
    fn works_as_a_map() {
        let mut m: FastMap<(u64, u64), u32> = FastMap::default();
        for i in 0..1000u64 {
            m.insert((i, i * 7), i as u32);
        }
        assert_eq!(m.len(), 1000);
        assert_eq!(m[&(10, 70)], 10);
        assert!(!m.contains_key(&(10, 71)));
    }
}
