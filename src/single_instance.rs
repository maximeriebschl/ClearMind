//! Single-instance protection using a named Windows mutex.
//!
//! The mutex lives in the `Local\` namespace, so it only spans the current
//! logon session and never requires elevated rights.

use std::io;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

use crate::platform::win32::to_wide;

/// Name of the per-session mutex.
pub const MUTEX_NAME: &str = "Local\\ClearMind.SingleInstance";

/// Owns the single-instance mutex handle. Dropping it releases the handle.
#[derive(Debug)]
pub struct SingleInstance {
    handle: HANDLE,
}

// The handle is only ever closed on the owning thread during shutdown.
impl SingleInstance {
    /// Tries to acquire the mutex. Returns `Ok(None)` when another ClearMind
    /// instance already holds it.
    pub fn acquire() -> io::Result<Option<Self>> {
        let name = to_wide(MUTEX_NAME);
        // SAFETY: `name` is a NUL-terminated UTF-16 string alive for the call;
        // a null security descriptor requests the default attributes and the
        // mutex is created unowned (no wait on it).
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `GetLastError` reads the calling thread's last error value
        // which `CreateMutexW` has just set; a non-null handle means the call
        // succeeded, so the error is either ERROR_SUCCESS or
        // ERROR_ALREADY_EXISTS.
        let already_running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already_running {
            // SAFETY: `handle` is a valid handle returned by CreateMutexW and
            // is not used afterwards.
            unsafe {
                CloseHandle(handle);
            }
            return Ok(None);
        }
        Ok(Some(Self { handle }))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: `self.handle` is the valid mutex handle created in
        // `acquire` and is closed exactly once here.
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

/// Asks an already running instance (identified by its controller window
/// class) to show its settings window. Best effort: failures are ignored.
pub fn notify_existing_instance(controller_class: &str, message: u32) {
    let class = to_wide(controller_class);
    // SAFETY: `class` is a NUL-terminated UTF-16 string alive during the call;
    // `FindWindowW` only looks up a window of the current desktop and returns
    // a borrowed handle. Posting a message to a foreign window of the same
    // user is allowed and does not block.
    unsafe {
        let hwnd: HWND = FindWindowW(class.as_ptr(), std::ptr::null());
        if !hwnd.is_null() {
            PostMessageW(hwnd, message, 0, 0);
        }
    }
}
