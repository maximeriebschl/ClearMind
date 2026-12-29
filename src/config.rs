//! Persistent application settings.
//!
//! Settings live in `%APPDATA%\ClearMind\settings.json`. The module is free of
//! Win32 dependencies so that it can be exercised by integration tests on any
//! Windows host.

use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const DEFAULT_INTERVAL_MINUTES: u32 = 30;
pub const MIN_INTERVAL_MINUTES: u32 = 1;
pub const MAX_INTERVAL_MINUTES: u32 = 240;
/// Quick-select presets offered by the settings window.
pub const INTERVAL_PRESETS_MINUTES: [u32; 5] = [5, 15, 30, 45, 60];

pub const DEFAULT_OVERLAY_DURATION_SECONDS: u32 = 60;
pub const MIN_OVERLAY_DURATION_SECONDS: u32 = 10;
pub const MAX_OVERLAY_DURATION_SECONDS: u32 = 600;

pub const DEFAULT_REMINDER_TEXT: &str =
    "Mach kurz Pause. Geh einen Moment weg vom Bildschirm, streck dich und trink etwas Wasser.";
pub const MAX_REMINDER_TEXT_CHARS: usize = 500;

pub const CONFIG_DIR_NAME: &str = "ClearMind";
pub const CONFIG_FILE_NAME: &str = "settings.json";
pub const CORRUPT_BACKUP_FILE_NAME: &str = "settings.corrupt.json";

/// User configuration. The JSON field names are part of the file format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub interval_minutes: u32,
    pub overlay_duration_seconds: u32,
    pub reminder_text: String,
    pub start_with_windows: bool,
    pub paused: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            interval_minutes: DEFAULT_INTERVAL_MINUTES,
            overlay_duration_seconds: DEFAULT_OVERLAY_DURATION_SECONDS,
            reminder_text: DEFAULT_REMINDER_TEXT.to_string(),
            start_with_windows: false,
            paused: false,
        }
    }
}

/// A validation problem that prevents saving user input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    IntervalOutOfRange(u32),
    OverlayDurationOutOfRange(u32),
    ReminderTextEmpty,
    ReminderTextTooLong(usize),
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IntervalOutOfRange(value) => write!(
                f,
                "Das Intervall muss zwischen {MIN_INTERVAL_MINUTES} und {MAX_INTERVAL_MINUTES} Minuten liegen (eingegeben: {value})."
            ),
            Self::OverlayDurationOutOfRange(value) => write!(
                f,
                "Die Anzeigedauer muss zwischen {MIN_OVERLAY_DURATION_SECONDS} und {MAX_OVERLAY_DURATION_SECONDS} Sekunden liegen (eingegeben: {value})."
            ),
            Self::ReminderTextEmpty => {
                write!(f, "Der Erinnerungstext darf nicht leer sein.")
            }
            Self::ReminderTextTooLong(count) => write!(
                f,
                "Der Erinnerungstext ist zu lang ({count} Zeichen, maximal {MAX_REMINDER_TEXT_CHARS})."
            ),
        }
    }
}

impl std::error::Error for ValidationError {}

/// Error returned when settings cannot be saved.
#[derive(Debug)]
pub enum SaveError {
    Validation(ValidationError),
    Io(io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(err) => err.fmt(f),
            Self::Io(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<ValidationError> for SaveError {
    fn from(value: ValidationError) -> Self {
        Self::Validation(value)
    }
}

impl From<io::Error> for SaveError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

/// Result of loading the configuration file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadStatus {
    /// The file was parsed successfully (values may have been clamped).
    Loaded,
    /// No file exists yet; in-memory defaults were returned.
    NotFound,
    /// The file was unreadable or corrupt; defaults were restored and written back
    /// after preserving a copy of the broken file.
    Recovered,
    /// The file exists but could not be read (for example because of permissions).
    /// Defaults were returned and nothing was written.
    Unreadable,
}

/// Normalises reminder text coming from the file or a multiline edit control:
/// CRLF/CR become LF, control characters other than newline and tab are
/// removed and surrounding whitespace is trimmed.
pub fn normalize_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(ch),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

impl Settings {
    /// Strict validation used before user input is saved.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !(MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(&self.interval_minutes) {
            return Err(ValidationError::IntervalOutOfRange(self.interval_minutes));
        }
        if !(MIN_OVERLAY_DURATION_SECONDS..=MAX_OVERLAY_DURATION_SECONDS)
            .contains(&self.overlay_duration_seconds)
        {
            return Err(ValidationError::OverlayDurationOutOfRange(
                self.overlay_duration_seconds,
            ));
        }
        let text = normalize_text(&self.reminder_text);
        if text.is_empty() {
            return Err(ValidationError::ReminderTextEmpty);
        }
        let count = text.chars().count();
        if count > MAX_REMINDER_TEXT_CHARS {
            return Err(ValidationError::ReminderTextTooLong(count));
        }
        Ok(())
    }

    /// Lenient repair used when reading the file: out-of-range numbers are
    /// clamped and an unusable reminder text falls back to the default.
    pub fn normalized(mut self) -> Self {
        self.interval_minutes = self
            .interval_minutes
            .clamp(MIN_INTERVAL_MINUTES, MAX_INTERVAL_MINUTES);
        self.overlay_duration_seconds = self
            .overlay_duration_seconds
            .clamp(MIN_OVERLAY_DURATION_SECONDS, MAX_OVERLAY_DURATION_SECONDS);
        self.reminder_text = normalize_text(&self.reminder_text);
        if self.reminder_text.is_empty()
            || self.reminder_text.chars().count() > MAX_REMINDER_TEXT_CHARS
        {
            self.reminder_text = DEFAULT_REMINDER_TEXT.to_string();
        }
        self
    }

    /// Interval as a `Duration`.
    pub fn interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.interval_minutes) * 60)
    }

    /// Overlay display duration as a `Duration`.
    pub fn overlay_duration(&self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.overlay_duration_seconds))
    }
}

/// Resolves the configuration directory from the relevant environment values.
/// Kept pure so path handling can be tested.
pub fn config_dir_from(appdata: Option<&OsStr>, userprofile: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(appdata) = appdata.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(appdata).join(CONFIG_DIR_NAME));
    }
    if let Some(profile) = userprofile.filter(|v| !v.is_empty()) {
        return Some(
            PathBuf::from(profile)
                .join("AppData")
                .join("Roaming")
                .join(CONFIG_DIR_NAME),
        );
    }
    None
}

/// `%APPDATA%\ClearMind`.
pub fn config_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA");
    let userprofile = std::env::var_os("USERPROFILE");
    config_dir_from(appdata.as_deref(), userprofile.as_deref())
}

/// `%APPDATA%\ClearMind\settings.json`.
pub fn config_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(CONFIG_FILE_NAME))
}

/// Path of the temporary file used for atomic saves.
pub fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Path of the backup copy kept when a corrupt file is recovered.
pub fn corrupt_backup_path(path: &Path) -> PathBuf {
    path.with_file_name(CORRUPT_BACKUP_FILE_NAME)
}

/// Loads settings from `path`.
///
/// * Missing file: defaults, nothing is written.
/// * Corrupt file: the broken file is copied to `settings.corrupt.json` and a
///   valid default file is written back atomically.
/// * Valid file: parsed settings with out-of-range values clamped.
pub fn load_from(path: &Path) -> (Settings, LoadStatus) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return (Settings::default(), LoadStatus::NotFound);
        }
        Err(_) => return (Settings::default(), LoadStatus::Unreadable),
    };

    match serde_json::from_slice::<Settings>(&bytes) {
        Ok(settings) => (settings.normalized(), LoadStatus::Loaded),
        Err(_) => {
            // Keep the broken content for diagnosis, then replace it with defaults.
            let _ = fs::copy(path, corrupt_backup_path(path));
            let defaults = Settings::default();
            let _ = save_to(path, &defaults);
            (defaults, LoadStatus::Recovered)
        }
    }
}

/// Validates and saves `settings` atomically: the JSON is written to
/// `settings.json.tmp`, flushed to disk and then renamed over the target file.
pub fn save_to(path: &Path, settings: &Settings) -> Result<(), SaveError> {
    settings.validate()?;

    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "config path has no parent"))?;
    fs::create_dir_all(parent)?;

    let mut data = serde_json::to_vec_pretty(settings)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    data.push(b'\n');

    let tmp = temp_path(path);
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&data)?;
        file.sync_all()?;
    }
    // `fs::rename` maps to MoveFileExW(MOVEFILE_REPLACE_EXISTING) on Windows and
    // therefore replaces an existing settings file in one step.
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_match_documented_values() {
        let s = Settings::default();
        assert_eq!(s.interval_minutes, 30);
        assert_eq!(s.overlay_duration_seconds, 60);
        assert_eq!(s.reminder_text, DEFAULT_REMINDER_TEXT);
        assert!(!s.start_with_windows);
        assert!(!s.paused);
    }

    #[test]
    fn json_uses_pascal_case_keys() {
        let json = serde_json::to_string(&Settings::default()).unwrap();
        assert!(json.contains("\"IntervalMinutes\":30"));
        assert!(json.contains("\"OverlayDurationSeconds\":60"));
        assert!(json.contains("\"StartWithWindows\":false"));
        assert!(json.contains("\"Paused\":false"));
        assert!(json.contains("\"ReminderText\""));
    }

    #[test]
    fn missing_fields_fall_back_to_defaults_and_unknown_fields_are_ignored() {
        let json = r#"{"IntervalMinutes": 15, "FutureOption": true}"#;
        let parsed: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.interval_minutes, 15);
        assert_eq!(
            parsed.overlay_duration_seconds,
            DEFAULT_OVERLAY_DURATION_SECONDS
        );
        assert_eq!(parsed.reminder_text, DEFAULT_REMINDER_TEXT);
        assert!(!parsed.paused);
    }

    #[test]
    fn normalize_text_handles_line_endings_controls_and_whitespace() {
        assert_eq!(normalize_text("  a\r\nb\rc\u{0007}d\t \n"), "a\nb\ncd");
        assert_eq!(normalize_text("\r\n\t  "), "");
    }

    #[test]
    fn validation_rejects_out_of_range_values() {
        let mut s = Settings {
            interval_minutes: 0,
            ..Settings::default()
        };
        assert_eq!(s.validate(), Err(ValidationError::IntervalOutOfRange(0)));
        s.interval_minutes = 241;
        assert_eq!(s.validate(), Err(ValidationError::IntervalOutOfRange(241)));
        s.interval_minutes = 240;
        assert!(s.validate().is_ok());

        s.overlay_duration_seconds = 9;
        assert_eq!(
            s.validate(),
            Err(ValidationError::OverlayDurationOutOfRange(9))
        );
        s.overlay_duration_seconds = 601;
        assert_eq!(
            s.validate(),
            Err(ValidationError::OverlayDurationOutOfRange(601))
        );
        s.overlay_duration_seconds = 10;
        assert!(s.validate().is_ok());
    }

    #[test]
    fn validation_checks_reminder_text() {
        let mut s = Settings {
            reminder_text: "   \r\n ".into(),
            ..Settings::default()
        };
        assert_eq!(s.validate(), Err(ValidationError::ReminderTextEmpty));
        s.reminder_text = "x".repeat(MAX_REMINDER_TEXT_CHARS);
        assert!(s.validate().is_ok());
        s.reminder_text = "ü".repeat(MAX_REMINDER_TEXT_CHARS + 1);
        assert_eq!(
            s.validate(),
            Err(ValidationError::ReminderTextTooLong(
                MAX_REMINDER_TEXT_CHARS + 1
            ))
        );
    }

    #[test]
    fn normalized_clamps_and_repairs() {
        let repaired = Settings {
            interval_minutes: 999,
            overlay_duration_seconds: 1,
            reminder_text: " \r\n ".into(),
            start_with_windows: true,
            paused: true,
        }
        .normalized();
        assert_eq!(repaired.interval_minutes, MAX_INTERVAL_MINUTES);
        assert_eq!(
            repaired.overlay_duration_seconds,
            MIN_OVERLAY_DURATION_SECONDS
        );
        assert_eq!(repaired.reminder_text, DEFAULT_REMINDER_TEXT);
        assert!(repaired.start_with_windows);
        assert!(repaired.paused);
    }

    #[test]
    fn config_dir_prefers_appdata_and_falls_back_to_profile() {
        let dir = config_dir_from(
            Some(OsStr::new("C:\\Roaming")),
            Some(OsStr::new("C:\\Users\\x")),
        );
        assert_eq!(dir, Some(PathBuf::from("C:\\Roaming").join("ClearMind")));
        let dir = config_dir_from(None, Some(OsStr::new("C:\\Users\\x")));
        assert_eq!(
            dir,
            Some(PathBuf::from("C:\\Users\\x\\AppData\\Roaming").join("ClearMind"))
        );
        let dir = config_dir_from(Some(OsStr::new("")), Some(OsStr::new("")));
        assert_eq!(dir, None);
    }
}
