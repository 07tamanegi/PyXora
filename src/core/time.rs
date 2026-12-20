//! Fixed-timestep clock (spec §6.2 / §6.4).
//!
//! Time is measured in seconds. Raw delta time is clamped to `max_dt` so that a
//! stalled window or a long pause cannot cause a "spiral of death".

pub const FIXED_DT: f64 = 1.0 / 60.0;
pub const MAX_DT: f64 = 0.25;

#[derive(Debug, Clone)]
pub struct FixedClock {
    fixed_dt: f64,
    max_dt: f64,
    accumulator: f64,
}

/// Result of advancing the clock by one rendered frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameTiming {
    /// Number of fixed updates to run this frame.
    pub fixed_steps: u32,
    /// Clamped frame delta time in seconds.
    pub dt: f64,
    /// Interpolation factor in `[0, 1)` for rendering between fixed steps.
    pub alpha: f64,
}

impl Default for FixedClock {
    fn default() -> Self {
        Self::new(FIXED_DT, MAX_DT)
    }
}

impl FixedClock {
    pub fn new(fixed_dt: f64, max_dt: f64) -> Self {
        assert!(fixed_dt > 0.0 && max_dt >= fixed_dt);
        Self { fixed_dt, max_dt, accumulator: 0.0 }
    }

    pub fn fixed_dt(&self) -> f64 {
        self.fixed_dt
    }

    pub fn advance(&mut self, raw_dt: f64) -> FrameTiming {
        let dt = if raw_dt.is_finite() { raw_dt.clamp(0.0, self.max_dt) } else { 0.0 };
        self.accumulator += dt;
        let mut steps = 0u32;
        while self.accumulator >= self.fixed_dt {
            self.accumulator -= self.fixed_dt;
            steps += 1;
        }
        FrameTiming { fixed_steps: steps, dt, alpha: self.accumulator / self.fixed_dt }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulates_fixed_steps() {
        let mut c = FixedClock::default();
        let t = c.advance(FIXED_DT * 2.5);
        assert_eq!(t.fixed_steps, 2);
        assert!((t.alpha - 0.5).abs() < 1e-9);
    }

    #[test]
    fn small_dt_runs_no_step_then_catches_up() {
        let mut c = FixedClock::default();
        assert_eq!(c.advance(FIXED_DT * 0.6).fixed_steps, 0);
        assert_eq!(c.advance(FIXED_DT * 0.6).fixed_steps, 1);
    }

    #[test]
    fn clamps_large_dt() {
        let mut c = FixedClock::default();
        let t = c.advance(10.0);
        assert_eq!(t.dt, MAX_DT);
        assert!(t.fixed_steps as f64 * FIXED_DT <= MAX_DT + 1e-9);
    }

    #[test]
    fn rejects_negative_and_nan() {
        let mut c = FixedClock::default();
        assert_eq!(c.advance(-1.0).dt, 0.0);
        assert_eq!(c.advance(f64::NAN).dt, 0.0);
    }
}
