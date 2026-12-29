//! ClearMind – minimalistischer Windows-Erinnerungsassistent.
//!
//! The crate is split into platform-independent logic ([`config`],
//! [`scheduler`], [`state`], [`overlay::keyboard`]) and the thin Win32 layer
//! ([`app`], [`platform`], [`monitors`], [`tray`], [`settings`], [`overlay`]).

pub mod app;
pub mod config;
pub mod monitors;
pub mod overlay;
pub mod platform;
pub mod scheduler;
pub mod settings;
pub mod single_instance;
pub mod startup;
pub mod state;
pub mod theme;
pub mod tray;
