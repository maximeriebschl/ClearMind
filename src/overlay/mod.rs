//! Fullscreen reminder overlay.
//!
//! * [`keyboard`] – pure hold-to-confirm timing (space bar held for 10 s).
//! * [`render`] – GDI painting and layout of the overlay content.
//! * [`window`] – Win32 overlay windows (one per monitor) and their messages.

pub mod keyboard;
pub mod render;
pub mod window;
