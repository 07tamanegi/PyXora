//! Uniform-grid spatial hash for the broad phase (spec §9.2).
//!
//! Each item is inserted into every cell its bounding box touches. Items spanning more than
//! `MAX_CELLS_PER_ITEM` cells (e.g. a huge floor) go to an "oversized" list instead of flooding the
//! grid; they are tested against everything.
//!
//! `pairs()` needs no sorting or de-duplication: a pair is reported only from the *first* cell both
//! items share, which is the cell `(max(min_x), max(min_y))` of their two minimum cells. The order
//! is deterministic (cells in creation order, items in insertion order).

use glam::Vec2;

use super::fast::FastMap;

const MAX_CELLS_PER_ITEM: i64 = 64;

#[derive(Debug)]
pub struct SpatialHash {
    cell: f32,
    index: FastMap<(i32, i32), u32>,
    cell_keys: Vec<(i32, i32)>,
    buckets: Vec<Vec<u32>>,
    oversized: Vec<u32>,
    is_oversized: Vec<bool>,
    /// Minimum cell of every item, by id.
    min_cell: Vec<(i32, i32)>,
}

impl SpatialHash {
    pub fn new(cell_size: f32) -> Self {
        assert!(cell_size > 0.0 && cell_size.is_finite());
        Self {
            cell: cell_size,
            index: FastMap::default(),
            cell_keys: Vec::new(),
            buckets: Vec::new(),
            oversized: Vec::new(),
            is_oversized: Vec::new(),
            min_cell: Vec::new(),
        }
    }

    /// Like `new`, pre-allocating for about `items` items.
    pub fn with_capacity(cell_size: f32, items: usize) -> Self {
        let mut h = Self::new(cell_size);
        h.index.reserve(items / 2 + 1);
        h.min_cell.reserve(items);
        h.is_oversized.reserve(items);
        h
    }

    pub fn len(&self) -> usize {
        self.min_cell.len()
    }

    pub fn is_empty(&self) -> bool {
        self.min_cell.is_empty()
    }

    fn range(&self, min: Vec2, max: Vec2) -> ((i32, i32), (i32, i32)) {
        let f = |v: f32| (v / self.cell).floor().clamp(i32::MIN as f32 / 2.0, i32::MAX as f32 / 2.0) as i32;
        ((f(min.x), f(min.y)), (f(max.x), f(max.y)))
    }

    /// Items must be inserted with increasing consecutive ids (0, 1, 2, ...).
    pub fn insert(&mut self, id: u32, min: Vec2, max: Vec2) {
        debug_assert_eq!(id as usize, self.min_cell.len(), "ids must be consecutive");
        let ((x0, y0), (x1, y1)) = self.range(min, max);
        self.min_cell.push((x0, y0));
        let n = (x1 as i64 - x0 as i64 + 1) * (y1 as i64 - y0 as i64 + 1);
        if n > MAX_CELLS_PER_ITEM {
            self.oversized.push(id);
            self.is_oversized.push(true);
            return;
        }
        self.is_oversized.push(false);
        for x in x0..=x1 {
            for y in y0..=y1 {
                let next = self.buckets.len() as u32;
                let b = *self.index.entry((x, y)).or_insert(next);
                if b == next {
                    self.cell_keys.push((x, y));
                    self.buckets.push(Vec::new());
                }
                self.buckets[b as usize].push(id);
            }
        }
    }

    /// Ids whose cells overlap the box (candidates only: callers run the exact test).
    pub fn query(&self, min: Vec2, max: Vec2) -> Vec<u32> {
        let ((x0, y0), (x1, y1)) = self.range(min, max);
        let mut out: Vec<u32> = self.oversized.clone();
        let n = (x1 as i64 - x0 as i64 + 1) * (y1 as i64 - y0 as i64 + 1);
        if n > self.buckets.len() as i64 {
            // Huge query box: cheaper to walk the occupied cells.
            for (b, &(x, y)) in self.cell_keys.iter().enumerate() {
                if (x0..=x1).contains(&x) && (y0..=y1).contains(&y) {
                    out.extend_from_slice(&self.buckets[b]);
                }
            }
        } else {
            for x in x0..=x1 {
                for y in y0..=y1 {
                    if let Some(&b) = self.index.get(&(x, y)) {
                        out.extend_from_slice(&self.buckets[b as usize]);
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Every distinct candidate pair `(a, b)` with `a < b` that shares a cell (or involves an
    /// oversized item), each exactly once.
    pub fn pairs(&self) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for (b, bucket) in self.buckets.iter().enumerate() {
            let c = self.cell_keys[b];
            for (i, &a) in bucket.iter().enumerate() {
                let ma = self.min_cell[a as usize];
                for &other in &bucket[i + 1..] {
                    let mo = self.min_cell[other as usize];
                    // Only the first cell the two items share reports the pair.
                    if ma.0.max(mo.0) == c.0 && ma.1.max(mo.1) == c.1 {
                        out.push((a, other)); // ids ascend inside a bucket, so a < other
                    }
                }
            }
        }
        for &big in &self.oversized {
            for other in 0..self.min_cell.len() as u32 {
                if other == big || (self.is_oversized[other as usize] && other < big) {
                    continue; // two oversized items are paired once, from the smaller id
                }
                out.push(if big < other { (big, other) } else { (other, big) });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    fn set(h: &SpatialHash) -> HashSet<(u32, u32)> {
        h.pairs().into_iter().collect()
    }

    #[test]
    fn nearby_items_pair_and_far_items_do_not() {
        let mut h = SpatialHash::new(10.0);
        h.insert(0, v(0.0, 0.0), v(5.0, 5.0));
        h.insert(1, v(4.0, 4.0), v(9.0, 9.0)); // same cell as 0
        h.insert(2, v(100.0, 100.0), v(105.0, 105.0));
        assert_eq!(h.pairs(), vec![(0, 1)]);
    }

    #[test]
    fn an_item_spanning_cells_is_found_from_each_and_pairs_are_not_repeated() {
        let mut h = SpatialHash::new(10.0);
        h.insert(0, v(5.0, 5.0), v(25.0, 8.0)); // spans cells x 0..2
        h.insert(1, v(8.0, 6.0), v(22.0, 7.0)); // shares cells 0,1,2 with item 0
        assert_eq!(h.pairs(), vec![(0, 1)], "one pair, not one per shared cell");
    }

    #[test]
    fn negative_coordinates_hash_correctly() {
        let mut h = SpatialHash::new(10.0);
        h.insert(0, v(-5.0, -5.0), v(-1.0, -1.0));
        h.insert(1, v(-9.0, -9.0), v(-6.0, -6.0));
        h.insert(2, v(1.0, 1.0), v(4.0, 4.0)); // positive side of the origin: a different cell
        assert_eq!(h.pairs(), vec![(0, 1)]);
    }

    #[test]
    fn oversized_items_pair_with_everything_once() {
        let mut h = SpatialHash::new(10.0);
        h.insert(0, v(0.0, 0.0), v(5.0, 5.0));
        h.insert(1, v(500.0, 500.0), v(505.0, 505.0));
        h.insert(2, v(-10_000.0, 100.0), v(10_000.0, 120.0)); // a huge floor
        h.insert(3, v(-10_000.0, 300.0), v(10_000.0, 320.0)); // another one
        let got = set(&h);
        assert_eq!(got, HashSet::from([(0, 2), (1, 2), (0, 3), (1, 3), (2, 3)]));
        assert_eq!(h.pairs().len(), got.len(), "no pair twice, including oversized-vs-oversized");
        assert!(h.query(v(500.0, 500.0), v(501.0, 501.0)).contains(&2));
    }

    #[test]
    fn query_returns_candidates_in_the_region_only() {
        let mut h = SpatialHash::new(10.0);
        h.insert(0, v(0.0, 0.0), v(5.0, 5.0));
        h.insert(1, v(50.0, 50.0), v(55.0, 55.0));
        assert_eq!(h.query(v(1.0, 1.0), v(2.0, 2.0)), vec![0]);
        assert_eq!(h.query(v(48.0, 48.0), v(52.0, 52.0)), vec![1]);
        assert_eq!(h.query(v(-1000.0, -1000.0), v(1000.0, 1000.0)), vec![0, 1], "huge query box");
        assert!(h.query(v(200.0, 200.0), v(210.0, 210.0)).is_empty());
    }

    fn random_items(seed: u64, n: usize, spread: f32, max_size: f32) -> Vec<(Vec2, Vec2)> {
        let mut state = seed;
        let mut rnd = move |m: f32| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((state >> 33) as f32 / (1u64 << 31) as f32) * m
        };
        (0..n)
            .map(|_| {
                let p = v(rnd(spread) - spread / 2.0, rnd(spread) - spread / 2.0);
                (p, p + v(1.0 + rnd(max_size), 1.0 + rnd(max_size)))
            })
            .collect()
    }

    fn build(items: &[(Vec2, Vec2)], cell: f32) -> SpatialHash {
        let mut h = SpatialHash::with_capacity(cell, items.len());
        for (i, (mn, mx)) in items.iter().enumerate() {
            h.insert(i as u32, *mn, *mx);
        }
        h
    }

    /// The broad phase must never miss a pair whose bounding boxes overlap.
    #[test]
    fn never_misses_an_overlapping_pair() {
        let items = random_items(0xDEADBEEF, 300, 400.0, 30.0);
        let got = set(&build(&items, 16.0));
        for a in 0..items.len() {
            for b in a + 1..items.len() {
                let overlap = items[a].0.x <= items[b].1.x && items[b].0.x <= items[a].1.x
                    && items[a].0.y <= items[b].1.y && items[b].0.y <= items[a].1.y;
                if overlap {
                    assert!(got.contains(&(a as u32, b as u32)), "missed pair {a},{b}");
                }
            }
        }
    }

    /// Exactly the pairs that share a grid cell, each once, for several cell sizes.
    #[test]
    fn pairs_are_exactly_the_cell_sharing_pairs_with_no_duplicates() {
        for cell in [4.0f32, 16.0, 50.0] {
            let items = random_items(0x1234 + cell as u64, 250, 300.0, 40.0);
            let h = build(&items, cell);
            let cells = |(mn, mx): &(Vec2, Vec2)| -> HashSet<(i32, i32)> {
                let (x0, y0, x1, y1) = ((mn.x / cell).floor() as i32, (mn.y / cell).floor() as i32, (mx.x / cell).floor() as i32, (mx.y / cell).floor() as i32);
                (x0..=x1).flat_map(|x| (y0..=y1).map(move |y| (x, y))).collect()
            };
            let all: Vec<_> = items.iter().map(cells).collect();
            if all.iter().any(|c| c.len() > 64) {
                continue; // oversized items take another path (tested separately)
            }
            let mut expected = HashSet::new();
            for a in 0..items.len() {
                for b in a + 1..items.len() {
                    if !all[a].is_disjoint(&all[b]) {
                        expected.insert((a as u32, b as u32));
                    }
                }
            }
            let pairs = h.pairs();
            assert_eq!(pairs.len(), expected.len(), "duplicates at cell size {cell}");
            assert_eq!(pairs.into_iter().collect::<HashSet<_>>(), expected, "cell size {cell}");
        }
    }

    #[test]
    fn pair_order_is_deterministic() {
        let items = random_items(77, 200, 200.0, 25.0);
        assert_eq!(build(&items, 12.0).pairs(), build(&items, 12.0).pairs());
    }
}
