use glam::{Mat4, Vec2, Vec3};

/// 2D camera. Coordinates are pixels, origin top-left, Y down (spec §8).
///
/// `position` is the world point shown at the centre of the screen. When it is
/// `None` the camera is centred on the window, i.e. the identity view.
#[derive(Debug, Clone)]
pub struct Camera {
    pub position: Option<Vec2>,
    pub zoom: f32,
    /// Degrees, clockwise on screen.
    pub rotation: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { position: None, zoom: 1.0, rotation: 0.0 }
    }
}

impl Camera {
    /// World -> clip space for a window of `size` logical pixels.
    pub fn view_projection(&self, size: Vec2) -> Mat4 {
        let center = self.position.unwrap_or(size * 0.5);
        let view = Mat4::from_translation(Vec3::new(size.x * 0.5, size.y * 0.5, 0.0))
            * Mat4::from_rotation_z(self.rotation.to_radians())
            * Mat4::from_scale(Vec3::new(self.zoom, self.zoom, 1.0))
            * Mat4::from_translation(Vec3::new(-center.x, -center.y, 0.0));
        Mat4::orthographic_rh_gl(0.0, size.x, size.y, 0.0, -1.0, 1.0) * view
    }

    pub fn world_to_screen(&self, world: Vec2, size: Vec2) -> Vec2 {
        let c = self.view_projection(size) * glam::Vec4::new(world.x, world.y, 0.0, 1.0);
        Vec2::new((c.x + 1.0) * 0.5 * size.x, (1.0 - c.y) * 0.5 * size.y)
    }

    pub fn screen_to_world(&self, screen: Vec2, size: Vec2) -> Vec2 {
        let inv = (self.view_projection(size)).inverse();
        let ndc = Vec2::new(screen.x / size.x * 2.0 - 1.0, 1.0 - screen.y / size.y * 2.0);
        let p = inv * glam::Vec4::new(ndc.x, ndc.y, 0.0, 1.0);
        Vec2::new(p.x, p.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_camera_is_identity_pixel_mapping() {
        let cam = Camera::default();
        let size = Vec2::new(800.0, 600.0);
        let m = cam.view_projection(size);
        // top-left pixel -> NDC (-1, +1); bottom-right -> (+1, -1)
        let tl = m * glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
        let br = m * glam::Vec4::new(800.0, 600.0, 0.0, 1.0);
        assert!((tl.x + 1.0).abs() < 1e-5 && (tl.y - 1.0).abs() < 1e-5);
        assert!((br.x - 1.0).abs() < 1e-5 && (br.y + 1.0).abs() < 1e-5);
    }

    #[test]
    fn world_to_screen_inverts_screen_to_world() {
        let cam = Camera { position: Some(Vec2::new(30.0, -20.0)), zoom: 1.5, rotation: 33.0 };
        let size = Vec2::new(800.0, 600.0);
        for p in [Vec2::new(0.0, 0.0), Vec2::new(123.0, 456.0), Vec2::new(799.0, 1.0)] {
            let back = cam.world_to_screen(cam.screen_to_world(p, size), size);
            assert!((back - p).length() < 1e-2, "{p} -> {back}");
        }
    }

    #[test]
    fn zoom_and_position() {
        let cam = Camera { position: Some(Vec2::new(100.0, 100.0)), zoom: 2.0, rotation: 0.0 };
        let size = Vec2::new(800.0, 600.0);
        let w = cam.screen_to_world(Vec2::new(400.0, 300.0), size);
        assert!((w - Vec2::new(100.0, 100.0)).length() < 1e-3);
        let w = cam.screen_to_world(Vec2::new(0.0, 0.0), size);
        assert!((w - Vec2::new(-100.0, -50.0)).length() < 1e-3);
    }
}
