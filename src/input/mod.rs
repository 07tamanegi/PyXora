//! Input and events (spec §10, §27). State lives in process-wide singletons that the
//! event loop updates and the Python API reads; everything runs on the main thread.

pub mod events;
pub mod gamepad;
pub mod keys;
pub mod state;

use std::sync::{LazyLock, Mutex, MutexGuard};

use events::EventQueue;
use state::InputState;

static INPUT: LazyLock<Mutex<InputState>> = LazyLock::new(|| Mutex::new(InputState::default()));
static EVENTS: LazyLock<Mutex<EventQueue>> = LazyLock::new(|| Mutex::new(EventQueue::default()));

pub fn input() -> MutexGuard<'static, InputState> {
    INPUT.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn events() -> MutexGuard<'static, EventQueue> {
    EVENTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reset everything at the start of a run so a previous run cannot leak state.
pub fn reset() {
    *input() = InputState::default();
    *events() = EventQueue::default();
}

pub fn mouse_button_name(b: winit::event::MouseButton) -> &'static str {
    use winit::event::MouseButton::*;
    match b {
        Left => "left",
        Right => "right",
        Middle => "middle",
        Back => "back",
        Forward => "forward",
        Other(_) => "other",
    }
}

pub const MOUSE_BUTTON_NAMES: &[&str] = &["left", "right", "middle", "back", "forward", "other"];
