//! Windows session notifications (lock / unlock).
//!
//! The hidden controller window registers with `WTSRegisterSessionNotification`
//! so it receives `WM_WTSSESSION_CHANGE` for the current session only. No
//! background thread or polling is involved.

// `HWND` is an opaque handle passed back to Win32, never dereferenced by Rust.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::RemoteDesktop::NOTIFY_FOR_THIS_SESSION;
use windows_sys::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

pub const MESSAGE: u32 = WM_WTSSESSION_CHANGE;

/// Registers `hwnd` (a top-level window of this process) for session change
/// notifications of the current session.
pub fn register(hwnd: HWND) -> bool {
    // SAFETY: `hwnd` is a valid top-level window owned by the calling thread;
    // the call only associates the window with session notifications.
    unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) != 0 }
}

/// Removes the session notification registration of `hwnd`.
pub fn unregister(hwnd: HWND) {
    // SAFETY: `hwnd` is the window previously registered on this thread. A
    // missing registration is ignored by Windows.
    unsafe {
        WTSUnRegisterSessionNotification(hwnd);
    }
}

/// True when the session was locked (secure desktop active).
pub fn is_lock(wparam: usize) -> bool {
    wparam as u32 == WTS_SESSION_LOCK
}

/// True when the session was unlocked.
pub fn is_unlock(wparam: usize) -> bool {
    wparam as u32 == WTS_SESSION_UNLOCK
}
