//! Native Win32 settings window.
//!
//! The window is created on demand when the user opens it from the tray or
//! starts a second instance. Closing it only destroys the window; ClearMind
//! keeps running in the background. While the window is visible a 1-second
//! timer refreshes the "next reminder" label; the timer dies with the window.

// `HINSTANCE` is an opaque handle passed back to Win32, never dereferenced by
// Rust.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetStockObject, InvalidateRect,
    RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor, HBRUSH, HDC, HFONT, NULL_PEN,
    PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::{
    BST_CHECKED, BST_UNCHECKED, DRAWITEMSTRUCT, EM_SETLIMITTEXT, EM_SETSEL, ODT_BUTTON,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetDlgItem, PostMessageW,
    SendMessageW, SetForegroundWindow, ShowWindow, SystemParametersInfoW, BM_GETCHECK, BM_SETCHECK,
    BN_CLICKED, BS_AUTOCHECKBOX, BS_OWNERDRAW, CBN_SELCHANGE, CBS_DROPDOWNLIST, CB_ADDSTRING,
    CB_GETCURSEL, CB_SETCURSEL, CREATESTRUCTW, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE,
    ES_NUMBER, ES_WANTRETURN, IDCANCEL, IDOK, SPI_GETWORKAREA, SW_SHOWNORMAL, WM_COMMAND,
    WM_CREATE, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DRAWITEM,
    WM_ERASEBKGND, WM_NCDESTROY, WM_PAINT, WM_SETFONT, WM_TIMER, WS_CAPTION, WS_CHILD,
    WS_EX_CLIENTEDGE, WS_EX_CONTROLPARENT, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE, WS_VSCROLL,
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
    ID_INTERVAL_EDIT, ID_NEXT_LABEL, ID_PAUSE_BUTTON, ID_SAVE_BUTTON, ID_TEST_BUTTON, ID_TEXT_EDIT,
};
use crate::state::{format_countdown, StatusSnapshot};
use crate::theme::{ACCENT, BG, TEXT, WHITE};

/// Window class name of the settings window.
pub const SETTINGS_CLASS: &str = "ClearMindSettings";
/// Refresh timer (only active while the window exists).
pub const TIMER_REFRESH: usize = 4;
const REFRESH_INTERVAL_MS: u32 = 1000;

// Logical client size at 96 DPI; scaled by the DPI of the primary monitor.
const CLIENT_WIDTH: i32 = 620;
const CLIENT_HEIGHT: i32 = 648;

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

struct Controls {
    interval_combo: HWND,
    interval_edit: HWND,
    duration_edit: HWND,
    text_edit: HWND,
    autostart_check: HWND,
    save_btn: HWND,
    test_btn: HWND,
    pause_btn: HWND,
    error_label: HWND,
    next_label: HWND,
}

impl Controls {
    fn empty() -> Self {
        Self {
            interval_combo: ptr::null_mut(),
            interval_edit: ptr::null_mut(),
            duration_edit: ptr::null_mut(),
            text_edit: ptr::null_mut(),
            autostart_check: ptr::null_mut(),
            save_btn: ptr::null_mut(),
            test_btn: ptr::null_mut(),
            pause_btn: ptr::null_mut(),
            error_label: ptr::null_mut(),
            next_label: ptr::null_mut(),
        }
    }

    fn all_valid(&self) -> bool {
        !self.interval_combo.is_null()
            && !self.interval_edit.is_null()
            && !self.duration_edit.is_null()
            && !self.text_edit.is_null()
            && !self.autostart_check.is_null()
            && !self.save_btn.is_null()
            && !self.test_btn.is_null()
            && !self.pause_btn.is_null()
            && !self.error_label.is_null()
            && !self.next_label.is_null()
    }
}

/// State attached to the settings window (`GWLP_USERDATA`).
struct SettingsCtx {
    controller: HWND,
    dpi: u32,
    controls: Controls,
    fonts: Fonts,
    bg_brush: HBRUSH,
    input_brush: HBRUSH,
}

impl Drop for SettingsCtx {
    fn drop(&mut self) {
        // SAFETY: all handles were created in `on_create` for this window and
        // are owned exclusively by this context; none is selected into a DC
        // at this point (WM_NCDESTROY runs after all painting finished).
        unsafe {
            for font in [
                self.fonts.title,
                self.fonts.subtitle,
                self.fonts.section,
                self.fonts.body,
                self.fonts.small,
                self.fonts.emphasis,
            ] {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
            if !self.bg_brush.is_null() {
                DeleteObject(self.bg_brush);
            }
            if !self.input_brush.is_null() {
                DeleteObject(self.input_brush);
            }
        }
    }
}

/// Creates and shows the settings window centered on the primary monitor's
/// work area. Returns the new window handle or null on failure.
pub fn open_settings_window(controller: HWND, hinstance: HINSTANCE) -> HWND {
    let class = to_wide(SETTINGS_CLASS);
    let title = to_wide("ClearMind – Einstellungen");
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let ex_style = WS_EX_CONTROLPARENT;

    let dpi = monitors::enumerate_monitors()
        .first()
        .map(|monitor| monitor.dpi)
        .unwrap_or(96);
    let scale = dpi as f32 / 96.0;
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: (CLIENT_WIDTH as f32 * scale).round() as i32,
        bottom: (CLIENT_HEIGHT as f32 * scale).round() as i32,
    };
    // SAFETY: `frame` is a live RECT initialised with the desired client size.
    unsafe {
        AdjustWindowRectEx(&mut frame, style, 0, ex_style);
    }
    let width = frame.right - frame.left;
    let height = frame.bottom - frame.top;

    // SAFETY: `work` is a live RECT filled by SystemParametersInfoW.
    let mut work = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut RECT as *mut c_void, 0);
    }
    let x = work.left + ((work.right - work.left) - width) / 2;
    let y = work.top + ((work.bottom - work.top) - height).max(0) / 2;

    // SAFETY: class name and title are NUL-terminated buffers alive for the
    // call; `controller` is passed as lpCreateParams and only stored. The
    // window is owned by the calling (UI) thread.
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            class.as_ptr(),
            title.as_ptr(),
            style,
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
    // SAFETY: `ctx_ptr` is the live box stored in GWLP_USERDATA. Only this
    // thread accesses it. Calls made while `ctx` is borrowed (SendMessageW to
    // the controller, GDI calls) never re-enter this window procedure.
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
                SetTextColor(hdc, TEXT);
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
                // SAFETY: for WM_DRAWITEM lParam is a valid DRAWITEMSTRUCT
                // pointer for the duration of the message; it belongs to one
                // of our owner-draw buttons.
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
            }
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
    let scale = dpi as f32 / 96.0;
    let s = |value: i32| -> i32 { (value as f32 * scale).round() as i32 };

    // SAFETY: font/brush creation only allocates GDI objects; they are owned
    // by the context and deleted in its Drop implementation.
    let ctx = Box::new(SettingsCtx {
        controller,
        dpi,
        controls: Controls::empty(),
        fonts: Fonts {
            title: create_font(s(30), FONT_WEIGHT_SEMIBOLD),
            subtitle: create_font(s(13), FONT_WEIGHT_REGULAR),
            section: create_font(s(14), FONT_WEIGHT_SEMIBOLD),
            body: create_font(s(15), FONT_WEIGHT_REGULAR),
            small: create_font(s(12), FONT_WEIGHT_REGULAR),
            emphasis: create_font(s(13), FONT_WEIGHT_SEMIBOLD),
        },
        bg_brush: unsafe { CreateSolidBrush(BG) },
        input_brush: unsafe { CreateSolidBrush(WHITE) },
    });
    let ctx_ptr = Box::into_raw(ctx);
    win32::set_user_data(hwnd, ctx_ptr as *mut c_void);
    // SAFETY: `ctx_ptr` is the freshly allocated box stored in GWLP_USERDATA;
    // it stays alive until WM_NCDESTROY, which also runs if WM_CREATE fails.
    let ctx = unsafe { &mut *ctx_ptr };

    let fonts_ok = [
        ctx.fonts.title,
        ctx.fonts.subtitle,
        ctx.fonts.section,
        ctx.fonts.body,
        ctx.fonts.small,
        ctx.fonts.emphasis,
    ]
    .iter()
    .all(|font| !font.is_null());
    if !fonts_ok || ctx.bg_brush.is_null() || ctx.input_brush.is_null() {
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
        (s(36), s(34), s(320), s(42)),
    );
    let subtitle = create_child(
        hinstance,
        0,
        "STATIC",
        "Kurz innehalten. Klar weiter.",
        0,
        hwnd,
        0,
        (s(36), s(78), s(320), s(20)),
    );
    let interval_label = create_child(
        hinstance,
        0,
        "STATIC",
        "Erinnerungsintervall",
        0,
        hwnd,
        0,
        (s(36), s(122), s(320), s(20)),
    );
    let combo = create_child(
        hinstance,
        0,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
        hwnd,
        ID_INTERVAL_COMBO,
        (s(36), s(148), s(220), s(240)),
    );
    let interval_edit = create_child(
        hinstance,
        WS_EX_CLIENTEDGE,
        "EDIT",
        "",
        ES_NUMBER as u32 | ES_AUTOHSCROLL as u32 | WS_TABSTOP,
        hwnd,
        ID_INTERVAL_EDIT,
        (s(270), s(148), s(80), s(30)),
    );
    let interval_hint = create_child(
        hinstance,
        0,
        "STATIC",
        &format!("Minuten ({MIN_INTERVAL_MINUTES}–{MAX_INTERVAL_MINUTES})"),
        0,
        hwnd,
        0,
        (s(358), s(154), s(200), s(20)),
    );
    let duration_label = create_child(
        hinstance,
        0,
        "STATIC",
        "Automatische Schließung",
        0,
        hwnd,
        0,
        (s(36), s(212), s(400), s(20)),
    );
    let duration_edit = create_child(
        hinstance,
        WS_EX_CLIENTEDGE,
        "EDIT",
        "",
        ES_NUMBER as u32 | ES_AUTOHSCROLL as u32 | WS_TABSTOP,
        hwnd,
        ID_DURATION_EDIT,
        (s(36), s(238), s(80), s(30)),
    );
    let duration_hint = create_child(
        hinstance,
        0,
        "STATIC",
        &format!("Sekunden ({MIN_OVERLAY_DURATION_SECONDS}–{MAX_OVERLAY_DURATION_SECONDS})"),
        0,
        hwnd,
        0,
        (s(124), s(244), s(220), s(20)),
    );
    let text_label = create_child(
        hinstance,
        0,
        "STATIC",
        "Erinnerungstext",
        0,
        hwnd,
        0,
        (s(36), s(302), s(300), s(20)),
    );
    let text_hint = create_child(
        hinstance,
        0,
        "STATIC",
        &format!("Maximal {MAX_REMINDER_TEXT_CHARS} Zeichen"),
        SS_RIGHT,
        hwnd,
        0,
        (s(384), s(304), s(200), s(18)),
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
        (s(36), s(328), s(548), s(130)),
    );
    let autostart_check = create_child(
        hinstance,
        0,
        "BUTTON",
        "Automatisch mit Windows starten",
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        hwnd,
        ID_AUTOSTART_CHECK,
        (s(36), s(478), s(400), s(24)),
    );
    let error_label = create_child(
        hinstance,
        0,
        "STATIC",
        "",
        0,
        hwnd,
        ID_ERROR_LABEL,
        (s(36), s(512), s(548), s(22)),
    );
    let next_label = create_child(
        hinstance,
        0,
        "STATIC",
        "",
        0,
        hwnd,
        ID_NEXT_LABEL,
        (s(36), s(538), s(548), s(22)),
    );
    let save_btn = create_child(
        hinstance,
        0,
        "BUTTON",
        "Speichern",
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        hwnd,
        ID_SAVE_BUTTON,
        (s(36), s(576), s(170), s(42)),
    );
    let test_btn = create_child(
        hinstance,
        0,
        "BUTTON",
        "Test-Overlay",
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        hwnd,
        ID_TEST_BUTTON,
        (s(216), s(576), s(170), s(42)),
    );
    let pause_btn = create_child(
        hinstance,
        0,
        "BUTTON",
        "Erinnerungen pausieren",
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        hwnd,
        ID_PAUSE_BUTTON,
        (s(396), s(576), s(188), s(42)),
    );

    ctx.controls = Controls {
        interval_combo: combo,
        interval_edit,
        duration_edit,
        text_edit,
        autostart_check,
        save_btn,
        test_btn,
        pause_btn,
        error_label,
        next_label,
    };
    if !ctx.controls.all_valid() {
        return -1;
    }

    // Fonts for all text-bearing controls.
    let plain_controls = [
        (title, ctx.fonts.title),
        (subtitle, ctx.fonts.subtitle),
        (interval_label, ctx.fonts.section),
        (interval_hint, ctx.fonts.small),
        (duration_label, ctx.fonts.section),
        (duration_hint, ctx.fonts.small),
        (text_label, ctx.fonts.section),
        (text_hint, ctx.fonts.small),
        (error_label, ctx.fonts.emphasis),
        (next_label, ctx.fonts.body),
    ];
    for (control, font) in plain_controls {
        if !control.is_null() {
            // SAFETY: `control` is a child control of this window and `font`
            // is a valid font owned by the context (deleted in Drop after the
            // window is destroyed).
            unsafe {
                SendMessageW(control, WM_SETFONT, font as usize, 1);
            }
        }
    }
    let body_controls = [
        combo,
        interval_edit,
        duration_edit,
        text_edit,
        autostart_check,
        save_btn,
        test_btn,
        pause_btn,
    ];
    for control in body_controls {
        // SAFETY: as above.
        unsafe {
            SendMessageW(control, WM_SETFONT, ctx.fonts.body as usize, 1);
        }
    }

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
    // SAFETY: class and text are NUL-terminated buffers alive for the call;
    // `parent` is the window currently being created on this thread, so the
    // new child window belongs to the same thread.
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
        let scale = ctx.dpi as f32 / 96.0;
        let s = |value: i32| -> i32 { (value as f32 * scale).round() as i32 };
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
        ID_INTERVAL_COMBO if code == CBN_SELCHANGE => on_preset_changed(ctx),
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
    win32::set_window_text(ctx.controls.error_label, message);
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
            win32::set_window_text(ctx.controls.next_label, "Einstellungen gespeichert.");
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
