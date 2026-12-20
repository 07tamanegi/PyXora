//! Window + OpenGL context creation (winit + glutin). All of this must live on
//! the main thread (spec §6.5).

use std::num::NonZeroU32;
use std::sync::Arc;

use glutin::config::ConfigTemplateBuilder;
use glutin::context::{ContextApi, ContextAttributesBuilder, GlProfile, PossiblyCurrentContext, Version};
use glutin::display::GetGlDisplay;
use glutin::prelude::*;
use glutin::surface::{Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use glutin_winit::{DisplayBuilder, GlWindow as _};
use raw_window_handle::HasRawWindowHandle;
use winit::event_loop::EventLoop;
use winit::window::{Window, WindowBuilder};

/// Field order matters: GL objects are dropped before the window.
pub struct GlWindow {
    pub gl: Arc<glow::Context>,
    context: PossiblyCurrentContext,
    surface: Surface<WindowSurface>,
    pub window: Window,
}

impl GlWindow {
    pub fn new(event_loop: &EventLoop<()>, builder: WindowBuilder, vsync: bool) -> Result<Self, String> {
        let template = ConfigTemplateBuilder::new();
        let (window, config) = DisplayBuilder::new()
            .with_window_builder(Some(builder))
            .build(event_loop, template, |configs| {
                configs
                    .reduce(|a, b| if b.num_samples() < a.num_samples() { b } else { a })
                    .expect("no GL config available")
            })
            .map_err(|e| format!("OpenGL display initialisation failed: {e}"))?;
        let window = window.ok_or("window was not created")?;

        let display = config.display();
        let attrs = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3))))
            .with_profile(GlProfile::Core)
            .build(Some(window.raw_window_handle()));
        let not_current = unsafe { display.create_context(&config, &attrs) }
            .map_err(|e| format!("failed to create an OpenGL 3.3 Core context: {e}"))?;

        let surface_attrs = window.build_surface_attributes(SurfaceAttributesBuilder::<WindowSurface>::new());
        let surface = unsafe { display.create_window_surface(&config, &surface_attrs) }
            .map_err(|e| format!("failed to create window surface: {e}"))?;
        let context = not_current
            .make_current(&surface)
            .map_err(|e| format!("failed to make the OpenGL context current: {e}"))?;

        let interval = if vsync { SwapInterval::Wait(NonZeroU32::MIN) } else { SwapInterval::DontWait };
        if let Err(e) = surface.set_swap_interval(&context, interval) {
            // Not fatal: some drivers refuse to change the swap interval.
            eprintln!("pyxora: could not set swap interval: {e}");
        }

        let gl = unsafe { glow::Context::from_loader_function_cstr(|s| display.get_proc_address(s)) };
        Ok(Self { gl: Arc::new(gl), context, surface, window })
    }

    pub fn resize(&self, width: u32, height: u32) {
        if let (Some(w), Some(h)) = (NonZeroU32::new(width), NonZeroU32::new(height)) {
            self.surface.resize(&self.context, w, h);
        }
    }

    pub fn swap_buffers(&self) -> Result<(), String> {
        self.surface.swap_buffers(&self.context).map_err(|e| format!("buffer swap failed: {e}"))
    }
}
