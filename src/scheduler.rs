//! Pure reminder scheduling logic; no Win32 dependencies.

use std::time::{Duration, Instant};

/// Scheduler state shared by the background logic.
///
/// Invariants:
/// * while paused there is no deadline,
/// * while a real reminder overlay is active there is no deadline,
/// * a deadline in the past means "due now" (used after unlock/resume so a
///   missed reminder is shown exactly once).
#[derive(Debug, Clone)]
pub struct ReminderScheduler {
    interval: Duration,
    deadline: Option<Instant>,
    paused: bool,
    overlay_active: bool,
}

impl ReminderScheduler {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            deadline: None,
            paused: false,
            overlay_active: false,
        }
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_overlay_active(&self) -> bool {
        self.overlay_active
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Starts a fresh, full interval from `now`.
    pub fn start(&mut self, now: Instant) {
        if !self.paused && !self.overlay_active {
            self.deadline = Some(now + self.interval);
        }
    }

    /// Time until the reminder is due. `Some(0)` means the reminder is due
    /// right now. `None` means nothing is scheduled (paused, overlay active or
    /// not started yet).
    pub fn time_until_due(&self, now: Instant) -> Option<Duration> {
        if self.paused || self.overlay_active {
            return None;
        }
        self.deadline
            .map(|deadline| deadline.saturating_duration_since(now))
    }

    /// True if a reminder should be shown at `now`.
    pub fn is_due(&self, now: Instant) -> bool {
        self.time_until_due(now) == Some(Duration::ZERO)
    }

    /// Marks the real reminder overlay as shown. Returns `false` if an overlay
    /// was already active.
    pub fn mark_shown(&mut self) -> bool {
        if self.overlay_active {
            return false;
        }
        self.overlay_active = true;
        self.deadline = None;
        true
    }

    /// The real reminder overlay was closed; the next reminder is a full
    /// interval away from `now`.
    pub fn overlay_closed(&mut self, now: Instant) {
        self.overlay_active = false;
        self.deadline = if self.paused {
            None
        } else {
            Some(now + self.interval)
        };
    }

    /// Pauses reminders. Returns `true` if the state changed.
    pub fn pause(&mut self) -> bool {
        if self.paused {
            return false;
        }
        self.paused = true;
        self.deadline = None;
        true
    }

    /// Resumes reminders; the next reminder is a full interval away from
    /// `now`. Returns `true` if the state changed.
    pub fn resume(&mut self, now: Instant) -> bool {
        if !self.paused {
            return false;
        }
        self.paused = false;
        if !self.overlay_active {
            self.deadline = Some(now + self.interval);
        }
        true
    }

    /// Changes the interval. A running countdown restarts as a full interval
    /// so the new value takes effect immediately and predictably.
    pub fn set_interval(&mut self, interval: Duration, now: Instant) -> bool {
        let changed = interval != self.interval;
        self.interval = interval;
        if changed && !self.paused && !self.overlay_active {
            self.deadline = Some(now + self.interval);
        }
        changed
    }
}

/// Time left until the overlay closes automatically.
pub fn overlay_remaining(opened_at: Instant, duration: Duration, now: Instant) -> Duration {
    (opened_at + duration).saturating_duration_since(now)
}

/// Whole seconds shown in the countdown; rounds up so the first visible value
/// equals the configured duration.
pub fn countdown_seconds(remaining: Duration) -> u64 {
    remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn new_scheduler_has_no_deadline_until_started() {
        let s = ReminderScheduler::new(30 * MIN);
        let now = Instant::now();
        assert_eq!(s.time_until_due(now), None);
        assert!(!s.is_due(now));
    }

    #[test]
    fn start_schedules_a_full_interval() {
        let now = Instant::now();
        let mut s = ReminderScheduler::new(30 * MIN);
        s.start(now);
        assert_eq!(s.time_until_due(now), Some(30 * MIN));
        assert!(!s.is_due(now + 29 * MIN));
        assert_eq!(s.time_until_due(now + 29 * MIN), Some(MIN));
        assert!(s.is_due(now + 30 * MIN));
        assert!(s.is_due(now + 45 * MIN));
    }

    #[test]
    fn overlay_closed_restarts_a_full_interval() {
        let t0 = Instant::now();
        let mut s = ReminderScheduler::new(30 * MIN);
        s.start(t0);
        let t_due = t0 + 30 * MIN;
        assert!(s.is_due(t_due));
        assert!(s.mark_shown());
        assert!(s.is_overlay_active());
        assert_eq!(s.time_until_due(t_due), None);
        assert!(!s.is_due(t_due + 5 * MIN));

        let t_closed = t_due + 65 * Duration::from_secs(1);
        s.overlay_closed(t_closed);
        assert!(!s.is_overlay_active());
        assert_eq!(s.time_until_due(t_closed), Some(30 * MIN));
        assert!(!s.is_due(t_closed + 29 * MIN));
        assert!(s.is_due(t_closed + 30 * MIN));
    }

    #[test]
    fn mark_shown_twice_is_rejected() {
        let now = Instant::now();
        let mut s = ReminderScheduler::new(MIN);
        s.start(now);
        assert!(s.mark_shown());
        assert!(!s.mark_shown());
    }

    #[test]
    fn pause_clears_deadline_and_resume_starts_full_interval() {
        let t0 = Instant::now();
        let mut s = ReminderScheduler::new(15 * MIN);
        s.start(t0);
        assert!(s.pause());
        assert!(!s.pause());
        assert!(s.is_paused());
        assert_eq!(s.time_until_due(t0 + 20 * MIN), None);
        assert!(!s.is_due(t0 + 20 * MIN));

        let t_resume = t0 + 45 * MIN;
        assert!(s.resume(t_resume));
        assert!(!s.resume(t_resume));
        assert_eq!(s.time_until_due(t_resume), Some(15 * MIN));
        assert!(!s.is_due(t_resume + 14 * MIN));
        assert!(s.is_due(t_resume + 15 * MIN));
    }

    #[test]
    fn set_interval_restarts_running_countdown() {
        let t0 = Instant::now();
        let mut s = ReminderScheduler::new(30 * MIN);
        s.start(t0);
        let t_change = t0 + 10 * MIN;
        assert!(s.set_interval(5 * MIN, t_change));
        assert_eq!(s.time_until_due(t_change), Some(5 * MIN));
        assert!(!s.set_interval(5 * MIN, t_change));
        assert_eq!(s.time_until_due(t_change), Some(5 * MIN));
    }

    #[test]
    fn set_interval_while_paused_does_not_schedule_anything() {
        let t0 = Instant::now();
        let mut s = ReminderScheduler::new(30 * MIN);
        s.start(t0);
        s.pause();
        assert!(s.set_interval(10 * MIN, t0));
        assert_eq!(s.time_until_due(t0), None);
        assert!(s.resume(t0));
        assert_eq!(s.time_until_due(t0), Some(10 * MIN));
    }

    #[test]
    fn overdue_deadline_stays_due_until_shown_once() {
        let t0 = Instant::now();
        let mut s = ReminderScheduler::new(30 * MIN);
        s.start(t0);
        // The timer fired while the session was locked: nothing was shown, the
        // deadline stays in the past.
        let t_after_lock = t0 + 120 * MIN;
        assert!(s.is_due(t_after_lock));
        assert_eq!(s.time_until_due(t_after_lock), Some(Duration::ZERO));
        // After unlock the reminder is shown exactly once ...
        assert!(s.mark_shown());
        s.overlay_closed(t_after_lock);
        // ... and the next one is a full interval later, not a catch-up burst.
        assert!(!s.is_due(t_after_lock));
        assert_eq!(s.time_until_due(t_after_lock), Some(30 * MIN));
    }

    #[test]
    fn fine_ticks_change_countdown_once_per_whole_second() {
        let opened = Instant::now();
        let duration = Duration::from_secs(10);
        let mut seen = vec![countdown_seconds(overlay_remaining(
            opened, duration, opened,
        ))];
        for step in 1..=50 {
            let now = opened + Duration::from_millis(step * 200);
            let value = countdown_seconds(overlay_remaining(opened, duration, now));
            if value != *seen.last().unwrap() {
                seen.push(value);
            }
            assert_eq!(
                overlay_remaining(opened, duration, now).is_zero(),
                step >= 50
            );
        }
        assert_eq!(seen, vec![10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0]);
    }

    #[test]
    fn overlay_remaining_and_countdown_seconds() {
        let opened = Instant::now();
        let duration = Duration::from_secs(60);
        assert_eq!(
            countdown_seconds(overlay_remaining(opened, duration, opened)),
            60
        );
        let after_one = opened + Duration::from_millis(1000);
        assert_eq!(
            countdown_seconds(overlay_remaining(opened, duration, after_one)),
            59
        );
        let almost = opened + Duration::from_millis(59_001);
        assert_eq!(
            countdown_seconds(overlay_remaining(opened, duration, almost)),
            1
        );
        let finished = opened + duration;
        assert_eq!(
            overlay_remaining(opened, duration, finished),
            Duration::ZERO
        );
        let late = opened + duration + Duration::from_secs(5);
        assert_eq!(overlay_remaining(opened, duration, late), Duration::ZERO);
    }
}
