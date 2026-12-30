//! Native Win32 settings window.

// `HINSTANCE` is an opaque handle passed back to Win32, never dereferenced by
// Rust.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreatePen, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetMonitorInfoW,
    InvalidateRect, MonitorFromRect, MonitorFromWindow, RoundRect, SelectObject, SetBkColor,
    SetTextColor, HBRUSH, HDC, HFONT, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
    PS_SOLID,
};
use windows_sys::Win32::UI::Controls::{
    BST_CHECKED, BST_UNCHECKED, DRAWITEMSTRUCT, EM_SETLIMITTEXT, EM_SETSEL, ODT_BUTTON, ODT_STATIC,
    WM_MOUSELEAVE,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, IsWindowEnabled, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_RETURN,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DrawIconEx, GetCursorPos,
    GetDlgCtrlID, GetParent, GetWindowRect, LoadIconW, MoveWindow, PostMessageW, SendMessageW,
    SetForegroundWindow, SetWindowPos, ShowWindow, SystemParametersInfoW, BM_GETCHECK, BM_SETCHECK,
    BN_CLICKED, BS_AUTOCHECKBOX, BS_OWNERDRAW, CREATESTRUCTW, DI_NORMAL, DLGC_WANTALLKEYS,
    EN_CHANGE, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_NUMBER, ES_WANTRETURN, HICON,
    IDCANCEL, IDI_APPLICATION, IDOK, MSG, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER,
    SW_SHOWNORMAL, WM_COMMAND, WM_CREATE, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC,
    WM_DPICHANGED, WM_DRAWITEM, WM_ENABLE, WM_ERASEBKGND, WM_GETDLGCODE, WM_KEYDOWN, WM_KILLFOCUS,
    WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_SETFOCUS, WM_SETFONT, WM_TIMER, WS_CAPTION, WS_CHILD,
    WS_EX_CONTROLPARENT, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
    WS_VSCROLL,
};

/// `SS_RIGHT` from `Win32::System::SystemServices` (static text, right-aligned).
const SS_RIGHT: u32 = 0x0000_0002;
/// `SS_OWNERDRAW` (static control painted through WM_DRAWITEM).
const SS_OWNERDRAW: u32 = 0x0000_000D;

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
    self, ButtonStyle, ID_AUTOSTART_CHECK, ID_CHAR_COUNTER, ID_DURATION_EDIT, ID_ERROR_LABEL,
    ID_INTERVAL_EDIT, ID_INTERVAL_PRESET_BASE, ID_MESSAGE_LABEL, ID_PAUSE_BUTTON, ID_SAVE_BUTTON,
    ID_STATUS_CHIP, ID_TEST_BUTTON, ID_TEXT_EDIT, INTERVAL_PRESET_COUNT,
};
use crate::state::{format_countdown, StatusSnapshot};
use crate::theme::{ACCENT, BG, BORDER, CARD, ERROR, TEXT, TEXT_SECONDARY, WHITE};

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
const CLIENT_WIDTH: i32 = 680;
const CLIENT_HEIGHT: i32 = 628;
const SETTINGS_STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
const SETTINGS_EX_STYLE: u32 = WS_EX_CONTROLPARENT;

/// Maximum number of characters accepted by the text edit control. Slightly
/// above the validated limit so the validation error can be demonstrated.
const TEXT_EDIT_LIMIT: usize = MAX_REMINDER_TEXT_CHARS + 100;

const PRESET_LABELS: [&str; INTERVAL_PRESET_COUNT] = ["5", "15", "30", "45", "60", "Eigene"];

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
            title: create_font(s(26), FONT_WEIGHT_SEMIBOLD),
            subtitle: create_font(s(12), FONT_WEIGHT_REGULAR),
            section: create_font(s(15), FONT_WEIGHT_SEMIBOLD),
            body: create_font(s(13), FONT_WEIGHT_REGULAR),
            small: create_font(s(12), FONT_WEIGHT_REGULAR),
            emphasis: create_font(s(12), FONT_WEIGHT_SEMIBOLD),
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
    status_chip: HWND,
    card1_title: HWND,
    card2_title: HWND,
    interval_label: HWND,
    interval_buttons: [HWND; INTERVAL_PRESET_COUNT],
    custom_label: HWND,
    interval_edit: HWND,
    interval_hint: HWND,
    duration_label: HWND,
    duration_edit: HWND,
    duration_hint: HWND,
    text_label: HWND,
    char_counter: HWND,
    text_edit: HWND,
    autostart_check: HWND,
    error_label: HWND,
    message_label: HWND,
    save_btn: HWND,
    test_btn: HWND,
    pause_btn: HWND,
}

impl Controls {
    fn empty() -> Self {
        Self {
            title: ptr::null_mut(),
            subtitle: ptr::null_mut(),
            status_chip: ptr::null_mut(),
            card1_title: ptr::null_mut(),
            card2_title: ptr::null_mut(),
            interval_label: ptr::null_mut(),
            interval_buttons: [ptr::null_mut(); INTERVAL_PRESET_COUNT],
            custom_label: ptr::null_mut(),
            interval_edit: ptr::null_mut(),
            interval_hint: ptr::null_mut(),
            duration_label: ptr::null_mut(),
            duration_edit: ptr::null_mut(),
            duration_hint: ptr::null_mut(),
            text_label: ptr::null_mut(),
            char_counter: ptr::null_mut(),
            text_edit: ptr::null_mut(),
            autostart_check: ptr::null_mut(),
            error_label: ptr::null_mut(),
            message_label: ptr::null_mut(),
            save_btn: ptr::null_mut(),
            test_btn: ptr::null_mut(),
            pause_btn: ptr::null_mut(),
        }
    }

    fn buttons(&self) -> impl Iterator<Item = HWND> + '_ {
        self.interval_buttons
            .iter()
            .copied()
            .chain([self.save_btn, self.test_btn, self.pause_btn])
    }

    fn all_valid(&self) -> bool {
        let singles = [
            self.title,
            self.subtitle,
            self.status_chip,
            self.card1_title,
            self.card2_title,
            self.interval_label,
            self.custom_label,
            self.interval_edit,
            self.interval_hint,
            self.duration_label,
            self.duration_edit,
            self.duration_hint,
            self.text_label,
            self.char_counter,
            self.text_edit,
            self.autostart_check,
            self.error_label,
            self.message_label,
            self.save_btn,
            self.test_btn,
            self.pause_btn,
        ];
        singles.iter().all(|control| !control.is_null())
            && self
                .interval_buttons
                .iter()
                .all(|control| !control.is_null())
    }

    fn is_preset_button(&self, hwnd: HWND) -> bool {
        self.interval_buttons.contains(&hwnd)
    }
}

/// State attached to the settings window (`GWLP_USERDATA`).
struct SettingsCtx {
    controller: HWND,
    hwnd: HWND,
    icon: HICON,
    /// Effective UI scale (DPI scale clamped to the work area).
    scale: f32,
    controls: Controls,
    fonts: Fonts,
    bg_brush: HBRUSH,
    card_brush: HBRUSH,
    input_brush: HBRUSH,
    /// Selected interval button index; `5` is the custom ("Eigene") mode.
    selected_preset: usize,
    status_paused: bool,
}

impl Drop for SettingsCtx {
    fn drop(&mut self) {
        self.fonts.delete_all();
        // SAFETY: the brushes were created in `on_create` for this context.
        unsafe {
            for brush in [self.bg_brush, self.card_brush, self.input_brush] {
                if !brush.is_null() {
                    DeleteObject(brush);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Geometry {
    scale: f32,
}

impl Geometry {
    fn p(&self, value: i32) -> i32 {
        (value as f32 * self.scale).round() as i32
    }

    fn rect(&self, x: i32, y: i32, width: i32, height: i32) -> RECT {
        let left = self.p(x);
        let top = self.p(y);
        RECT {
            left,
            top,
            right: left + self.p(width).max(1),
            bottom: top + self.p(height).max(1),
        }
    }

    fn logo(&self) -> RECT {
        self.rect(32, 20, 36, 36)
    }

    fn status_chip(&self) -> RECT {
        self.rect(438, 24, 210, 32)
    }

    fn card1(&self) -> RECT {
        self.rect(32, 88, 616, 208)
    }

    fn card2(&self) -> RECT {
        self.rect(32, 308, 616, 196)
    }

    fn interval_edit_frame(&self) -> RECT {
        self.rect(160, 196, 76, 28)
    }

    fn duration_edit_frame(&self) -> RECT {
        self.rect(52, 254, 76, 28)
    }

    fn text_edit_frame(&self) -> RECT {
        self.rect(52, 374, 576, 78)
    }

    fn preset_button(&self, index: usize) -> RECT {
        self.rect(52 + index as i32 * 97, 156, 89, 32)
    }
}

fn inset(rect: RECT, by: i32) -> RECT {
    RECT {
        left: rect.left + by,
        top: rect.top + by,
        right: rect.right - by,
        bottom: rect.bottom - by,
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
    // Request rounded corners on Windows 11; unsupported systems simply ignore
    // the attribute.
    let preference: i32 = DWMWCP_ROUND;
    // SAFETY: `hwnd` is a valid window of this process and `preference` is a
    // live i32 with its size passed alongside.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &preference as *const i32 as *const c_void,
            size_of::<i32>() as u32,
        );
    }
    // Focus the currently selected interval preset so keyboard users start on
    // the active choice.
    // SAFETY: `hwnd` was just created on this thread and initialised in
    // `on_create`, which stored the context in GWLP_USERDATA.
    let initial_focus = unsafe {
        let ctx = win32::user_data::<SettingsCtx>(hwnd);
        if ctx.is_null() {
            ptr::null_mut()
        } else {
            let index = (*ctx).selected_preset.min(INTERVAL_PRESET_COUNT - 1);
            (*ctx).controls.interval_buttons[index]
        }
    };
    // SAFETY: `hwnd` is the freshly created window of this thread.
    unsafe {
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
        if !initial_focus.is_null() {
            SetFocus(initial_focus);
        }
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
            paint_settings(hwnd, ctx);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            let control = lparam as HWND;
            let id = if control.is_null() {
                0
            } else {
                // SAFETY: `control` is the child window that requested colours.
                unsafe { GetDlgCtrlID(control) }
            };
            let c = &ctx.controls;
            let secondary = !control.is_null()
                && [
                    c.subtitle,
                    c.interval_label,
                    c.custom_label,
                    c.interval_hint,
                    c.duration_label,
                    c.duration_hint,
                    c.text_label,
                    c.char_counter,
                ]
                .contains(&control);
            let on_card = !control.is_null()
                && ([
                    c.card1_title,
                    c.card2_title,
                    c.interval_label,
                    c.custom_label,
                    c.interval_hint,
                    c.duration_label,
                    c.duration_hint,
                    c.text_label,
                    c.char_counter,
                    c.interval_edit,
                    c.duration_edit,
                    c.text_edit,
                    c.autostart_check,
                ]
                .contains(&control)
                    || c.is_preset_button(control));
            let disabled_edit =
                control == c.interval_edit && unsafe { IsWindowEnabled(control) } == 0;
            let color = if id == ID_ERROR_LABEL {
                ERROR
            } else if id == ID_MESSAGE_LABEL {
                ACCENT
            } else if secondary || disabled_edit {
                TEXT_SECONDARY
            } else {
                TEXT
            };
            // SAFETY: `hdc` is the device context of a child control of this
            // window; colours and the returned brush are valid during the draw.
            unsafe {
                SetTextColor(hdc, color);
                SetBkColor(hdc, if on_card { WHITE } else { BG });
            }
            if on_card {
                ctx.card_brush as LRESULT
            } else {
                ctx.bg_brush as LRESULT
            }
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
        WM_DRAWITEM => {
            if lparam != 0 {
                // SAFETY: for WM_DRAWITEM lParam is a valid DRAWITEMSTRUCT pointer for the duration
                // of the message; it belongs to one of our owner-draw controls.
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                if dis.CtlType == ODT_STATIC && dis.CtlID == ID_STATUS_CHIP as u32 {
                    controls::draw_chip(dis, ctx.status_paused);
                    return 1;
                }
                if dis.CtlType == ODT_BUTTON {
                    let id = dis.CtlID as i32;
                    let is_preset = id >= ID_INTERVAL_PRESET_BASE
                        && id < ID_INTERVAL_PRESET_BASE + INTERVAL_PRESET_COUNT as i32;
                    let selected =
                        is_preset && ctx.selected_preset == (id - ID_INTERVAL_PRESET_BASE) as usize;
                    // SAFETY: `dis.hwndItem` is our live button.
                    let hovered = cursor_over(dis.hwndItem);
                    controls::draw_button(
                        dis,
                        ButtonStyle {
                            primary: id == ID_SAVE_BUTTON,
                            selected,
                            hovered,
                            background: if is_preset { CARD } else { BG },
                        },
                    );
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
    // SAFETY: resource id 1 is the embedded icon group; falls back to the
    // shared system icon. Shared icons must not be destroyed.
    let icon = unsafe {
        let loaded = LoadIconW(hinstance, 1 as *const u16);
        if loaded.is_null() {
            LoadIconW(ptr::null_mut(), IDI_APPLICATION)
        } else {
            loaded
        }
    };

    // SAFETY: font/brush creation only allocates GDI objects; they are owned
    // by the context and deleted in its Drop implementation.
    let ctx = Box::new(SettingsCtx {
        controller,
        hwnd,
        icon,
        scale,
        controls: Controls::empty(),
        fonts: Fonts::create(scale),
        bg_brush: unsafe { CreateSolidBrush(BG) },
        card_brush: unsafe { CreateSolidBrush(CARD) },
        input_brush: unsafe { CreateSolidBrush(WHITE) },
        selected_preset: INTERVAL_PRESET_COUNT - 1,
        status_paused: false,
    });
    let ctx_ptr = Box::into_raw(ctx);
    win32::set_user_data(hwnd, ctx_ptr as *mut c_void);
    // SAFETY: `ctx_ptr` is the freshly allocated box stored in GWLP_USERDATA;
    // it stays alive until WM_NCDESTROY, which also runs if WM_CREATE fails.
    let ctx = unsafe { &mut *ctx_ptr };

    if !ctx.fonts.all_valid()
        || ctx.bg_brush.is_null()
        || ctx.card_brush.is_null()
        || ctx.input_brush.is_null()
    {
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
    let status_chip = create_child(
        hinstance,
        0,
        "STATIC",
        "",
        SS_OWNERDRAW,
        hwnd,
        ID_STATUS_CHIP,
        (0, 0, 0, 0),
    );
    let card1_title = create_child(hinstance, 0, "STATIC", "Rhythmus", 0, hwnd, 0, (0, 0, 0, 0));
    let card2_title = create_child(
        hinstance,
        0,
        "STATIC",
        "Nachricht",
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
    let mut interval_buttons = [ptr::null_mut(); INTERVAL_PRESET_COUNT];
    for (index, button) in interval_buttons.iter_mut().enumerate() {
        *button = create_child(
            hinstance,
            0,
            "BUTTON",
            PRESET_LABELS[index],
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            hwnd,
            ID_INTERVAL_PRESET_BASE + index as i32,
            (0, 0, 0, 0),
        );
    }
    let custom_label = create_child(
        hinstance,
        0,
        "STATIC",
        "Eigene Minuten",
        0,
        hwnd,
        0,
        (0, 0, 0, 0),
    );
    let interval_edit = create_child(
        hinstance,
        0,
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
        "Anzeigedauer",
        0,
        hwnd,
        0,
        (0, 0, 0, 0),
    );
    let duration_edit = create_child(
        hinstance,
        0,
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
    let char_counter = create_child(
        hinstance,
        0,
        "STATIC",
        &format!("0 / {MAX_REMINDER_TEXT_CHARS} Zeichen"),
        SS_RIGHT,
        hwnd,
        ID_CHAR_COUNTER,
        (0, 0, 0, 0),
    );
    let text_edit = create_child(
        hinstance,
        0,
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
        "Testen",
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        hwnd,
        ID_TEST_BUTTON,
        (0, 0, 0, 0),
    );
    let pause_btn = create_child(
        hinstance,
        0,
        "BUTTON",
        "Pausieren",
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        hwnd,
        ID_PAUSE_BUTTON,
        (0, 0, 0, 0),
    );

    ctx.controls = Controls {
        title,
        subtitle,
        status_chip,
        card1_title,
        card2_title,
        interval_label,
        interval_buttons,
        custom_label,
        interval_edit,
        interval_hint,
        duration_label,
        duration_edit,
        duration_hint,
        text_label,
        char_counter,
        text_edit,
        autostart_check,
        error_label,
        message_label,
        save_btn,
        test_btn,
        pause_btn,
    };
    if !ctx.controls.all_valid() {
        return -1;
    }
    for button in ctx.controls.buttons() {
        install_button_subclass(button);
    }
    apply_fonts(ctx);
    layout_controls(ctx);

    // SAFETY: `text_edit` is our edit control; it copies the limit.
    unsafe {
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
    let styled: [(HWND, HFONT); 18] = [
        (c.title, ctx.fonts.title),
        (c.subtitle, ctx.fonts.subtitle),
        (c.status_chip, ctx.fonts.emphasis),
        (c.card1_title, ctx.fonts.section),
        (c.card2_title, ctx.fonts.section),
        (c.interval_label, ctx.fonts.small),
        (c.custom_label, ctx.fonts.small),
        (c.interval_hint, ctx.fonts.small),
        (c.duration_label, ctx.fonts.small),
        (c.duration_hint, ctx.fonts.small),
        (c.text_label, ctx.fonts.small),
        (c.char_counter, ctx.fonts.small),
        (c.interval_edit, ctx.fonts.body),
        (c.duration_edit, ctx.fonts.body),
        (c.text_edit, ctx.fonts.body),
        (c.autostart_check, ctx.fonts.body),
        (c.error_label, ctx.fonts.emphasis),
        (c.message_label, ctx.fonts.emphasis),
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
    let g = Geometry { scale: ctx.scale };
    let c = &ctx.controls;
    let placed: [(HWND, RECT); 20] = [
        (c.title, g.rect(80, 14, 260, 36)),
        (c.subtitle, g.rect(80, 50, 300, 18)),
        (c.status_chip, g.status_chip()),
        (c.card1_title, g.rect(52, 106, 200, 22)),
        (c.card2_title, g.rect(52, 326, 200, 22)),
        (c.interval_label, g.rect(52, 134, 300, 18)),
        (c.custom_label, g.rect(52, 198, 100, 18)),
        (c.interval_edit, inset(g.interval_edit_frame(), 1)),
        (c.interval_hint, g.rect(244, 200, 200, 18)),
        (c.duration_label, g.rect(52, 232, 300, 18)),
        (c.duration_edit, inset(g.duration_edit_frame(), 1)),
        (c.duration_hint, g.rect(136, 258, 220, 18)),
        (c.text_label, g.rect(52, 352, 250, 18)),
        (c.char_counter, g.rect(408, 352, 220, 18)),
        (c.text_edit, inset(g.text_edit_frame(), 1)),
        (c.autostart_check, g.rect(52, 462, 400, 24)),
        (c.error_label, g.rect(32, 512, 616, 18)),
        (c.message_label, g.rect(32, 532, 616, 18)),
        (c.test_btn, g.rect(32, 556, 100, 40)),
        (c.pause_btn, g.rect(140, 556, 128, 40)),
    ];
    for (control, rect) in placed {
        if !control.is_null() {
            place(control, rect);
        }
    }
    for (index, &button) in c.interval_buttons.iter().enumerate() {
        place(button, g.preset_button(index));
    }
    place(c.save_btn, g.rect(488, 556, 160, 40));
}

fn place(hwnd: HWND, rect: RECT) {
    if hwnd.is_null() {
        return;
    }
    // SAFETY: `hwnd` is a child control of this window.
    unsafe {
        MoveWindow(
            hwnd,
            rect.left,
            rect.top,
            (rect.right - rect.left).max(1),
            (rect.bottom - rect.top).max(1),
            1,
        );
    }
}

fn paint_settings(hwnd: HWND, ctx: &SettingsCtx) {
    // SAFETY: PAINTSTRUCT is a plain C struct, all-zero is valid.
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    // SAFETY: called from WM_PAINT of our own window; BeginPaint/EndPaint are
    // paired and GDI objects are restored and deleted before returning.
    unsafe {
        let hdc = BeginPaint(hwnd, &mut ps);
        if hdc.is_null() {
            return;
        }
        let mut client: RECT = std::mem::zeroed();
        windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client);
        FillRect(hdc, &client, ctx.bg_brush);

        let g = Geometry { scale: ctx.scale };
        if !ctx.icon.is_null() {
            let logo = g.logo();
            DrawIconEx(
                hdc,
                logo.left,
                logo.top,
                ctx.icon,
                (logo.right - logo.left).max(1),
                (logo.bottom - logo.top).max(1),
                0,
                ptr::null_mut(),
                DI_NORMAL,
            );
        }

        draw_card(hdc, g.card1(), g.p(24));
        draw_card(hdc, g.card2(), g.p(24));
        for frame in [
            g.interval_edit_frame(),
            g.duration_edit_frame(),
            g.text_edit_frame(),
        ] {
            draw_card(hdc, frame, g.p(12));
        }
        EndPaint(hwnd, &ps);
    }
}

unsafe fn draw_card(hdc: HDC, rect: RECT, corner: i32) {
    // SAFETY: `hdc` is a valid paint device context; GDI objects are restored
    // and deleted before returning.
    unsafe {
        let brush = CreateSolidBrush(CARD);
        let pen = CreatePen(PS_SOLID, 1, BORDER);
        if !brush.is_null() && !pen.is_null() {
            let previous_brush = SelectObject(hdc, brush);
            let previous_pen = SelectObject(hdc, pen);
            let corner = corner.max(2);
            RoundRect(
                hdc,
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                corner,
                corner,
            );
            SelectObject(hdc, previous_pen);
            SelectObject(hdc, previous_brush);
        }
        if !brush.is_null() {
            DeleteObject(brush);
        }
        if !pen.is_null() {
            DeleteObject(pen);
        }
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

fn install_button_subclass(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    let data = Box::into_raw(Box::new(false)) as usize;
    // SAFETY: `hwnd` is a live button of this window; the refdata pointer is
    // released in WM_NCDESTROY of the subclass.
    let ok = unsafe { SetWindowSubclass(hwnd, Some(button_subclass), SUBCLASS_ID, data) };
    if ok == 0 {
        // SAFETY: subclass installation failed, so WM_NCDESTROY will not free
        // the refdata allocation.
        unsafe {
            drop(Box::from_raw(data as *mut bool));
        }
    }
}

unsafe extern "system" fn button_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid: usize,
    refdata: usize,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            if refdata != 0 {
                let hovered = refdata as *mut bool;
                if unsafe { !*hovered } {
                    // SAFETY: `refdata` is the live boxed flag for this button.
                    unsafe {
                        *hovered = true;
                        InvalidateRect(hwnd, ptr::null(), 0);
                    }
                }
            }
            let mut track: TRACKMOUSEEVENT = unsafe { std::mem::zeroed() };
            track.cbSize = size_of::<TRACKMOUSEEVENT>() as u32;
            track.dwFlags = TME_LEAVE;
            track.hwndTrack = hwnd;
            // SAFETY: `track` is a fully initialised TRACKMOUSEEVENT for this
            // live button window.
            unsafe {
                TrackMouseEvent(&mut track);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
        }
        WM_MOUSELEAVE => {
            if refdata != 0 {
                let hovered = refdata as *mut bool;
                if unsafe { *hovered } {
                    // SAFETY: as above.
                    unsafe {
                        *hovered = false;
                        InvalidateRect(hwnd, ptr::null(), 0);
                    }
                }
            }
            // SAFETY: default button processing.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE => {
            // SAFETY: repaint the button with its focus/enabled state.
            unsafe {
                InvalidateRect(hwnd, ptr::null(), 0);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
        }
        WM_GETDLGCODE => {
            // SAFETY: `hwnd` is our button; `lparam` is a MSG pointer or null.
            let base = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            let id = unsafe { GetDlgCtrlID(hwnd) };
            let special = id == ID_TEST_BUTTON || id == ID_PAUSE_BUTTON;
            let is_enter = lparam != 0
                && unsafe {
                    let message = &*(lparam as *const MSG);
                    message.message == WM_KEYDOWN && message.wParam == VK_RETURN as usize
                };
            if special && is_enter {
                base | DLGC_WANTALLKEYS as LRESULT
            } else {
                base
            }
        }
        WM_KEYDOWN if wparam == VK_RETURN as usize => {
            let id = unsafe { GetDlgCtrlID(hwnd) };
            if id == ID_TEST_BUTTON || id == ID_PAUSE_BUTTON {
                // SAFETY: the parent is the settings window; saving runs
                // synchronously via WM_COMMAND.
                let parent = unsafe { GetParent(hwnd) };
                if !parent.is_null() {
                    // SAFETY: ID_SAVE_BUTTON with BN_CLICKED is handled by the
                    // parent's WM_COMMAND branch.
                    unsafe {
                        SendMessageW(parent, WM_COMMAND, ID_SAVE_BUTTON as usize, 0);
                    }
                }
                return 0;
            }
            // SAFETY: default button processing.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        WM_NCDESTROY => {
            // SAFETY: removes the subclass installed in `install_button_subclass`.
            unsafe {
                RemoveWindowSubclass(hwnd, Some(button_subclass), uid);
            }
            if refdata != 0 {
                // SAFETY: reclaims the boxed hover flag exactly once.
                unsafe {
                    drop(Box::from_raw(refdata as *mut bool));
                }
            }
            // SAFETY: default processing after cleanup.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        _ => {
            // SAFETY: forwards all other messages to the original button.
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
    }
}

fn cursor_over(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let mut point = POINT { x: 0, y: 0 };
    let mut rect: RECT = unsafe { std::mem::zeroed() };
    // SAFETY: both out-pointers are valid locals; the calls only read state.
    unsafe {
        GetCursorPos(&mut point);
        GetWindowRect(hwnd, &mut rect);
    }
    point.x >= rect.left && point.x < rect.right && point.y >= rect.top && point.y < rect.bottom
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

fn on_command(hwnd: HWND, ctx: &mut SettingsCtx, id: i32, code: u32) {
    if !ctx.controls.all_valid() {
        return;
    }
    if id >= ID_INTERVAL_PRESET_BASE && id < ID_INTERVAL_PRESET_BASE + INTERVAL_PRESET_COUNT as i32
    {
        if code == BN_CLICKED {
            show_error(ctx, "");
            on_preset_clicked(ctx, (id - ID_INTERVAL_PRESET_BASE) as usize);
        }
        return;
    }
    match id {
        ID_INTERVAL_EDIT | ID_DURATION_EDIT if code == EN_CHANGE => show_error(ctx, ""),
        ID_TEXT_EDIT if code == EN_CHANGE => {
            show_error(ctx, "");
            update_counter(ctx);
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

fn on_preset_clicked(ctx: &mut SettingsCtx, index: usize) {
    if index >= INTERVAL_PRESET_COUNT {
        return;
    }
    ctx.selected_preset = index;
    if let Some(&minutes) = INTERVAL_PRESETS_MINUTES.get(index) {
        win32::set_window_text(ctx.controls.interval_edit, &minutes.to_string());
        // SAFETY: both handles are our own controls; disabled state switches
        // the edit to WM_CTLCOLORSTATIC.
        unsafe {
            EnableWindow(ctx.controls.interval_edit, 0);
            InvalidateRect(ctx.controls.interval_edit, ptr::null(), 1);
        }
    } else {
        // SAFETY: enable the custom field and select its content for quick
        // replacement.
        unsafe {
            EnableWindow(ctx.controls.interval_edit, 1);
            SetFocus(ctx.controls.interval_edit);
            SendMessageW(ctx.controls.interval_edit, EM_SETSEL, 0, -1);
        }
    }
    for &button in &ctx.controls.interval_buttons {
        // SAFETY: repaint all preset buttons with the new selected state.
        unsafe {
            InvalidateRect(button, ptr::null(), 0);
        }
    }
}

fn update_counter(ctx: &SettingsCtx) {
    let count = win32::window_text(ctx.controls.text_edit).chars().count();
    let text = format!("{count} / {MAX_REMINDER_TEXT_CHARS} Zeichen");
    if win32::window_text(ctx.controls.char_counter) != text {
        win32::set_window_text(ctx.controls.char_counter, &text);
    }
}

/// Reads and validates the form. Returns a user-facing German error message on
/// invalid input.
fn read_form(ctx: &SettingsCtx) -> Result<Settings, String> {
    let interval_minutes = if let Some(&minutes) = INTERVAL_PRESETS_MINUTES.get(ctx.selected_preset)
    {
        minutes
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

fn populate_form(ctx: &mut SettingsCtx, settings: &Settings) {
    let preset = INTERVAL_PRESETS_MINUTES
        .iter()
        .position(|&minutes| minutes == settings.interval_minutes)
        .unwrap_or(INTERVAL_PRESET_COUNT - 1);
    ctx.selected_preset = preset;
    // SAFETY: all handles are our own controls; BM_SETCHECK only changes the
    // visual state, EnableWindow toggles the custom edit field.
    unsafe {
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
        EnableWindow(
            ctx.controls.interval_edit,
            i32::from(preset == INTERVAL_PRESET_COUNT - 1),
        );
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
    update_counter(ctx);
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

fn refresh_status(ctx: &mut SettingsCtx) {
    let status = query_status(ctx);
    let chip_text = if status.overlay_active {
        "Pause läuft".to_string()
    } else if status.locked {
        "Gesperrt".to_string()
    } else if status.paused {
        "Pausiert".to_string()
    } else {
        match status.next_reminder {
            Some(remaining) => format!("Nächste Pause in {}", format_countdown(remaining)),
            None => "Keine Pause geplant".to_string(),
        }
    };
    let chip_changed = win32::window_text(ctx.controls.status_chip) != chip_text;
    if chip_changed {
        win32::set_window_text(ctx.controls.status_chip, &chip_text);
    }
    if chip_changed || ctx.status_paused != status.paused {
        ctx.status_paused = status.paused;
        // SAFETY: repaint the owner-draw chip with its new text/state.
        unsafe {
            InvalidateRect(ctx.controls.status_chip, ptr::null(), 0);
        }
    }

    let pause_text = if status.paused {
        "Fortsetzen"
    } else {
        "Pausieren"
    };
    if win32::window_text(ctx.controls.pause_btn) != pause_text {
        win32::set_window_text(ctx.controls.pause_btn, pause_text);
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

fn toggle_pause(ctx: &mut SettingsCtx) {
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
