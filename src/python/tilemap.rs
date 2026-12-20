use glam::Vec2;
use pyo3::exceptions::{PyIndexError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;

use super::animation::PySpriteSheet;
use super::ecs::PyEntity;
use crate::core::game::active_render_state;
use crate::ecs::component::{BoxCollider, Collider, Transform};
use crate::renderer::{queue, view_bounds};
use crate::tilemap::TileMap;

fn value_err(msg: String) -> PyErr {
    PyValueError::new_err(msg)
}

fn cell(x: i64, y: i64) -> PyResult<(u32, u32)> {
    if x < 0 || y < 0 || x > u32::MAX as i64 || y > u32::MAX as i64 {
        return Err(PyIndexError::new_err(format!("tile ({x}, {y}) is outside the map")));
    }
    Ok((x as u32, y as u32))
}

fn parse_color(c: Option<Vec<f32>>) -> PyResult<[f32; 4]> {
    match c.as_deref() {
        None => Ok([1.0; 4]),
        Some([r, g, b]) => Ok([*r, *g, *b, 1.0]),
        Some([r, g, b, a]) => Ok([*r, *g, *b, *a]),
        Some(_) => Err(PyValueError::new_err("color must have 3 or 4 components")),
    }
}

/// A grid of tiles from a `SpriteSheet`. Tile ids are the sheet's frame numbers (row by row);
/// `-1` is empty. `draw()` submits only the tiles inside the camera view.
#[pyclass(name = "TileMap", module = "pyxora._native")]
pub struct PyTileMap {
    inner: TileMap,
    last_drawn: usize,
}

fn build(
    sheet: &PySpriteSheet,
    columns: u32,
    rows: u32,
    tile_size: Option<(f32, f32)>,
    position: (f32, f32),
    z_index: i32,
    color: Option<Vec<f32>>,
) -> PyResult<PyTileMap> {
    let ts = tile_size.unwrap_or_else(|| sheet.frame_size_px());
    let mut inner = TileMap::new(
        sheet.texture_asset(),
        sheet.all_regions(),
        columns,
        rows,
        Vec2::new(ts.0, ts.1),
        Vec2::new(position.0, position.1),
    )
    .map_err(value_err)?;
    inner.z_index = z_index;
    inner.color = parse_color(color)?;
    Ok(PyTileMap { inner, last_drawn: 0 })
}

#[pymethods]
impl PyTileMap {
    /// An empty map of `columns` x `rows` tiles. `tile_size` defaults to the sheet's frame size;
    /// a different size scales the tiles. Use nearest filtering on the tileset texture to avoid
    /// bleeding between neighbouring tiles.
    #[new]
    #[pyo3(signature = (sheet, columns, rows, tile_size=None, position=(0.0, 0.0), z_index=0, color=None))]
    fn new(
        sheet: PyRef<'_, PySpriteSheet>,
        columns: u32,
        rows: u32,
        tile_size: Option<(f32, f32)>,
        position: (f32, f32),
        z_index: i32,
        color: Option<Vec<f32>>,
    ) -> PyResult<Self> {
        build(&sheet, columns, rows, tile_size, position, z_index, color)
    }

    /// Build a map from rows of tile ids (`-1` = empty).
    #[staticmethod]
    #[pyo3(signature = (sheet, rows, tile_size=None, position=(0.0, 0.0), z_index=0, color=None))]
    fn from_rows(
        sheet: PyRef<'_, PySpriteSheet>,
        rows: Vec<Vec<i32>>,
        tile_size: Option<(f32, f32)>,
        position: (f32, f32),
        z_index: i32,
        color: Option<Vec<f32>>,
    ) -> PyResult<Self> {
        let w = rows.first().map_or(0, Vec::len) as u32;
        let mut map = build(&sheet, w.max(1), (rows.len() as u32).max(1), tile_size, position, z_index, color)?;
        map.inner.load_rows(&rows).map_err(value_err)?;
        Ok(map)
    }

    /// Build a map from CSV text: one row per line, comma separated ids; an empty cell is empty.
    #[staticmethod]
    #[pyo3(signature = (sheet, text, tile_size=None, position=(0.0, 0.0), z_index=0, color=None))]
    fn from_csv(
        sheet: PyRef<'_, PySpriteSheet>,
        text: &str,
        tile_size: Option<(f32, f32)>,
        position: (f32, f32),
        z_index: i32,
        color: Option<Vec<f32>>,
    ) -> PyResult<Self> {
        let mut rows: Vec<Vec<i32>> = Vec::new();
        for (n, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let row = line
                .split(',')
                .enumerate()
                .map(|(c, cell)| {
                    let cell = cell.trim();
                    if cell.is_empty() {
                        Ok(-1)
                    } else {
                        cell.parse::<i32>().map_err(|_| value_err(format!("line {}, column {}: {cell:?} is not an integer", n + 1, c + 1)))
                    }
                })
                .collect::<PyResult<Vec<i32>>>()?;
            rows.push(row);
        }
        Self::from_rows(sheet, rows, tile_size, position, z_index, color)
    }

    #[getter]
    fn columns(&self) -> u32 { self.inner.columns() }
    #[getter]
    fn rows(&self) -> u32 { self.inner.rows() }
    /// Size of the whole map in world pixels.
    #[getter]
    fn size(&self) -> (f32, f32) { let s = self.inner.size(); (s.x, s.y) }
    #[getter]
    fn tile_size(&self) -> (f32, f32) { (self.inner.tile_size.x, self.inner.tile_size.y) }

    #[getter]
    fn position(&self) -> (f32, f32) { (self.inner.position.x, self.inner.position.y) }
    #[setter]
    fn set_position(&mut self, p: (f32, f32)) { self.inner.position = Vec2::new(p.0, p.1); }
    #[getter]
    fn z_index(&self) -> i32 { self.inner.z_index }
    #[setter]
    fn set_z_index(&mut self, z: i32) { self.inner.z_index = z; }
    #[getter]
    fn color(&self) -> (f32, f32, f32, f32) { let c = self.inner.color; (c[0], c[1], c[2], c[3]) }
    #[setter]
    fn set_color(&mut self, c: Vec<f32>) -> PyResult<()> { self.inner.color = parse_color(Some(c))?; Ok(()) }

    /// How many tiles the last `draw()` submitted (visible, non-empty tiles).
    #[getter]
    fn last_drawn(&self) -> usize { self.last_drawn }

    fn get(&self, x: i64, y: i64) -> PyResult<i32> {
        let (x, y) = cell(x, y)?;
        self.inner.get(x, y).ok_or_else(|| PyIndexError::new_err(format!("tile ({x}, {y}) is outside the {}x{} map", self.inner.columns(), self.inner.rows())))
    }
    fn set(&mut self, x: i64, y: i64, tile: i32) -> PyResult<()> {
        let (x, y) = cell(x, y)?;
        self.inner.set(x, y, tile).map_err(|m| if m.contains("outside") { PyIndexError::new_err(m) } else { value_err(m) })
    }
    fn __getitem__(&self, key: (i64, i64)) -> PyResult<i32> { self.get(key.0, key.1) }
    fn __setitem__(&mut self, key: (i64, i64), tile: i32) -> PyResult<()> { self.set(key.0, key.1, tile) }

    fn fill(&mut self, tile: i32) -> PyResult<()> { self.inner.fill(tile).map_err(value_err) }

    /// Fill a rectangle of tiles; the part outside the map is ignored.
    fn fill_rect(&mut self, x: i32, y: i32, width: u32, height: u32, tile: i32) -> PyResult<()> {
        self.inner.fill_rect(x, y, width, height, tile).map_err(value_err)
    }

    /// Set many tiles `[(x, y, tile), ...]`; nothing changes if any entry is invalid.
    fn set_many(&mut self, cells: Vec<(i64, i64, i32)>) -> PyResult<()> {
        let mut list = Vec::with_capacity(cells.len());
        for (x, y, t) in cells {
            let (x, y) = cell(x, y)?;
            list.push((x, y, t));
        }
        self.inner.set_many(&list).map_err(|m| if m.contains("outside") { PyIndexError::new_err(m) } else { value_err(m) })
    }

    /// The tile ids as a list of rows.
    fn to_rows(&self) -> Vec<Vec<i32>> { self.inner.to_rows() }

    /// Tile `(x, y)` under a world position (negative or too large when outside the map).
    fn world_to_tile(&self, x: f32, y: f32) -> (i32, i32) { self.inner.world_to_tile(Vec2::new(x, y)) }
    /// World position of a tile's top-left corner.
    fn tile_to_world(&self, x: i32, y: i32) -> (f32, f32) { let p = self.inner.tile_to_world(x, y); (p.x, p.y) }
    /// Tile id under a world position, or `None` outside the map.
    fn tile_at(&self, x: f32, y: f32) -> Option<i32> { self.inner.tile_at_world(Vec2::new(x, y)) }

    /// Tile ids that count as solid (for `is_solid_at` and `build_colliders`).
    #[getter]
    fn solid(&self) -> Vec<i32> { self.inner.solid_ids() }
    #[setter]
    fn set_solid(&mut self, ids: Vec<i32>) -> PyResult<()> { self.inner.set_solid(&ids).map_err(value_err) }
    fn is_solid_at(&self, x: f32, y: f32) -> bool { self.inner.is_solid_at_world(Vec2::new(x, y)) }

    /// Create static box colliders covering the solid tiles, merged into as few rectangles as
    /// possible, and return their entities. Re-run it after changing the map (destroy the old
    /// ones first). They are ordinary entities: use them with `px.Rigidbody` bodies.
    fn build_colliders(&self) -> PyResult<Vec<PyEntity>> {
        let ts = self.inner.tile_size;
        let mut world = crate::ecs::world();
        Ok(self
            .inner
            .solid_rects()
            .into_iter()
            .map(|(x, y, w, h)| {
                let id = world.spawn(Transform { position: self.inner.tile_to_world(x as i32, y as i32), ..Default::default() });
                let size = Vec2::new(w as f32, h as f32) * ts;
                world
                    .set_collider(id, Collider::Box(BoxCollider { size, offset: Vec2::ZERO, origin: Vec2::ZERO, trigger: false }))
                    .expect("fresh entity is alive");
                PyEntity::from_id(id)
            })
            .collect())
    }

    /// Submit the visible tiles (only valid inside `on_draw`).
    fn draw(&mut self) -> PyResult<()> {
        let not_drawing = || PyRuntimeError::new_err("TileMap.draw() can only be called inside an on_draw callback");
        if !queue::is_drawing() {
            return Err(not_drawing());
        }
        let state = active_render_state().ok_or_else(not_drawing)?;
        let (min, max) = view_bounds(&state.camera, state.window_size);
        let cmds = self.inner.commands(min, max);
        self.last_drawn = cmds.len();
        queue::push_sprites(cmds);
        Ok(())
    }

    fn __repr__(&self) -> String {
        format!("TileMap({}x{} tiles, tile_size={:?})", self.inner.columns(), self.inner.rows(), self.tile_size())
    }
}
