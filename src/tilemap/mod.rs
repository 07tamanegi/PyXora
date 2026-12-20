//! Tile maps (spec §12.2 `TileMap`).
//!
//! A map is a grid of tile ids (`-1` = empty) over a tileset. Drawing submits only the tiles inside
//! the camera view, so a 1000x1000 map costs about the same as one screenful. Solid tiles can be
//! merged into a small set of rectangles, which become ordinary static colliders for the physics.

use std::sync::Arc;

use glam::Vec2;

use crate::assets::{Region, TextureAsset};
use crate::renderer::queue::SpriteCommand;

pub const EMPTY: i32 = -1;

#[derive(Debug)]
pub struct TileMap {
    columns: u32,
    rows: u32,
    tiles: Vec<i32>,
    pub tile_size: Vec2,
    /// World position of the map's top-left corner.
    pub position: Vec2,
    tileset: Arc<TextureAsset>,
    /// Tile id -> region of the tileset texture.
    regions: Vec<Region>,
    pub z_index: i32,
    pub color: [f32; 4],
    solid: Vec<bool>,
}

impl TileMap {
    pub fn new(
        tileset: Arc<TextureAsset>,
        regions: Vec<Region>,
        columns: u32,
        rows: u32,
        tile_size: Vec2,
        position: Vec2,
    ) -> Result<Self, String> {
        if columns == 0 || rows == 0 {
            return Err("a tile map needs at least 1 column and 1 row".into());
        }
        if (columns as u64) * (rows as u64) > 100_000_000 {
            return Err("tile map too large (more than 100 million tiles)".into());
        }
        if regions.is_empty() {
            return Err("the tileset has no tiles".into());
        }
        if !(tile_size.x > 0.0 && tile_size.y > 0.0 && tile_size.is_finite()) {
            return Err("tile_size must be finite and greater than 0".into());
        }
        let solid = vec![false; regions.len()];
        Ok(Self {
            columns,
            rows,
            tiles: vec![EMPTY; columns as usize * rows as usize],
            tile_size,
            position,
            tileset,
            regions,
            z_index: 0,
            color: [1.0; 4],
            solid,
        })
    }

    pub fn columns(&self) -> u32 {
        self.columns
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    pub fn tile_count(&self) -> usize {
        self.regions.len()
    }

    /// Size of the whole map in world pixels.
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.columns as f32, self.rows as f32) * self.tile_size
    }

    fn index(&self, x: u32, y: u32) -> Option<usize> {
        (x < self.columns && y < self.rows).then(|| y as usize * self.columns as usize + x as usize)
    }

    fn check_id(&self, id: i32) -> Result<(), String> {
        if id == EMPTY || (id >= 0 && (id as usize) < self.regions.len()) {
            Ok(())
        } else {
            Err(format!("tile id {id} is not in the tileset (valid: -1 for empty, or 0..{})", self.regions.len() - 1))
        }
    }

    pub fn get(&self, x: u32, y: u32) -> Option<i32> {
        self.index(x, y).map(|i| self.tiles[i])
    }

    pub fn set(&mut self, x: u32, y: u32, id: i32) -> Result<(), String> {
        self.check_id(id)?;
        let i = self.index(x, y).ok_or_else(|| format!("tile ({x}, {y}) is outside the {}x{} map", self.columns, self.rows))?;
        self.tiles[i] = id;
        Ok(())
    }

    pub fn fill(&mut self, id: i32) -> Result<(), String> {
        self.check_id(id)?;
        self.tiles.fill(id);
        Ok(())
    }

    /// Fill a rectangle of tiles; the part outside the map is ignored (clipped).
    pub fn fill_rect(&mut self, x: i32, y: i32, w: u32, h: u32, id: i32) -> Result<(), String> {
        self.check_id(id)?;
        let x0 = x.max(0) as i64;
        let y0 = y.max(0) as i64;
        let x1 = (x as i64 + w as i64).min(self.columns as i64);
        let y1 = (y as i64 + h as i64).min(self.rows as i64);
        for yy in y0..y1 {
            let row = yy as usize * self.columns as usize;
            for xx in x0..x1 {
                self.tiles[row + xx as usize] = id;
            }
        }
        Ok(())
    }

    /// Set many tiles; nothing is changed if any entry is invalid.
    pub fn set_many(&mut self, cells: &[(u32, u32, i32)]) -> Result<(), String> {
        for &(x, y, id) in cells {
            self.check_id(id)?;
            if self.index(x, y).is_none() {
                return Err(format!("tile ({x}, {y}) is outside the {}x{} map", self.columns, self.rows));
            }
        }
        for &(x, y, id) in cells {
            let i = self.index(x, y).expect("validated");
            self.tiles[i] = id;
        }
        Ok(())
    }

    /// Load from rows of ids (every row the same length). Resizes the map.
    pub fn load_rows(&mut self, rows: &[Vec<i32>]) -> Result<(), String> {
        let h = rows.len();
        let w = rows.first().map_or(0, Vec::len);
        if h == 0 || w == 0 {
            return Err("the map needs at least one non-empty row".into());
        }
        for (y, r) in rows.iter().enumerate() {
            if r.len() != w {
                return Err(format!("row {y} has {} tiles but row 0 has {w}", r.len()));
            }
            for &id in r {
                self.check_id(id)?;
            }
        }
        self.columns = w as u32;
        self.rows = h as u32;
        self.tiles = rows.iter().flatten().copied().collect();
        Ok(())
    }

    pub fn to_rows(&self) -> Vec<Vec<i32>> {
        self.tiles.chunks(self.columns as usize).map(<[i32]>::to_vec).collect()
    }

    // ---- coordinates ---------------------------------------------------------------------

    /// Tile under a world position (may be outside the map: negative or too large).
    pub fn world_to_tile(&self, p: Vec2) -> (i32, i32) {
        let t = ((p - self.position) / self.tile_size).floor();
        (t.x as i32, t.y as i32)
    }

    /// World position of a tile's top-left corner.
    pub fn tile_to_world(&self, x: i32, y: i32) -> Vec2 {
        self.position + Vec2::new(x as f32, y as f32) * self.tile_size
    }

    /// Tile id under a world position; `None` outside the map.
    pub fn tile_at_world(&self, p: Vec2) -> Option<i32> {
        let (x, y) = self.world_to_tile(p);
        if x < 0 || y < 0 {
            return None;
        }
        self.get(x as u32, y as u32)
    }

    // ---- solidity ------------------------------------------------------------------------

    /// Mark which tile ids are solid (all others are not).
    pub fn set_solid(&mut self, ids: &[i32]) -> Result<(), String> {
        let mut flags = vec![false; self.regions.len()];
        for &id in ids {
            if id < 0 || id as usize >= flags.len() {
                return Err(format!("tile id {id} is not in the tileset (0..{})", flags.len() - 1));
            }
            flags[id as usize] = true;
        }
        self.solid = flags;
        Ok(())
    }

    pub fn solid_ids(&self) -> Vec<i32> {
        self.solid.iter().enumerate().filter(|(_, s)| **s).map(|(i, _)| i as i32).collect()
    }

    fn is_solid_id(&self, id: i32) -> bool {
        id >= 0 && self.solid.get(id as usize).copied().unwrap_or(false)
    }

    /// Whether the tile under a world position is solid (`false` outside the map).
    pub fn is_solid_at_world(&self, p: Vec2) -> bool {
        self.tile_at_world(p).is_some_and(|id| self.is_solid_id(id))
    }

    /// Merge solid tiles into rectangles `(x, y, w, h)` in tile units: horizontal runs first, then
    /// identical runs in consecutive rows are stacked. The rectangles exactly cover the solid tiles,
    /// never overlap, and are returned in `(y, x)` order.
    pub fn solid_rects(&self) -> Vec<(u32, u32, u32, u32)> {
        let w = self.columns as usize;
        let mut done: Vec<(u32, u32, u32, u32)> = Vec::new();
        // open rectangles from the previous row: (x, width) -> (start_y, height)
        let mut open: Vec<(u32, u32, u32, u32)> = Vec::new(); // (x, w, start_y, height)
        for y in 0..self.rows as usize {
            let mut runs: Vec<(u32, u32)> = Vec::new();
            let mut x = 0;
            while x < w {
                if self.is_solid_id(self.tiles[y * w + x]) {
                    let start = x;
                    while x < w && self.is_solid_id(self.tiles[y * w + x]) {
                        x += 1;
                    }
                    runs.push((start as u32, (x - start) as u32));
                } else {
                    x += 1;
                }
            }
            let mut next_open = Vec::with_capacity(runs.len());
            for &(rx, rw) in &runs {
                match open.iter().position(|o| o.0 == rx && o.1 == rw) {
                    Some(i) => {
                        let o = open.swap_remove(i);
                        next_open.push((o.0, o.1, o.2, o.3 + 1));
                    }
                    None => next_open.push((rx, rw, y as u32, 1)),
                }
            }
            done.extend(open.drain(..).map(|o| (o.0, o.2, o.1, o.3)));
            open = next_open;
        }
        done.extend(open.into_iter().map(|o| (o.0, o.2, o.1, o.3)));
        done.sort_by_key(|r| (r.1, r.0));
        done
    }

    // ---- drawing -------------------------------------------------------------------------

    /// Inclusive tile range `(x0, y0, x1, y1)` covering the world-space rectangle, clipped to the map.
    pub fn visible_range(&self, view_min: Vec2, view_max: Vec2) -> Option<(u32, u32, u32, u32)> {
        let lo = ((view_min - self.position) / self.tile_size).floor();
        let hi = ((view_max - self.position) / self.tile_size).floor();
        if !(lo.is_finite() && hi.is_finite()) {
            return None;
        }
        let (x0, y0) = (lo.x.max(0.0), lo.y.max(0.0));
        let (x1, y1) = (hi.x.min(self.columns as f32 - 1.0), hi.y.min(self.rows as f32 - 1.0));
        if x1 < x0 || y1 < y0 {
            return None;
        }
        Some((x0 as u32, y0 as u32, x1 as u32, y1 as u32))
    }

    /// Draw commands for the non-empty tiles that intersect the view (world-space rectangle).
    pub fn commands(&self, view_min: Vec2, view_max: Vec2) -> Vec<SpriteCommand> {
        let Some((x0, y0, x1, y1)) = self.visible_range(view_min, view_max) else { return Vec::new() };
        let mut out = Vec::with_capacity(((x1 - x0 + 1) * (y1 - y0 + 1)) as usize);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let id = self.tiles[y as usize * self.columns as usize + x as usize];
                if id < 0 {
                    continue;
                }
                out.push(SpriteCommand {
                    texture: self.tileset.clone(),
                    position: self.position + Vec2::new(x as f32, y as f32) * self.tile_size,
                    size: self.tile_size,
                    origin: Vec2::ZERO,
                    rotation: 0.0,
                    color: self.color,
                    uv: self.tileset.uv(Some(self.regions[id as usize])),
                    z_index: self.z_index,
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::Filter;
    use std::collections::HashSet;

    fn tileset() -> Arc<TextureAsset> {
        TextureAsset::from_rgba(32, 16, vec![255; 32 * 16 * 4], Filter::Nearest).unwrap()
    }

    /// 4x2 grid of 8x8 tiles -> ids 0..8
    fn regions() -> Vec<Region> {
        (0..8).map(|i| ((i % 4) as f32 * 8.0, (i / 4) as f32 * 8.0, 8.0, 8.0)).collect()
    }

    fn map(cols: u32, rows: u32) -> TileMap {
        TileMap::new(tileset(), regions(), cols, rows, Vec2::new(16.0, 16.0), Vec2::ZERO).unwrap()
    }

    #[test]
    fn construction_validates() {
        let t = tileset();
        assert!(TileMap::new(t.clone(), regions(), 0, 5, Vec2::ONE, Vec2::ZERO).is_err());
        assert!(TileMap::new(t.clone(), vec![], 5, 5, Vec2::ONE, Vec2::ZERO).is_err());
        assert!(TileMap::new(t.clone(), regions(), 5, 5, Vec2::new(0.0, 1.0), Vec2::ZERO).is_err());
        assert!(TileMap::new(t, regions(), 100_000, 100_000, Vec2::ONE, Vec2::ZERO).is_err(), "absurd sizes are refused");
    }

    #[test]
    fn get_set_fill_and_bounds() {
        let mut m = map(4, 3);
        assert_eq!(m.get(0, 0), Some(EMPTY));
        m.set(3, 2, 5).unwrap();
        assert_eq!(m.get(3, 2), Some(5));
        assert_eq!(m.get(4, 0), None);
        assert!(m.set(4, 0, 1).is_err() && m.set(0, 3, 1).is_err());
        assert!(m.set(0, 0, 8).is_err() && m.set(0, 0, -2).is_err(), "ids must be in the tileset");
        m.fill(2).unwrap();
        assert!(m.to_rows().iter().flatten().all(|&t| t == 2));
    }

    #[test]
    fn fill_rect_clips_to_the_map() {
        let mut m = map(5, 5);
        m.fill_rect(-2, -2, 4, 4, 1).unwrap(); // covers (0..2, 0..2)
        m.fill_rect(4, 4, 10, 10, 3).unwrap(); // only (4,4)
        let rows = m.to_rows();
        assert_eq!(rows[0][..3], [1, 1, EMPTY]);
        assert_eq!(rows[1][..3], [1, 1, EMPTY]);
        assert_eq!(rows[4][4], 3);
        assert_eq!(rows.iter().flatten().filter(|&&t| t != EMPTY).count(), 5);
        m.fill_rect(100, 100, 3, 3, 1).unwrap(); // entirely outside: no effect, no panic
        assert!(m.fill_rect(0, 0, 1, 1, 99).is_err());
    }

    #[test]
    fn set_many_is_all_or_nothing() {
        let mut m = map(3, 3);
        assert!(m.set_many(&[(0, 0, 1), (1, 1, 2), (9, 9, 3)]).is_err());
        assert_eq!(m.get(0, 0), Some(EMPTY), "nothing applied");
        assert!(m.set_many(&[(0, 0, 1), (1, 1, 99)]).is_err());
        m.set_many(&[(0, 0, 1), (1, 1, 2)]).unwrap();
        assert_eq!((m.get(0, 0), m.get(1, 1)), (Some(1), Some(2)));
    }

    #[test]
    fn load_rows_validates_and_resizes() {
        let mut m = map(2, 2);
        assert!(m.load_rows(&[]).is_err() && m.load_rows(&[vec![]]).is_err());
        assert!(m.load_rows(&[vec![0, 1], vec![2]]).is_err(), "ragged rows");
        assert!(m.load_rows(&[vec![0, 99]]).is_err());
        m.load_rows(&[vec![0, 1, 2], vec![3, EMPTY, 5]]).unwrap();
        assert_eq!((m.columns(), m.rows()), (3, 2));
        assert_eq!(m.to_rows(), vec![vec![0, 1, 2], vec![3, EMPTY, 5]]);
    }

    #[test]
    fn coordinate_conversion_handles_offsets_negatives_and_fractions() {
        let mut m = TileMap::new(tileset(), regions(), 10, 10, Vec2::new(16.0, 8.0), Vec2::new(100.0, 50.0)).unwrap();
        assert_eq!(m.world_to_tile(Vec2::new(100.0, 50.0)), (0, 0));
        assert_eq!(m.world_to_tile(Vec2::new(115.99, 57.99)), (0, 0));
        assert_eq!(m.world_to_tile(Vec2::new(116.0, 58.0)), (1, 1));
        assert_eq!(m.world_to_tile(Vec2::new(99.9, 49.9)), (-1, -1), "floor, not truncation");
        assert_eq!(m.tile_to_world(2, 3), Vec2::new(132.0, 74.0));
        m.set(2, 3, 4).unwrap();
        assert_eq!(m.tile_at_world(Vec2::new(140.0, 80.0)), Some(4));
        assert_eq!(m.tile_at_world(Vec2::new(50.0, 80.0)), None);
        assert_eq!(m.tile_at_world(Vec2::new(100.0 + 160.0, 60.0)), None, "just past the right edge");
        assert_eq!(m.size(), Vec2::new(160.0, 80.0));
    }

    #[test]
    fn solid_ids_and_queries() {
        let mut m = map(4, 4);
        m.fill(0).unwrap();
        m.set(1, 1, 3).unwrap();
        m.set_solid(&[3]).unwrap();
        assert_eq!(m.solid_ids(), vec![3]);
        assert!(m.is_solid_at_world(Vec2::new(20.0, 20.0)));
        assert!(!m.is_solid_at_world(Vec2::new(5.0, 5.0)));
        assert!(!m.is_solid_at_world(Vec2::new(-5.0, 5.0)) && !m.is_solid_at_world(Vec2::new(999.0, 5.0)));
        assert!(m.set_solid(&[8]).is_err() && m.set_solid(&[-1]).is_err());
    }

    // ---- greedy rectangles -----------------------------------------------------------------

    fn solid_map(rows: &[&str]) -> TileMap {
        let mut m = map(rows[0].len() as u32, rows.len() as u32);
        for (y, r) in rows.iter().enumerate() {
            for (x, c) in r.chars().enumerate() {
                m.set(x as u32, y as u32, if c == '#' { 1 } else { 0 }).unwrap();
            }
        }
        m.set_solid(&[1]).unwrap();
        m
    }

    #[test]
    fn solid_rects_merge_runs_and_stack_equal_rows() {
        assert_eq!(solid_map(&["####", "####", "####"]).solid_rects(), vec![(0, 0, 4, 3)], "a full block is one rectangle");
        assert_eq!(solid_map(&["....", "....", "...."]).solid_rects(), vec![]);
        assert_eq!(solid_map(&["#.#", "#.#", "#.#"]).solid_rects(), vec![(0, 0, 1, 3), (2, 0, 1, 3)]);
        // L shape: a 1x3 column plus a 3x1 foot -> the foot cannot stack with the column
        let l = solid_map(&["#..", "#..", "###"]).solid_rects();
        assert_eq!(l.len(), 2);
    }

    /// The rectangles must cover every solid tile exactly once and nothing else.
    fn assert_exact_cover(m: &TileMap) {
        let rects = m.solid_rects();
        let mut covered: HashSet<(u32, u32)> = HashSet::new();
        for (x, y, w, h) in &rects {
            assert!(*w >= 1 && *h >= 1);
            for yy in *y..*y + *h {
                for xx in *x..*x + *w {
                    assert!(covered.insert((xx, yy)), "tile ({xx},{yy}) covered twice by {rects:?}");
                }
            }
        }
        let expected: HashSet<_> = (0..m.rows())
            .flat_map(|y| (0..m.columns()).map(move |x| (x, y)))
            .filter(|&(x, y)| m.is_solid_id(m.get(x, y).unwrap()))
            .collect();
        assert_eq!(covered, expected, "coverage differs from the solid tiles");
    }

    #[test]
    fn solid_rects_are_an_exact_cover_for_random_maps() {
        let mut state = 0x1234_5678_9abc_def0u64;
        let mut rnd = move || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) as u32
        };
        for density in [10, 40, 70, 95] {
            for _ in 0..30 {
                let (w, h) = (1 + rnd() % 24, 1 + rnd() % 24);
                let mut m = map(w, h);
                for y in 0..h {
                    for x in 0..w {
                        m.set(x, y, if rnd() % 100 < density { 1 } else { 0 }).unwrap();
                    }
                }
                m.set_solid(&[1]).unwrap();
                assert_exact_cover(&m);
            }
        }
    }

    #[test]
    fn solid_rects_use_few_rectangles_for_typical_levels() {
        // a 40x20 room: solid border + a few platforms
        let mut m = map(40, 20);
        m.fill(0).unwrap();
        m.fill_rect(0, 0, 40, 1, 1).unwrap();
        m.fill_rect(0, 19, 40, 1, 1).unwrap();
        m.fill_rect(0, 0, 1, 20, 1).unwrap();
        m.fill_rect(39, 0, 1, 20, 1).unwrap();
        m.fill_rect(10, 12, 8, 1, 1).unwrap();
        m.fill_rect(25, 8, 6, 1, 1).unwrap();
        m.set_solid(&[1]).unwrap();
        assert_exact_cover(&m);
        let solid_tiles = m.to_rows().iter().flatten().filter(|&&t| t == 1).count();
        let rects = m.solid_rects().len();
        assert!(rects <= 8, "{rects} rectangles for {solid_tiles} solid tiles");
    }

    // ---- drawing / culling ----------------------------------------------------------------

    #[test]
    fn visible_range_clips_to_the_map_and_handles_partial_tiles() {
        let m = map(10, 10); // 160x160 px
        assert_eq!(m.visible_range(Vec2::new(0.0, 0.0), Vec2::new(159.0, 159.0)), Some((0, 0, 9, 9)));
        assert_eq!(m.visible_range(Vec2::new(-500.0, -500.0), Vec2::new(500.0, 500.0)), Some((0, 0, 9, 9)));
        assert_eq!(m.visible_range(Vec2::new(17.0, 33.0), Vec2::new(48.0, 40.0)), Some((1, 2, 3, 2)), "partially covered tiles count");
        assert_eq!(m.visible_range(Vec2::new(200.0, 0.0), Vec2::new(300.0, 100.0)), None, "entirely right of the map");
        assert_eq!(m.visible_range(Vec2::new(-100.0, -100.0), Vec2::new(-1.0, -1.0)), None);
        assert_eq!(m.visible_range(Vec2::new(f32::NAN, 0.0), Vec2::new(1.0, 1.0)), None);
    }

    #[test]
    fn commands_cull_skip_empty_and_carry_position_uv_and_size() {
        let mut m = TileMap::new(tileset(), regions(), 100, 100, Vec2::new(16.0, 16.0), Vec2::new(10.0, 20.0)).unwrap();
        m.fill(0).unwrap();
        m.set(5, 5, 6).unwrap(); // tile 6 = column 2, row 1 of the 4x2 tileset
        m.set(6, 5, EMPTY).unwrap();
        m.z_index = 7;
        m.color = [1.0, 0.5, 0.25, 1.0];
        // view: 3x2 tiles around (5,5)
        let view_min = Vec2::new(10.0 + 5.0 * 16.0 + 1.0, 20.0 + 5.0 * 16.0 + 1.0);
        let cmds = m.commands(view_min, view_min + Vec2::new(40.0, 20.0));
        assert!(cmds.len() < 10, "only the visible tiles are produced, got {}", cmds.len());
        let t = cmds.iter().find(|c| c.uv == [0.5, 0.5, 0.75, 1.0]).expect("tile 6 uv");
        assert_eq!(t.position, Vec2::new(10.0 + 5.0 * 16.0, 20.0 + 5.0 * 16.0));
        assert_eq!((t.size, t.z_index, t.color), (Vec2::new(16.0, 16.0), 7, [1.0, 0.5, 0.25, 1.0]));
        assert!(!cmds.iter().any(|c| c.position == Vec2::new(10.0 + 6.0 * 16.0, 20.0 + 5.0 * 16.0)), "empty tiles are skipped");
    }

    #[test]
    fn a_huge_map_draws_only_what_is_on_screen() {
        let mut m = TileMap::new(tileset(), regions(), 5000, 5000, Vec2::new(16.0, 16.0), Vec2::ZERO).unwrap();
        m.fill(1).unwrap();
        let n = m.commands(Vec2::new(40_000.0, 40_000.0), Vec2::new(40_000.0 + 1280.0, 40_000.0 + 720.0)).len();
        assert!((80 * 45..=82 * 47).contains(&n), "a 1280x720 view of 16px tiles needs ~3600 tiles, got {n}");
        assert!(m.commands(Vec2::new(-9e9, -9e9), Vec2::new(-8e9, -8e9)).is_empty());
    }
}
