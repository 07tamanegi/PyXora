//! Input state (spec §10.2): `down`, `pressed` and `released` for keys, mouse
//! buttons and gamepad buttons.
//!
//! **Fixed-update semantics.** Fixed updates run 0..n times per rendered frame, so
//! frame-based "pressed" flags would be lost (0 steps) or seen twice (2 steps). Each
//! button set therefore keeps a second, *fixed* latch: it is filled by the same events
//! but only cleared after the first fixed step that runs. Inside `on_fixed_update` a press
//! is reported exactly once, even if no fixed step ran in the frame it happened.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

use winit::keyboard::KeyCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    /// Per-frame callbacks (`on_update`, `on_draw`, events).
    #[default]
    Frame,
    /// Inside `on_fixed_update`.
    Fixed,
}

#[derive(Debug)]
pub struct ButtonSet<T: Copy + Eq + Hash> {
    down: HashSet<T>,
    pressed: HashSet<T>,
    released: HashSet<T>,
    fixed_pressed: HashSet<T>,
    fixed_released: HashSet<T>,
}

// Manual impl: `derive(Default)` would wrongly require `T: Default`.
impl<T: Copy + Eq + Hash> Default for ButtonSet<T> {
    fn default() -> Self {
        Self {
            down: HashSet::new(),
            pressed: HashSet::new(),
            released: HashSet::new(),
            fixed_pressed: HashSet::new(),
            fixed_released: HashSet::new(),
        }
    }
}

impl<T: Copy + Eq + Hash> ButtonSet<T> {
    /// Returns `true` if the state changed. Auto-repeat re-sends "pressed" for a key that
    /// is already down: that is ignored (returns `false`).
    pub fn press(&mut self, t: T) -> bool {
        let changed = self.down.insert(t);
        if changed {
            self.pressed.insert(t);
            self.fixed_pressed.insert(t);
        }
        changed
    }

    /// Returns `true` if the state changed (a release without a press is ignored).
    pub fn release(&mut self, t: T) -> bool {
        let changed = self.down.remove(&t);
        if changed {
            self.released.insert(t);
            self.fixed_released.insert(t);
        }
        changed
    }

    pub fn release_all(&mut self) {
        let all: Vec<T> = self.down.iter().copied().collect();
        for t in all {
            self.release(t);
        }
    }

    pub fn is_down(&self, t: T) -> bool {
        self.down.contains(&t)
    }

    pub fn is_pressed(&self, t: T, phase: Phase) -> bool {
        match phase {
            Phase::Frame => self.pressed.contains(&t),
            Phase::Fixed => self.fixed_pressed.contains(&t),
        }
    }

    pub fn is_released(&self, t: T, phase: Phase) -> bool {
        match phase {
            Phase::Frame => self.released.contains(&t),
            Phase::Fixed => self.fixed_released.contains(&t),
        }
    }

    pub fn down_items(&self) -> impl Iterator<Item = &T> {
        self.down.iter()
    }

    pub fn end_frame(&mut self) {
        self.pressed.clear();
        self.released.clear();
    }

    pub fn end_first_fixed_step(&mut self) {
        self.fixed_pressed.clear();
        self.fixed_released.clear();
    }
}

#[derive(Debug, Default)]
pub struct PadState {
    pub name: String,
    pub buttons: ButtonSet<&'static str>,
    pub axes: HashMap<&'static str, f32>,
}

#[derive(Debug, Default)]
pub struct InputState {
    pub keys: ButtonSet<KeyCode>,
    pub mouse: ButtonSet<&'static str>,
    /// Cursor position in logical window pixels; `None` until the cursor has been seen.
    pub mouse_pos: Option<(f32, f32)>,
    /// Cursor movement this frame.
    pub mouse_delta: (f32, f32),
    /// Wheel scroll this frame, in lines.
    pub wheel: (f32, f32),
    pub window_size: (f32, f32),
    pub focused: bool,
    pub phase: Phase,
    pub pads: BTreeMap<usize, PadState>,
}

impl InputState {
    pub fn key_event(&mut self, code: KeyCode, pressed: bool) -> bool {
        if pressed {
            self.keys.press(code)
        } else {
            self.keys.release(code)
        }
    }

    pub fn mouse_button(&mut self, name: &'static str, pressed: bool) -> bool {
        if pressed {
            self.mouse.press(name)
        } else {
            self.mouse.release(name)
        }
    }

    /// Returns the movement since the previous known position (0 on first sight).
    pub fn mouse_move(&mut self, x: f32, y: f32) -> (f32, f32) {
        let (dx, dy) = match self.mouse_pos {
            Some((px, py)) => (x - px, y - py),
            None => (0.0, 0.0),
        };
        self.mouse_pos = Some((x, y));
        self.mouse_delta.0 += dx;
        self.mouse_delta.1 += dy;
        (dx, dy)
    }

    pub fn scroll(&mut self, dx: f32, dy: f32) {
        self.wheel.0 += dx;
        self.wheel.1 += dy;
    }

    /// Losing focus releases everything, otherwise keys would stay "stuck" down because
    /// the key-up event goes to another window.
    pub fn set_focus(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            self.keys.release_all();
            self.mouse.release_all();
        }
    }

    pub fn end_frame(&mut self) {
        self.keys.end_frame();
        self.mouse.end_frame();
        self.mouse_delta = (0.0, 0.0);
        self.wheel = (0.0, 0.0);
        for p in self.pads.values_mut() {
            p.buttons.end_frame();
        }
    }

    pub fn end_first_fixed_step(&mut self) {
        self.keys.end_first_fixed_step();
        self.mouse.end_first_fixed_step();
        for p in self.pads.values_mut() {
            p.buttons.end_first_fixed_step();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode::*;

    #[test]
    fn press_hold_release_cycle() {
        let mut s = InputState::default();
        s.key_event(KeyD, true);
        assert!(s.keys.is_down(KeyD) && s.keys.is_pressed(KeyD, Phase::Frame));
        s.end_frame();
        // held: still down, but "pressed" was a one-frame event
        assert!(s.keys.is_down(KeyD) && !s.keys.is_pressed(KeyD, Phase::Frame));
        s.key_event(KeyD, false);
        assert!(!s.keys.is_down(KeyD) && s.keys.is_released(KeyD, Phase::Frame));
        s.end_frame();
        assert!(!s.keys.is_released(KeyD, Phase::Frame));
    }

    #[test]
    fn auto_repeat_is_not_a_new_press() {
        let mut s = InputState::default();
        s.key_event(KeyA, true);
        s.end_frame();
        s.key_event(KeyA, true); // OS key repeat
        assert!(!s.keys.is_pressed(KeyA, Phase::Frame));
    }

    #[test]
    fn tap_within_one_frame_is_not_lost() {
        let mut s = InputState::default();
        s.key_event(Space, true);
        s.key_event(Space, false);
        assert!(!s.keys.is_down(Space));
        assert!(s.keys.is_pressed(Space, Phase::Frame) && s.keys.is_released(Space, Phase::Frame));
    }

    #[test]
    fn release_without_press_is_ignored() {
        let mut s = InputState::default();
        s.key_event(KeyQ, false);
        assert!(!s.keys.is_released(KeyQ, Phase::Frame));
    }

    #[test]
    fn fixed_latch_survives_frames_without_a_fixed_step() {
        let mut s = InputState::default();
        s.key_event(KeyJ, true);
        s.end_frame(); // frame rendered, but 0 fixed steps ran (e.g. 144 fps)
        assert!(!s.keys.is_pressed(KeyJ, Phase::Frame));
        assert!(s.keys.is_pressed(KeyJ, Phase::Fixed), "press must wait for the next fixed step");
    }

    #[test]
    fn fixed_press_is_seen_exactly_once_when_two_steps_run() {
        let mut s = InputState::default();
        s.key_event(KeyJ, true);
        let mut seen = 0;
        for step in 0..2 {
            if s.keys.is_pressed(KeyJ, Phase::Fixed) {
                seen += 1;
            }
            if step == 0 {
                s.end_first_fixed_step();
            }
        }
        assert_eq!(seen, 1);
    }

    #[test]
    fn fixed_release_latch_works_too() {
        let mut s = InputState::default();
        s.key_event(KeyJ, true);
        s.end_first_fixed_step();
        s.end_frame();
        s.key_event(KeyJ, false);
        s.end_frame();
        assert!(s.keys.is_released(KeyJ, Phase::Fixed));
        s.end_first_fixed_step();
        assert!(!s.keys.is_released(KeyJ, Phase::Fixed));
    }

    #[test]
    fn focus_loss_releases_everything() {
        let mut s = InputState::default();
        s.key_event(ShiftLeft, true);
        s.mouse_button("left", true);
        s.end_frame();
        s.set_focus(false);
        assert!(!s.keys.is_down(ShiftLeft) && !s.mouse.is_down("left"));
        assert!(s.keys.is_released(ShiftLeft, Phase::Frame));
    }

    #[test]
    fn mouse_delta_accumulates_per_frame_and_first_move_is_zero() {
        let mut s = InputState::default();
        assert_eq!(s.mouse_move(100.0, 100.0), (0.0, 0.0));
        s.mouse_move(110.0, 95.0);
        s.mouse_move(113.0, 95.0);
        assert_eq!(s.mouse_delta, (13.0, -5.0));
        s.end_frame();
        assert_eq!(s.mouse_delta, (0.0, 0.0));
        assert_eq!(s.mouse_pos, Some((113.0, 95.0)));
    }

    #[test]
    fn wheel_accumulates_and_resets() {
        let mut s = InputState::default();
        s.scroll(0.0, 1.0);
        s.scroll(0.0, 2.0);
        assert_eq!(s.wheel, (0.0, 3.0));
        s.end_frame();
        assert_eq!(s.wheel, (0.0, 0.0));
    }
}
