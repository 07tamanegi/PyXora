//! Gamepad polling (gilrs). Compiled only with the `gamepad` cargo feature; without
//! it `GamepadHub` is an inert stub so the rest of the engine is unchanged.
//!
//! Axis convention: stick Y is **positive downwards**, like screen coordinates (spec §8).
//! Triggers are 0.0..=1.0. Values below `DEADZONE` read as 0.

use super::state::InputState;

pub const DEADZONE: f32 = 0.1;

pub const BUTTON_NAMES: &[&str] = &[
    "south", "east", "north", "west", "left_shoulder", "right_shoulder", "left_trigger", "right_trigger",
    "select", "start", "mode", "left_stick", "right_stick", "dpad_up", "dpad_down", "dpad_left", "dpad_right",
];
pub const AXIS_NAMES: &[&str] = &["left_x", "left_y", "right_x", "right_y", "left_trigger", "right_trigger"];

pub fn apply_deadzone(v: f32) -> f32 {
    if v.abs() < DEADZONE { 0.0 } else { v }
}

#[cfg(feature = "gamepad")]
mod imp {
    use super::*;
    use crate::input::state::PadState;
    use gilrs::{Axis, Button, EventType, Gilrs};

    pub struct GamepadHub {
        gilrs: Option<Gilrs>,
    }

    fn button_name(b: Button) -> Option<&'static str> {
        Some(match b {
            Button::South => "south",
            Button::East => "east",
            Button::North => "north",
            Button::West => "west",
            Button::LeftTrigger => "left_shoulder",
            Button::RightTrigger => "right_shoulder",
            Button::LeftTrigger2 => "left_trigger",
            Button::RightTrigger2 => "right_trigger",
            Button::Select => "select",
            Button::Start => "start",
            Button::Mode => "mode",
            Button::LeftThumb => "left_stick",
            Button::RightThumb => "right_stick",
            Button::DPadUp => "dpad_up",
            Button::DPadDown => "dpad_down",
            Button::DPadLeft => "dpad_left",
            Button::DPadRight => "dpad_right",
            _ => return None,
        })
    }

    fn axis_name(a: Axis) -> Option<(&'static str, f32)> {
        // (name, sign): Y axes are flipped so that positive means "down".
        Some(match a {
            Axis::LeftStickX => ("left_x", 1.0),
            Axis::LeftStickY => ("left_y", -1.0),
            Axis::RightStickX => ("right_x", 1.0),
            Axis::RightStickY => ("right_y", -1.0),
            _ => return None,
        })
    }

    impl GamepadHub {
        pub fn new() -> Self {
            match Gilrs::new() {
                Ok(g) => Self { gilrs: Some(g) },
                Err(e) => {
                    // Not fatal: the game just has no gamepad support on this system.
                    eprintln!("pyxora: gamepad support unavailable: {e}");
                    Self { gilrs: None }
                }
            }
        }

        pub fn poll(&mut self, state: &mut InputState) {
            let Some(g) = self.gilrs.as_mut() else { return };
            while let Some(ev) = g.next_event() {
                let id: usize = ev.id.into();
                match ev.event {
                    EventType::Connected => {
                        let name = g.gamepad(ev.id).name().to_owned();
                        state.pads.insert(id, PadState { name, ..Default::default() });
                    }
                    EventType::Disconnected => {
                        state.pads.remove(&id);
                    }
                    EventType::ButtonPressed(b, _) => {
                        if let Some(n) = button_name(b) {
                            state.pads.entry(id).or_default().buttons.press(n);
                        }
                    }
                    EventType::ButtonReleased(b, _) => {
                        if let Some(n) = button_name(b) {
                            state.pads.entry(id).or_default().buttons.release(n);
                        }
                    }
                    EventType::ButtonChanged(b, v, _) => match b {
                        Button::LeftTrigger2 => {
                            state.pads.entry(id).or_default().axes.insert("left_trigger", apply_deadzone(v));
                        }
                        Button::RightTrigger2 => {
                            state.pads.entry(id).or_default().axes.insert("right_trigger", apply_deadzone(v));
                        }
                        _ => {}
                    },
                    EventType::AxisChanged(a, v, _) => {
                        if let Some((n, sign)) = axis_name(a) {
                            state.pads.entry(id).or_default().axes.insert(n, apply_deadzone(v * sign));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(not(feature = "gamepad"))]
mod imp {
    use super::*;
    pub struct GamepadHub;
    impl GamepadHub {
        pub fn new() -> Self { Self }
        pub fn poll(&mut self, _state: &mut InputState) {}
    }
}

pub use imp::GamepadHub;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone() {
        assert_eq!(apply_deadzone(0.05), 0.0);
        assert_eq!(apply_deadzone(-0.09), 0.0);
        assert_eq!(apply_deadzone(0.5), 0.5);
        assert_eq!(apply_deadzone(-1.0), -1.0);
    }

    #[test]
    fn names_have_no_duplicates() {
        let mut b = BUTTON_NAMES.to_vec();
        b.sort();
        b.dedup();
        assert_eq!(b.len(), BUTTON_NAMES.len());
    }
}
