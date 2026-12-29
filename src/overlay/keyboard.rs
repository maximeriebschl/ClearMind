//! Hold-to-confirm logic for the space bar.
//!
//! The overlay keeps the space bar held for [`HOLD_DURATION`] (10 seconds) to
//! dismiss the reminder. This module contains the timing state machine without
//! any Win32 dependency. Key events are only ever delivered to the focused
//! overlay window; there is no global keyboard hook and no key is stored.

use std::time::{Duration, Instant};

/// Time the space bar has to be held continuously.
pub const HOLD_DURATION: Duration = Duration::from_secs(10);

/// Result of a `WM_KEYDOWN` for the space bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyDownOutcome {
    /// The hold started now.
    Started,
    /// A hold is already running; repeated key-down events are ignored.
    AlreadyHolding,
    /// An auto-repeat event without a preceding key-down; ignored so that a
    /// stray repeat can never start a hold on its own.
    IgnoredRepeat,
}

/// Result of a `WM_KEYUP` for the space bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyUpOutcome {
    /// The key was held for at least [`HOLD_DURATION`]; the overlay may close.
    Completed,
    /// The key was released too early; progress is reset.
    Cancelled,
    /// No hold was active (for example a stale key-up after completion).
    NotHolding,
}

#[derive(Debug, Default, Clone)]
pub struct HoldTracker {
    started_at: Option<Instant>,
}

impl HoldTracker {
    pub fn new() -> Self {
        Self { started_at: None }
    }

    pub fn is_holding(&self) -> bool {
        self.started_at.is_some()
    }

    /// Handles a space key-down event. `is_repeat` must be true when the
    /// key-down originates from keyboard auto-repeat (bit 30 of `lParam`).
    pub fn key_down(&mut self, now: Instant, is_repeat: bool) -> KeyDownOutcome {
        if self.started_at.is_some() {
            return KeyDownOutcome::AlreadyHolding;
        }
        if is_repeat {
            return KeyDownOutcome::IgnoredRepeat;
        }
        self.started_at = Some(now);
        KeyDownOutcome::Started
    }

    /// Handles a space key-up event. A hold of at least [`HOLD_DURATION`]
    /// completes, anything shorter cancels and resets the progress.
    pub fn key_up(&mut self, now: Instant) -> KeyUpOutcome {
        match self.started_at.take() {
            None => KeyUpOutcome::NotHolding,
            Some(start) if now.saturating_duration_since(start) >= HOLD_DURATION => {
                KeyUpOutcome::Completed
            }
            Some(_) => KeyUpOutcome::Cancelled,
        }
    }

    /// Resets any running hold (focus loss, overlay closed, lock).
    pub fn cancel(&mut self) {
        self.started_at = None;
    }

    /// Progress while holding, clamped to `0..=HOLD_DURATION`. `None` when no
    /// hold is active.
    pub fn progress(&self, now: Instant) -> Option<Duration> {
        self.started_at
            .map(|start| now.saturating_duration_since(start).min(HOLD_DURATION))
    }

    /// Progress as a fraction in `0.0..=1.0`.
    pub fn progress_fraction(&self, now: Instant) -> Option<f32> {
        self.progress(now)
            .map(|elapsed| (elapsed.as_secs_f32() / HOLD_DURATION.as_secs_f32()).clamp(0.0, 1.0))
    }

    /// Called by the progress timer. Returns `true` once the hold duration is
    /// reached and resets the tracker. This guarantees completion even if the
    /// `WM_KEYUP` message was lost, so the overlay can never stay blocked.
    pub fn tick(&mut self, now: Instant) -> bool {
        match self.started_at {
            Some(start) if now.saturating_duration_since(start) >= HOLD_DURATION => {
                self.started_at = None;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holding_for_ten_seconds_completes_on_key_up() {
        let t0 = Instant::now();
        let mut tracker = HoldTracker::new();
        assert_eq!(tracker.key_down(t0, false), KeyDownOutcome::Started);
        assert!(tracker.is_holding());
        assert_eq!(tracker.progress(t0), Some(Duration::ZERO));
        assert_eq!(
            tracker.progress(t0 + Duration::from_secs(5)),
            Some(Duration::from_secs(5))
        );
        assert_eq!(
            tracker.progress(t0 + Duration::from_secs(12)),
            Some(HOLD_DURATION)
        );
        assert_eq!(
            tracker.key_up(t0 + Duration::from_secs(10)),
            KeyUpOutcome::Completed
        );
        assert!(!tracker.is_holding());
        assert_eq!(tracker.progress(t0 + Duration::from_secs(10)), None);
    }

    #[test]
    fn early_release_resets_progress() {
        let t0 = Instant::now();
        let mut tracker = HoldTracker::new();
        tracker.key_down(t0, false);
        assert_eq!(
            tracker.key_up(t0 + Duration::from_millis(9_999)),
            KeyUpOutcome::Cancelled
        );
        assert!(!tracker.is_holding());
        assert_eq!(tracker.progress(t0 + Duration::from_secs(5)), None);
        // Pressing again starts from zero.
        let t1 = t0 + Duration::from_secs(6);
        assert_eq!(tracker.key_down(t1, false), KeyDownOutcome::Started);
        assert_eq!(tracker.progress(t1), Some(Duration::ZERO));
        assert_eq!(
            tracker.key_up(t1 + Duration::from_secs(9)),
            KeyUpOutcome::Cancelled
        );
    }

    #[test]
    fn repeated_key_down_does_not_restart_the_timer() {
        let t0 = Instant::now();
        let mut tracker = HoldTracker::new();
        tracker.key_down(t0, false);
        assert_eq!(
            tracker.key_down(t0 + Duration::from_secs(4), true),
            KeyDownOutcome::AlreadyHolding
        );
        assert_eq!(
            tracker.progress(t0 + Duration::from_secs(5)),
            Some(Duration::from_secs(5))
        );
        assert_eq!(
            tracker.key_up(t0 + Duration::from_secs(10)),
            KeyUpOutcome::Completed
        );
    }

    #[test]
    fn key_up_without_press_is_ignored() {
        let mut tracker = HoldTracker::new();
        assert_eq!(tracker.key_up(Instant::now()), KeyUpOutcome::NotHolding);
        assert!(!tracker.tick(Instant::now()));
    }

    #[test]
    fn stray_repeat_never_starts_a_hold() {
        let now = Instant::now();
        let mut tracker = HoldTracker::new();
        assert_eq!(tracker.key_down(now, true), KeyDownOutcome::IgnoredRepeat);
        assert!(!tracker.is_holding());
        assert!(!tracker.tick(now + Duration::from_secs(10)));
    }

    #[test]
    fn focus_loss_cancels_the_hold() {
        let t0 = Instant::now();
        let mut tracker = HoldTracker::new();
        tracker.key_down(t0, false);
        tracker.cancel();
        assert!(!tracker.is_holding());
        assert_eq!(tracker.progress(t0 + Duration::from_secs(3)), None);
        // A later key-up (delivered after focus returns) does nothing.
        assert_eq!(
            tracker.key_up(t0 + Duration::from_secs(4)),
            KeyUpOutcome::NotHolding
        );
        assert!(!tracker.tick(t0 + Duration::from_secs(20)));
    }

    #[test]
    fn tick_completes_hold_even_if_key_up_was_lost() {
        let t0 = Instant::now();
        let mut tracker = HoldTracker::new();
        tracker.key_down(t0, false);
        assert!(!tracker.tick(t0 + Duration::from_millis(9_900)));
        assert!(tracker.is_holding());
        assert!(tracker.tick(t0 + Duration::from_secs(10)));
        assert!(!tracker.is_holding());
        // Only completes once; a stale key-up afterwards is harmless.
        assert!(!tracker.tick(t0 + Duration::from_secs(11)));
        assert_eq!(tracker.key_up(t1(t0)), KeyUpOutcome::NotHolding);
    }

    fn t1(t0: Instant) -> Instant {
        t0 + Duration::from_secs(11)
    }

    #[test]
    fn progress_fraction_is_clamped() {
        let t0 = Instant::now();
        let mut tracker = HoldTracker::new();
        assert_eq!(tracker.progress_fraction(t0), None);
        tracker.key_down(t0, false);
        assert_eq!(tracker.progress_fraction(t0), Some(0.0));
        let half = tracker
            .progress_fraction(t0 + Duration::from_secs(5))
            .unwrap();
        assert!((half - 0.5).abs() < 0.001);
        assert_eq!(
            tracker.progress_fraction(t0 + Duration::from_secs(30)),
            Some(1.0)
        );
    }
}
