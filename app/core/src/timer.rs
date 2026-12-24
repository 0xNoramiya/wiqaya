//! Counts screen time down. When it runs out, the Quran opens.

/// No keyboard or mouse for this long means nobody is at the PC.
pub const IDLE_AFTER_MS: u64 = 120_000;
/// A longer gap between two ticks means the PC slept, so only this much counts.
const MAX_STEP_MS: u64 = 15_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Running,
    Paused,
    /// Turned off in Settings. Only alarms open a reading.
    Off,
    /// The time ran out and the reading has not been finished, put off or skipped yet.
    Due,
}

#[derive(Clone, Debug)]
pub struct Timer {
    interval_ms: u64,
    left_ms: u64,
    enabled: bool,
    paused: bool,
    due: bool,
    /// Put off, so it comes back even while the timer is turned off.
    owed: bool,
}

impl Timer {
    pub fn new(interval_ms: u64) -> Self {
        let interval_ms = interval_ms.max(1);
        Self { interval_ms, left_ms: interval_ms, enabled: true, paused: false, due: false, owed: false }
    }

    pub fn phase(&self) -> Phase {
        match self {
            Self { due: true, .. } => Phase::Due,
            Self { enabled: false, owed: false, .. } => Phase::Off,
            Self { paused: true, .. } => Phase::Paused,
            _ => Phase::Running,
        }
    }

    /// Turning it back on starts from the beginning.
    pub fn enable(&mut self, on: bool) {
        if on != self.enabled {
            self.enabled = on;
            self.paused = false;
            if !self.due {
                self.restart();
            }
        }
    }

    pub fn left_ms(&self) -> u64 {
        self.left_ms
    }

    /// Minutes left, rounded up, so the last minute still reads as 1.
    pub fn minutes_left(&self) -> u64 {
        self.left_ms.div_ceil(60_000)
    }

    /// 0 at the start, 1 when the time is up.
    pub fn progress(&self) -> f32 {
        if self.phase() == Phase::Off {
            return 0.0;
        }
        1.0 - (self.left_ms as f32 / self.interval_ms as f32).clamp(0.0, 1.0)
    }

    /// Takes the time since the last tick. Returns true on the tick where the time runs out.
    pub fn tick(&mut self, elapsed_ms: u64, someone_is_here: bool) -> bool {
        if self.phase() != Phase::Running || !someone_is_here {
            return false;
        }
        self.left_ms = self.left_ms.saturating_sub(elapsed_ms.min(MAX_STEP_MS));
        self.due = self.left_ms == 0;
        self.due
    }

    pub fn toggle_pause(&mut self) {
        if matches!(self.phase(), Phase::Running | Phase::Paused) {
            self.paused = !self.paused;
        }
    }

    /// A timer that was paused stays paused.
    pub fn restart(&mut self) {
        self.left_ms = self.interval_ms;
        self.due = false;
        self.owed = false;
    }

    /// Holds the timer while someone reads, whether it ran out or they opened the page themselves.
    pub fn hold(&mut self) {
        self.due = true;
    }

    /// Puts the reading off. The rosette keeps filling over the shorter wait.
    pub fn put_off(&mut self, ms: u64) {
        self.left_ms = ms.max(1);
        self.due = false;
        self.paused = false;
        self.owed = true;
    }

    /// Changes the interval without losing the time already counted.
    pub fn set_interval(&mut self, interval_ms: u64) {
        let spent = self.interval_ms.saturating_sub(self.left_ms);
        self.interval_ms = interval_ms.max(1);
        if !self.due {
            // Keep at least a minute, so picking a shorter interval never opens the page at once.
            self.left_ms = self.interval_ms.saturating_sub(spent).max(60_000.min(self.interval_ms));
        }
    }
}

/// A reading that opens by itself waits until nobody has typed for this long.
const PAUSE_MS: u64 = 5_000;
/// It does not wait for ever.
const PATIENCE_MS: u64 = 180_000;

/// How long to wait before looking again, or `None` when this is a good moment.
pub fn wait_for_a_pause(idle_ms: u64, waited_ms: u64) -> Option<u64> {
    let pause = PAUSE_MS.saturating_sub(idle_ms).min(PATIENCE_MS.saturating_sub(waited_ms));
    (pause > 0).then_some(pause)
}

pub fn someone_is_here(idle_ms: u64, locked: bool) -> bool {
    !locked && idle_ms < IDLE_AFTER_MS
}

#[cfg(test)]
mod tests {
    use super::*;
    const MIN: u64 = 60_000;

    #[test]
    fn runs_out_once() {
        let mut t = Timer::new(10_000);
        assert!(!t.tick(5_000, true));
        assert!(t.tick(5_000, true));
        assert_eq!(t.phase(), Phase::Due);
        assert!(!t.tick(5_000, true), "a due timer must not fire again");
    }

    #[test]
    fn off_never_runs_out_but_an_alarm_can_still_hold_it() {
        let mut t = Timer::new(10_000);
        t.enable(false);
        assert_eq!(t.phase(), Phase::Off);
        assert!(!t.tick(15_000, true));
        t.toggle_pause();
        assert_eq!(t.phase(), Phase::Off);
        t.hold();
        assert_eq!(t.phase(), Phase::Due);
        t.restart();
        assert_eq!(t.phase(), Phase::Off);
        t.enable(true);
        assert_eq!((t.phase(), t.left_ms()), (Phase::Running, 10_000));
    }

    #[test]
    fn a_reading_put_off_comes_back_even_with_the_timer_off() {
        let mut t = Timer::new(100_000);
        t.enable(false);
        t.hold();
        t.put_off(10_000);
        assert_eq!(t.phase(), Phase::Running);
        assert!(t.tick(10_000, true));
        t.restart();
        assert_eq!(t.phase(), Phase::Off);
    }

    #[test]
    fn reading_does_not_undo_a_pause() {
        let mut t = Timer::new(10_000);
        t.toggle_pause();
        t.hold();
        t.restart();
        assert_eq!(t.phase(), Phase::Paused);
    }

    #[test]
    fn time_away_does_not_count() {
        let mut t = Timer::new(MIN);
        t.tick(5_000, someone_is_here(IDLE_AFTER_MS, false));
        t.tick(5_000, someone_is_here(0, true));
        assert_eq!(t.left_ms(), MIN);
    }

    #[test]
    fn sleep_does_not_use_up_the_timer() {
        let mut t = Timer::new(45 * MIN);
        t.tick(8 * 60 * MIN, true);
        assert_eq!(t.left_ms(), 45 * MIN - MAX_STEP_MS);
    }

    #[test]
    fn pause_holds_and_resume_continues() {
        let mut t = Timer::new(MIN);
        t.tick(10_000, true);
        t.toggle_pause();
        t.tick(10_000, true);
        assert_eq!(t.left_ms(), 50_000);
        t.toggle_pause();
        t.tick(10_000, true);
        assert_eq!(t.left_ms(), 40_000);
    }

    #[test]
    fn waits_for_a_pause_but_not_for_ever() {
        assert_eq!(wait_for_a_pause(200, 0), Some(4_800));
        assert_eq!(wait_for_a_pause(5_000, 0), None);
        assert_eq!(wait_for_a_pause(100, 179_000), Some(1_000));
        assert_eq!(wait_for_a_pause(0, 180_000), None);
    }

    #[test]
    fn put_off_then_due_again() {
        let mut t = Timer::new(MIN);
        for _ in 0..12 {
            t.tick(5_000, true);
        }
        assert_eq!(t.phase(), Phase::Due);
        t.put_off(10_000);
        assert!(!t.tick(5_000, true));
        assert!(t.tick(5_000, true));
    }

    #[test]
    fn new_interval_keeps_time_spent_and_never_fires_at_once() {
        let mut t = Timer::new(45 * MIN);
        for _ in 0..(20 * 12) {
            t.tick(5_000, true);
        }
        assert_eq!(t.minutes_left(), 25);
        t.set_interval(60 * MIN);
        assert_eq!(t.minutes_left(), 40);
        t.set_interval(15 * MIN);
        assert_eq!(t.minutes_left(), 1);
        assert_eq!(t.phase(), Phase::Running);
    }
}
