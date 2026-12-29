//! ClearMind executable entry point.
//!
//! The process is a GUI application (`windows` subsystem in release builds)
//! with a single UI thread and a single message loop.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(err) = clearmind::app::run() {
        clearmind::app::report_fatal_error(&err.to_string());
        std::process::exit(1);
    }
}
