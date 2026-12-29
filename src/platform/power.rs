//! Suspend / resume notifications.
//!
//! A top-level window receives `WM_POWERBROADCAST` without any registration or
//! extra API call. ClearMind does not call `SetThreadExecutionState` and does
//! not prevent the system from sleeping.

use windows_sys::Win32::UI::WindowsAndMessaging::{
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, WM_POWERBROADCAST,
};

pub const MESSAGE: u32 = WM_POWERBROADCAST;

/// True for the "system resumed from sleep/hibernation" events.
pub fn is_resume(wparam: usize) -> bool {
    matches!(wparam as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND)
}

/// True for the "system is about to suspend" event.
pub fn is_suspend(wparam: usize) -> bool {
    wparam as u32 == PBT_APMSUSPEND
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_power_events() {
        assert!(is_resume(PBT_APMRESUMEAUTOMATIC as usize));
        assert!(is_resume(PBT_APMRESUMESUSPEND as usize));
        assert!(is_suspend(PBT_APMSUSPEND as usize));
        assert!(!is_resume(PBT_APMSUSPEND as usize));
        assert!(!is_suspend(PBT_APMRESUMEAUTOMATIC as usize));
    }
}
