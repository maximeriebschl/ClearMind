//! Integration tests for the persistent settings file.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use clearmind::config::{
    corrupt_backup_path, load_from, save_to, temp_path, LoadStatus, Settings, ValidationError,
    DEFAULT_REMINDER_TEXT, MAX_INTERVAL_MINUTES, MAX_OVERLAY_DURATION_SECONDS,
    MIN_OVERLAY_DURATION_SECONDS,
};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Unique, initially empty directory per test inside the system temp folder.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "clearmind-test-{}-{}-{}",
            label,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> PathBuf {
        self.0.join("settings.json")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn missing_file_returns_defaults_without_writing_anything() {
    let dir = TempDir::new("missing");
    let path = dir.path();
    let (settings, status) = load_from(&path);
    assert_eq!(settings, Settings::default());
    assert_eq!(status, LoadStatus::NotFound);
    assert!(!path.exists());
    assert!(!temp_path(&path).exists());
    assert!(!dir.0.join("settings.corrupt.json").exists());
}

#[test]
fn save_then_load_round_trips_all_fields() {
    let dir = TempDir::new("roundtrip");
    let path = dir.path();
    let settings = Settings {
        interval_minutes: 45,
        overlay_duration_seconds: 25,
        reminder_text: "Rücken gerade machen.\nTief durchatmen.".to_string(),
        start_with_windows: true,
        paused: true,
    };
    save_to(&path, &settings).expect("save succeeds");
    assert!(path.exists());
    assert!(!temp_path(&path).exists(), "temporary file is renamed");

    let raw = fs::read_to_string(&path).unwrap();
    for key in [
        "\"IntervalMinutes\"",
        "\"OverlayDurationSeconds\"",
        "\"ReminderText\"",
        "\"StartWithWindows\"",
        "\"Paused\"",
    ] {
        assert!(raw.contains(key), "missing key {key} in {raw}");
    }

    let (loaded, status) = load_from(&path);
    assert_eq!(status, LoadStatus::Loaded);
    assert_eq!(loaded, settings);
}

#[test]
fn saving_overwrites_existing_file_atomically() {
    let dir = TempDir::new("overwrite");
    let path = dir.path();
    let first = Settings::default();
    save_to(&path, &first).unwrap();
    let second = Settings {
        interval_minutes: 5,
        ..Settings::default()
    };
    save_to(&path, &second).unwrap();
    let (loaded, status) = load_from(&path);
    assert_eq!(status, LoadStatus::Loaded);
    assert_eq!(loaded.interval_minutes, 5);
    // No leftover temporary or backup file after regular saves.
    assert!(!temp_path(&path).exists());
    assert!(!corrupt_backup_path(&path).exists());
}

#[test]
fn invalid_settings_are_rejected_and_nothing_is_written() {
    let dir = TempDir::new("invalid");
    let path = dir.path();
    let invalid = Settings {
        interval_minutes: MAX_INTERVAL_MINUTES + 1,
        ..Settings::default()
    };
    let err = save_to(&path, &invalid).unwrap_err();
    assert!(matches!(
        err,
        clearmind::config::SaveError::Validation(ValidationError::IntervalOutOfRange(_))
    ));
    assert!(!path.exists());
    assert!(!temp_path(&path).exists());

    let invalid_duration = Settings {
        overlay_duration_seconds: MIN_OVERLAY_DURATION_SECONDS - 1,
        ..Settings::default()
    };
    assert!(save_to(&path, &invalid_duration).is_err());

    let empty_text = Settings {
        reminder_text: " \n\t".to_string(),
        ..Settings::default()
    };
    assert!(save_to(&path, &empty_text).is_err());
    assert!(!path.exists());
}

#[test]
fn corrupt_file_is_backed_up_and_replaced_by_defaults() {
    let dir = TempDir::new("corrupt");
    let path = dir.path();
    let garbage = "{ this is not json";
    fs::write(&path, garbage).unwrap();

    let (settings, status) = load_from(&path);
    assert_eq!(status, LoadStatus::Recovered);
    assert_eq!(settings, Settings::default());

    // The broken content is preserved for diagnosis ...
    let backup = corrupt_backup_path(&path);
    assert_eq!(backup, dir.0.join("settings.corrupt.json"));
    assert_eq!(fs::read_to_string(&backup).unwrap(), garbage);
    // ... and the settings file is valid again.
    let (reloaded, status) = load_from(&path);
    assert_eq!(status, LoadStatus::Loaded);
    assert_eq!(reloaded, Settings::default());
}

#[test]
fn wrong_json_types_are_treated_as_corrupt() {
    let dir = TempDir::new("types");
    let path = dir.path();
    fs::write(&path, r#"{"IntervalMinutes": "viel zu oft"}"#).unwrap();
    let (settings, status) = load_from(&path);
    assert_eq!(status, LoadStatus::Recovered);
    assert_eq!(settings, Settings::default());
    assert!(corrupt_backup_path(&path).exists());
}

#[test]
fn out_of_range_values_in_file_are_clamped_and_missing_keys_defaulted() {
    let dir = TempDir::new("clamp");
    let path = dir.path();
    // Older file: only a subset of keys, interval and duration out of range.
    fs::write(
        &path,
        r#"{
            "IntervalMinutes": 999,
            "OverlayDurationSeconds": 1,
            "ReminderText": "  Erinnerung mit Leerzeichen  "
        }"#,
    )
    .unwrap();

    let (settings, status) = load_from(&path);
    assert_eq!(status, LoadStatus::Loaded);
    assert_eq!(settings.interval_minutes, MAX_INTERVAL_MINUTES);
    assert_eq!(
        settings.overlay_duration_seconds,
        MIN_OVERLAY_DURATION_SECONDS
    );
    assert_eq!(settings.reminder_text, "Erinnerung mit Leerzeichen");
    assert!(!settings.start_with_windows);
    assert!(!settings.paused);
}

#[test]
fn empty_or_overlong_text_in_file_falls_back_to_default() {
    let dir = TempDir::new("text");
    let path = dir.path();

    fs::write(&path, r#"{"ReminderText": "   "}"#).unwrap();
    let (settings, status) = load_from(&path);
    assert_eq!(status, LoadStatus::Loaded);
    assert_eq!(settings.reminder_text, DEFAULT_REMINDER_TEXT);

    fs::write(
        &path,
        format!(r#"{{"ReminderText": "{}"}}"#, "x".repeat(600)),
    )
    .unwrap();
    let (settings, _) = load_from(&path);
    assert_eq!(settings.reminder_text, DEFAULT_REMINDER_TEXT);
}

#[test]
fn utf8_bom_is_skipped_when_loading() {
    let dir = TempDir::new("bom");
    let path = dir.path();
    let mut content = vec![0xEF, 0xBB, 0xBF];
    content.extend_from_slice(br#"{"IntervalMinutes": 15, "ReminderText": "Mit BOM."}"#);
    fs::write(&path, content).unwrap();

    let (settings, status) = load_from(&path);
    assert_eq!(status, LoadStatus::Loaded);
    assert_eq!(settings.interval_minutes, 15);
    assert_eq!(settings.reminder_text, "Mit BOM.");
    assert!(!corrupt_backup_path(&path).exists());
}

#[test]
fn future_unknown_keys_are_ignored() {
    let dir = TempDir::new("future");
    let path = dir.path();
    fs::write(
        &path,
        r#"{
            "IntervalMinutes": 15,
            "OverlayDurationSeconds": 30,
            "FutureFeature": {"enabled": true},
            "Paused": true
        }"#,
    )
    .unwrap();
    let (settings, status) = load_from(&path);
    assert_eq!(status, LoadStatus::Loaded);
    assert_eq!(settings.interval_minutes, 15);
    assert_eq!(settings.overlay_duration_seconds, 30);
    assert!(settings.paused);
    assert_eq!(
        settings.overlay_duration_seconds.clamp(
            clearmind::config::MIN_OVERLAY_DURATION_SECONDS,
            MAX_OVERLAY_DURATION_SECONDS
        ),
        30
    );
}

#[test]
fn unreadable_path_returns_defaults_without_writing() {
    // A directory used as file path cannot be read and cannot be replaced.
    let dir = TempDir::new("unreadable");
    let path = dir.0.join("settings.json");
    fs::create_dir(&path).unwrap();

    let (settings, status) = load_from(&path);
    assert_eq!(status, LoadStatus::Unreadable);
    assert_eq!(settings, Settings::default());
    assert!(path.is_dir());
    assert!(!corrupt_backup_path(&path).exists());
}
