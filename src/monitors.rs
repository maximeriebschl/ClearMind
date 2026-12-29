//! Monitor enumeration via `EnumDisplayMonitors` / `GetMonitorInfoW`.
//!
//! Each physical monitor is reported with its full bounds (including the
//! taskbar area), its work area, whether it is the primary monitor and its
//! effective DPI (via `GetDpiForMonitor`, the process is Per-Monitor-V2 DPI
//! aware through the embedded manifest).

use std::ffi::c_void;

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

/// Device independent rectangle of a monitor in virtual-screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

impl From<RECT> for Rect {
    fn from(rect: RECT) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

/// Geometry and DPI information of one connected monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorInfo {
    /// Full monitor bounds; the overlay covers exactly this rectangle,
    /// including any taskbar area.
    pub rect: Rect,
    /// Work area (excluding the taskbar).
    pub work_rect: Rect,
    pub is_primary: bool,
    /// Effective horizontal DPI (96 = 100 %, 144 = 150 %, ...).
    pub dpi: u32,
}

/// Enumerates all monitors attached to the desktop, primary monitor first.
/// Never returns an empty list on a normal interactive desktop; if Windows
/// reports none, callers should fall back to a primary-screen rectangle.
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();
    let context = &mut monitors as *mut Vec<MonitorInfo> as *mut c_void;
    // SAFETY: `EnumDisplayMonitors` invokes `monitor_callback` synchronously on
    // this thread with `context` as `lParam`. `monitors` lives on this stack
    // frame for the entire call, the callback only pushes into it and never
    // unwinds (the callback body performs no panicking operations).
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(monitor_callback),
            context as LPARAM,
        );
    }
    // Keep the primary monitor first so it receives keyboard focus.
    monitors.sort_by_key(|monitor| !monitor.is_primary);
    monitors
}

/// Callback for `EnumDisplayMonitors`. Returns `TRUE` (1) to continue.
unsafe extern "system" fn monitor_callback(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    if lparam == 0 {
        return 1;
    }
    // SAFETY: `lparam` is the pointer to the `Vec<MonitorInfo>` that
    // `enumerate_monitors` keeps alive for the duration of the enumeration.
    let monitors = unsafe { &mut *(lparam as *mut Vec<MonitorInfo>) };

    // SAFETY: `MONITORINFOEXW` is a plain C struct for which the all-zero bit
    // pattern is valid (integer fields and a `u16` array).
    let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;

    // SAFETY: `hmonitor` is supplied by EnumDisplayMonitors and `info` is a
    // correctly sized MONITORINFOEXW (a superset of MONITORINFO) whose
    // `cbSize` is set as required by GetMonitorInfoW.
    let ok = unsafe { GetMonitorInfoW(hmonitor, &mut info.monitorInfo as *mut MONITORINFO) };
    if ok == 0 {
        return 1;
    }

    let mut dpi_x: u32 = 96;
    let mut dpi_y: u32 = 96;
    // SAFETY: `hmonitor` is valid during the callback; both output pointers
    // reference live local variables. On failure the 96 DPI defaults are kept.
    let hr = unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    let dpi = if hr == 0 && dpi_x > 0 { dpi_x } else { 96 };

    monitors.push(MonitorInfo {
        rect: Rect::from(info.monitorInfo.rcMonitor),
        work_rect: Rect::from(info.monitorInfo.rcWork),
        is_primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        dpi,
    });
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_from_win32_rect() {
        let rect = Rect::from(RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        });
        assert_eq!(rect.width(), 1920);
        assert_eq!(rect.height(), 1080);
        assert_eq!(rect.left, -1920);
    }

    #[test]
    fn enumeration_finds_the_primary_monitor_with_sane_dpi() {
        let monitors = enumerate_monitors();
        assert!(!monitors.is_empty(), "an interactive desktop has a monitor");
        assert!(monitors[0].is_primary);
        for monitor in &monitors {
            assert!(monitor.rect.width() > 0);
            assert!(monitor.rect.height() > 0);
            assert!((48..=960).contains(&monitor.dpi));
        }
    }
}
