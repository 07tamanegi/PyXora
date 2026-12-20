//! Systems: functions that run over components (spec §4.1 `Engine Core / ECS`).

use super::component::{SpriteData, Transform};
use super::world::World;
use crate::renderer::queue::SpriteCommand;

/// Position used for drawing. Moving bodies are drawn between their previous and current physics
/// position (`alpha` = fraction of the next fixed step already elapsed), so 144 FPS rendering stays
/// smooth with 60 Hz physics (spec §6.3 "Interpolation").
fn render_position(world: &World, index: u32, t: &Transform, alpha: f32) -> glam::Vec2 {
    match world.rigidbody_at(index) {
        Some(rb) if rb.moves() => rb.prev_position.lerp(t.position, alpha.clamp(0.0, 1.0)),
        _ => t.position,
    }
}

/// Render commands for every visible sprite, in registration order. The renderer then orders
/// by z-index with a stable sort, so equal z-indices keep this order (spec §7.3).
pub fn sprite_commands(world: &World, alpha: f32) -> Vec<SpriteCommand> {
    world
        .sprites_in_draw_order()
        .filter(|(_, s, _)| s.visible)
        .map(|(i, s, t)| {
            let t = Transform { position: render_position(world, i, t, alpha), ..*t };
            s.command(&t)
        })
        .collect()
}

/// The draw command for a single entity slot (caller guarantees it is alive and has a sprite).
pub fn sprite_command_for(world: &World, index: u32, sprite: &SpriteData, t: &Transform, alpha: f32) -> SpriteCommand {
    let t = Transform { position: render_position(world, index, t, alpha), ..*t };
    sprite.command(&t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{Filter, TextureAsset};
    use crate::ecs::component::Rigidbody;
    use glam::Vec2;

    #[test]
    fn commands_apply_transform_and_skip_hidden_sprites() {
        let tex = TextureAsset::from_rgba(4, 2, vec![255; 32], Filter::Nearest).unwrap();
        let mut w = World::new();
        let data = SpriteData {
            texture: tex.clone(), size: Vec2::new(4.0, 2.0), origin: Vec2::new(0.5, 0.5), color: [1.0, 0.5, 0.25, 0.75],
            region: Some((2.0, 0.0, 2.0, 2.0)), z_index: 3, visible: true, seq: 0,
        };
        let shown = w.spawn(Transform { position: Vec2::new(10.0, 20.0), rotation: 90.0, scale: Vec2::new(2.0, 3.0) });
        w.set_sprite(shown, data.clone()).unwrap();
        let hidden = w.spawn(Transform::default());
        w.set_sprite(hidden, SpriteData { visible: false, ..data }).unwrap();

        let cmds = sprite_commands(&w, 0.0);
        assert_eq!(cmds.len(), 1);
        let c = &cmds[0];
        assert_eq!(c.position, Vec2::new(10.0, 20.0));
        assert_eq!(c.size, Vec2::new(8.0, 6.0)); // size * scale
        assert!((c.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(c.uv, [0.5, 0.0, 1.0, 1.0]);
        assert_eq!((c.z_index, c.color, c.origin), (3, [1.0, 0.5, 0.25, 0.75], Vec2::new(0.5, 0.5)));
        assert_eq!(c.texture.id, tex.id);
    }

    #[test]
    fn moving_bodies_are_drawn_interpolated_and_teleports_do_not_slide() {
        let tex = TextureAsset::from_rgba(2, 2, vec![255; 16], Filter::Nearest).unwrap();
        let data = SpriteData {
            texture: tex, size: Vec2::ONE, origin: Vec2::ZERO, color: [1.0; 4], region: None,
            z_index: 0, visible: true, seq: 0,
        };
        let mut w = World::new();
        let body = w.spawn(Transform::default());
        w.set_sprite(body, data.clone()).unwrap();
        w.set_rigidbody(body, Rigidbody::default()).unwrap();
        let still = w.spawn(Transform { position: Vec2::new(100.0, 0.0), ..Default::default() });
        w.set_sprite(still, data).unwrap();

        // pretend a physics step moved the body from x=0 to x=10
        w.rigidbody_mut(body).unwrap().unwrap().prev_position = Vec2::ZERO;
        w.transform_mut(body).unwrap().position = Vec2::new(10.0, 0.0);
        let xs = |w: &World, alpha| sprite_commands(w, alpha).iter().map(|c| c.position.x).collect::<Vec<_>>();
        assert_eq!(xs(&w, 0.0), vec![0.0, 100.0]);
        assert_eq!(xs(&w, 0.5), vec![5.0, 100.0], "only the moving body is interpolated");
        assert_eq!(xs(&w, 1.0), vec![10.0, 100.0]);
        assert_eq!(xs(&w, 7.0), vec![10.0, 100.0], "alpha is clamped");

        w.set_position(body, Vec2::new(500.0, 0.0)).unwrap(); // teleport
        assert_eq!(xs(&w, 0.5)[0], 500.0, "no sliding from the old position");
    }
}
