//! Integration tests for the platform-independent application core, covering
//! the user-visible reminder flows end to end.

use std::time::{Duration, Instant};

use clearmind::config::Settings;
use clearmind::state::{format_countdown, AppCore, OverlayKind, OverlayTick};

const SEC: Duration = Duration::from_secs(1);
const MIN: Duration = Duration::from_secs(60);

fn core_with(settings: Settings, now: Instant) -> AppCore {
    AppCore::new(settings, now)
}

fn fast_settings() -> Settings {
    Settings {
        interval_minutes: 1,
        overlay_duration_seconds: 10,
        reminder_text: "Kurz innehalten.".into(),
        start_with_windows: false,
        paused: false,
    }
}

#[test]
fn reminder_appears_after_interval_and_closes_automatically() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);

    // Nothing happens before the interval elapsed.
    assert_eq!(core.timer_wait(t0 + 59 * SEC), Some(SEC));
    assert!(core.reminder_timer_fired(t0 + 59 * SEC).is_none());

    // Timer fires at 1 minute.
    let due = t0 + MIN;
    let plan = core.reminder_timer_fired(due).expect("reminder due");
    assert_eq!(plan.kind, OverlayKind::Reminder);
    assert_eq!(plan.text, "Kurz innehalten.");
    assert_eq!(plan.duration, 10 * SEC);
    assert!(core.is_overlay_active());
    // While the overlay is visible no reminder timer is armed.
    assert_eq!(core.timer_wait(due + 5 * SEC), None);

    // Countdown ticks.
    assert_eq!(core.overlay_tick(due + 1 * SEC), OverlayTick::Remaining(9));
    assert_eq!(core.overlay_tick(due + 9 * SEC), OverlayTick::Remaining(1));
    assert_eq!(
        core.overlay_tick(due + 10 * SEC),
        OverlayTick::Closed(OverlayKind::Reminder)
    );
    assert!(!core.is_overlay_active());

    // After automatic closure the next reminder is a full interval away.
    let closed = due + 10 * SEC;
    assert_eq!(core.timer_wait(closed), Some(MIN));
    assert_eq!(core.timer_wait(closed + 30 * SEC), Some(30 * SEC));
    assert!(core.reminder_timer_fired(closed + 59 * SEC).is_none());
    assert!(core.reminder_timer_fired(closed + 60 * SEC).is_some());
}

#[test]
fn holding_space_closes_overlay_and_restarts_full_interval() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);
    let due = t0 + MIN;
    core.reminder_timer_fired(due).unwrap();

    // User holds space for 10 seconds: overlay dismissed at `held`.
    let held = due + 10 * SEC;
    assert_eq!(core.dismiss_overlay(held), Some(OverlayKind::Reminder));
    assert!(!core.is_overlay_active());
    // A duplicate/late dismissal notification is ignored.
    assert_eq!(core.dismiss_overlay(held + SEC), None);
    // The next reminder comes a full interval after dismissal.
    assert_eq!(core.timer_wait(held), Some(MIN));
    assert!(core.reminder_timer_fired(held + 59 * SEC).is_none());
}

#[test]
fn test_overlay_does_not_disturb_schedule_and_real_reminder_follows_once() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);
    let deadline = t0 + MIN;

    // Test overlay starts 4 seconds before the real reminder and lasts 10 s.
    let opened = deadline - 4 * SEC;
    let plan = core
        .show_test_overlay(opened, "Test".into(), 10 * SEC)
        .expect("test overlay allowed");
    assert_eq!(plan.kind, OverlayKind::Test);
    assert_eq!(core.overlay_kind(), Some(OverlayKind::Test));

    // The real reminder becomes due while the test overlay is still open: it
    // must wait instead of stacking.
    assert!(core.reminder_timer_fired(deadline).is_none());
    assert_eq!(core.timer_wait(deadline), None);
    // A second test overlay cannot be opened on top.
    assert!(core
        .show_test_overlay(deadline, "Noch ein Test".into(), 10 * SEC)
        .is_none());

    // Test overlay closes automatically after 10 s; the overdue reminder is
    // immediately due and shown exactly once.
    let closed = opened + 10 * SEC;
    assert_eq!(
        core.overlay_tick(closed),
        OverlayTick::Closed(OverlayKind::Test)
    );
    assert_eq!(core.timer_wait(closed), Some(Duration::ZERO));
    let plan = core.reminder_timer_fired(closed).expect("overdue reminder");
    assert_eq!(plan.kind, OverlayKind::Reminder);
    assert!(core.reminder_timer_fired(closed + SEC).is_none());
}

#[test]
fn dismissed_test_overlay_keeps_the_real_schedule() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);
    let opened = t0 + 20 * SEC;
    core.show_test_overlay(opened, "Test".into(), 60 * SEC)
        .unwrap();
    let dismissed = opened + 5 * SEC;
    assert_eq!(core.dismiss_overlay(dismissed), Some(OverlayKind::Test));
    // Original deadline (1 minute after start) is still valid: 35 s remain.
    assert_eq!(core.timer_wait(dismissed), Some(35 * SEC));
}

#[test]
fn pause_and_resume_from_tray_or_settings() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);

    assert!(core.pause(t0 + 30 * SEC));
    assert!(core.settings().paused);
    assert!(core.scheduler().is_paused());
    assert_eq!(core.timer_wait(t0 + 5 * MIN), None);
    // No reminder fires while paused.
    assert!(core.reminder_timer_fired(t0 + 5 * MIN).is_none());
    assert!(!core.pause(t0 + 5 * MIN));

    let resumed = t0 + 10 * MIN;
    assert!(core.resume(resumed));
    assert!(!core.settings().paused);
    // Resume starts a completely new interval.
    assert_eq!(core.timer_wait(resumed), Some(MIN));
    assert!(core.reminder_timer_fired(resumed + 30 * SEC).is_none());
    assert!(core.reminder_timer_fired(resumed + MIN).is_some());
}

#[test]
fn session_lock_hides_overlay_and_long_unlock_starts_fresh_interval() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);
    let due = t0 + MIN;
    core.reminder_timer_fired(due).unwrap();

    // Lock 2 seconds after the overlay appeared: overlay is cancelled.
    let locked_at = due + 2 * SEC;
    assert_eq!(core.on_session_lock(locked_at), Some(OverlayKind::Reminder));
    assert!(core.is_locked());
    assert!(!core.is_overlay_active());
    // No timers and no reminders while locked.
    assert_eq!(core.timer_wait(locked_at + 10 * MIN), None);
    assert!(core.reminder_timer_fired(locked_at + 10 * MIN).is_none());

    // Unlock two hours later: the break was long enough to reset the interval.
    let unlock = locked_at + 120 * MIN;
    core.on_session_unlock(unlock);
    assert!(!core.is_locked());
    assert_eq!(core.timer_wait(unlock), Some(MIN));
    assert!(core.reminder_timer_fired(unlock).is_none());
    let plan = core
        .reminder_timer_fired(unlock + MIN)
        .expect("fresh reminder");
    assert_eq!(plan.kind, OverlayKind::Reminder);
    // No catch-up burst.
    assert!(core.reminder_timer_fired(unlock + MIN + SEC).is_none());
    let closed = unlock + MIN + 10 * SEC;
    assert_eq!(
        core.overlay_tick(closed),
        OverlayTick::Closed(OverlayKind::Reminder)
    );
    assert_eq!(core.timer_wait(closed), Some(MIN));
}

#[test]
fn lock_before_deadline_and_short_unlock_keeps_remaining_time() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);
    core.on_session_lock(t0 + 20 * SEC);
    assert_eq!(core.on_session_lock(t0 + 21 * SEC), None);
    let unlock = t0 + 35 * SEC;
    core.on_session_unlock(unlock);
    // Shorter than five minutes: deadline stays at t0 + 60 s, 25 s remain.
    assert_eq!(core.timer_wait(unlock), Some(25 * SEC));
    assert!(core.reminder_timer_fired(unlock + 24 * SEC).is_none());
    assert!(core.reminder_timer_fired(unlock + 25 * SEC).is_some());
}

#[test]
fn resume_from_short_sleep_shows_missed_reminder_once() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);
    core.on_suspend(t0 + 50 * SEC);
    // Laptop slept for about three minutes; no timer message was delivered.
    let wake = t0 + 4 * MIN;
    core.on_resume(wake);
    assert_eq!(core.timer_wait(wake), Some(Duration::ZERO));
    assert!(core.reminder_timer_fired(wake).is_some());
    assert!(core.reminder_timer_fired(wake + SEC).is_none());
}

#[test]
fn resume_from_long_sleep_starts_fresh_interval() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);
    core.on_suspend(t0 + 50 * SEC);
    // Sleeping for six minutes counts as a real break: no missed reminder.
    let wake = t0 + 6 * MIN;
    core.on_resume(wake);
    assert_eq!(core.timer_wait(wake), Some(MIN));
    assert!(core.reminder_timer_fired(wake).is_none());
    assert!(core.reminder_timer_fired(wake + MIN).is_some());
}

#[test]
fn resume_from_sleep_with_expired_overlay_closes_it() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);
    let due = t0 + MIN;
    core.reminder_timer_fired(due).unwrap();
    // Sleep begins while the overlay is visible; wake 2 hours later.
    core.on_suspend(due);
    let wake = due + 120 * MIN;
    core.on_resume(wake);
    assert_eq!(core.overlay_remaining(wake), Some(Duration::ZERO));
    assert_eq!(
        core.overlay_tick(wake),
        OverlayTick::Closed(OverlayKind::Reminder)
    );
    // Fresh interval after the closed overlay, not an immediate re-show.
    assert_eq!(core.timer_wait(wake), Some(MIN));
}

#[test]
fn settings_changes_restart_interval_and_keep_pause_flag() {
    let t0 = Instant::now();
    let mut core = core_with(Settings::default(), t0);
    core.pause(t0);

    let change_at = t0 + 5 * MIN;
    let new_settings = Settings {
        interval_minutes: 15,
        overlay_duration_seconds: 20,
        reminder_text: "Neu".into(),
        start_with_windows: true,
        paused: false, // stale flag from the form must be ignored
    };
    let outcome = core.apply_settings(new_settings, change_at);
    assert!(outcome.settings_changed);
    assert!(outcome.interval_changed);
    assert!(outcome.start_with_windows_changed);
    // Pause state belongs to the scheduler and stays active.
    assert!(core.settings().paused);
    assert_eq!(core.timer_wait(change_at), None);

    let resumed = change_at + MIN;
    core.resume(resumed);
    assert_eq!(core.timer_wait(resumed), Some(15 * MIN));

    // Saving identical values does not restart the interval.
    let later = resumed + 5 * MIN;
    let same = core.settings().clone();
    let outcome = core.apply_settings(same, later);
    assert!(!outcome.settings_changed);
    assert!(!outcome.interval_changed);
    assert_eq!(core.timer_wait(later), Some(10 * MIN));
}

#[test]
fn new_reminder_uses_latest_text_and_duration() {
    let t0 = Instant::now();
    let mut core = core_with(Settings::default(), t0);
    let new_settings = Settings {
        interval_minutes: 1,
        overlay_duration_seconds: 12,
        reminder_text: "Schultern lockern.".into(),
        ..Settings::default()
    };
    core.apply_settings(new_settings, t0);
    let due = t0 + MIN;
    let plan = core.reminder_timer_fired(due).unwrap();
    assert_eq!(plan.text, "Schultern lockern.");
    assert_eq!(plan.duration, 12 * SEC);
}

#[test]
fn status_snapshot_reflects_pause_lock_overlay_and_countdown() {
    let t0 = Instant::now();
    let mut core = core_with(fast_settings(), t0);

    let idle = core.status(t0 + 20 * SEC);
    assert!(!idle.paused);
    assert!(!idle.locked);
    assert!(!idle.overlay_active);
    assert_eq!(idle.next_reminder, Some(40 * SEC));
    assert_eq!(format_countdown(idle.next_reminder.unwrap()), "00:40");

    core.pause(t0 + 30 * SEC);
    let paused = core.status(t0 + 30 * SEC);
    assert!(paused.paused);
    assert_eq!(paused.next_reminder, None);

    core.resume(t0 + 40 * SEC);
    let running = core.status(t0 + 40 * SEC);
    assert!(!running.paused);
    assert_eq!(running.next_reminder, Some(MIN));

    let due = t0 + 40 * SEC + MIN;
    core.reminder_timer_fired(due).unwrap();
    let overlay = core.status(due + SEC);
    assert!(overlay.overlay_active);
    assert_eq!(overlay.next_reminder, None);

    core.on_session_lock(due + 2 * SEC);
    let locked = core.status(due + 2 * SEC);
    assert!(locked.locked);
    assert!(!locked.overlay_active);
    assert_eq!(locked.next_reminder, None);
}
