//! Event queue (spec §27). Decisions for the items the spec left open (§27.3):
//!
//! * **Timestamp** – seconds since the game loop started (monotonic), taken when the
//!   OS event is received, not when it is delivered.
//! * **Delivery timing** – events are collected while the OS delivers them and handed to
//!   the game once per frame, after input state is updated and before fixed updates.
//! * **Order** – FIFO, in arrival order.
//! * **Duplicates** – key auto-repeat never produces another `KeyPressed`. Consecutive
//!   `MouseMoved` events are merged into one (last position, summed delta).
//! * **Discard** – when the queue is full the *oldest* event is dropped and counted in
//!   `dropped`. Nothing else is discarded.
//! * **Collision events** – produced by the physics step and queued like any other event, so they
//!   are delivered at the start of the *next* frame (physics runs after event delivery).
//! * **Overload / re-entrancy** – at most `MAX_PER_FRAME` events are delivered per frame; the
//!   rest wait for the next frame. A frame delivers a snapshot, so anything raised while
//!   handling events is delivered next frame and can never recurse.

use std::collections::VecDeque;

pub const QUEUE_CAPACITY: usize = 4096;
pub const MAX_PER_FRAME: usize = 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum EventKind {
    KeyPressed { key: String },
    KeyReleased { key: String },
    MousePressed { button: &'static str, x: f32, y: f32 },
    MouseReleased { button: &'static str, x: f32, y: f32 },
    MouseMoved { x: f32, y: f32, dx: f32, dy: f32 },
    MouseWheel { dx: f32, dy: f32 },
    WindowResized { width: f32, height: f32 },
    FocusChanged { focused: bool },
    /// Two colliders started overlapping. The pair is always reported in the same order, which is
    /// stable but not meaningful (use `involves` / `other_than` in Python); `normal` points from
    /// `entity` to `other`.
    CollisionEnter { entity: u64, other: u64, normal: (f32, f32), trigger: bool },
    CollisionExit { entity: u64, other: u64, trigger: bool },
    /// A `once` animation clip reached its end.
    AnimationFinished { entity: u64, clip: String },
}

impl EventKind {
    /// Name used by the Python API.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::KeyPressed { .. } => "key_pressed",
            Self::KeyReleased { .. } => "key_released",
            Self::MousePressed { .. } => "mouse_pressed",
            Self::MouseReleased { .. } => "mouse_released",
            Self::MouseMoved { .. } => "mouse_moved",
            Self::MouseWheel { .. } => "mouse_wheel",
            Self::WindowResized { .. } => "window_resized",
            Self::FocusChanged { .. } => "focus_changed",
            Self::CollisionEnter { trigger: false, .. } => "collision_enter",
            Self::CollisionEnter { trigger: true, .. } => "trigger_enter",
            Self::CollisionExit { trigger: false, .. } => "collision_exit",
            Self::CollisionExit { trigger: true, .. } => "trigger_exit",
            Self::AnimationFinished { .. } => "animation_finished",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// Seconds since the game loop started.
    pub time: f64,
    pub kind: EventKind,
}

#[derive(Debug)]
pub struct EventQueue {
    queue: VecDeque<Event>,
    capacity: usize,
    pub dropped: u64,
}

impl Default for EventQueue {
    fn default() -> Self {
        Self::with_capacity(QUEUE_CAPACITY)
    }
}

impl EventQueue {
    pub fn with_capacity(capacity: usize) -> Self {
        Self { queue: VecDeque::new(), capacity: capacity.max(1), dropped: 0 }
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn push(&mut self, ev: Event) {
        // Merge consecutive mouse moves so a fast mouse cannot flood the queue.
        if let EventKind::MouseMoved { x, y, dx, dy } = ev.kind {
            if let Some(Event { kind: EventKind::MouseMoved { x: px, y: py, dx: pdx, dy: pdy }, time }) =
                self.queue.back_mut()
            {
                *px = x;
                *py = y;
                *pdx += dx;
                *pdy += dy;
                *time = ev.time;
                return;
            }
        }
        if self.queue.len() >= self.capacity {
            self.queue.pop_front();
            self.dropped += 1;
        }
        self.queue.push_back(ev);
    }

    /// Take up to `max` events (oldest first) for this frame's delivery.
    pub fn take_batch(&mut self, max: usize) -> Vec<Event> {
        let n = self.queue.len().min(max);
        self.queue.drain(..n).collect()
    }

    pub fn clear(&mut self) {
        self.queue.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(t: f64, k: &str) -> Event {
        Event { time: t, kind: EventKind::KeyPressed { key: k.into() } }
    }
    fn mv(t: f64, x: f32, dx: f32) -> Event {
        Event { time: t, kind: EventKind::MouseMoved { x, y: 0.0, dx, dy: 0.0 } }
    }

    #[test]
    fn fifo_order() {
        let mut q = EventQueue::default();
        q.push(key(0.0, "A"));
        q.push(key(0.1, "B"));
        q.push(key(0.2, "C"));
        let names: Vec<_> = q.take_batch(10).into_iter().map(|e| e.time).collect();
        assert_eq!(names, vec![0.0, 0.1, 0.2]);
        assert!(q.is_empty());
    }

    #[test]
    fn consecutive_mouse_moves_merge() {
        let mut q = EventQueue::default();
        q.push(mv(0.0, 10.0, 10.0));
        q.push(mv(0.1, 15.0, 5.0));
        q.push(mv(0.2, 18.0, 3.0));
        assert_eq!(q.len(), 1);
        assert_eq!(
            q.take_batch(10)[0],
            Event { time: 0.2, kind: EventKind::MouseMoved { x: 18.0, y: 0.0, dx: 18.0, dy: 0.0 } }
        );
    }

    #[test]
    fn mouse_moves_do_not_merge_across_other_events() {
        let mut q = EventQueue::default();
        q.push(mv(0.0, 1.0, 1.0));
        q.push(key(0.1, "A"));
        q.push(mv(0.2, 2.0, 1.0));
        assert_eq!(q.len(), 3); // order between move and key must be preserved
    }

    #[test]
    fn overflow_drops_oldest_and_counts() {
        let mut q = EventQueue::with_capacity(3);
        for i in 0..5 {
            q.push(key(i as f64, "A"));
        }
        assert_eq!(q.dropped, 2);
        let times: Vec<_> = q.take_batch(10).into_iter().map(|e| e.time).collect();
        assert_eq!(times, vec![2.0, 3.0, 4.0]);
    }

    #[test]
    fn per_frame_limit_carries_over() {
        let mut q = EventQueue::default();
        for i in 0..10 {
            q.push(key(i as f64, "A"));
        }
        assert_eq!(q.take_batch(4).len(), 4);
        assert_eq!(q.len(), 6);
        let rest = q.take_batch(100);
        assert_eq!(rest.first().unwrap().time, 4.0);
        assert_eq!(rest.len(), 6);
    }

    #[test]
    fn type_names_are_stable() {
        assert_eq!(key(0.0, "A").kind.type_name(), "key_pressed");
        assert_eq!(mv(0.0, 0.0, 0.0).kind.type_name(), "mouse_moved");
    }
}
