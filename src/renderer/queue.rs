//! Per-frame render command queue and GPU destroy queue.
//!
//! Python callbacks run on the main thread and only *record* commands here;
//! all OpenGL calls happen later in `Renderer::render` (spec §26.1).

use std::sync::{Arc, Mutex};

use glam::Vec2;

use crate::assets::TextureAsset;

#[derive(Clone)]
pub struct SpriteCommand {
    pub texture: Arc<TextureAsset>,
    pub position: Vec2,
    pub size: Vec2,
    pub origin: Vec2,
    pub rotation: f32, // radians
    pub color: [f32; 4],
    /// Texture sub-rectangle (u0, v0, u1, v1); (0,0,1,1) = whole texture.
    pub uv: [f32; 4],
    pub z_index: i32,
}

#[derive(Default)]
struct State {
    drawing: bool,
    commands: Vec<SpriteCommand>,
    /// Screen-space commands (UI, HUD): drawn after the world, unaffected by the camera.
    ui_commands: Vec<SpriteCommand>,
    destroy: Vec<u64>,
}

static STATE: Mutex<State> = Mutex::new(State {
    drawing: false,
    commands: Vec::new(),
    ui_commands: Vec::new(),
    destroy: Vec::new(),
});

/// Everything recorded during one `on_draw`.
#[derive(Default)]
pub struct FrameCommands {
    pub world: Vec<SpriteCommand>,
    pub ui: Vec<SpriteCommand>,
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn begin_frame() {
    let mut s = lock();
    s.commands.clear();
    s.ui_commands.clear();
    s.drawing = true;
}

pub fn end_frame() -> FrameCommands {
    let mut s = lock();
    s.drawing = false;
    FrameCommands { world: std::mem::take(&mut s.commands), ui: std::mem::take(&mut s.ui_commands) }
}

pub fn is_drawing() -> bool {
    lock().drawing
}

/// Returns `false` (and records nothing) if called outside the draw callback.
pub fn push_sprite(cmd: SpriteCommand) -> bool {
    let mut s = lock();
    if !s.drawing {
        return false;
    }
    s.commands.push(cmd);
    true
}

/// Bulk variant: one lock for many commands. Returns `false` outside the draw callback.
pub fn push_sprites(cmds: impl IntoIterator<Item = SpriteCommand>) -> bool {
    let mut s = lock();
    if !s.drawing {
        return false;
    }
    s.commands.extend(cmds);
    true
}

/// Screen-space variant: positions are window pixels (top-left origin), the camera is ignored, and
/// the sprites are drawn after (on top of) all world sprites. Returns `false` outside `on_draw`.
pub fn push_ui_sprites(cmds: impl IntoIterator<Item = SpriteCommand>) -> bool {
    let mut s = lock();
    if !s.drawing {
        return false;
    }
    s.ui_commands.extend(cmds);
    true
}

pub fn request_texture_destroy(id: u64) {
    lock().destroy.push(id);
}

pub fn take_destroy_requests() -> Vec<u64> {
    std::mem::take(&mut lock().destroy)
}
