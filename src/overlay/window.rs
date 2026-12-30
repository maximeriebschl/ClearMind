//! Borderless topmost overlay windows, one per monitor.

// `HINSTANCE` is an opaque handle passed back to Win32, never dereferenced by
// Rust.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::ptr;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EndPaint, InvalidateRect, SelectObject, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, PostMessageW,
    SetForegroundWindow, SetWindowPos, CREATESTRUCTW, HWND_TOPMOST, MA_ACTIVATE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_MOUSEACTIVATE,
    WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_SETFOCUS, WM_SYSCHAR, WM_TIMER, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::app::messages;
use crate::monitors::MonitorInfo;
use crate::overlay::keyboard::{HoldTracker, KeyDownOutcome, KeyUpOutcome};
use crate::overlay::render::{self, OverlayLayout, OverlayView};
use crate::platform::win32::{self, to_wide};
use crate::state::OverlayPlan;

/// Window class name of the overlay windows.
pub const OVERLAY_CLASS: &str = "ClearMindOverlay";
/// Timer ID used on the primary overlay while the space bar is held.
pub const TIMER_HOLD_PROGRESS: usize = 3;
const HOLD_PROGRESS_INTERVAL_MS: u32 = 50;

/// State attached to every overlay window (`GWLP_USERDATA`).
struct OverlayCtx {
    controller: HWND,
    dpi: u32,
    overlay_has_focus: bool,
    remaining_secs: u64,
    text: String,
    hold: HoldTracker,
    hold_timer_active: bool,
    countdown_rect: RECT,
    progress_rect: RECT,
    has_layout: bool,
}

/// Creates and shows one overlay window per monitor. The primary monitor's
/// window is activated with `SetForegroundWindow`; if Windows denies the
/// activation the overlay stays visible and can be clicked to gain focus.
pub fn create_overlay_windows(
    controller: HWND,
    hinstance: HINSTANCE,
    monitors: &[MonitorInfo],
    plan: &OverlayPlan,
    remaining_secs: u64,
) -> Vec<HWND> {
    if monitors.is_empty() {
        return Vec::new();
    }
    let class = to_wide(OVERLAY_CLASS);
    let title = to_wide("ClearMind");
    let primary_index = monitors
        .iter()
        .position(|monitor| monitor.is_primary)
        .unwrap_or(0);

    let mut shown: Vec<(HWND, bool)> = Vec::with_capacity(monitors.len());

    for (index, monitor) in monitors.iter().enumerate() {
        let is_primary = index == primary_index;
        let ex_style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let ctx = Box::new(OverlayCtx {
            controller,
            dpi: monitor.dpi,
            overlay_has_focus: false,
            remaining_secs,
            text: plan.text.clone(),
            hold: HoldTracker::new(),
            hold_timer_active: false,
            countdown_rect: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            progress_rect: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            has_layout: false,
        });
        let ctx_ptr = Box::into_raw(ctx);
        // SAFETY: the class name and title are NUL-terminated UTF-16 buffers alive during the call.
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                monitor.rect.left,
                monitor.rect.top,
                monitor.rect.width(),
                monitor.rect.height(),
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ctx_ptr as *const c_void,
            )
        };
        if hwnd.is_null() {
            // Creation failed before the window took ownership of the context
            // (WM_NCCREATE/WM_NCDESTROY were not reached), so reclaim it here.
            // SAFETY: `ctx_ptr` was just created with Box::into_raw and was not
            // handed to any window.
            unsafe {
                drop(Box::from_raw(ctx_ptr));
            }
            continue;
        }
        shown.push((hwnd, is_primary));
    }

    // Show secondary overlays without activation first, then the primary one.
    for &(hwnd, is_primary) in &shown {
        if is_primary {
            continue;
        }
        // SAFETY: `hwnd` is a valid window created above; SWP_NOACTIVATE keeps
        // focus where it is while the window is shown topmost.
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    for &(hwnd, is_primary) in &shown {
        if !is_primary {
            continue;
        }
        // SAFETY: valid window handle; SWP_SHOWWINDOW shows it topmost.
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            // Regular activation request; Windows' foreground rules still
            // apply and a denial is fine – the overlay remains visible and
            // can be clicked to receive keyboard focus.
            SetForegroundWindow(hwnd);
        }
    }

    shown.into_iter().map(|(hwnd, _)| hwnd).collect()
}

/// Destroys all overlay windows created for one reminder.
pub fn destroy_overlay_windows(windows: &[HWND]) {
    for &hwnd in windows {
        // SAFETY: `hwnd` is an overlay window owned by this thread; destroying it triggers
        // WM_NCDESTROY which frees its `OverlayCtx` box and kills the progress timer.
        unsafe {
            DestroyWindow(hwnd);
        }
    }
}

/// Window procedure of the overlay windows.
///
/// # Safety
/// Only to be used as the `lpfnWndProc` of the `ClearMindOverlay` window
/// class; `hwnd` must be a window created with that class on this thread.
/// `lparam` must be the CREATESTRUCTW pointer during `WM_NCCREATE`, a `RECT`
/// pointer during `WM_DPICHANGED` and otherwise unused.
pub unsafe extern "system" fn overlay_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        // SAFETY: during WM_NCCREATE `lParam` is a valid pointer to the CREATESTRUCTW of this
        // CreateWindowExW call; `lpCreateParams` is the `Box<OverlayCtx>` pointer we passed in.
        let create = lparam as *const CREATESTRUCTW;
        let ctx = unsafe { (*create).lpCreateParams };
        win32::set_user_data(hwnd, ctx);
        return 1;
    }
    if msg == WM_NCDESTROY {
        let ctx = unsafe { win32::user_data::<OverlayCtx>(hwnd) };
        if !ctx.is_null() {
            win32::set_user_data(hwnd, ptr::null_mut());
            // SAFETY: the pointer was created with Box::into_raw in
            // `create_overlay_windows` and is reclaimed exactly once here.
            unsafe {
                drop(Box::from_raw(ctx));
            }
        }
        // SAFETY: default processing after the user data has been released.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    let ctx_ptr = unsafe { win32::user_data::<OverlayCtx>(hwnd) };
    if ctx_ptr.is_null() {
        // SAFETY: no context yet (messages sent before WM_NCCREATE).
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ctx_ptr` is the live box stored at WM_NCCREATE.
    let ctx = unsafe { &mut *ctx_ptr };

    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hwnd, ctx);
            0
        }
        WM_KEYDOWN => {
            handle_key_down(hwnd, ctx, wparam, lparam);
            0
        }
        WM_KEYUP => {
            handle_key_up(hwnd, ctx, wparam);
            0
        }
        WM_CHAR | WM_SYSCHAR => 0,
        WM_SETFOCUS => {
            notify_focus_changed(ctx);
            0
        }
        WM_KILLFOCUS => {
            // Losing focus always resets a running hold.
            reset_hold(hwnd, ctx);
            notify_focus_changed(ctx);
            0
        }
        messages::OVERLAY_FOCUS_STATE => {
            let has_focus = wparam != 0;
            if ctx.overlay_has_focus != has_focus {
                ctx.overlay_has_focus = has_focus;
                invalidate_all(hwnd);
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_HOLD_PROGRESS {
                handle_hold_tick(hwnd, ctx);
            }
            0
        }
        messages::OVERLAY_REMAINING => {
            ctx.remaining_secs = wparam as u64;
            if ctx.has_layout {
                let mut rect = ctx.countdown_rect;
                rect.left -= 2;
                rect.top -= 2;
                rect.right += 2;
                rect.bottom += 2;
                // SAFETY: `hwnd` is valid, `rect` is the countdown area last
                // painted by this window. bErase = FALSE avoids flicker.
                unsafe {
                    InvalidateRect(hwnd, &rect, 0);
                }
            } else {
                invalidate_all(hwnd);
            }
            0
        }
        WM_DPICHANGED => {
            ctx.dpi = (wparam & 0xFFFF) as u32;
            ctx.has_layout = false;
            // Follow the rectangle suggested by Windows so the overlay keeps
            // covering the monitor after a DPI change.
            if lparam != 0 {
                // SAFETY: for WM_DPICHANGED lParam points to a RECT owned by
                // Windows for the duration of the message.
                let suggested = unsafe { *(lparam as *const RECT) };
                // SAFETY: `hwnd` is valid; the suggested rectangle is a plain
                // geometry update without activation or z-order change.
                unsafe {
                    SetWindowPos(
                        hwnd,
                        ptr::null_mut(),
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            invalidate_all(hwnd);
            0
        }
        WM_MOUSEACTIVATE => MA_ACTIVATE as LRESULT,
        // Alt+F4 and similar requests are ignored: the overlay is only closed
        // by holding the space bar, by the automatic timer, by a session lock
        // or when the application exits.
        WM_CLOSE => 0,
        WM_DESTROY => {
            stop_hold_timer(hwnd, ctx);
            ctx.hold.cancel();
            0
        }
        _ => {
            // SAFETY: default processing for all unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn paint(hwnd: HWND, ctx: &mut OverlayCtx) {
    // SAFETY: PAINTSTRUCT is a plain C struct for which all-zero is valid.
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    // SAFETY: called from WM_PAINT of our own window; BeginPaint/EndPaint are
    // paired and only touch this window's update region.
    unsafe {
        let hdc = BeginPaint(hwnd, &mut ps);
        if hdc.is_null() {
            return;
        }
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let width = rc.right - rc.left;
        let height = rc.bottom - rc.top;
        if width <= 0 || height <= 0 {
            EndPaint(hwnd, &ps);
            return;
        }
        let countdown = format!("Noch {} s", ctx.remaining_secs);
        let hold_fraction = ctx.hold.progress_fraction(Instant::now());
        let hint = if ctx.overlay_has_focus {
            render::HOLD_HINT
        } else {
            render::NO_FOCUS_HINT
        };
        let view = OverlayView {
            width,
            height,
            dpi: ctx.dpi,
            text: &ctx.text,
            hint,
            auto_close: render::AUTO_CLOSE_HINT,
            countdown: &countdown,
            hold_fraction,
        };
        // Draw the whole frame into an off-screen bitmap and copy it in one
        // BitBlt, so partial repaints never show a half-finished frame.
        let memory_dc = CreateCompatibleDC(hdc);
        let bitmap = if memory_dc.is_null() {
            std::ptr::null_mut()
        } else {
            CreateCompatibleBitmap(hdc, width, height)
        };
        if !memory_dc.is_null() && !bitmap.is_null() {
            let previous = SelectObject(memory_dc, bitmap);
            if let Some(layout) = render::paint_overlay(memory_dc, &view) {
                apply_layout(ctx, &layout);
            }
            BitBlt(hdc, 0, 0, width, height, memory_dc, 0, 0, SRCCOPY);
            SelectObject(memory_dc, previous);
            DeleteObject(bitmap);
            DeleteDC(memory_dc);
        } else {
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !memory_dc.is_null() {
                DeleteDC(memory_dc);
            }
            if let Some(layout) = render::paint_overlay(hdc, &view) {
                apply_layout(ctx, &layout);
            }
        }
        EndPaint(hwnd, &ps);
    }
}

fn apply_layout(ctx: &mut OverlayCtx, layout: &OverlayLayout) {
    ctx.countdown_rect = layout.countdown;
    ctx.progress_rect = layout.progress;
    ctx.has_layout = true;
}

fn invalidate_all(hwnd: HWND) {
    // SAFETY: `hwnd` is valid; a null rect invalidates the whole client area.
    // bErase = FALSE because the window paints its full background itself.
    unsafe {
        InvalidateRect(hwnd, ptr::null(), 0);
    }
}

fn invalidate_progress(hwnd: HWND, ctx: &OverlayCtx) {
    if ctx.has_layout {
        let mut rect = ctx.progress_rect;
        rect.left -= 1;
        rect.top -= 1;
        rect.right += 1;
        rect.bottom += 1;
        // SAFETY: valid window and rect inside the client area.
        unsafe {
            InvalidateRect(hwnd, &rect, 0);
        }
    } else {
        invalidate_all(hwnd);
    }
}

fn handle_key_down(hwnd: HWND, ctx: &mut OverlayCtx, wparam: WPARAM, lparam: LPARAM) {
    if wparam as u16 != VK_SPACE {
        return;
    }
    // Bit 30 of lParam is set for auto-repeat key-down messages.
    let is_repeat = (lparam & (1 << 30)) != 0;
    if ctx.hold.key_down(Instant::now(), is_repeat) == KeyDownOutcome::Started {
        if !ctx.hold_timer_active {
            win32::set_timer(hwnd, TIMER_HOLD_PROGRESS, HOLD_PROGRESS_INTERVAL_MS);
            ctx.hold_timer_active = true;
        }
        invalidate_progress(hwnd, ctx);
    }
}

fn handle_key_up(hwnd: HWND, ctx: &mut OverlayCtx, wparam: WPARAM) {
    if wparam as u16 != VK_SPACE {
        return;
    }
    match ctx.hold.key_up(Instant::now()) {
        KeyUpOutcome::Completed => {
            stop_hold_timer(hwnd, ctx);
            notify_hold_complete(ctx);
        }
        KeyUpOutcome::Cancelled => {
            stop_hold_timer(hwnd, ctx);
            invalidate_progress(hwnd, ctx);
        }
        KeyUpOutcome::NotHolding => {}
    }
}

fn handle_hold_tick(hwnd: HWND, ctx: &mut OverlayCtx) {
    if ctx.hold.tick(Instant::now()) {
        stop_hold_timer(hwnd, ctx);
        notify_hold_complete(ctx);
    } else {
        invalidate_progress(hwnd, ctx);
    }
}

fn reset_hold(hwnd: HWND, ctx: &mut OverlayCtx) {
    let was_active = ctx.hold.is_holding() || ctx.hold_timer_active;
    ctx.hold.cancel();
    stop_hold_timer(hwnd, ctx);
    if was_active {
        invalidate_progress(hwnd, ctx);
    }
}

fn stop_hold_timer(hwnd: HWND, ctx: &mut OverlayCtx) {
    if ctx.hold_timer_active {
        win32::kill_timer(hwnd, TIMER_HOLD_PROGRESS);
        ctx.hold_timer_active = false;
    }
}

fn notify_hold_complete(ctx: &OverlayCtx) {
    // SAFETY: `controller` is the valid controller window of this process;
    // PostMessageW only queues the notification and never blocks.
    unsafe {
        PostMessageW(ctx.controller, messages::OVERLAY_HOLD_COMPLETE, 0, 0);
    }
}

fn notify_focus_changed(ctx: &OverlayCtx) {
    // SAFETY: as in `notify_hold_complete`; the controller recomputes the
    // shared focus state once the new focus is settled.
    unsafe {
        PostMessageW(ctx.controller, messages::OVERLAY_FOCUS_CHANGED, 0, 0);
    }
}
