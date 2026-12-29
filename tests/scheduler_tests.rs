//! Integration tests for the pure reminder scheduler.

use std::time::{Duration, Instant};

use clearmind::scheduler::{countdown_seconds, overlay_remaining, ReminderScheduler};

const MIN: Duration = Duration::from_secs(60);

#[test]
fn full_cycle_reminder_overlay_close_new_interval() {
    let t0 = Instant::now();
    let mut scheduler = ReminderScheduler::new(30 * MIN);
    scheduler.start(t0);

    // 29 minutes later the timer must still wait one more minute.
    let almost = t0 + 29 * MIN;
    assert_eq!(scheduler.time_until_due(almost), Some(MIN));
    assert!(!scheduler.is_due(almost));

    // At the deadline the reminder is due and is shown exactly once.
    let due = t0 + 30 * MIN;
    assert!(scheduler.is_due(due));
    assert!(scheduler.time_until_due(due) == Some(Duration::ZERO));
    assert!(scheduler.mark_shown());
    assert!(!scheduler.mark_shown());
    assert!(scheduler.is_overlay_active());
    assert_eq!(scheduler.time_until_due(due + MIN), None);

    // Closing the overlay (auto or by holding space) starts a full interval.
    let closed = due + 12 * MIN;
    scheduler.overlay_closed(closed);
    assert!(!scheduler.is_overlay_active());
    assert_eq!(scheduler.time_until_due(closed), Some(30 * MIN));
    assert!(!scheduler.is_due(closed + 29 * MIN));
    assert!(scheduler.is_due(closed + 30 * MIN));
}

#[test]
fn pause_resume_and_interval_change_behaviour() {
    let t0 = Instant::now();
    let mut scheduler = ReminderScheduler::new(15 * MIN);
    scheduler.start(t0);

    // Pausing removes the deadline; resuming starts a full interval.
    assert!(scheduler.pause());
    assert!(!scheduler.pause());
    assert_eq!(scheduler.time_until_due(t0 + 60 * MIN), None);
    let resumed = t0 + 90 * MIN;
    assert!(scheduler.resume(resumed));
    assert_eq!(scheduler.time_until_due(resumed), Some(15 * MIN));

    // Changing the interval restarts the countdown from the change time.
    let changed = resumed + 10 * MIN;
    assert!(scheduler.set_interval(5 * MIN, changed));
    assert_eq!(scheduler.time_until_due(changed), Some(5 * MIN));
    assert!(scheduler.is_due(changed + 5 * MIN));

    // Setting the same interval does not disturb the running countdown.
    let before = changed + MIN;
    assert!(!scheduler.set_interval(5 * MIN, before));
    assert_eq!(scheduler.time_until_due(before), Some(4 * MIN));
}

#[test]
fn pausing_while_overlay_is_active_does_not_schedule_until_resume() {
    let t0 = Instant::now();
    let mut scheduler = ReminderScheduler::new(10 * MIN);
    scheduler.start(t0);
    let due = t0 + 10 * MIN;
    assert!(scheduler.mark_shown());
    assert!(scheduler.pause());
    scheduler.overlay_closed(due + MIN);
    assert_eq!(scheduler.time_until_due(due + 2 * MIN), None);
    assert!(!scheduler.is_due(due + 120 * MIN));
    assert!(scheduler.resume(due + 120 * MIN));
    assert_eq!(scheduler.time_until_due(due + 120 * MIN), Some(10 * MIN));
}

#[test]
fn overdue_reminder_after_long_absence_is_not_repeated() {
    let t0 = Instant::now();
    let mut scheduler = ReminderScheduler::new(30 * MIN);
    scheduler.start(t0);

    // Simulate sleep/lock for five hours: the deadline is far in the past.
    let wake = t0 + 5 * 60 * MIN;
    assert_eq!(scheduler.time_until_due(wake), Some(Duration::ZERO));
    assert!(scheduler.is_due(wake));

    // Shown once ...
    assert!(scheduler.mark_shown());
    scheduler.overlay_closed(wake);
    // ... and the next deadline is a full interval later, not in the past.
    assert_eq!(scheduler.time_until_due(wake), Some(30 * MIN));
    assert!(!scheduler.is_due(wake));
}

#[test]
fn countdown_helpers_round_up_and_clamp() {
    let opened = Instant::now();
    let duration = Duration::from_secs(10);

    assert_eq!(overlay_remaining(opened, duration, opened), duration);
    assert_eq!(countdown_seconds(Duration::from_millis(1)), 1);
    assert_eq!(countdown_seconds(Duration::from_millis(9_001)), 10);
    assert_eq!(countdown_seconds(Duration::from_secs(10)), 10);
    assert_eq!(countdown_seconds(Duration::ZERO), 0);

    let after_open = opened + Duration::from_millis(3_500);
    assert_eq!(
        overlay_remaining(opened, duration, after_open),
        Duration::from_millis(6_500)
    );
    assert_eq!(
        countdown_seconds(overlay_remaining(opened, duration, after_open)),
        7
    );
    // Never negative after the duration elapsed.
    let long_after = opened + Duration::from_secs(100);
    assert_eq!(
        overlay_remaining(opened, duration, long_after),
        Duration::ZERO
    );
}
