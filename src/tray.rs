//! System tray icon and context menu via `Shell_NotifyIconW`.

// `HWND` is an opaque handle passed back to Win32, never dereferenced by Rust.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::mem::size_of;
use std::ptr;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW, SetForegroundWindow,
    SetMenuDefaultItem, TrackPopupMenu, HICON, MF_SEPARATOR, MF_STRING, TPM_RIGHTBUTTON,
    WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
};

use crate::platform::win32::to_wide;

/// Icon identifier inside the tray.
pub const TRAY_ICON_ID: u32 = 1;

const MENU_OPEN: u32 = 101;
const MENU_TEST: u32 = 102;
const MENU_PAUSE: u32 = 103;
const MENU_RESUME: u32 = 104;
const MENU_SETTINGS: u32 = 105;
const MENU_EXIT: u32 = 106;

/// Events the tray icon forwards to the controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// Left click / double click: open the settings window.
    Open,
    /// Right click: show the context menu.
    ContextMenu,
}

/// Commands of the tray context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    Open,
    TestReminder,
    Pause,
    Resume,
    Settings,
    Exit,
}

/// Interprets the `lParam` of the tray callback message (the low word holds
/// the mouse message for the classic notification format).
pub fn classify_callback(lparam: LPARAM) -> Option<TrayEvent> {
    match (lparam as u32) & 0xFFFF {
        WM_LBUTTONUP | WM_LBUTTONDBLCLK => Some(TrayEvent::Open),
        WM_RBUTTONUP | WM_CONTEXTMENU => Some(TrayEvent::ContextMenu),
        _ => None,
    }
}

/// Owns the tray icon registration.
pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    callback_message: u32,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, icon: HICON, callback_message: u32) -> Self {
        Self {
            hwnd,
            icon,
            callback_message,
            added: false,
        }
    }

    pub fn is_added(&self) -> bool {
        self.added
    }

    fn data(&self, tooltip: &str) -> NOTIFYICONDATAW {
        // SAFETY: NOTIFYICONDATAW is a plain C struct; the all-zero value is
        // valid and every field used by the shell is set below.
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.hwnd;
        data.uID = TRAY_ICON_ID;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = self.callback_message;
        data.hIcon = self.icon;
        fill_wide(&mut data.szTip, tooltip);
        data
    }

    /// Adds the icon to the notification area. Also used to re-add it after
    /// Explorer restarted (`TaskbarCreated`).
    pub fn add(&mut self, tooltip: &str) -> bool {
        let data = self.data(tooltip);
        // SAFETY: `data` is a fully initialised NOTIFYICONDATAW whose cbSize
        // matches the struct size; the shell copies what it needs.
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data) } != 0;
        self.added = ok;
        ok
    }

    /// Updates the tooltip of an existing icon.
    pub fn update_tooltip(&mut self, tooltip: &str) {
        if !self.added {
            return;
        }
        let mut data = self.data(tooltip);
        data.uFlags = NIF_TIP;
        // SAFETY: as in `add`; NIM_MODIFY only updates the tooltip.
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// Removes the icon from the notification area.
    pub fn remove(&mut self) {
        if !self.added {
            return;
        }
        let data = self.data("");
        // SAFETY: removes our own icon identified by hWnd/uID.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
        self.added = false;
    }
}

/// Copies `text` into a fixed-size UTF-16 buffer, always NUL-terminated.
fn fill_wide(destination: &mut [u16], text: &str) {
    destination.fill(0);
    if destination.is_empty() {
        return;
    }
    let capacity = destination.len() - 1;
    for (slot, unit) in destination
        .iter_mut()
        .take(capacity)
        .zip(text.encode_utf16())
    {
        *slot = unit;
    }
}

/// Shows the tray context menu at the cursor position and returns the chosen
/// command. `paused` selects between "pausieren" and "fortsetzen".
pub fn show_context_menu(hwnd: HWND, paused: bool) -> Option<MenuCommand> {
    // SAFETY: the menu is created, used and destroyed on the UI thread for our
    // own hidden controller window. `TrackPopupMenu` runs its own modal menu
    // loop on this thread while the app is otherwise idle.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        append_item(menu, MENU_OPEN, "ClearMind öffnen");
        append_item(menu, MENU_TEST, "Erinnerung jetzt testen");
        // SAFETY: separator item; text pointer is NULL as required.
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        if paused {
            append_item(menu, MENU_RESUME, "Erinnerungen fortsetzen");
        } else {
            append_item(menu, MENU_PAUSE, "Erinnerungen pausieren");
        }
        append_item(menu, MENU_SETTINGS, "Einstellungen");
        // SAFETY: separator item.
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        append_item(menu, MENU_EXIT, "Beenden");
        SetMenuDefaultItem(menu, MENU_OPEN, 0);

        let mut point = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        // Required so that the popup menu closes when the user clicks
        // somewhere else (classic shell notification area behaviour).
        SetForegroundWindow(hwnd);
        let selected = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        match selected as u32 {
            MENU_OPEN => Some(MenuCommand::Open),
            MENU_TEST => Some(MenuCommand::TestReminder),
            MENU_PAUSE => Some(MenuCommand::Pause),
            MENU_RESUME => Some(MenuCommand::Resume),
            MENU_SETTINGS => Some(MenuCommand::Settings),
            MENU_EXIT => Some(MenuCommand::Exit),
            _ => None,
        }
    }
}

/// Appends a string item to a menu. The text buffer only needs to live during
/// the call because Windows copies the string.
fn append_item(menu: windows_sys::Win32::UI::WindowsAndMessaging::HMENU, id: u32, text: &str) {
    let wide = to_wide(text);
    // SAFETY: `menu` is a valid menu handle created by the caller; `wide` is
    // NUL-terminated and alive for the duration of the call.
    unsafe {
        AppendMenuW(menu, MF_STRING, id as usize, wide.as_ptr());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_classification() {
        assert_eq!(
            classify_callback(WM_LBUTTONUP as LPARAM),
            Some(TrayEvent::Open)
        );
        assert_eq!(
            classify_callback(WM_LBUTTONDBLCLK as LPARAM),
            Some(TrayEvent::Open)
        );
        assert_eq!(
            classify_callback(WM_RBUTTONUP as LPARAM),
            Some(TrayEvent::ContextMenu)
        );
        assert_eq!(
            classify_callback(WM_CONTEXTMENU as LPARAM),
            Some(TrayEvent::ContextMenu)
        );
        assert_eq!(classify_callback(0), None);
    }

    #[test]
    fn fill_wide_truncates_and_nul_terminates() {
        let mut buffer = [1u16; 6];
        fill_wide(&mut buffer, "abcdefgh");
        assert_eq!(&buffer[..5], &[97, 98, 99, 100, 101]);
        assert_eq!(buffer[5], 0);
        fill_wide(&mut buffer, "ö");
        assert_eq!(buffer[0], 0x00F6);
        assert_eq!(buffer[1], 0);
        assert_eq!(buffer[5], 0);
    }
}
