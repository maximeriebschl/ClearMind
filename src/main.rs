//! ClearMind executable entry point (GUI subsystem in release builds).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(err) = clearmind::app::run() {
        clearmind::app::report_fatal_error(&err.to_string());
        std::process::exit(1);
    }
}
