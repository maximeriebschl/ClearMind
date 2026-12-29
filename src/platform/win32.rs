//! Shared Win32 helpers (strings, timers, window properties, GDI fonts).

// Win32 handles (`HWND`, `HFONT`, ...) are opaque pointer-sized tokens that are
// only passed back to Win32; Rust never dereferences them. Clippy's
// `not_unsafe_ptr_arg_deref` lint does not apply to such handle wrappers.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    FF_DONTCARE, HFONT, OUT_DEFAULT_PRECIS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, KillTimer, SendMessageW, SetTimer,
    SetWindowLongPtrW, SetWindowTextW, GWLP_USERDATA, WM_SETTEXT,
};

/// Font face used everywhere in the application.
pub const FONT_FACE: &str = "Segoe UI";
pub const FONT_WEIGHT_REGULAR: i32 = 400;
pub const FONT_WEIGHT_SEMIBOLD: i32 = 600;

/// Converts a Rust string to a NUL-terminated UTF-16 buffer for `...W` APIs.
pub fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Handle to the current executable module.
pub fn module_handle() -> windows_sys::Win32::Foundation::HINSTANCE {
    // SAFETY: `GetModuleHandleW(NULL)` returns the handle of the calling
    // process' executable and does not take ownership of any pointer.
    unsafe { GetModuleHandleW(std::ptr::null()) }
}

/// Stores a pointer-sized value in the window's `GWLP_USERDATA` slot.
pub fn set_user_data(hwnd: HWND, ptr: *mut c_void) {
    // SAFETY: `hwnd` must be a valid window created by this process (the
    // callers only pass their own windows). `GWLP_USERDATA` is unused by
    // Windows for our window classes, so storing an owned pointer is sound as
    // long as it is cleared before the pointee is dropped (done in
    // `WM_NCDESTROY`).
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
    }
}

/// Reads the pointer stored in the window's `GWLP_USERDATA` slot.
///
/// # Safety
/// The returned pointer is only valid if it was set with [`set_user_data`]
/// for the same window and the pointee is still alive.
pub unsafe fn user_data<T>(hwnd: HWND) -> *mut T {
    // SAFETY: guaranteed by the caller; `GetWindowLongPtrW` only reads window
    // metadata for a valid window handle of this process.
    unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut T }
}

/// Arms (or replaces) a window timer that posts `WM_TIMER` to `hwnd`.
/// An elapse of zero is clamped to 1 ms because `SetTimer` rejects 0.
pub fn set_timer(hwnd: HWND, id: usize, elapse_ms: u32) {
    // SAFETY: `hwnd` is our own window; a null callback requests the timer to
    // post `WM_TIMER` to the window's message queue.
    unsafe {
        SetTimer(hwnd, id, elapse_ms.max(1), None);
    }
}

/// Stops a timer previously armed with [`set_timer`].
pub fn kill_timer(hwnd: HWND, id: usize) {
    // SAFETY: `hwnd` is our own window; killing an unknown timer is a no-op.
    unsafe {
        KillTimer(hwnd, id);
    }
}

/// Reads the text of a control owned by this process.
pub fn window_text(hwnd: HWND) -> String {
    // SAFETY: `hwnd` is our own control; length query and copy are confined to
    // the allocated buffer.
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buffer = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
        String::from_utf16_lossy(&buffer[..copied.max(0) as usize])
    }
}

/// Sets the text of a control owned by this process.
pub fn set_window_text(hwnd: HWND, text: &str) {
    let wide = to_wide(text);
    if hwnd.is_null() {
        return;
    }
    // SAFETY: `hwnd` is our own control and `wide` is NUL-terminated and alive
    // for the duration of the call.
    unsafe {
        SendMessageW(hwnd, WM_SETTEXT, 0 as WPARAM, wide.as_ptr() as LPARAM);
    }
}

/// Convenience wrapper with the `SetWindowTextW` signature.
pub fn set_window_text_direct(hwnd: HWND, text: &str) {
    let wide = to_wide(text);
    // SAFETY: as above.
    unsafe {
        SetWindowTextW(hwnd, wide.as_ptr());
    }
}

/// Creates a ClearType `Segoe UI` font. `height_px` is the character height in
/// physical pixels (positive value; converted to the negative `lfHeight` form).
pub fn create_font(height_px: i32, weight: i32) -> HFONT {
    let face = to_wide(FONT_FACE);
    // SAFETY: `face` is a NUL-terminated UTF-16 string alive during the call;
    // the returned HFONT is owned by the caller and must be deleted with
    // `DeleteObject`.
    unsafe {
        CreateFontW(
            -height_px.abs().max(1),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            face.as_ptr(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_wide_is_nul_terminated() {
        let wide = to_wide("Grüße");
        assert_eq!(wide.last(), Some(&0));
        assert_eq!(wide.len(), 6);
        assert_eq!(&wide[..5], &[71, 114, 252, 223, 101]);
        assert_eq!(to_wide(""), vec![0]);
    }
}
