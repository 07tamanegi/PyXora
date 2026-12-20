//! Engine-side game loop. Owns the winit event loop (spec §6.1).
//!
//! Independent of PyO3: Python integration goes through `GameHandler`
//! (spec §4.2 principle 1).
//!
//! Per-frame order (spec §6.3): OS events -> input update -> event delivery -> fixed
//! updates -> update -> draw -> render -> swap.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glam::Vec2;
use thiserror::Error;
use winit::{
    dpi::LogicalSize,
    event::{ElementState, Event as WinitEvent, MouseScrollDelta, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    keyboard::PhysicalKey,
    window::WindowBuilder,
};

use super::time::FixedClock;
use crate::input::{self, events::{Event, EventKind, MAX_PER_FRAME}, gamepad::GamepadHub, keys, state::Phase};
use crate::platform::context::GlWindow;
use crate::renderer::{camera::Camera, opengl::OpenGlBackend, queue, Renderer};

/// Per-frame measurements of the most recent frame (spec §30.3).
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameStats {
    pub draw_calls: u32,
    pub sprites_submitted: u32,
    pub sprites_drawn: u32,
    pub sprites_culled: u32,
    /// Time spent in callbacks + render submission, excluding the buffer-swap wait.
    pub cpu_ms: f64,
    /// Wall-clock time since the previous frame.
    pub frame_ms: f64,
    /// Fixed-step interpolation factor used to draw the frame (0..1).
    pub alpha: f32,
}

/// State shared between the Python API (camera, clear colour, stats) and the renderer.
#[derive(Debug, Clone)]
pub struct RenderState {
    pub camera: Camera,
    pub clear_color: [f32; 4],
    pub stats: FrameStats,
    /// Logical window size, kept current by the loop (used for screen<->world conversion).
    pub window_size: Vec2,
}

impl Default for RenderState {
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            clear_color: [0.1, 0.1, 0.12, 1.0],
            stats: FrameStats::default(),
            window_size: Vec2::ZERO,
        }
    }
}

pub type SharedRenderState = Arc<Mutex<RenderState>>;

/// The render state (camera, window size) of the game that is currently running, so drawing helpers
/// like `TileMap.draw()` can cull against the *live* camera.
static ACTIVE_RENDER: Mutex<Option<SharedRenderState>> = Mutex::new(None);

pub fn active_render_state() -> Option<RenderState> {
    let guard = ACTIVE_RENDER.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().map(|s| s.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

/// Clears the active render state when the loop ends, however it ends.
struct ActiveRenderGuard;

impl Drop for ActiveRenderGuard {
    fn drop(&mut self) {
        *ACTIVE_RENDER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[derive(Debug, Clone)]
pub struct GameConfig {
    pub width: u32,
    pub height: u32,
    pub title: String,
    /// Target frame rate. `0` means uncapped.
    pub fps: u32,
    pub vsync: bool,
    pub render: SharedRenderState,
}

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("failed to create event loop: {0}")]
    EventLoop(String),
    #[error("graphics error: {0}")]
    Graphics(String),
}

/// Callbacks invoked by the loop, always on the main thread.
pub trait GameHandler {
    type Error;

    /// One queued input/window event (delivered once per frame, before fixed updates).
    fn event(&mut self, event: &Event) -> Result<(), Self::Error>;
    fn fixed_update(&mut self, dt: f64) -> Result<(), Self::Error>;
    fn update(&mut self, dt: f64) -> Result<(), Self::Error>;
    /// Record draw commands (e.g. `Sprite.draw()`); `alpha` is the fixed-step interpolation factor.
    fn draw(&mut self, alpha: f64) -> Result<(), Self::Error>;
    /// Return `Some(e)` to stop the loop and surface `e`, `None` to continue.
    fn handle_error(&mut self, err: Self::Error) -> Option<Self::Error>;
}

fn push_event(started: Instant, kind: EventKind) {
    input::events().push(Event { time: started.elapsed().as_secs_f64(), kind });
}

/// Run until the window is closed or a fatal error occurs. Main thread only.
pub fn run<H: GameHandler>(config: &GameConfig, mut handler: H) -> Result<Option<H::Error>, EngineError> {
    let event_loop = EventLoop::new().map_err(|e| EngineError::EventLoop(e.to_string()))?;
    let builder = WindowBuilder::new()
        .with_title(config.title.clone())
        .with_inner_size(LogicalSize::new(config.width, config.height));
    let win = GlWindow::new(&event_loop, builder, config.vsync).map_err(EngineError::Graphics)?;
    let backend = OpenGlBackend::new(win.gl.clone()).map_err(EngineError::Graphics)?;
    // Declared after `win`, so the renderer (and its GL objects) drops first.
    let mut renderer = Renderer::new(Box::new(backend));

    *ACTIVE_RENDER.lock().unwrap_or_else(|e| e.into_inner()) = Some(config.render.clone());
    let _active = ActiveRenderGuard;
    input::reset();
    {
        let mut st = input::input();
        st.window_size = (config.width as f32, config.height as f32);
        st.focused = true;
    }
    let mut pads = GamepadHub::new();

    let started = Instant::now();
    let frame_interval = (config.fps > 0).then(|| Duration::from_secs_f64(1.0 / config.fps as f64));
    let mut clock = FixedClock::default();
    let mut last = started;
    let mut next_frame = last;
    let mut fatal: Option<H::Error> = None;
    let mut graphics_error: Option<String> = None;

    let result = event_loop.run(|event, elwt| match event {
        WinitEvent::WindowEvent { event: we, .. } => match we {
            WindowEvent::CloseRequested => elwt.exit(),
            WindowEvent::Resized(size) => {
                win.resize(size.width, size.height);
                let l: LogicalSize<f32> = size.to_logical(win.window.scale_factor());
                input::input().window_size = (l.width, l.height);
                push_event(started, EventKind::WindowResized { width: l.width, height: l.height });
            }
            WindowEvent::Focused(focused) => {
                input::input().set_focus(focused);
                push_event(started, EventKind::FocusChanged { focused });
            }
            WindowEvent::KeyboardInput { event: ke, .. } => {
                // `repeat` is OS key auto-repeat: never a new press (spec §27.3).
                if let (PhysicalKey::Code(code), false) = (ke.physical_key, ke.repeat) {
                    let pressed = ke.state == ElementState::Pressed;
                    let changed = input::input().key_event(code, pressed);
                    if let (true, Some(name)) = (changed, keys::name_of(code)) {
                        let key = name.to_owned();
                        push_event(started, if pressed { EventKind::KeyPressed { key } } else { EventKind::KeyReleased { key } });
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p: winit::dpi::LogicalPosition<f32> = position.to_logical(win.window.scale_factor());
                let (dx, dy) = input::input().mouse_move(p.x, p.y);
                push_event(started, EventKind::MouseMoved { x: p.x, y: p.y, dx, dy });
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let name = input::mouse_button_name(button);
                let pressed = state == ElementState::Pressed;
                let (changed, (x, y)) = {
                    let mut st = input::input();
                    (st.mouse_button(name, pressed), st.mouse_pos.unwrap_or((0.0, 0.0)))
                };
                if changed {
                    push_event(
                        started,
                        if pressed { EventKind::MousePressed { button: name, x, y } } else { EventKind::MouseReleased { button: name, x, y } },
                    );
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // Lines; positive y = away from the user (scroll up).
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32 / 20.0, p.y as f32 / 20.0),
                };
                input::input().scroll(dx, dy);
                push_event(started, EventKind::MouseWheel { dx, dy });
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let frame_dt = now.duration_since(last);
                let timing = clock.advance(frame_dt.as_secs_f64());
                last = now;

                pads.poll(&mut input::input());

                let fixed_dt = clock.fixed_dt();
                let mut step = || -> Result<queue::FrameCommands, H::Error> {
                    // Deliver a snapshot of queued events. Nothing raised while handling them
                    // can recurse: it waits for the next frame (spec §27.4).
                    input::input().phase = Phase::Frame;
                    let batch = input::events().take_batch(MAX_PER_FRAME);
                    for ev in &batch {
                        handler.event(ev)?;
                    }
                    for i in 0..timing.fixed_steps {
                        input::input().phase = Phase::Fixed;
                        let r = handler.fixed_update(fixed_dt);
                        if i == 0 {
                            // The press/release latches are consumed by the first step only.
                            input::input().end_first_fixed_step();
                        }
                        r?;
                        // Physics runs after the fixed update (spec §6.3); its collision events
                        // are queued and delivered at the start of the next frame.
                        for ev in crate::physics::fixed_step(fixed_dt as f32) {
                            push_event(started, ev);
                        }
                    }
                    input::input().phase = Phase::Frame;
                    handler.update(timing.dt)?;
                    // Animations advance with the frame clock, after the game's own update so a
                    // `play()` call made there takes effect in the same frame.
                    let report = crate::ecs::animate_default(timing.dt);
                    for ev in report.events {
                        push_event(started, EventKind::AnimationFinished { entity: ev.entity.to_bits(), clip: ev.clip });
                    }
                    for (entity, why) in report.errors {
                        eprintln!("pyxora: animation on entity {} stopped: {why}", entity.index);
                    }
                    crate::ecs::set_frame_alpha(timing.alpha as f32);
                    queue::begin_frame();
                    let drawn = handler.draw(timing.alpha);
                    let commands = queue::end_frame();
                    drawn?;
                    Ok(commands)
                };
                let outcome = step();
                {
                    let mut st = input::input();
                    st.phase = Phase::Frame;
                    st.end_frame();
                }
                match outcome {
                    Ok(frame) => {
                        let physical = win.window.inner_size();
                        if physical.width == 0 || physical.height == 0 {
                            return; // minimised
                        }
                        let logical: LogicalSize<f32> = physical.to_logical(win.window.scale_factor());
                        let size = Vec2::new(logical.width, logical.height);
                        let (camera, clear) = {
                            let mut s = config.render.lock().unwrap_or_else(|e| e.into_inner());
                            s.window_size = size;
                            (s.camera.clone(), s.clear_color)
                        };
                        let rendered = renderer.render(frame.world, frame.ui, &camera, size, (physical.width, physical.height), clear);
                        let cpu_ms = now.elapsed().as_secs_f64() * 1000.0; // before the (possibly blocking) swap
                        let outcome = rendered.and_then(|st| {
                            let mut shared = config.render.lock().unwrap_or_else(|e| e.into_inner());
                            shared.stats = FrameStats {
                                draw_calls: st.draw_calls,
                                sprites_submitted: st.sprites_submitted,
                                sprites_drawn: st.sprites_drawn,
                                sprites_culled: st.sprites_culled,
                                cpu_ms,
                                frame_ms: frame_dt.as_secs_f64() * 1000.0,
                                alpha: timing.alpha as f32,
                            };
                            drop(shared);
                            win.swap_buffers()
                        });
                        if let Err(e) = outcome {
                            graphics_error = Some(e);
                            elwt.exit();
                        }
                    }
                    Err(e) => {
                        if let Some(e) = handler.handle_error(e) {
                            fatal = Some(e);
                            elwt.exit();
                        }
                    }
                }
            }
            _ => {}
        },
        WinitEvent::AboutToWait => match frame_interval {
            Some(interval) => {
                let now = Instant::now();
                if now >= next_frame {
                    win.window.request_redraw();
                    next_frame = (next_frame + interval).max(now);
                }
                elwt.set_control_flow(ControlFlow::WaitUntil(next_frame));
            }
            None => {
                elwt.set_control_flow(ControlFlow::Poll);
                win.window.request_redraw();
            }
        },
        _ => {}
    });

    // Release GPU textures queued for destruction while the context is still current.
    renderer.process_destroy_queue();
    let dropped = input::events().dropped;
    if dropped > 0 {
        eprintln!("pyxora: {dropped} input event(s) were dropped because the event queue was full");
    }
    result.map_err(|e| EngineError::EventLoop(e.to_string()))?;
    if let Some(e) = graphics_error {
        return Err(EngineError::Graphics(e));
    }
    Ok(fatal)
}
