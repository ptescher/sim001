//! The beat a window repaints to while telemetry or a game streams in on another thread.
//!
//! A timer that waits a fixed time after each repaint runs slow: the repaint's own time is added
//! to the wait, and the display then shows the frame a whole refresh later (33 ms of waiting
//! became 50 ms between frames, 20 a second). [`Beat`] waits for fixed deadlines instead, so the
//! window draws [`REPAINT_HZ`] times a second however long a repaint takes, up to the period.

use std::time::{Duration, Instant};

/// How often the console and the commander app repaint: the rate of the displays they run on.
pub const REPAINT_HZ: f64 = 60.0;

/// Deadlines one period apart. A beat that falls behind (the app was busy for more than a period)
/// starts again from now rather than repaint several times at once to catch up.
#[derive(Debug, Clone)]
pub struct Beat {
    period: Duration,
    next: Instant,
}

impl Beat {
    pub fn new(hz: f64, now: Instant) -> Beat {
        let period = Duration::from_secs_f64(1.0 / hz);
        Beat { period, next: now + period }
    }

    /// The repaints of [`REPAINT_HZ`], from now.
    pub fn repaint(now: Instant) -> Beat {
        Beat::new(REPAINT_HZ, now)
    }

    /// How long to wait, from `now`, for the next deadline; and moves on to the one after.
    pub fn wait(&mut self, now: Instant) -> Duration {
        if self.next < now {
            self.next = now;
        }
        let wait = self.next - now;
        self.next += self.period;
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn the_time_a_repaint_takes_comes_out_of_the_wait() {
        let t0 = Instant::now();
        let mut beat = Beat::new(50.0, t0);
        // The first deadline is a period away.
        assert_eq!(beat.wait(t0), 20 * MS);
        // The repaint at 20 ms took 12 ms: the next one is 8 ms away, at 40 ms, not 20 ms on.
        assert_eq!(beat.wait(t0 + 32 * MS), 8 * MS);
        assert_eq!(beat.wait(t0 + 40 * MS), 20 * MS);
    }

    #[test]
    fn a_beat_that_falls_behind_starts_again_from_now() {
        let t0 = Instant::now();
        let mut beat = Beat::new(50.0, t0);
        beat.wait(t0);
        // Busy for 100 ms past the deadline at 20 ms: repaint at once, then a period later.
        assert_eq!(beat.wait(t0 + 120 * MS), Duration::ZERO);
        assert_eq!(beat.wait(t0 + 121 * MS), 19 * MS);
    }

    #[test]
    fn the_windows_repaint_at_the_display_rate() {
        let t0 = Instant::now();
        let mut beat = Beat::repaint(t0);
        // Each repaint takes 1 ms: 60 of them still end on the second.
        let mut now = t0;
        for _ in 0..60 {
            now += beat.wait(now) + MS;
        }
        let last = (now - MS - t0).as_secs_f64();
        assert!((last - 1.0).abs() < 1e-6, "{last}");
    }
}
