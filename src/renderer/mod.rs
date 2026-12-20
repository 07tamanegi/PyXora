//! 2D renderer. Backend-agnostic culling, ordering and batching on top of a
//! `GraphicsBackend` (spec §7.1). Only an OpenGL backend exists today.

pub mod camera;
pub mod opengl;
pub mod queue;

use glam::{Mat4, Vec2};

use crate::assets::TextureAsset;
use camera::Camera;
use queue::SpriteCommand;

/// Per-sprite instance data (16 floats, 64 bytes):
/// `[x, y, w, h, origin_x, origin_y, sin, cos, u0, v0, u1, v1, r, g, b, a]`.
pub type Instance = [f32; 16];

pub trait GraphicsBackend {
    fn begin_frame(&mut self, viewport: (u32, u32), clear_color: [f32; 4], view_proj: Mat4);
    /// Switch the view-projection used by the following draw calls (world <-> screen space).
    fn set_view_proj(&mut self, view_proj: Mat4);
    fn has_texture(&self, id: u64) -> bool;
    fn create_texture(&mut self, asset: &TextureAsset) -> Result<(), String>;
    fn delete_texture(&mut self, id: u64);
    /// Upload every instance of the frame in one go (called once per frame).
    fn upload_instances(&mut self, instances: &[Instance]);
    /// Draw `count` quads of one texture, starting at `first` in the uploaded
    /// instances, with a single instanced call.
    fn draw_instances(&mut self, texture_id: u64, first: usize, count: usize);
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderStats {
    pub draw_calls: u32,
    pub sprites_submitted: u32,
    pub sprites_drawn: u32,
    pub sprites_culled: u32,
}

pub struct Renderer {
    backend: Box<dyn GraphicsBackend>,
    instances: Vec<Instance>,
    /// (texture id, first instance, count, screen_space) in draw order.
    batches: Vec<(u64, usize, usize, bool)>,
}

fn instance(c: &SpriteCommand) -> Instance {
    let (sin, cos) = c.rotation.sin_cos();
    [
        c.position.x, c.position.y, c.size.x, c.size.y, c.origin.x, c.origin.y, sin, cos,
        c.uv[0], c.uv[1], c.uv[2], c.uv[3], c.color[0], c.color[1], c.color[2], c.color[3],
    ]
}

/// World-space axis-aligned bounds of a sprite (exact for its rotated quad).
fn sprite_bounds(c: &SpriteCommand) -> (Vec2, Vec2) {
    let (sin, cos) = c.rotation.sin_cos();
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for (lx, ly) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
        let x = (lx - c.origin.x) * c.size.x;
        let y = (ly - c.origin.y) * c.size.y;
        let p = c.position + Vec2::new(x * cos - y * sin, x * sin + y * cos);
        min = min.min(p);
        max = max.max(p);
    }
    (min, max)
}

/// World-space AABB of everything the camera can see (conservative when rotated).
pub fn view_bounds(camera: &Camera, size: Vec2) -> (Vec2, Vec2) {
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for s in [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)] {
        let w = camera.screen_to_world(s, size);
        min = min.min(w);
        max = max.max(w);
    }
    (min, max)
}

impl Renderer {
    pub fn new(backend: Box<dyn GraphicsBackend>) -> Self {
        Self { backend, instances: Vec::with_capacity(4096), batches: Vec::new() }
    }

    /// Free GPU textures whose CPU assets were dropped.
    pub fn process_destroy_queue(&mut self) {
        for id in queue::take_destroy_requests() {
            self.backend.delete_texture(id);
        }
    }

    /// `ui` commands are in window pixels and are drawn after all world commands, ignoring the camera.
    pub fn render(
        &mut self,
        mut commands: Vec<SpriteCommand>,
        mut ui: Vec<SpriteCommand>,
        camera: &Camera,
        logical_size: Vec2,
        viewport: (u32, u32),
        clear_color: [f32; 4],
    ) -> Result<RenderStats, String> {
        self.process_destroy_queue();
        let mut stats = RenderStats { sprites_submitted: (commands.len() + ui.len()) as u32, ..Default::default() };
        self.backend.begin_frame(viewport, clear_color, camera.view_projection(logical_size));

        // Visibility culling first, so we only sort and upload what can be seen.
        let (vmin, vmax) = view_bounds(camera, logical_size);
        commands.retain(|c| {
            let (min, max) = sprite_bounds(c);
            !(max.x < vmin.x || min.x > vmax.x || max.y < vmin.y || min.y > vmax.y)
        });
        // UI sprites are never culled by the camera (they live in screen space).
        stats.sprites_drawn = (commands.len() + ui.len()) as u32;
        stats.sprites_culled = stats.sprites_submitted - stats.sprites_drawn;

        // Z-index ascending; the sort is stable so submission order is kept (spec §7.3).
        commands.sort_by_key(|c| c.z_index);
        ui.sort_by_key(|c| c.z_index);

        // Build one instance array for the whole frame plus a list of batches. Only
        // *consecutive* sprites sharing a texture are merged, so order never changes.
        self.instances.clear();
        self.batches.clear();
        for (screen, list) in [(false, &commands), (true, &ui)] {
            for c in list {
                match self.batches.last_mut() {
                    // A batch never spans the world/UI boundary: they use different projections.
                    Some((id, _, count, scr)) if *id == c.texture.id && *scr == screen => *count += 1,
                    _ => {
                        if !self.backend.has_texture(c.texture.id) {
                            self.backend.create_texture(&c.texture)?;
                        }
                        self.batches.push((c.texture.id, self.instances.len(), 1, screen));
                    }
                }
                self.instances.push(instance(c));
            }
        }
        self.backend.upload_instances(&self.instances);
        let screen_vp = Camera::default().view_projection(logical_size);
        let mut in_screen_space = false;
        for &(id, first, count, screen) in &self.batches {
            if screen != in_screen_space {
                in_screen_space = screen;
                self.backend.set_view_proj(if screen { screen_vp } else { camera.view_projection(logical_size) });
            }
            self.backend.draw_instances(id, first, count);
        }
        stats.draw_calls = self.batches.len() as u32;
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{Filter, TextureAsset};
    use std::{cell::RefCell, rc::Rc, sync::Arc};

    #[derive(Default)]
    struct Mock {
        textures: Vec<u64>,
        calls: Vec<(u64, usize)>,
        instances: Vec<Instance>,
        /// Index in `calls` at which the projection was switched.
        projection_switches: Vec<usize>,
    }
    struct Shared(Rc<RefCell<Mock>>);
    impl GraphicsBackend for Shared {
        fn begin_frame(&mut self, _: (u32, u32), _: [f32; 4], _: Mat4) {}
        fn set_view_proj(&mut self, _: Mat4) {
            let mut m = self.0.borrow_mut();
            let at = m.calls.len();
            m.projection_switches.push(at);
        }
        fn has_texture(&self, id: u64) -> bool { self.0.borrow().textures.contains(&id) }
        fn create_texture(&mut self, a: &TextureAsset) -> Result<(), String> { self.0.borrow_mut().textures.push(a.id); Ok(()) }
        fn delete_texture(&mut self, id: u64) { self.0.borrow_mut().textures.retain(|t| *t != id) }
        fn upload_instances(&mut self, v: &[Instance]) {
            let mut m = self.0.borrow_mut();
            assert!(m.instances.is_empty(), "instances must be uploaded once per frame");
            m.instances.extend_from_slice(v);
        }
        fn draw_instances(&mut self, id: u64, first: usize, count: usize) {
            let mut m = self.0.borrow_mut();
            assert!(first + count <= m.instances.len(), "batch outside the uploaded range");
            m.calls.push((id, count));
        }
    }

    fn tex() -> Arc<TextureAsset> {
        TextureAsset::from_rgba(1, 1, vec![255; 4], Filter::Nearest).unwrap()
    }

    fn cmd_at(t: &Arc<TextureAsset>, pos: Vec2, z: i32) -> SpriteCommand {
        SpriteCommand {
            texture: t.clone(), position: pos, size: Vec2::splat(10.0), origin: Vec2::ZERO,
            rotation: 0.0, color: [1.0; 4], uv: [0.0, 0.0, 1.0, 1.0], z_index: z,
        }
    }
    fn cmd(t: &Arc<TextureAsset>, z: i32) -> SpriteCommand { cmd_at(t, Vec2::new(50.0, 50.0), z) }

    fn run_with(cmds: Vec<SpriteCommand>, camera: &Camera) -> (Vec<(u64, usize)>, Vec<Instance>, RenderStats) {
        let m = Rc::new(RefCell::new(Mock::default()));
        let mut r = Renderer::new(Box::new(Shared(m.clone())));
        let st = r.render(cmds, Vec::new(), camera, Vec2::new(100.0, 100.0), (100, 100), [0.0; 4]).unwrap();
        let b = m.borrow();
        (b.calls.clone(), b.instances.clone(), st)
    }
    fn run(cmds: Vec<SpriteCommand>) -> Vec<(u64, usize)> { run_with(cmds, &Camera::default()).0 }

    #[test]
    fn same_texture_is_one_instanced_call() {
        let a = tex();
        let (calls, _, st) = run_with(vec![cmd(&a, 0), cmd(&a, 0), cmd(&a, 0)], &Camera::default());
        assert_eq!(calls, vec![(a.id, 3)]);
        assert_eq!((st.draw_calls, st.sprites_drawn, st.sprites_culled), (1, 3, 0));
    }

    #[test]
    fn batching_never_reorders_across_textures() {
        let (a, b) = (tex(), tex());
        assert_eq!(run(vec![cmd(&a, 0), cmd(&b, 0), cmd(&a, 0)]), vec![(a.id, 1), (b.id, 1), (a.id, 1)]);
    }

    #[test]
    fn z_index_orders_and_ties_keep_submission_order() {
        let (a, b) = (tex(), tex());
        // sorted: b(z1), a(z1), a(z5) -> b alone, then the two `a` instances merge.
        assert_eq!(run(vec![cmd(&a, 5), cmd(&b, 1), cmd(&a, 1)]), vec![(b.id, 1), (a.id, 2)]);
    }

    #[test]
    fn offscreen_sprites_are_culled() {
        let a = tex();
        let cmds = vec![
            cmd_at(&a, Vec2::new(50.0, 50.0), 0),     // visible
            cmd_at(&a, Vec2::new(-11.0, 10.0), 0),    // just left of view (width 10)
            cmd_at(&a, Vec2::new(101.0, 10.0), 0),    // just right
            cmd_at(&a, Vec2::new(10.0, -11.0), 0),    // above
            cmd_at(&a, Vec2::new(10.0, 101.0), 0),    // below
            cmd_at(&a, Vec2::new(-9.0, 10.0), 0),     // partially visible: kept
        ];
        let (calls, _, st) = run_with(cmds, &Camera::default());
        assert_eq!(calls, vec![(a.id, 2)]);
        assert_eq!((st.sprites_submitted, st.sprites_drawn, st.sprites_culled), (6, 2, 4));
    }

    #[test]
    fn fully_culled_frame_makes_no_draw_calls() {
        let a = tex();
        let (calls, _, st) = run_with(vec![cmd_at(&a, Vec2::new(5000.0, 5000.0), 0)], &Camera::default());
        assert!(calls.is_empty());
        assert_eq!(st.draw_calls, 0);
    }

    #[test]
    fn culling_follows_camera_position_and_zoom() {
        let a = tex();
        let s = cmd_at(&a, Vec2::new(500.0, 500.0), 0);
        assert_eq!(run_with(vec![s.clone()], &Camera::default()).2.sprites_drawn, 0);
        let cam = Camera { position: Some(Vec2::new(500.0, 500.0)), zoom: 1.0, rotation: 0.0 };
        assert_eq!(run_with(vec![s.clone()], &cam).2.sprites_drawn, 1);
        // zoomed out 10x: the view spans 1000x1000 world units around (500,500) -> still visible
        let far = cmd_at(&a, Vec2::new(900.0, 500.0), 0);
        let wide = Camera { position: Some(Vec2::new(500.0, 500.0)), zoom: 0.1, rotation: 0.0 };
        assert_eq!(run_with(vec![far.clone()], &wide).2.sprites_drawn, 1);
        let tight = Camera { position: Some(Vec2::new(500.0, 500.0)), zoom: 4.0, rotation: 0.0 };
        assert_eq!(run_with(vec![far], &tight).2.sprites_drawn, 0);
    }

    #[test]
    fn rotation_is_included_in_bounds() {
        let a = tex();
        // 40x4 bar anchored at (5,-30): unrotated it lies entirely above the view...
        let mut c = cmd_at(&a, Vec2::new(5.0, -30.0), 0);
        c.size = Vec2::new(40.0, 4.0);
        assert_eq!(run_with(vec![c.clone()], &Camera::default()).2.sprites_drawn, 0);
        // ...but rotated 90 degrees about its origin it hangs down into the view.
        c.rotation = std::f32::consts::FRAC_PI_2;
        assert_eq!(run_with(vec![c], &Camera::default()).2.sprites_drawn, 1);
    }

    #[test]
    fn instance_layout() {
        let a = tex();
        let mut c = cmd_at(&a, Vec2::new(10.0, 20.0), 0);
        c.size = Vec2::new(30.0, 40.0);
        c.origin = Vec2::new(0.5, 0.25);
        c.uv = [0.1, 0.2, 0.3, 0.4];
        c.color = [0.5, 0.6, 0.7, 0.8];
        c.rotation = std::f32::consts::FRAC_PI_2;
        let (_, inst, _) = run_with(vec![c], &Camera::default());
        let i = inst[0];
        assert_eq!(&i[0..6], &[10.0, 20.0, 30.0, 40.0, 0.5, 0.25]);
        assert!((i[6] - 1.0).abs() < 1e-6 && i[7].abs() < 1e-6); // sin, cos of 90deg
        assert_eq!(&i[8..16], &[0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8]);
    }

    #[test]
    fn large_frames_are_one_upload_and_one_batch() {
        let a = tex();
        let cmds: Vec<_> = (0..50_000).map(|_| cmd(&a, 0)).collect();
        assert_eq!(run(cmds), vec![(a.id, 50_000)]);
    }

    #[test]
    fn batches_index_into_the_single_upload() {
        let (a, b) = (tex(), tex());
        // draw order is a, a, b, a -> batches (a,0,2) (b,2,1) (a,3,1); mock asserts ranges are in bounds.
        let (calls, inst, _) = run_with(
            vec![cmd_at(&a, Vec2::new(1.0, 1.0), 0), cmd_at(&a, Vec2::new(2.0, 1.0), 0),
                 cmd_at(&b, Vec2::new(3.0, 1.0), 0), cmd_at(&a, Vec2::new(4.0, 1.0), 0)],
            &Camera::default(),
        );
        assert_eq!(calls, vec![(a.id, 2), (b.id, 1), (a.id, 1)]);
        assert_eq!(inst.iter().map(|i| i[0]).collect::<Vec<_>>(), vec![1.0, 2.0, 3.0, 4.0]);
    }

    // ---- screen-space (UI) pass --------------------------------------------------------------

    fn run_ui(world: Vec<SpriteCommand>, ui: Vec<SpriteCommand>, camera: &Camera) -> (Vec<(u64, usize)>, Vec<usize>, RenderStats) {
        let m = Rc::new(RefCell::new(Mock::default()));
        let mut r = Renderer::new(Box::new(Shared(m.clone())));
        let st = r.render(world, ui, camera, Vec2::new(100.0, 100.0), (100, 100), [0.0; 4]).unwrap();
        let b = m.borrow();
        (b.calls.clone(), b.projection_switches.clone(), st)
    }

    #[test]
    fn ui_is_drawn_after_the_world_whatever_the_z_index() {
        let (a, b) = (tex(), tex());
        // the UI sprite has a *lower* z than the world sprite but must still come last
        let (calls, switches, _) = run_ui(vec![cmd(&a, 100)], vec![cmd(&b, -100)], &Camera::default());
        assert_eq!(calls, vec![(a.id, 1), (b.id, 1)]);
        assert_eq!(switches, vec![1], "the projection switches to screen space once, before the UI batch");
    }

    #[test]
    fn world_and_ui_never_share_a_batch_even_with_one_texture() {
        let a = tex();
        let (calls, switches, _) = run_ui(vec![cmd(&a, 0), cmd(&a, 0)], vec![cmd(&a, 0)], &Camera::default());
        assert_eq!(calls, vec![(a.id, 2), (a.id, 1)]);
        assert_eq!(switches.len(), 1);
    }

    #[test]
    fn no_projection_switch_without_ui_and_ui_is_not_culled_by_the_camera() {
        let a = tex();
        let (_, switches, _) = run_ui(vec![cmd(&a, 0)], vec![], &Camera::default());
        assert!(switches.is_empty());
        // camera far away: the world sprite is culled, the UI sprite (screen coordinates) is not
        let far = Camera { position: Some(Vec2::new(9000.0, 9000.0)), zoom: 1.0, rotation: 0.0 };
        let (calls, _, st) = run_ui(vec![cmd(&a, 0)], vec![cmd(&a, 0)], &far);
        assert_eq!(calls, vec![(a.id, 1)]);
        assert_eq!((st.sprites_submitted, st.sprites_drawn, st.sprites_culled), (2, 1, 1));
    }

    #[test]
    fn ui_commands_keep_z_order_among_themselves() {
        let (a, b) = (tex(), tex());
        let (calls, _, _) = run_ui(vec![], vec![cmd(&a, 5), cmd(&b, 1), cmd(&a, 1)], &Camera::default());
        assert_eq!(calls, vec![(b.id, 1), (a.id, 2)]);
    }
}
