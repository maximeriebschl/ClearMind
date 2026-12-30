//! Platform-independent application state and overlay scheduling.

use std::time::{Duration, Instant};

use crate::config::Settings;
use crate::scheduler::{countdown_seconds, overlay_remaining, ReminderScheduler};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    /// Regular reminder driven by the scheduler.
    Reminder,
    /// Manual test triggered from the settings window or tray menu; does not
    /// touch the reminder schedule.
    Test,
}

/// Everything the Win32 layer needs to create the overlay windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayPlan {
    pub kind: OverlayKind,
    pub text: String,
    pub duration: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveOverlay {
    kind: OverlayKind,
    opened_at: Instant,
    duration: Duration,
}

/// Result of a one-second overlay tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayTick {
    /// No overlay is active.
    Idle,
    /// Overlay stays open; `n` seconds remain until automatic closure.
    Remaining(u64),
    /// The overlay reached its display duration and must be closed now.
    Closed(OverlayKind),
}

/// Which parts of the settings changed in [`AppCore::apply_settings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsOutcome {
    /// Effective settings differ from before (includes pause flag state).
    pub settings_changed: bool,
    pub interval_changed: bool,
    pub start_with_windows_changed: bool,
}

/// Formats a remaining time as `MM:SS` for the settings window (rounds up to
/// full seconds, minutes are not capped at 60).
pub fn format_countdown(remaining: Duration) -> String {
    let total = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// State shown in the settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusSnapshot {
    pub paused: bool,
    pub locked: bool,
    pub overlay_active: bool,
    /// Time until the next reminder, `None` when paused, locked or an overlay
    /// is currently visible.
    pub next_reminder: Option<Duration>,
}

/// A lock or suspend break at least this long counts as a real break: the
/// next reminder is a full interval after returning.
const BREAK_RESET_THRESHOLD: Duration = Duration::from_secs(5 * 60);

#[derive(Debug)]
pub struct AppCore {
    settings: Settings,
    scheduler: ReminderScheduler,
    locked: bool,
    /// Earliest lock or suspend timestamp of the current break.
    break_since: Option<Instant>,
    overlay: Option<ActiveOverlay>,
}

impl AppCore {
    /// Creates the core from persisted settings. A running reminder interval
    /// starts at `now`; when the saved state is paused no timer is scheduled.
    pub fn new(settings: Settings, now: Instant) -> Self {
        let mut scheduler = ReminderScheduler::new(settings.interval());
        if settings.paused {
            scheduler.pause();
        } else {
            scheduler.start(now);
        }
        Self {
            settings,
            scheduler,
            locked: false,
            break_since: None,
            overlay: None,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn scheduler(&self) -> &ReminderScheduler {
        &self.scheduler
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn overlay_kind(&self) -> Option<OverlayKind> {
        self.overlay.as_ref().map(|overlay| overlay.kind)
    }

    pub fn is_overlay_active(&self) -> bool {
        self.overlay.is_some()
    }

    /// Snapshot for the settings window and tray.
    pub fn status(&self, now: Instant) -> StatusSnapshot {
        StatusSnapshot {
            paused: self.scheduler.is_paused(),
            locked: self.locked,
            overlay_active: self.overlay.is_some(),
            next_reminder: self.timer_wait(now),
        }
    }

    /// How long the reminder timer should run. `Some(Duration::ZERO)` means a
    /// reminder is due right now and should be shown immediately, `None`
    /// means no timer must be armed.
    pub fn timer_wait(&self, now: Instant) -> Option<Duration> {
        if self.locked || self.overlay.is_some() {
            return None;
        }
        self.scheduler.time_until_due(now)
    }

    /// The single-shot reminder timer fired. Returns the overlay to show, if
    /// any. The scheduler deadline is left untouched when the reminder cannot
    /// be shown (locked, overlay busy, paused) or is not due yet.
    pub fn reminder_timer_fired(&mut self, now: Instant) -> Option<OverlayPlan> {
        if self.locked
            || self.overlay.is_some()
            || self.scheduler.is_paused()
            || !self.scheduler.is_due(now)
        {
            return None;
        }
        self.scheduler.mark_shown();
        let plan = OverlayPlan {
            kind: OverlayKind::Reminder,
            text: self.settings.reminder_text.clone(),
            duration: self.settings.overlay_duration(),
        };
        self.overlay = Some(ActiveOverlay {
            kind: OverlayKind::Reminder,
            opened_at: now,
            duration: plan.duration,
        });
        Some(plan)
    }

    /// Shows the test overlay with the given text and duration. The reminder
    /// schedule is not modified. Returns `None` if an overlay is already open.
    pub fn show_test_overlay(
        &mut self,
        now: Instant,
        text: String,
        duration: Duration,
    ) -> Option<OverlayPlan> {
        if self.overlay.is_some() {
            return None;
        }
        let plan = OverlayPlan {
            kind: OverlayKind::Test,
            text,
            duration,
        };
        self.overlay = Some(ActiveOverlay {
            kind: OverlayKind::Test,
            opened_at: now,
            duration,
        });
        Some(plan)
    }

    /// One-second tick while an overlay is visible.
    pub fn overlay_tick(&mut self, now: Instant) -> OverlayTick {
        let Some(overlay) = self.overlay.as_ref() else {
            return OverlayTick::Idle;
        };
        let remaining = overlay_remaining(overlay.opened_at, overlay.duration, now);
        if remaining.is_zero() {
            let kind = overlay.kind;
            self.finish_overlay(now);
            OverlayTick::Closed(kind)
        } else {
            OverlayTick::Remaining(countdown_seconds(remaining))
        }
    }

    /// Time left until the active overlay closes automatically.
    pub fn overlay_remaining(&self, now: Instant) -> Option<Duration> {
        self.overlay
            .as_ref()
            .map(|overlay| overlay_remaining(overlay.opened_at, overlay.duration, now))
    }

    /// Closes the overlay because the user held the space bar long enough.
    pub fn dismiss_overlay(&mut self, now: Instant) -> Option<OverlayKind> {
        let overlay = self.overlay.take()?;
        if overlay.kind == OverlayKind::Reminder {
            self.scheduler.overlay_closed(now);
        }
        Some(overlay.kind)
    }

    fn finish_overlay(&mut self, now: Instant) {
        if let Some(overlay) = self.overlay.take() {
            if overlay.kind == OverlayKind::Reminder {
                self.scheduler.overlay_closed(now);
            }
        }
    }

    /// Pauses reminders and persists the flag in the in-memory settings.
    pub fn pause(&mut self, _now: Instant) -> bool {
        if self.scheduler.pause() {
            self.settings.paused = true;
            true
        } else {
            false
        }
    }

    /// Resumes reminders with a fresh, full interval.
    pub fn resume(&mut self, now: Instant) -> bool {
        if self.scheduler.resume(now) {
            self.settings.paused = false;
            true
        } else {
            false
        }
    }

    fn record_break_start(&mut self, now: Instant) {
        self.break_since = Some(self.break_since.map_or(now, |since| since.min(now)));
    }

    fn finish_break(&mut self, now: Instant) {
        let Some(since) = self.break_since.take() else {
            return;
        };
        if now.saturating_duration_since(since) >= BREAK_RESET_THRESHOLD {
            // `start` ignores paused and active-overlay states, so pause stays
            // pause and a visible overlay keeps its schedule.
            self.scheduler.start(now);
        }
    }

    /// Session was locked: no reminder may be shown on the secure desktop. An
    /// overlay that is currently visible is cancelled. Returns the kind of the
    /// cancelled overlay so the Win32 layer can destroy its windows.
    pub fn on_session_lock(&mut self, now: Instant) -> Option<OverlayKind> {
        if self.locked {
            return None;
        }
        self.locked = true;
        self.record_break_start(now);
        self.dismiss_overlay(now)
    }

    /// Session was unlocked. A break of at least five minutes starts a full
    /// new interval; shorter breaks keep the existing schedule. The caller
    /// must resynchronise the timer with [`AppCore::timer_wait`].
    pub fn on_session_unlock(&mut self, now: Instant) {
        self.locked = false;
        self.finish_break(now);
    }

    /// The system is suspending. The timestamp is recorded so the resume can
    /// tell a short sleep from a real break.
    pub fn on_suspend(&mut self, now: Instant) {
        self.record_break_start(now);
    }

    /// The system resumed. A break of at least five minutes starts a full new
    /// interval; shorter breaks keep the existing schedule. While the session
    /// is still locked the elapsed time is accounted for at unlock instead.
    pub fn on_resume(&mut self, now: Instant) {
        if !self.locked {
            self.finish_break(now);
        }
    }

    /// Applies validated settings from the settings window. The pause flag is
    /// owned by the scheduler and therefore preserved from the current state.
    pub fn apply_settings(&mut self, new: Settings, now: Instant) -> SettingsOutcome {
        let old = self.settings.clone();
        let mut next = new;
        next.paused = old.paused;
        let settings_changed = next != old;
        let interval_changed = next.interval_minutes != old.interval_minutes;
        let start_with_windows_changed = next.start_with_windows != old.start_with_windows;
        if interval_changed {
            self.scheduler.set_interval(next.interval(), now);
        }
        self.settings = next;
        SettingsOutcome {
            settings_changed,
            interval_changed,
            start_with_windows_changed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core() -> AppCore {
        AppCore::new(Settings::default(), Instant::now())
    }

    #[test]
    fn countdown_formatting() {
        assert_eq!(format_countdown(Duration::from_secs(0)), "00:00");
        assert_eq!(format_countdown(Duration::from_millis(1)), "00:01");
        assert_eq!(format_countdown(Duration::from_secs(59)), "00:59");
        assert_eq!(format_countdown(Duration::from_secs(60)), "01:00");
        assert_eq!(format_countdown(Duration::from_secs(30 * 60)), "30:00");
        assert_eq!(format_countdown(Duration::from_secs(240 * 60)), "240:00");
        assert_eq!(format_countdown(Duration::from_millis(61_500)), "01:02");
    }

    #[test]
    fn new_core_starts_full_interval() {
        let now = Instant::now();
        let core = AppCore::new(Settings::default(), now);
        assert_eq!(core.timer_wait(now), Some(Duration::from_secs(30 * 60)));
        assert!(!core.is_overlay_active());
    }

    #[test]
    fn new_core_honours_persisted_pause() {
        let now = Instant::now();
        let settings = Settings {
            paused: true,
            ..Settings::default()
        };
        let core = AppCore::new(settings, now);
        assert!(core.scheduler().is_paused());
        assert_eq!(core.timer_wait(now), None);
    }

    #[test]
    fn reminder_flow_restarts_interval_after_auto_close() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        let due = t0 + Duration::from_secs(30 * 60);
        assert!(core
            .reminder_timer_fired(due - Duration::from_secs(1))
            .is_none());

        let plan = core.reminder_timer_fired(due).expect("reminder due");
        assert_eq!(plan.kind, OverlayKind::Reminder);
        assert_eq!(plan.duration, Duration::from_secs(60));
        assert_eq!(core.overlay_kind(), Some(OverlayKind::Reminder));
        // No timer while the overlay is visible.
        assert_eq!(core.timer_wait(due + Duration::from_secs(5)), None);

        // Tick every second; still open shortly before the duration elapses.
        assert_eq!(
            core.overlay_tick(due + Duration::from_millis(500)),
            OverlayTick::Remaining(60)
        );
        assert_eq!(
            core.overlay_tick(due + Duration::from_secs(59)),
            OverlayTick::Remaining(1)
        );
        let closed_at = due + Duration::from_secs(60);
        assert_eq!(
            core.overlay_tick(closed_at),
            OverlayTick::Closed(OverlayKind::Reminder)
        );
        assert!(!core.is_overlay_active());
        // New full interval after the overlay was closed.
        assert_eq!(
            core.timer_wait(closed_at),
            Some(Duration::from_secs(30 * 60))
        );
        assert_eq!(
            core.timer_wait(closed_at + Duration::from_secs(29 * 60)),
            Some(Duration::from_secs(60))
        );
        assert!(core
            .reminder_timer_fired(closed_at + Duration::from_secs(29 * 60))
            .is_none());
    }

    #[test]
    fn failed_overlay_dismissal_schedules_a_fresh_interval() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        let due = t0 + Duration::from_secs(30 * 60);
        core.reminder_timer_fired(due).unwrap();
        // Overlay creation failed right when the reminder became due.
        assert_eq!(core.dismiss_overlay(due), Some(OverlayKind::Reminder));
        // The timer must be re-armed for a full interval, never immediately due.
        assert_eq!(core.timer_wait(due), Some(Duration::from_secs(30 * 60)));
        assert!(core.reminder_timer_fired(due).is_none());
    }

    #[test]
    fn dismiss_by_hold_restarts_interval() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        let due = t0 + Duration::from_secs(30 * 60);
        core.reminder_timer_fired(due).unwrap();
        let held = due + Duration::from_secs(10);
        assert_eq!(core.dismiss_overlay(held), Some(OverlayKind::Reminder));
        assert!(!core.is_overlay_active());
        // A second dismiss is a no-op.
        assert_eq!(core.dismiss_overlay(held), None);
        assert_eq!(core.timer_wait(held), Some(Duration::from_secs(30 * 60)));
    }

    #[test]
    fn test_overlay_does_not_touch_schedule_and_real_reminder_follows() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        let deadline = t0 + Duration::from_secs(30 * 60);
        // Test overlay opened shortly before the real reminder is due.
        let opened = deadline - Duration::from_secs(3);
        let plan = core
            .show_test_overlay(opened, "Test".into(), Duration::from_secs(60))
            .unwrap();
        assert_eq!(plan.kind, OverlayKind::Test);
        // While the test overlay is open the real reminder cannot be shown.
        assert!(core.reminder_timer_fired(deadline).is_none());
        assert_eq!(core.timer_wait(deadline), None);
        // Test overlay auto-closes after 60 s; the overdue reminder follows once.
        let closed = opened + Duration::from_secs(60);
        assert_eq!(
            core.overlay_tick(closed),
            OverlayTick::Closed(OverlayKind::Test)
        );
        assert_eq!(core.timer_wait(closed), Some(Duration::ZERO));
        let plan = core.reminder_timer_fired(closed).unwrap();
        assert_eq!(plan.kind, OverlayKind::Reminder);
    }

    #[test]
    fn test_overlay_dismiss_keeps_original_deadline() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        let opened = t0 + Duration::from_secs(10);
        core.show_test_overlay(opened, "Test".into(), Duration::from_secs(60))
            .unwrap();
        let dismissed = opened + Duration::from_secs(5);
        assert_eq!(core.dismiss_overlay(dismissed), Some(OverlayKind::Test));
        assert_eq!(
            core.timer_wait(dismissed),
            Some(Duration::from_secs(30 * 60 - 15))
        );
    }

    #[test]
    fn test_overlay_is_rejected_while_another_overlay_is_open() {
        let now = Instant::now();
        let mut core = core();
        assert!(core
            .show_test_overlay(now, "A".into(), Duration::from_secs(10))
            .is_some());
        assert!(core
            .show_test_overlay(now, "B".into(), Duration::from_secs(10))
            .is_none());
    }

    #[test]
    fn pause_and_resume() {
        let t0 = Instant::now();
        let mut core = core();
        assert!(core.pause(t0 + Duration::from_secs(60)));
        assert!(core.settings().paused);
        assert!(!core.pause(t0 + Duration::from_secs(61)));
        assert_eq!(core.timer_wait(t0 + Duration::from_secs(40 * 60)), None);
        let resume_at = t0 + Duration::from_secs(60 * 60);
        assert!(core.resume(resume_at));
        assert!(!core.settings().paused);
        assert_eq!(
            core.timer_wait(resume_at),
            Some(Duration::from_secs(30 * 60))
        );
    }

    #[test]
    fn lock_cancels_overlay_and_long_unlock_starts_fresh_interval() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        let due = t0 + Duration::from_secs(30 * 60);
        let lock_at = due + Duration::from_secs(3);
        core.reminder_timer_fired(due).unwrap();
        assert_eq!(core.on_session_lock(lock_at), Some(OverlayKind::Reminder));
        assert!(core.is_locked());
        assert!(!core.is_overlay_active());
        // No timers and no overdue reminder loop while locked.
        assert_eq!(core.timer_wait(lock_at + Duration::from_secs(10)), None);
        assert!(core
            .reminder_timer_fired(lock_at + Duration::from_secs(10))
            .is_none());

        let unlock = lock_at + Duration::from_secs(3600);
        core.on_session_unlock(unlock);
        // A lock of at least five minutes counts as a real break: the next
        // reminder is a full interval after unlock, not an overdue reminder.
        assert_eq!(core.timer_wait(unlock), Some(Duration::from_secs(30 * 60)));
        assert!(core.reminder_timer_fired(unlock).is_none());
        assert_eq!(
            core.timer_wait(unlock + Duration::from_secs(29 * 60)),
            Some(Duration::from_secs(60))
        );
    }

    #[test]
    fn lock_before_deadline_short_lock_keeps_deadline_and_shows_late_reminder() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        let lock_at = t0 + Duration::from_secs(29 * 60);
        assert_eq!(core.on_session_lock(lock_at), None);
        // While locked nothing is scheduled.
        assert_eq!(core.timer_wait(lock_at + Duration::from_secs(90)), None);
        // Timer fires while locked: ignored, deadline stays.
        assert!(core
            .reminder_timer_fired(lock_at + Duration::from_secs(60))
            .is_none());
        let unlock = lock_at + Duration::from_secs(120);
        core.on_session_unlock(unlock);
        // The lock was shorter than five minutes: the overdue reminder follows.
        assert_eq!(core.timer_wait(unlock), Some(Duration::ZERO));
        assert!(core.reminder_timer_fired(unlock).is_some());
        // Only one reminder, no burst.
        assert!(core.reminder_timer_fired(unlock).is_none());
    }

    #[test]
    fn unlock_before_deadline_continues_remaining_time() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        let lock_at = t0 + Duration::from_secs(10 * 60);
        core.on_session_lock(lock_at);
        let unlock = lock_at + Duration::from_secs(4 * 60);
        core.on_session_unlock(unlock);
        assert_eq!(core.timer_wait(unlock), Some(Duration::from_secs(16 * 60)));
        assert!(core.reminder_timer_fired(unlock).is_none());
    }

    #[test]
    fn exactly_five_minutes_away_resets_the_interval() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        core.on_suspend(t0 + Duration::from_secs(10 * 60));
        let resume = t0 + Duration::from_secs(15 * 60);
        core.on_resume(resume);
        assert_eq!(core.timer_wait(resume), Some(Duration::from_secs(30 * 60)));
        assert!(core.reminder_timer_fired(resume).is_none());
    }

    #[test]
    fn short_suspend_keeps_schedule_and_long_suspend_resets_interval() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        core.on_suspend(t0 + Duration::from_secs(10 * 60));
        let short_resume = t0 + Duration::from_secs(14 * 60);
        core.on_resume(short_resume);
        assert_eq!(
            core.timer_wait(short_resume),
            Some(Duration::from_secs(16 * 60))
        );

        core.on_suspend(t0 + Duration::from_secs(28 * 60));
        let long_resume = t0 + Duration::from_secs(34 * 60);
        core.on_resume(long_resume);
        assert_eq!(
            core.timer_wait(long_resume),
            Some(Duration::from_secs(30 * 60))
        );
        assert!(core.reminder_timer_fired(long_resume).is_none());
    }

    #[test]
    fn break_timestamp_keeps_the_earlier_lock_or_suspend() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        core.on_session_lock(t0 + Duration::from_secs(10 * 60));
        core.on_suspend(t0 + Duration::from_secs(12 * 60));
        // Resume while still locked must not finish the break early.
        core.on_resume(t0 + Duration::from_secs(14 * 60));
        assert!(core.is_locked());
        let unlock = t0 + Duration::from_secs(15 * 60);
        core.on_session_unlock(unlock);
        assert_eq!(core.timer_wait(unlock), Some(Duration::from_secs(30 * 60)));
    }

    #[test]
    fn long_break_keeps_paused_state() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        core.pause(t0);
        core.on_session_lock(t0 + Duration::from_secs(60));
        let unlock = t0 + Duration::from_secs(60 * 60);
        core.on_session_unlock(unlock);
        assert!(core.scheduler().is_paused());
        assert_eq!(core.timer_wait(unlock), None);
        assert!(core.reminder_timer_fired(unlock).is_none());
    }

    #[test]
    fn resume_from_short_sleep_reevaluates_overdue_reminder() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        core.on_suspend(t0 + Duration::from_secs(29 * 60));
        let wake = t0 + Duration::from_secs(32 * 60);
        core.on_resume(wake);
        // Less than five minutes of sleep: current overdue behaviour applies.
        assert_eq!(core.timer_wait(wake), Some(Duration::ZERO));
        assert!(core.reminder_timer_fired(wake).is_some());
        assert!(core.reminder_timer_fired(wake).is_none());
    }

    #[test]
    fn resume_from_sleep_with_overlay_open_closes_it_if_expired() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        let due = t0 + Duration::from_secs(30 * 60);
        core.reminder_timer_fired(due).unwrap();
        let wake = due + Duration::from_secs(600);
        assert_eq!(core.overlay_remaining(wake), Some(Duration::ZERO));
        assert_eq!(
            core.overlay_tick(wake),
            OverlayTick::Closed(OverlayKind::Reminder)
        );
        assert_eq!(core.timer_wait(wake), Some(Duration::from_secs(30 * 60)));
    }

    #[test]
    fn apply_settings_restarts_interval_and_preserves_pause_flag() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        core.pause(t0);
        let change_at = t0 + Duration::from_secs(5);
        let mut new = Settings {
            interval_minutes: 15,
            overlay_duration_seconds: 20,
            reminder_text: "Neu".into(),
            start_with_windows: true,
            paused: false, // stale value from the form must be ignored
        };
        new.overlay_duration_seconds = 20;
        let outcome = core.apply_settings(new.clone(), change_at);
        assert!(outcome.settings_changed);
        assert!(outcome.interval_changed);
        assert!(outcome.start_with_windows_changed);
        assert!(core.settings().paused);
        assert_eq!(core.settings().overlay_duration_seconds, 20);
        // Still paused: no timer despite the new interval.
        assert_eq!(core.timer_wait(change_at), None);

        core.resume(change_at);
        assert_eq!(
            core.timer_wait(change_at),
            Some(Duration::from_secs(15 * 60))
        );

        // Saving identical settings reports no change and does not move the deadline.
        let later = change_at + Duration::from_secs(60);
        let mut same = core.settings().clone();
        same.paused = false;
        let outcome = core.apply_settings(same, later);
        assert!(!outcome.settings_changed);
        assert!(!outcome.interval_changed);
        assert_eq!(core.timer_wait(later), Some(Duration::from_secs(14 * 60)));
    }

    #[test]
    fn new_reminder_uses_current_duration_and_text() {
        let t0 = Instant::now();
        let mut core = AppCore::new(Settings::default(), t0);
        let new = Settings {
            interval_minutes: 1,
            overlay_duration_seconds: 10,
            reminder_text: "Kurz durchatmen.".into(),
            ..Settings::default()
        };
        core.apply_settings(new, t0);
        let due = t0 + Duration::from_secs(60);
        let plan = core.reminder_timer_fired(due).unwrap();
        assert_eq!(plan.text, "Kurz durchatmen.");
        assert_eq!(plan.duration, Duration::from_secs(10));
        let closed = due + Duration::from_secs(10);
        assert_eq!(
            core.overlay_tick(closed),
            OverlayTick::Closed(OverlayKind::Reminder)
        );
        assert_eq!(core.timer_wait(closed), Some(Duration::from_secs(60)));
    }
}
