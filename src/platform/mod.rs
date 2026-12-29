//! Thin, documented wrappers around the Win32 APIs used by ClearMind.
//!
//! All `unsafe` Win32 calls are concentrated in these modules and in the
//! window procedures (`overlay::window`, `settings::window`, `app`).

pub mod power;
pub mod session;
pub mod win32;
