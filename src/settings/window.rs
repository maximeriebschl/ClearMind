//! Native Win32 settings window.

// `HINSTANCE` is an opaque handle passed back to Win32, never dereferenced by
// Rust.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetMonitorInfoW,
    GetStockObject, InvalidateRect, MonitorFromRect, MonitorFromWindow, RoundRect, SelectObject,
    SetBkColor, SetBkMode, SetTextColor, HBRUSH, HDC, HFONT, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, NULL_PEN, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::{
    BST_CHECKED, BST_UNCHECKED, DRAWITEMSTRUCT, EM_SETLIMITTEXT, EM_SETSEL, ODT_BUTTON,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus, VK_RETURN};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetDlgCtrlID, GetDlgItem,
    GetParent, MoveWindow, PostMessageW, SendMessageW, SetForegroundWindow, SetWindowPos,
    ShowWindow, SystemParametersInfoW, BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX,
    BS_OWNERDRAW, CBN_SELCHANGE, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL,
    CREATESTRUCTW, DLGC_WANTALLKEYS, EN_CHANGE, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE,
    ES_NUMBER, ES_WANTRETURN, IDCANCEL, IDOK, MSG, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER,
    SW_SHOWNORMAL, WM_COMMAND, WM_CREATE, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX,
    WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_GETDLGCODE, WM_KEYDOWN,
    WM_NCDESTROY, WM_PAINT, WM_SETFONT, WM_TIMER, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE,
    WS_EX_CONTROLPARENT, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
    WS_VSCROLL,
};

/// `SS_RIGHT` from `Win32::System::SystemServices` (static text, right-aligned).
const SS_RIGHT: u32 = 0x0000_0002;

use crate::app::messages;
use crate::app::TestRequest;
use crate::config::{
    self, Settings, INTERVAL_PRESETS_MINUTES, MAX_INTERVAL_MINUTES, MAX_OVERLAY_DURATION_SECONDS,
    MAX_REMINDER_TEXT_CHARS, MIN_INTERVAL_MINUTES, MIN_OVERLAY_DURATION_SECONDS,
};
use crate::monitors;
use crate::platform::win32::{
    self, create_font, to_wide, FONT_WEIGHT_REGULAR, FONT_WEIGHT_SEMIBOLD,
};
use crate::settings::controls::{
    self, ID_AUTOSTART_CHECK, ID_DURATION_EDIT, ID_ERROR_LABEL, ID_INTERVAL_COMBO,
    ID_INTERVAL_EDIT, ID_MESSAGE_LABEL, ID_NEXT_LABEL, ID_PAUSE_BUTTON, ID_SAVE_BUTTON,
    ID_TEST_BUTTON, ID_TEXT_EDIT,
};
use crate::state::{format_countdown, StatusSnapshot};
use crate::theme::{self, ACCENT, BG, TEXT, WHITE};

/// Window class name of the settings window.
pub const SETTINGS_CLASS: &str = "ClearMindSettings";
/// Refresh timer (only active while the window exists).
pub const TIMER_REFRESH: usize = 4;
/// One-shot timer that clears the success message.
const TIMER_MESSAGE: usize = 5;
const REFRESH_INTERVAL_MS: u32 = 1000;
const MESSAGE_DURATION_MS: u32 = 3000;
const SUBCLASS_ID: usize = 1;

// Logical client size at 96 DPI; scaled by the effective DPI, clamped to the
// monitor work area.
const CLIENT_WIDTH: i32 = 620;
const CLIENT_HEIGHT: i32 = 648;
const SETTINGS_STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
const SETTINGS_EX_STYLE: u32 = WS_EX_CONTROLPARENT;

/// Maximum number of characters accepted by the text edit control. Slightly
/// above the validated limit so the validation error can be demonstrated.
const TEXT_EDIT_LIMIT: usize = MAX_REMINDER_TEXT_CHARS + 100;

struct Fonts {
    title: HFONT,
    subtitle: HFONT,
    section: HFONT,
    body: HFONT,
    small: HFONT,
    emphasis: HFONT,
}

impl Fonts {
    fn create(scale: f32) -> Self {
        let s = |value: i32| -> i32 { (value as f32 * scale).round().max(1.0) as i32 };
        // SAFETY: font creation only allocates GDI objects owned by the context.
        Self {
            title: create_font(s(30), FONT_WEIGHT_SEMIBOLD),
            subtitle: create_font(s(13), FONT_WEIGHT_REGULAR),
            section: create_font(s(14), FONT_WEIGHT_SEMIBOLD),
            body: create_font(s(15), FONT_WEIGHT_REGULAR),
            small: create_font(s(12), FONT_WEIGHT_REGULAR),
            emphasis: create_font(s(13), FONT_WEIGHT_SEMIBOLD),
        }
    }

    fn all_valid(&self) -> bool {
        [
            self.title,
            self.subtitle,
            self.section,
            self.body,
            self.small,
            self.emphasis,
        ]
        .iter()
        .all(|font| !font.is_null())
    }

    fn delete_all(&mut self) {
        // SAFETY: each non-null handle is a font created for this context and
        // is deleted exactly once.
        unsafe {
            for font in [
                &mut self.title,
                &mut self.subtitle,
                &mut self.section,
                &mut self.body,
                &mut self.small,
                &mut self.emphasis,
            ] {
                if !font.is_null() {
                    DeleteObject(*font);
                    *font = ptr::null_mut();
                }
            }
        }
    }
}

struct Controls {
    title: HWND,
    subtitle: HWND,
    interval_label: HWND,
    interval_combo: HWND,
    interval_edit: HWND,
    interval_hint: HWND,
    duration_label: HWND,
    duration_edit: HWND,
    duration_hint: HWND,
    text_label: HWND,
    text_hint: HWND,
    text_edit: HWND,
    autostart_check: HWND,
    error_label: HWND,
    message_label: HWND,
    next_label: HWND,
    save_btn: HWND,
    test_btn: HWND,
    pause_btn: HWND,
}

impl Controls {
    fn empty() -> Self {
        Self {
            title: ptr::null_mut(),
            subtitle: ptr::null_mut(),
            interval_label: ptr::null_mut(),
            interval_combo: ptr::null_mut(),
            interval_edit: ptr::null_mut(),
            interval_hint: ptr::null_mut(),
            duration_label: ptr::null_mut(),
            duration_edit: ptr::null_mut(),
            duration_hint: ptr::null_mut(),
            text_label: ptr::null_mut(),
            text_hint: ptr::null_mut(),
            text_edit: ptr::null_mut(),
            autostart_check: ptr::null_mut(),
            error_label: ptr::null_mut(),
            message_label: ptr::null_mut(),
            next_label: ptr::null_mut(),
            save_btn: ptr::null_mut(),
            test_btn: ptr::null_mut(),
            pause_btn: ptr::null_mut(),
        }
    }

    fn all_valid(&self) -> bool {
        [
            self.title,
            self.subtitle,
            self.interval_label,
            self.interval_combo,
            self.interval_edit,
            self.interval_hint,
            self.duration_label,
            self.duration_edit,
            self.duration_hint,
            self.text_label,
            self.text_hint,
            self.text_edit,
            self.autostart_check,
            self.error_label,
            self.message_label,
            self.next_label,
            self.save_btn,
            self.test_btn,
            self.pause_btn,
        ]
        .iter()
        .all(|control| !control.is_null())
    }
}

/// State attached to the settings window (`GWLP_USERDATA`).
struct SettingsCtx {
    controller: HWND,
    hwnd: HWND,
    /// Effective UI scale (DPI scale clamped to the work area).
    scale: f32,
    controls: Controls,
    fonts: Fonts,
    bg_brush: HBRUSH,
    input_brush: HBRUSH,
}

impl Drop for SettingsCtx {
    fn drop(&mut self) {
        self.fonts.delete_all();
        // SAFETY: the brushes were created in `on_create` for this context.
        unsafe {
            if !self.bg_brush.is_null() {
                DeleteObject(self.bg_brush);
            }
            if !self.input_brush.is_null() {
                DeleteObject(self.input_brush);
            }
        }
    }
}

fn window_frame_size(scale: f32, style: u32, ex_style: u32) -> (i32, i32) {
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: (CLIENT_WIDTH as f32 * scale).round().max(1.0) as i32,
        bottom: (CLIENT_HEIGHT as f32 * scale).round().max(1.0) as i32,
    };
    // SAFETY: `frame` is a live RECT initialised with the desired client size.
    unsafe {
        AdjustWindowRectEx(&mut frame, style, 0, ex_style);
    }
    (frame.right - frame.left, frame.bottom - frame.top)
}

/// Shrinks `initial` until the window frame fits into the work area.
fn fitted_scale(
    initial: f32,
    work_width: i32,
    work_height: i32,
    frame: impl Fn(f32) -> (i32, i32),
) -> f32 {
    let mut scale = initial.max(0.25);
    if work_width <= 0 || work_height <= 0 {
        return scale;
    }
    for _ in 0..16 {
        let (width, height) = frame(scale);
        if width <= work_width && height <= work_height {
            break;
        }
        let fit = (work_width as f32 / width.max(1) as f32)
            .min(work_height as f32 / height.max(1) as f32);
        if !fit.is_finite() || fit <= 0.0 {
            break;
        }
        let next = (scale * fit).max(0.25);
        if (next - scale).abs() < f32::EPSILON {
            break;
        }
        scale = next;
    }
    scale
}

fn effective_scale(dpi: u32, work: &RECT, style: u32, ex_style: u32) -> f32 {
    fitted_scale(
        dpi.max(48) as f32 / 96.0,
        work.right - work.left,
        work.bottom - work.top,
        |scale| window_frame_size(scale, style, ex_style),
    )
}

fn primary_work_area() -> RECT {
    let mut work = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `work` is a live RECT filled by SystemParametersInfoW.
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut RECT as *mut c_void, 0);
    }
    work
}

fn monitor_work_area(monitor: HMONITOR) -> Option<RECT> {
    // SAFETY: `MONITORINFO` is a plain C struct; zero is a valid starting point.
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    // SAFETY: `monitor` comes from MonitorFromRect/MonitorFromWindow and `info`
    // is a correctly sized out-pointer for the duration of the call.
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info) };
    if ok != 0 {
        Some(info.rcWork)
    } else {
        None
    }
}

fn work_area_for_rect(rect: &RECT) -> RECT {
    // SAFETY: `rect` is a live RECT; MonitorFromRect has no side effects.
    let monitor = unsafe { MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST) };
    monitor_work_area(monitor).unwrap_or_else(primary_work_area)
}

fn work_area_for_window(hwnd: HWND) -> RECT {
    // SAFETY: `hwnd` is our window; MonitorFromWindow has no side effects.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    monitor_work_area(monitor).unwrap_or_else(primary_work_area)
}

/// Creates and shows the settings window centered on the primary monitor's
/// work area. Returns the new window handle or null on failure.
pub fn open_settings_window(controller: HWND, hinstance: HINSTANCE) -> HWND {
    let class = to_wide(SETTINGS_CLASS);
    let title = to_wide("ClearMind – Einstellungen");

    let dpi = monitors::enumerate_monitors()
        .first()
        .map(|monitor| monitor.dpi)
        .unwrap_or(96);
    let work = primary_work_area();
    let scale = effective_scale(dpi, &work, SETTINGS_STYLE, SETTINGS_EX_STYLE);
    let (width, height) = window_frame_size(scale, SETTINGS_STYLE, SETTINGS_EX_STYLE);
    let x = work.left + ((work.right - work.left) - width).max(0) / 2;
    let y = work.top + ((work.bottom - work.top) - height).max(0) / 2;

    // SAFETY: class name and title are NUL-terminated buffers alive for the call; `controller` is
    // passed as lpCreateParams and only stored. The window is owned by the calling (UI) thread.
    let hwnd = unsafe {
        CreateWindowExW(
            SETTINGS_EX_STYLE,
            class.as_ptr(),
            title.as_ptr(),
            SETTINGS_STYLE,
            x,
            y,
            width,
            height,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            controller as *const c_void,
        )
    };
    if hwnd.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: `hwnd` is the freshly created window of this thread.
    unsafe {
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
        SetFocus(GetDlgItem(hwnd, ID_INTERVAL_COMBO));
    }
    hwnd
}

/// Window procedure of the settings window.
///
/// # Safety
/// Only to be used as the `lpfnWndProc` of the `ClearMindSettings` window
/// class; `hwnd` must be a window created with that class on this thread.
/// `lparam` must be the CREATESTRUCTW pointer during `WM_CREATE`, a
/// `DRAWITEMSTRUCT` pointer during `WM_DRAWITEM` and otherwise unused.
pub unsafe extern "system" fn settings_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let ctx = unsafe { win32::user_data::<SettingsCtx>(hwnd) };
        if !ctx.is_null() {
            win32::set_user_data(hwnd, ptr::null_mut());
            // SAFETY: the pointer was created with Box::into_raw in `on_create`
            // and is reclaimed exactly once here.
            let controller = unsafe { (*ctx).controller };
            unsafe {
                drop(Box::from_raw(ctx));
            }
            // SAFETY: `controller` is the controller window of this process;
            // PostMessageW only queues a notification.
            unsafe {
                PostMessageW(controller, messages::SETTINGS_CLOSED, 0, 0);
            }
        }
        // SAFETY: default processing after releasing the context.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    if msg == WM_CREATE {
        // SAFETY: lParam is the CREATESTRUCTW of this creation; see on_create.
        return on_create(hwnd, lparam);
    }

    let ctx_ptr = unsafe { win32::user_data::<SettingsCtx>(hwnd) };
    if ctx_ptr.is_null() {
        // SAFETY: window not fully initialised; default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ctx_ptr` is the live box stored in GWLP_USERDATA. Only this thread accesses it.
    let ctx = unsafe { &mut *ctx_ptr };

    match msg {
        WM_ERASEBKGND => {
            let hdc = wparam as HDC;
            let mut rc: RECT = unsafe { std::mem::zeroed() };
            // SAFETY: `hdc` is the paint DC supplied with WM_ERASEBKGND.
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
                FillRect(hdc, &rc, ctx.bg_brush);
            }
            1
        }
        WM_PAINT => {
            paint_accent_bar(hwnd, ctx);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            // SAFETY: `hdc` is the device context of a child control of this
            // window; colours and the returned brush are valid during the draw.
            unsafe {
                let is_error = msg == WM_CTLCOLORSTATIC
                    && lparam != 0
                    && GetDlgCtrlID(lparam as HWND) == ID_ERROR_LABEL;
                SetTextColor(hdc, if is_error { theme::ERROR } else { TEXT });
                SetBkColor(hdc, BG);
            }
            ctx.bg_brush as LRESULT
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            // SAFETY: see above.
            unsafe {
                SetTextColor(hdc, TEXT);
                SetBkColor(hdc, WHITE);
            }
            ctx.input_brush as LRESULT
        }
        WM_CTLCOLORLISTBOX => {
            let hdc = wparam as HDC;
            // SAFETY: see above.
            unsafe {
                SetTextColor(hdc, TEXT);
                SetBkColor(hdc, WHITE);
            }
            ctx.input_brush as LRESULT
        }
        WM_DRAWITEM => {
            if lparam != 0 {
                // SAFETY: for WM_DRAWITEM lParam is a valid DRAWITEMSTRUCT pointer for the duration
                // of the message; it belongs to one of our owner-draw buttons.
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                if dis.CtlType == ODT_BUTTON {
                    controls::draw_button(dis);
                    return 1;
                }
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let code = ((wparam >> 16) & 0xFFFF) as u32;
            on_command(hwnd, ctx, id, code);
            0
        }
        WM_TIMER => {
            if wparam == TIMER_REFRESH {
                refresh_status(ctx);
            } else if wparam == TIMER_MESSAGE {
                show_message(ctx, "");
            }
            0
        }
        WM_DPICHANGED => {
            on_dpi_changed(hwnd, ctx, lparam);
            0
        }
        _ => {
            // SAFETY: default processing for all unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn on_create(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    // SAFETY: during WM_CREATE lParam is a valid CREATESTRUCTW pointer whose
    // lpCreateParams is the controller HWND passed by `open_settings_window`.
    let controller = unsafe { (*(lparam as *const CREATESTRUCTW)).lpCreateParams as HWND };
    let hinstance = win32::module_handle();
    // SAFETY: hwnd is the window currently being created on this thread.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let dpi = if dpi == 0 { 96 } else { dpi };
    let work = work_area_for_window(hwnd);
    let scale = effective_scale(dpi, &work, SETTINGS_STYLE, SETTINGS_EX_STYLE);

    // SAFETY: font/brush creation only allocates GDI objects; they are owned
    // by the context and deleted in its Drop implementation.
    let ctx = Box::new(SettingsCtx {
        controller,
        hwnd,
        scale,
        controls: Controls::empty(),
        fonts: Fonts::create(scale),
        bg_brush: unsafe { CreateSolidBrush(BG) },
        input_brush: unsafe { CreateSolidBrush(WHITE) },
    });
    let ctx_ptr = Box::into_raw(ctx);
    win32::set_user_data(hwnd, ctx_ptr as *mut c_void);
    // SAFETY: `ctx_ptr` is the freshly allocated box stored in GWLP_USERDATA;
    // it stays alive until WM_NCDESTROY, which also runs if WM_CREATE fails.
    let ctx = unsafe { &mut *ctx_ptr };

    if !ctx.fonts.all_valid() || ctx.bg_brush.is_null() || ctx.input_brush.is_null() {
        return -1;
    }

    let title = create_child(
        hinstance,
        0,
        "STATIC",
        "ClearMind",
        0,
        hwnd,
        0,
        (0, 0, 0, 0),
    );
    let subtitle = create_child(
        hinstance,
        0,
        "STATIC",
        "Kurz innehalten. Klar weiter.",
        0,
        hwnd,
        0,
        (0, 0, 0, 0),
    );
    let interval_label = create_child(
        hinstance,
        0,
        "STATIC",
        "Erinnerungsintervall",
        0,
        hwnd,
        0,
        (0, 0, 0, 0),
    );
    let combo = create_child(
        hinstance,
        0,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
        hwnd,
        ID_INTERVAL_COMBO,
        (0, 0, 0, 0),
    );
    let interval_edit = create_child(
        hinstance,
        WS_EX_CLIENTEDGE,
        "EDIT",
        "",
        ES_NUMBER as u32 | ES_AUTOHSCROLL as u32 | WS_TABSTOP,
        hwnd,
        ID_INTERVAL_EDIT,
        (0, 0, 0, 0),
    );
    let interval_hint = create_child(
        hinstance,
        0,
        "STATIC",
        &format!("Minuten ({MIN_INTERVAL_MINUTES}–{MAX_INTERVAL_MINUTES})"),
        0,
        hwnd,
        0,
        (0, 0, 0, 0),
    );
    let duration_label = create_child(
        hinstance,
        0,
        "STATIC",
        "Automatische Schließung",
        0,
        hwnd,
        0,
        (0, 0, 0, 0),
    );
    let duration_edit = create_child(
        hinstance,
        WS_EX_CLIENTEDGE,
        "EDIT",
        "",
        ES_NUMBER as u32 | ES_AUTOHSCROLL as u32 | WS_TABSTOP,
        hwnd,
        ID_DURATION_EDIT,
        (0, 0, 0, 0),
    );
    let duration_hint = create_child(
        hinstance,
        0,
        "STATIC",
        &format!("Sekunden ({MIN_OVERLAY_DURATION_SECONDS}–{MAX_OVERLAY_DURATION_SECONDS})"),
        0,
        hwnd,
        0,
        (0, 0, 0, 0),
    );
    let text_label = create_child(
        hinstance,
        0,
        "STATIC",
        "Erinnerungstext",
        0,
        hwnd,
        0,
        (0, 0, 0, 0),
    );
    let text_hint = create_child(
        hinstance,
        0,
        "STATIC",
        &format!("Maximal {MAX_REMINDER_TEXT_CHARS} Zeichen"),
        SS_RIGHT,
        hwnd,
        0,
        (0, 0, 0, 0),
    );
    let text_edit = create_child(
        hinstance,
        WS_EX_CLIENTEDGE,
        "EDIT",
        "",
        ES_MULTILINE as u32
            | ES_AUTOVSCROLL as u32
            | ES_WANTRETURN as u32
            | WS_VSCROLL
            | WS_TABSTOP,
        hwnd,
        ID_TEXT_EDIT,
        (0, 0, 0, 0),
    );
    let autostart_check = create_child(
        hinstance,
        0,
        "BUTTON",
        "Automatisch mit Windows starten",
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        hwnd,
        ID_AUTOSTART_CHECK,
        (0, 0, 0, 0),
    );
    let error_label = create_child(
        hinstance,
        0,
        "STATIC",
        "",
        0,
        hwnd,
        ID_ERROR_LABEL,
        (0, 0, 0, 0),
    );
    let message_label = create_child(
        hinstance,
        0,
        "STATIC",
        "",
        0,
        hwnd,
        ID_MESSAGE_LABEL,
        (0, 0, 0, 0),
    );
    let next_label = create_child(
        hinstance,
        0,
        "STATIC",
        "",
        0,
        hwnd,
        ID_NEXT_LABEL,
        (0, 0, 0, 0),
    );
    let save_btn = create_child(
        hinstance,
        0,
        "BUTTON",
        "Speichern",
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        hwnd,
        ID_SAVE_BUTTON,
        (0, 0, 0, 0),
    );
    let test_btn = create_child(
        hinstance,
        0,
        "BUTTON",
        "Test-Overlay",
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        hwnd,
        ID_TEST_BUTTON,
        (0, 0, 0, 0),
    );
    let pause_btn = create_child(
        hinstance,
        0,
        "BUTTON",
        "Erinnerungen pausieren",
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        hwnd,
        ID_PAUSE_BUTTON,
        (0, 0, 0, 0),
    );

    ctx.controls = Controls {
        title,
        subtitle,
        interval_label,
        interval_combo: combo,
        interval_edit,
        interval_hint,
        duration_label,
        duration_edit,
        duration_hint,
        text_label,
        text_hint,
        text_edit,
        autostart_check,
        error_label,
        message_label,
        next_label,
        save_btn,
        test_btn,
        pause_btn,
    };
    if !ctx.controls.all_valid() {
        return -1;
    }
    // Enter on "Test-Overlay" or "Pausieren" saves instead of activating the
    // focused button.
    // SAFETY: both are child buttons of this window and stay alive until the
    // subclass is removed in WM_NCDESTROY.
    unsafe {
        SetWindowSubclass(test_btn, Some(enter_to_save_subclass), SUBCLASS_ID, 0);
        SetWindowSubclass(pause_btn, Some(enter_to_save_subclass), SUBCLASS_ID, 0);
    }
    apply_fonts(ctx);
    layout_controls(ctx);

    // Populate the interval preset list.
    for preset in INTERVAL_PRESETS_MINUTES {
        let label = to_wide(&format!("{preset} Minuten"));
        // SAFETY: `combo` is our combo box; the string only needs to live
        // during the CB_ADDSTRING call because the control copies it.
        unsafe {
            SendMessageW(combo, CB_ADDSTRING, 0, label.as_ptr() as LPARAM);
        }
    }
    let custom = to_wide("Individuell (1–240 Minuten)");
    // SAFETY: as above.
    unsafe {
        SendMessageW(combo, CB_ADDSTRING, 0, custom.as_ptr() as LPARAM);
        SendMessageW(text_edit, EM_SETLIMITTEXT, TEXT_EDIT_LIMIT, 0);
    }

    // Load current values from the controller.
    let mut settings = Settings::default();
    // SAFETY: `controller` is the valid controller window; `settings` is a
    // live local that the controller writes to via the pointer.
    unsafe {
        SendMessageW(
            controller,
            messages::GET_SETTINGS,
            0,
            &mut settings as *mut Settings as LPARAM,
        );
    }
    populate_form(ctx, &settings);
    refresh_status(ctx);

    // The timer posts WM_TIMER to this window until it is destroyed
    // (Windows removes the timer automatically).
    win32::set_timer(hwnd, TIMER_REFRESH, REFRESH_INTERVAL_MS);
    0
}

fn apply_fonts(ctx: &SettingsCtx) {
    let c = &ctx.controls;
    let styled: [(HWND, HFONT); 19] = [
        (c.title, ctx.fonts.title),
        (c.subtitle, ctx.fonts.subtitle),
        (c.interval_label, ctx.fonts.section),
        (c.interval_hint, ctx.fonts.small),
        (c.duration_label, ctx.fonts.section),
        (c.duration_hint, ctx.fonts.small),
        (c.text_label, ctx.fonts.section),
        (c.text_hint, ctx.fonts.small),
        (c.error_label, ctx.fonts.emphasis),
        (c.message_label, ctx.fonts.body),
        (c.next_label, ctx.fonts.body),
        (c.interval_combo, ctx.fonts.body),
        (c.interval_edit, ctx.fonts.body),
        (c.duration_edit, ctx.fonts.body),
        (c.text_edit, ctx.fonts.body),
        (c.autostart_check, ctx.fonts.body),
        (c.save_btn, ctx.fonts.body),
        (c.test_btn, ctx.fonts.body),
        (c.pause_btn, ctx.fonts.body),
    ];
    for (control, font) in styled {
        if !control.is_null() {
            // SAFETY: `control` belongs to this window and `font` is a valid
            // font owned by the context.
            unsafe {
                SendMessageW(control, WM_SETFONT, font as usize, 1);
            }
        }
    }
}

fn layout_controls(ctx: &SettingsCtx) {
    let s = |value: i32| -> i32 { (value as f32 * ctx.scale).round() as i32 };
    let c = &ctx.controls;
    let layout: [(HWND, i32, i32, i32, i32); 19] = [
        (c.title, 36, 34, 320, 42),
        (c.subtitle, 36, 78, 320, 20),
        (c.interval_label, 36, 122, 320, 20),
        (c.interval_combo, 36, 148, 220, 240),
        (c.interval_edit, 270, 148, 80, 30),
        (c.interval_hint, 358, 154, 200, 20),
        (c.duration_label, 36, 212, 400, 20),
        (c.duration_edit, 36, 238, 80, 30),
        (c.duration_hint, 124, 244, 220, 20),
        (c.text_label, 36, 302, 300, 20),
        (c.text_hint, 384, 304, 200, 18),
        (c.text_edit, 36, 328, 548, 130),
        (c.autostart_check, 36, 478, 400, 24),
        (c.error_label, 36, 504, 548, 20),
        (c.message_label, 36, 526, 548, 20),
        (c.next_label, 36, 548, 548, 20),
        (c.save_btn, 36, 580, 170, 42),
        (c.test_btn, 216, 580, 170, 42),
        (c.pause_btn, 396, 580, 188, 42),
    ];
    for (control, x, y, width, height) in layout {
        if !control.is_null() {
            // SAFETY: `control` is a child of the settings window.
            unsafe {
                MoveWindow(control, s(x), s(y), s(width), s(height), 1);
            }
        }
    }
}

fn on_dpi_changed(hwnd: HWND, ctx: &mut SettingsCtx, lparam: LPARAM) {
    if lparam == 0 {
        return;
    }
    // SAFETY: for WM_DPICHANGED lParam points to the suggested window RECT.
    let suggested = unsafe { *(lparam as *const RECT) };
    // SAFETY: hwnd is the settings window currently handling the message.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let dpi = if dpi == 0 { 96 } else { dpi };
    let work = work_area_for_rect(&suggested);
    let scale = effective_scale(dpi, &work, SETTINGS_STYLE, SETTINGS_EX_STYLE);
    let (width, height) = window_frame_size(scale, SETTINGS_STYLE, SETTINGS_EX_STYLE);
    let max_x = (work.right - width).max(work.left);
    let max_y = (work.bottom - height).max(work.top);
    let x = suggested.left.clamp(work.left, max_x);
    let y = suggested.top.clamp(work.top, max_y);
    // SAFETY: `hwnd` is our top-level window; size and position are valid for
    // the new monitor and work area.
    unsafe {
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    if (ctx.scale - scale).abs() > f32::EPSILON {
        ctx.scale = scale;
        ctx.fonts.delete_all();
        ctx.fonts = Fonts::create(scale);
    }
    apply_fonts(ctx);
    layout_controls(ctx);
    // SAFETY: `hwnd` is our window; repaint with the new layout.
    unsafe {
        InvalidateRect(hwnd, ptr::null(), 1);
    }
}

/// Creates one child control of the settings window.
#[allow(clippy::too_many_arguments)]
fn create_child(
    hinstance: HINSTANCE,
    ex_style: u32,
    class: &str,
    text: &str,
    style: u32,
    parent: HWND,
    id: i32,
    rect: (i32, i32, i32, i32),
) -> HWND {
    let class_w = to_wide(class);
    let text_w = to_wide(text);
    // SAFETY: class and text are NUL-terminated buffers alive for the call; `parent` is the window
    // currently being created on this thread, so the new child window belongs to the same thread.
    unsafe {
        CreateWindowExW(
            ex_style,
            class_w.as_ptr(),
            text_w.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            rect.0,
            rect.1,
            rect.2,
            rect.3,
            parent,
            id as usize as *mut c_void,
            hinstance,
            ptr::null(),
        )
    }
}

fn paint_accent_bar(hwnd: HWND, ctx: &SettingsCtx) {
    // SAFETY: PAINTSTRUCT is a plain C struct, all-zero is valid.
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    // SAFETY: called from WM_PAINT of our own window; BeginPaint/EndPaint are
    // paired. GDI objects are restored and deleted before returning.
    unsafe {
        let hdc = BeginPaint(hwnd, &mut ps);
        if hdc.is_null() {
            return;
        }
        let s = |value: i32| -> i32 { (value as f32 * ctx.scale).round() as i32 };
        let brush = CreateSolidBrush(ACCENT);
        if !brush.is_null() {
            let previous_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
            let previous_brush = SelectObject(hdc, brush);
            let (x, y, width, height) = (s(36), s(22), s(44), s(4));
            RoundRect(hdc, x, y, x + width, y + height, height, height);
            SelectObject(hdc, previous_brush);
            SelectObject(hdc, previous_pen);
            DeleteObject(brush);
        }
        // Reset the background mode changed by other paint operations.
        SetBkMode(hdc, TRANSPARENT as i32);
        EndPaint(hwnd, &ps);
    }
}

fn on_command(hwnd: HWND, ctx: &SettingsCtx, id: i32, code: u32) {
    match id {
        ID_INTERVAL_COMBO => {
            show_error(ctx, "");
            if code == CBN_SELCHANGE {
                on_preset_changed(ctx);
            }
        }
        ID_INTERVAL_EDIT | ID_DURATION_EDIT | ID_TEXT_EDIT if code == EN_CHANGE => {
            show_error(ctx, "");
        }
        ID_AUTOSTART_CHECK if code == BN_CLICKED => show_error(ctx, ""),
        ID_SAVE_BUTTON if code == BN_CLICKED => save(ctx),
        ID_TEST_BUTTON if code == BN_CLICKED => test_overlay(ctx),
        ID_PAUSE_BUTTON if code == BN_CLICKED => toggle_pause(ctx),
        // Enter in a single-line edit or the default push button.
        IDOK => save(ctx),
        // Escape or the window's close button.
        IDCANCEL => {
            // SAFETY: `hwnd` is the settings window receiving the command.
            unsafe {
                DestroyWindow(hwnd);
            }
        }
        _ => {}
    }
}

/// Lets Enter on secondary buttons fall through to the normal message loop,
/// where it is turned into a save instead of activating the focused button.
unsafe extern "system" fn enter_to_save_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid: usize,
    _refdata: usize,
) -> LRESULT {
    match msg {
        WM_GETDLGCODE => {
            let is_enter = lparam != 0
                && unsafe {
                    let message = &*(lparam as *const MSG);
                    message.message == WM_KEYDOWN && message.wParam == VK_RETURN as usize
                };
            if is_enter {
                // SAFETY: forwards the message to the original button procedure.
                return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
                    | DLGC_WANTALLKEYS as LRESULT;
            }
            // SAFETY: forwards the message to the original button procedure.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        WM_KEYDOWN if wparam == VK_RETURN as usize => {
            // SAFETY: `hwnd` is a button whose parent is the settings window;
            // the parent handles WM_COMMAND synchronously.
            let parent = unsafe { GetParent(hwnd) };
            if !parent.is_null() {
                // SAFETY: the parent handles WM_COMMAND synchronously and does
                // not touch the button's keyboard state.
                unsafe {
                    SendMessageW(parent, WM_COMMAND, ID_SAVE_BUTTON as usize, 0);
                }
            }
            0
        }
        WM_NCDESTROY => {
            // SAFETY: removes the subclass installed in `on_create`.
            unsafe {
                RemoveWindowSubclass(hwnd, Some(enter_to_save_subclass), uid);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
        }
        _ => {
            // SAFETY: forwards all other messages to the original button.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
    }
}

fn on_preset_changed(ctx: &SettingsCtx) {
    // SAFETY: `ctx.controls.interval_combo` is our combo box.
    let selection =
        unsafe { SendMessageW(ctx.controls.interval_combo, CB_GETCURSEL, 0, 0) } as isize;
    if selection >= 0 && (selection as usize) < INTERVAL_PRESETS_MINUTES.len() {
        let minutes = INTERVAL_PRESETS_MINUTES[selection as usize];
        win32::set_window_text(ctx.controls.interval_edit, &minutes.to_string());
        // SAFETY: both handles are our own controls; a disabled edit control
        // sends WM_CTLCOLORSTATIC, which paints it in the window background.
        unsafe {
            EnableWindow(ctx.controls.interval_edit, 0);
            InvalidateRect(ctx.controls.interval_edit, ptr::null(), 1);
        }
    } else {
        // SAFETY: as above; enable the edit field for an individual value and
        // select its current content for quick replacement.
        unsafe {
            EnableWindow(ctx.controls.interval_edit, 1);
            SetFocus(ctx.controls.interval_edit);
            SendMessageW(ctx.controls.interval_edit, EM_SETSEL, 0, -1);
        }
    }
}

/// Reads and validates the form. Returns a user-facing German error message on
/// invalid input.
fn read_form(ctx: &SettingsCtx) -> Result<Settings, String> {
    // SAFETY: all handles are child controls of the settings window.
    let selection =
        unsafe { SendMessageW(ctx.controls.interval_combo, CB_GETCURSEL, 0, 0) } as isize;
    let interval_minutes = if selection >= 0
        && (selection as usize) < INTERVAL_PRESETS_MINUTES.len()
    {
        INTERVAL_PRESETS_MINUTES[selection as usize]
    } else {
        let raw = win32::window_text(ctx.controls.interval_edit);
        raw.trim().parse::<u32>().map_err(|_| {
            format!(
                "Das Intervall muss eine ganze Zahl zwischen {MIN_INTERVAL_MINUTES} und {MAX_INTERVAL_MINUTES} Minuten sein."
            )
        })?
    };
    let raw_duration = win32::window_text(ctx.controls.duration_edit);
    let overlay_duration_seconds = raw_duration.trim().parse::<u32>().map_err(|_| {
        format!(
            "Die Anzeigedauer muss eine ganze Zahl zwischen {MIN_OVERLAY_DURATION_SECONDS} und {MAX_OVERLAY_DURATION_SECONDS} Sekunden sein."
        )
    })?;
    let reminder_text = config::normalize_text(&win32::window_text(ctx.controls.text_edit));
    // SAFETY: BM_GETCHECK only reads the check state of our checkbox.
    let start_with_windows =
        unsafe { SendMessageW(ctx.controls.autostart_check, BM_GETCHECK, 0, 0) } != 0;

    let settings = Settings {
        interval_minutes,
        overlay_duration_seconds,
        reminder_text,
        start_with_windows,
        paused: false,
    };
    settings.validate().map_err(|err| err.to_string())?;
    Ok(settings)
}

fn populate_form(ctx: &SettingsCtx, settings: &Settings) {
    let preset = INTERVAL_PRESETS_MINUTES
        .iter()
        .position(|&minutes| minutes == settings.interval_minutes);
    let selection = preset.unwrap_or(INTERVAL_PRESETS_MINUTES.len());
    // SAFETY: all handles are our own controls; CB_SETCURSEL/BM_SETCHECK only
    // change the visual state, EnableWindow toggles the edit field.
    unsafe {
        SendMessageW(ctx.controls.interval_combo, CB_SETCURSEL, selection, 0);
        SendMessageW(
            ctx.controls.autostart_check,
            BM_SETCHECK,
            if settings.start_with_windows {
                BST_CHECKED as usize
            } else {
                BST_UNCHECKED as usize
            },
            0,
        );
        EnableWindow(ctx.controls.interval_edit, i32::from(preset.is_none()));
    }
    win32::set_window_text(
        ctx.controls.interval_edit,
        &settings.interval_minutes.to_string(),
    );
    win32::set_window_text(
        ctx.controls.duration_edit,
        &settings.overlay_duration_seconds.to_string(),
    );
    win32::set_window_text(ctx.controls.text_edit, &settings.reminder_text);
}

fn query_status(ctx: &SettingsCtx) -> StatusSnapshot {
    let mut status = StatusSnapshot {
        paused: false,
        locked: false,
        overlay_active: false,
        next_reminder: None,
    };
    // SAFETY: `controller` is the valid controller window; it writes a
    // StatusSnapshot into the live local through the pointer.
    unsafe {
        SendMessageW(
            ctx.controller,
            messages::GET_STATUS,
            0,
            &mut status as *mut StatusSnapshot as LPARAM,
        );
    }
    status
}

fn refresh_status(ctx: &SettingsCtx) {
    let status = query_status(ctx);
    let next_text = if status.overlay_active {
        "Erinnerung wird gerade angezeigt.".to_string()
    } else if status.locked {
        "Der Bildschirm ist gesperrt.".to_string()
    } else if status.paused {
        "Erinnerungen sind pausiert.".to_string()
    } else {
        match status.next_reminder {
            Some(remaining) => format!("Nächste Erinnerung in {}", format_countdown(remaining)),
            None => "Keine Erinnerung geplant.".to_string(),
        }
    };
    if win32::window_text(ctx.controls.next_label) != next_text {
        win32::set_window_text(ctx.controls.next_label, &next_text);
    }

    let pause_text = if status.paused {
        "Erinnerungen fortsetzen"
    } else {
        "Erinnerungen pausieren"
    };
    if win32::window_text(ctx.controls.pause_btn) != pause_text {
        win32::set_window_text(ctx.controls.pause_btn, pause_text);
        // Owner-draw buttons repaint on WM_DRAWITEM; invalidate so the new
        // label is shown immediately.
        // SAFETY: handle is our own button.
        unsafe {
            InvalidateRect(ctx.controls.pause_btn, ptr::null(), 0);
        }
    }
}

fn show_error(ctx: &SettingsCtx, message: &str) {
    if !message.is_empty() {
        show_message(ctx, "");
    }
    if win32::window_text(ctx.controls.error_label) != message {
        win32::set_window_text(ctx.controls.error_label, message);
    }
    // SAFETY: repaint the static so the error colour from WM_CTLCOLORSTATIC is
    // applied or removed immediately.
    unsafe {
        InvalidateRect(ctx.controls.error_label, ptr::null(), 1);
    }
}

fn show_message(ctx: &SettingsCtx, message: &str) {
    if win32::window_text(ctx.controls.message_label) != message {
        win32::set_window_text(ctx.controls.message_label, message);
    }
    if message.is_empty() {
        win32::kill_timer(ctx.hwnd, TIMER_MESSAGE);
    } else {
        win32::set_timer(ctx.hwnd, TIMER_MESSAGE, MESSAGE_DURATION_MS);
    }
}

fn save(ctx: &SettingsCtx) {
    let settings = match read_form(ctx) {
        Ok(settings) => settings,
        Err(message) => {
            show_error(ctx, &message);
            return;
        }
    };
    // SAFETY: `controller` is the valid controller window; it copies the
    // settings through the pointer during this synchronous SendMessageW call.
    let result = unsafe {
        SendMessageW(
            ctx.controller,
            messages::SAVE_SETTINGS,
            0,
            &settings as *const Settings as LPARAM,
        )
    };
    match result {
        0 => {
            show_error(ctx, "");
            show_message(ctx, "Einstellungen gespeichert.");
        }
        1 => show_error(
            ctx,
            "Der Autostart-Eintrag konnte nicht geändert werden. Es wurde nichts gespeichert.",
        ),
        _ => show_error(
            ctx,
            "Die Einstellungen konnten nicht gespeichert werden. Bitte die Schreibrechte für %APPDATA%\\ClearMind prüfen.",
        ),
    }
}

fn test_overlay(ctx: &SettingsCtx) {
    let settings = match read_form(ctx) {
        Ok(settings) => settings,
        Err(message) => {
            show_error(ctx, &message);
            return;
        }
    };
    let request = TestRequest {
        text: settings.reminder_text,
        duration_secs: settings.overlay_duration_seconds,
    };
    // SAFETY: `controller` is valid; it copies the request during the
    // synchronous SendMessageW call.
    let result = unsafe {
        SendMessageW(
            ctx.controller,
            messages::TEST_OVERLAY,
            0,
            &request as *const TestRequest as LPARAM,
        )
    };
    if result == 0 {
        show_error(ctx, "");
    } else {
        show_error(ctx, "Das Test-Overlay kann gerade nicht angezeigt werden.");
    }
}

fn toggle_pause(ctx: &SettingsCtx) {
    let status = query_status(ctx);
    let pause = !status.paused;
    // SAFETY: `controller` is valid; the message only carries a boolean flag.
    let result =
        unsafe { SendMessageW(ctx.controller, messages::SET_PAUSED, usize::from(pause), 0) };
    if result == 0 {
        show_error(ctx, "");
    } else {
        show_error(
            ctx,
            "Der Pausenzustand konnte nicht gespeichert werden. Bitte die Schreibrechte für %APPDATA%\\ClearMind prüfen.",
        );
    }
    refresh_status(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitted_scale_shrinks_window_to_work_area() {
        // Logical frame includes chrome; at 175 % a 648 px client is ~1134 px
        // tall plus caption, which does not fit a 1080p work area.
        let frame = |scale: f32| -> (i32, i32) {
            let width = (620.0 * scale).round() as i32 + 16;
            let height = (648.0 * scale).round() as i32 + 39;
            (width, height)
        };
        let scale = fitted_scale(175.0 / 96.0, 1920, 1050, frame);
        let (width, height) = frame(scale);
        assert!(width <= 1920, "width {width}");
        assert!(height <= 1050, "height {height}");
        assert!(scale < 175.0 / 96.0);
        assert!((fitted_scale(1.0, 1920, 1050, frame) - 1.0).abs() < f32::EPSILON);
    }
}
