//! Sprite-sheet frame animation (spec §5.4 `Animation`).
//!
//! An `Animator` component holds named clips (lists of texture regions) and drives the entity's
//! `Sprite.region` from the frame clock. Time is `f64` seconds so long sessions do not drift.
//! Tweening / property animation is not implemented.

use glam::Vec2;

use super::entity::Entity;
use super::world::World;
use crate::assets::Region;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayMode {
    /// 0,1,2,0,1,2,...
    Loop,
    /// 0,1,2 then holds the last frame and reports `finished` once.
    Once,
    /// 0,1,2,1,0,1,2,...
    PingPong,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub frames: Vec<Region>,
    pub fps: f64,
    pub mode: PlayMode,
}

impl Clip {
    /// Frame index at `time` seconds and whether a `Once` clip has run past its last frame.
    pub fn frame_at(&self, time: f64) -> (usize, bool) {
        let n = self.frames.len() as u64;
        debug_assert!(n > 0);
        let step = (time.max(0.0) * self.fps).floor() as u64;
        match self.mode {
            PlayMode::Loop => ((step % n) as usize, false),
            PlayMode::Once => (step.min(n - 1) as usize, step >= n),
            PlayMode::PingPong => {
                if n == 1 {
                    return (0, false);
                }
                let period = 2 * n - 2;
                let k = step % period;
                ((if k < n { k } else { period - k }) as usize, false)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Animator {
    /// Clips in insertion order.
    pub clips: Vec<(String, Clip)>,
    pub current: Option<usize>,
    pub time: f64,
    /// Playback speed multiplier (>= 0).
    pub speed: f64,
    pub playing: bool,
    /// Set the sprite's size to the frame size whenever a frame is applied.
    pub resize: bool,
    pub finished: bool,
    /// Apply the current frame on the next update even if the animation is not playing.
    dirty: bool,
}

impl Animator {
    pub fn new(clips: Vec<(String, Clip)>) -> Self {
        Self { clips, current: None, time: 0.0, speed: 1.0, playing: false, resize: true, finished: false, dirty: false }
    }

    pub fn clip_index(&self, name: &str) -> Option<usize> {
        self.clips.iter().position(|(n, _)| n == name)
    }

    pub fn current_name(&self) -> Option<&str> {
        self.current.map(|i| self.clips[i].0.as_str())
    }

    /// Frame index within the current clip.
    pub fn frame(&self) -> Option<usize> {
        self.current.map(|i| self.clips[i].1.frame_at(self.time).0)
    }

    /// Start (or continue) a clip. Playing the clip that is already running is a no-op unless
    /// `restart`; a finished `Once` clip always starts over.
    pub fn play(&mut self, name: &str, restart: bool) -> Result<(), String> {
        let idx = self.clip_index(name).ok_or_else(|| {
            let names: Vec<_> = self.clips.iter().map(|(n, _)| n.as_str()).collect();
            format!("no clip named {name:?}; available: {names:?}")
        })?;
        if self.current == Some(idx) && self.playing && !self.finished && !restart {
            return Ok(());
        }
        self.current = Some(idx);
        self.time = 0.0;
        self.playing = true;
        self.finished = false;
        self.dirty = true;
        Ok(())
    }

    pub fn stop(&mut self) {
        self.playing = false;
    }

    pub fn add_clip(&mut self, name: String, clip: Clip) {
        match self.clip_index(&name) {
            Some(i) => {
                self.clips[i].1 = clip;
                self.dirty = true;
            }
            None => self.clips.push((name, clip)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnimationEvent {
    pub entity: Entity,
    /// Name of the clip that finished.
    pub clip: String,
}

#[derive(Debug, Default)]
pub struct AnimationReport {
    pub events: Vec<AnimationEvent>,
    /// Animations that had to be stopped because a frame was invalid (entity, reason).
    pub errors: Vec<(Entity, String)>,
}

/// Advance every animator by `dt` seconds and write the frames into the sprites.
pub fn animate(world: &mut World, dt: f64) -> AnimationReport {
    let mut report = AnimationReport::default();
    let (alloc, animators, sprites) = world.animation_parts();
    for (index, a) in animators.iter_mut() {
        let Some(cur) = a.current else { continue };
        if !(a.playing || a.dirty) {
            continue;
        }
        if a.playing {
            a.time += dt.max(0.0) * a.speed;
        }
        a.dirty = false;
        let clip = &a.clips[cur].1;
        let (frame, ran_out) = clip.frame_at(a.time);
        let Some(entity) = alloc.entity_at(index) else { continue };

        if let Some(sprite) = sprites.get_mut(index) {
            let region = clip.frames[frame];
            if sprite.region != Some(region) {
                if let Err(why) = sprite.texture.check_region(region) {
                    a.playing = false; // do not repeat the same error every frame
                    report.errors.push((entity, format!("clip {:?} frame {frame}: {why}", a.clips[cur].0)));
                    continue;
                }
                sprite.region = Some(region);
            }
            if a.resize {
                sprite.size = Vec2::new(region.2, region.3);
            }
        }
        if ran_out && !a.finished {
            a.finished = true;
            a.playing = false;
            report.events.push(AnimationEvent { entity, clip: a.clips[cur].0.clone() });
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{Filter, TextureAsset};
    use crate::ecs::component::{SpriteData, Transform};

    fn frames(n: usize) -> Vec<Region> {
        (0..n).map(|i| (i as f32 * 8.0, 0.0, 8.0, 8.0)).collect()
    }

    fn clip(n: usize, fps: f64, mode: PlayMode) -> Clip {
        Clip { frames: frames(n), fps, mode }
    }

    fn indices(c: &Clip, times: &[f64]) -> Vec<usize> {
        times.iter().map(|&t| c.frame_at(t).0).collect()
    }

    #[test]
    fn loop_wraps() {
        let c = clip(3, 10.0, PlayMode::Loop);
        assert_eq!(indices(&c, &[0.0, 0.05, 0.1, 0.2, 0.3, 0.4, 1.0]), vec![0, 0, 1, 2, 0, 1, 1]);
        assert!(!c.frame_at(100.0).1);
    }

    #[test]
    fn once_holds_the_last_frame_and_reports_finished_only_after_it() {
        let c = clip(3, 10.0, PlayMode::Once);
        assert_eq!(c.frame_at(0.25), (2, false), "still showing the last frame");
        assert_eq!(c.frame_at(0.3), (2, true), "its time is up");
        assert_eq!(c.frame_at(99.0), (2, true));
    }

    #[test]
    fn ping_pong_bounces_without_repeating_the_ends() {
        let c = clip(4, 1.0, PlayMode::PingPong);
        let seq = indices(&c, &(0..14).map(|i| i as f64).collect::<Vec<_>>());
        assert_eq!(seq, vec![0, 1, 2, 3, 2, 1, 0, 1, 2, 3, 2, 1, 0, 1]);
        assert_eq!(clip(1, 1.0, PlayMode::PingPong).frame_at(5.0), (0, false));
        assert_eq!(indices(&clip(2, 1.0, PlayMode::PingPong), &[0.0, 1.0, 2.0, 3.0]), vec![0, 1, 0, 1]);
    }

    #[test]
    fn single_frame_clips_work_in_every_mode() {
        for m in [PlayMode::Loop, PlayMode::Once, PlayMode::PingPong] {
            assert_eq!(clip(1, 5.0, m).frame_at(0.0).0, 0);
            assert_eq!(clip(1, 5.0, m).frame_at(7.7).0, 0);
        }
    }

    #[test]
    fn long_sessions_do_not_drift() {
        // 50 hours at 12 fps: f32 time would be off by whole frames, f64 is exact.
        let c = clip(8, 12.0, PlayMode::Loop);
        let t = 50.0 * 3600.0 + 0.5 / 12.0;
        assert_eq!(c.frame_at(t).0, ((50.0 * 3600.0 * 12.0) as u64 % 8) as usize);
    }

    // ---- the system ------------------------------------------------------------------------

    fn world_with(clips: Vec<(String, Clip)>) -> (World, Entity) {
        let tex = TextureAsset::from_rgba(32, 8, vec![255; 32 * 8 * 4], Filter::Nearest).unwrap();
        let mut w = World::new();
        let e = w.spawn(Transform::default());
        w.set_sprite(
            e,
            SpriteData {
                texture: tex, size: Vec2::new(32.0, 8.0), origin: Vec2::ZERO, color: [1.0; 4],
                region: None, z_index: 0, visible: true, seq: 0,
            },
        )
        .unwrap();
        w.set_animator(e, Animator::new(clips)).unwrap();
        (w, e)
    }

    fn region_of(w: &World, e: Entity) -> Option<Region> {
        w.sprite(e).unwrap().unwrap().region
    }

    #[test]
    fn play_applies_frames_and_sizes_the_sprite() {
        let (mut w, e) = world_with(vec![("walk".into(), clip(4, 10.0, PlayMode::Loop))]);
        w.animator_mut(e).unwrap().unwrap().play("walk", false).unwrap();
        animate(&mut w, 0.0);
        assert_eq!(region_of(&w, e), Some((0.0, 0.0, 8.0, 8.0)));
        assert_eq!(w.sprite(e).unwrap().unwrap().size, Vec2::new(8.0, 8.0), "resized to the frame");
        animate(&mut w, 0.1);
        assert_eq!(region_of(&w, e), Some((8.0, 0.0, 8.0, 8.0)));
        animate(&mut w, 0.25);
        assert_eq!(region_of(&w, e), Some((24.0, 0.0, 8.0, 8.0)), "0.35 s -> frame 3");
    }

    #[test]
    fn speed_scales_time_and_zero_freezes() {
        let (mut w, e) = world_with(vec![("a".into(), clip(4, 10.0, PlayMode::Loop))]);
        {
            let a = w.animator_mut(e).unwrap().unwrap();
            a.play("a", false).unwrap();
            a.speed = 2.0;
        }
        animate(&mut w, 0.1); // 0.2 effective seconds -> frame 2
        assert_eq!(w.animator(e).unwrap().unwrap().frame(), Some(2));
        w.animator_mut(e).unwrap().unwrap().speed = 0.0;
        animate(&mut w, 5.0);
        assert_eq!(w.animator(e).unwrap().unwrap().frame(), Some(2));
    }

    #[test]
    fn once_clip_reports_finished_exactly_once_and_stops() {
        let (mut w, e) = world_with(vec![("attack".into(), clip(3, 10.0, PlayMode::Once))]);
        w.animator_mut(e).unwrap().unwrap().play("attack", false).unwrap();
        let mut events = Vec::new();
        for _ in 0..20 {
            events.extend(animate(&mut w, 0.05).events);
        }
        assert_eq!(events, vec![AnimationEvent { entity: e, clip: "attack".into() }]);
        let a = w.animator(e).unwrap().unwrap();
        assert!(!a.playing && a.finished);
        assert_eq!(region_of(&w, e), Some((16.0, 0.0, 8.0, 8.0)), "holds the last frame");
    }

    #[test]
    fn replaying_a_finished_clip_starts_over_and_finishes_again() {
        let (mut w, e) = world_with(vec![("a".into(), clip(2, 10.0, PlayMode::Once))]);
        let mut finishes = 0;
        for _ in 0..3 {
            w.animator_mut(e).unwrap().unwrap().play("a", false).unwrap();
            for _ in 0..10 {
                finishes += animate(&mut w, 0.05).events.len();
            }
        }
        assert_eq!(finishes, 3);
    }

    #[test]
    fn play_same_clip_continues_unless_restart() {
        let (mut w, e) = world_with(vec![("a".into(), clip(4, 10.0, PlayMode::Loop)), ("b".into(), clip(4, 10.0, PlayMode::Loop))]);
        fn a(w: &mut World, e: Entity) -> &mut Animator {
            w.animator_mut(e).unwrap().unwrap()
        }
        a(&mut w, e).play("a", false).unwrap();
        animate(&mut w, 0.25);
        a(&mut w, e).play("a", false).unwrap(); // already playing: keeps its position
        assert_eq!(a(&mut w, e).frame(), Some(2));
        a(&mut w, e).play("a", true).unwrap();
        assert_eq!(a(&mut w, e).frame(), Some(0));
        animate(&mut w, 0.25);
        a(&mut w, e).play("b", false).unwrap(); // switching starts the new clip from 0
        let (name, frame) = (a(&mut w, e).current_name().map(str::to_owned), a(&mut w, e).frame());
        assert_eq!((name.as_deref(), frame), (Some("b"), Some(0)));
    }

    #[test]
    fn unknown_clip_names_are_reported_with_the_available_ones() {
        let (mut w, e) = world_with(vec![("idle".into(), clip(1, 1.0, PlayMode::Loop))]);
        let err = w.animator_mut(e).unwrap().unwrap().play("run", false).unwrap_err();
        assert!(err.contains("run") && err.contains("idle"), "{err}");
    }

    #[test]
    fn stopped_animators_leave_the_sprite_alone() {
        let (mut w, e) = world_with(vec![("a".into(), clip(4, 10.0, PlayMode::Loop))]);
        w.animator_mut(e).unwrap().unwrap().play("a", false).unwrap();
        animate(&mut w, 0.15);
        w.animator_mut(e).unwrap().unwrap().stop();
        w.sprite_mut(e).unwrap().unwrap().region = Some((0.0, 0.0, 1.0, 1.0)); // user override while stopped
        animate(&mut w, 1.0);
        assert_eq!(region_of(&w, e), Some((0.0, 0.0, 1.0, 1.0)));
    }

    #[test]
    fn a_replaced_sprite_gets_the_frame_again() {
        let (mut w, e) = world_with(vec![("a".into(), clip(4, 10.0, PlayMode::Loop))]);
        w.animator_mut(e).unwrap().unwrap().play("a", false).unwrap();
        animate(&mut w, 0.15);
        let fresh = w.sprite(e).unwrap().unwrap().clone();
        w.set_sprite(e, SpriteData { region: None, ..fresh }).unwrap();
        animate(&mut w, 0.0);
        assert_eq!(region_of(&w, e), Some((8.0, 0.0, 8.0, 8.0)), "mismatch is detected and corrected");
    }

    #[test]
    fn animator_without_a_sprite_still_advances_and_finishes() {
        let mut w = World::new();
        let e = w.spawn(Transform::default());
        let mut a = Animator::new(vec![("a".into(), clip(2, 10.0, PlayMode::Once))]);
        a.play("a", false).unwrap();
        w.set_animator(e, a).unwrap();
        let events: usize = (0..10).map(|_| animate(&mut w, 0.05).events.len()).sum();
        assert_eq!(events, 1);
    }

    #[test]
    fn out_of_bounds_frames_stop_the_animation_with_an_error_instead_of_being_ignored() {
        let bad = Clip { frames: vec![(0.0, 0.0, 8.0, 8.0), (30.0, 0.0, 8.0, 8.0)], fps: 10.0, mode: PlayMode::Loop };
        let (mut w, e) = world_with(vec![("bad".into(), bad)]);
        w.animator_mut(e).unwrap().unwrap().play("bad", false).unwrap();
        assert!(animate(&mut w, 0.0).errors.is_empty());
        let report = animate(&mut w, 0.1); // reaches frame 1, which lies outside the 32x8 texture
        assert_eq!(report.errors.len(), 1);
        assert!(report.errors[0].1.contains("frame 1"), "{:?}", report.errors);
        assert!(!w.animator(e).unwrap().unwrap().playing, "stopped so the error is not repeated every frame");
        assert!(animate(&mut w, 0.1).errors.is_empty());
    }

    #[test]
    fn destroyed_entities_take_their_animator_with_them() {
        let (mut w, e) = world_with(vec![("a".into(), clip(2, 10.0, PlayMode::Loop))]);
        w.destroy(e).unwrap();
        assert!(animate(&mut w, 1.0).events.is_empty());
        assert!(w.entities_with_animator().is_empty());
    }
}
