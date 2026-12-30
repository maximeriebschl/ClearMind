//! Application entry point and Win32 message plumbing.
//! All domain decisions live in `state::AppCore`.

use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::path::PathBuf;
use std::ptr;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetMessageW, IsChild, IsDialogMessageW, IsIconic, IsWindow, LoadCursorW, LoadIconW,
    MessageBoxW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SendMessageW,
    SetForegroundWindow, ShowWindow, TranslateMessage, CREATESTRUCTW, HICON, IDC_ARROW,
    IDI_APPLICATION, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MSG, SW_RESTORE, SW_SHOW, WM_CLOSE,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_NCCREATE, WM_NCDESTROY, WM_QUERYENDSESSION,
    WM_TIMER, WNDCLASSEXW, WS_OVERLAPPED,
};

use crate::config::{self, LoadStatus, SaveError, Settings};
use crate::monitors::{self, MonitorInfo, Rect};
use crate::overlay;
use crate::platform::{power, session, win32};
use crate::scheduler::countdown_seconds;
use crate::settings;
use crate::single_instance::{self, SingleInstance};
use crate::startup;
use crate::state::{AppCore, OverlayPlan, OverlayTick, StatusSnapshot};
use crate::tray::{self, MenuCommand, TrayEvent, TrayIcon};

/// Window class name of the hidden controller window.
pub const CONTROLLER_CLASS: &str = "ClearMindController";

/// Reminder interval timer on the controller window (one-shot).
pub const TIMER_REMINDER: usize = 1;
/// Countdown timer while an overlay is visible.
pub const TIMER_OVERLAY_COUNTDOWN: usize = 2;
const OVERLAY_COUNTDOWN_INTERVAL_MS: u32 = 200;

/// Custom window messages (`WM_APP + n`).
pub mod messages {
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;

    /// Tray icon callback (lParam = mouse message).
    pub const TRAY_CALLBACK: u32 = WM_APP + 1;
    /// Bring up the settings window (also sent by a second instance).
    pub const SHOW_SETTINGS: u32 = WM_APP + 2;
    /// Controller → overlay: update the countdown (wParam = seconds).
    pub const OVERLAY_REMAINING: u32 = WM_APP + 3;
    /// Overlay → controller: the space bar was held long enough.
    pub const OVERLAY_HOLD_COMPLETE: u32 = WM_APP + 4;
    /// Overlay → controller: keyboard focus moved between overlay windows.
    pub const OVERLAY_FOCUS_CHANGED: u32 = WM_APP + 5;
    /// Settings → controller: write a `StatusSnapshot` to lParam.
    pub const GET_STATUS: u32 = WM_APP + 6;
    /// Settings → controller: write a clone of `Settings` to lParam.
    pub const GET_SETTINGS: u32 = WM_APP + 7;
    /// Settings → controller: apply/save `*const Settings` from lParam.
    pub const SAVE_SETTINGS: u32 = WM_APP + 8;
    /// Settings → controller: pause (wParam != 0) or resume reminders.
    pub const SET_PAUSED: u32 = WM_APP + 9;
    /// Settings → controller: show a test overlay from `*const TestRequest`.
    pub const TEST_OVERLAY: u32 = WM_APP + 10;
    /// Settings window destroyed → controller clears its handle.
    pub const SETTINGS_CLOSED: u32 = WM_APP + 11;
    /// Controller → overlay: whether any overlay has focus (wParam != 0).
    pub const OVERLAY_FOCUS_STATE: u32 = WM_APP + 12;
}

/// Test overlay request passed by pointer within a synchronous `SendMessageW`.
pub struct TestRequest {
    pub text: String,
    pub duration_secs: u32,
}

/// All Win32 handles and state of the running application.
struct App {
    hinstance: HINSTANCE,
    controller: HWND,
    tray: Option<TrayIcon>,
    core: AppCore,
    config_path: Option<PathBuf>,
    /// Last settings that were written to (or read from) disk.
    saved: Settings,
    overlay_windows: Vec<HWND>,
    /// Whole seconds last sent to the overlays, to skip unchanged updates.
    last_overlay_seconds: Option<u64>,
    /// Plan of the currently shown overlay, used to rebuild it on display changes.
    active_overlay_plan: Option<OverlayPlan>,
    settings_hwnd: HWND,
    taskbar_created_msg: u32,
    shutting_down: bool,
}

/// Returns a short-lived mutable borrow of the [`App`] attached to the
/// controller window.
///
/// # Safety
/// The returned reference must not be held across calls that can re-enter the
/// controller window procedure (window creation, modal menus, destruction).
/// The code below therefore performs every re-entrant call with the borrow
/// released, using separate short borrows before and after.
unsafe fn app_mut<'a>(hwnd: HWND) -> Option<&'a mut App> {
    // SAFETY: `GWLP_USERDATA` of the controller window holds the pointer to the `Box<App>` created
    // in `run`.
    unsafe { win32::user_data::<App>(hwnd).as_mut() }
}

/// Entry point of the application. Keeps the single-instance mutex alive for
/// the whole lifetime of the process.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let hinstance = win32::module_handle();
    if hinstance.is_null() {
        return Err(io::Error::last_os_error().into());
    }

    // Single-instance guard: the mutex lives until `run` returns.
    let single_instance = match SingleInstance::acquire()? {
        Some(guard) => guard,
        None => {
            // Another instance runs already: ask it to show its settings
            // window and exit quietly.
            single_instance::notify_existing_instance(CONTROLLER_CLASS, messages::SHOW_SETTINGS);
            return Ok(());
        }
    };

    let icon = load_app_icon(hinstance);
    register_window_classes(hinstance, icon)?;

    let config_path = config::config_path();
    let (settings, load_status) = match config_path.as_deref() {
        Some(path) => config::load_from(path),
        None => (Settings::default(), LoadStatus::Unreadable),
    };
    // Reconcile the Run key with the saved preference. `sync` writes only when
    // the stored command differs from the current executable path. When the
    // settings file could not be read, keep the existing autostart entry
    // instead of treating the defaults as the user's choice.
    if load_status != LoadStatus::Unreadable {
        let _ = startup::sync(settings.start_with_windows);
    }

    let taskbar_message_text = win32::to_wide("TaskbarCreated");
    // SAFETY: the string is NUL-terminated and alive for the call.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(taskbar_message_text.as_ptr()) };

    let app_ptr = Box::into_raw(Box::new(App::new(
        hinstance,
        settings,
        config_path,
        taskbar_created_msg,
    )));

    let class = win32::to_wide(CONTROLLER_CLASS);
    let title = win32::to_wide("ClearMind");
    // SAFETY: class and title are NUL-terminated buffers alive during the call. `app_ptr` is passed
    // as lpCreateParams; the window procedure stores it in GWLP_USERDATA during WM_NCCREATE.
    let controller = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            app_ptr as *const c_void,
        )
    };
    if controller.is_null() {
        // SAFETY: the window was never created, so the box was not published.
        unsafe {
            drop(Box::from_raw(app_ptr));
        }
        return Err(io::Error::last_os_error().into());
    }

    // Publish handles, add the tray icon, register for session notifications
    // and arm the first reminder timer.
    let tooltip = {
        // SAFETY: `app_ptr` is valid and owned by `run`; the borrow ends here.
        let app = unsafe { &mut *app_ptr };
        app.controller = controller;
        app.tray = Some(TrayIcon::new(controller, icon, messages::TRAY_CALLBACK));
        app.tooltip()
    };
    {
        // SAFETY: short borrow without re-entrant calls.
        let app = unsafe { &mut *app_ptr };
        if let Some(tray) = app.tray.as_mut() {
            tray.add(&tooltip);
        }
        session::register(controller);
        app.sync_schedule();
    }

    // The single message loop of the application.
    // SAFETY: MSG is a plain C struct for which all-zero is a valid value.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `msg` is a valid out-pointer. GetMessageW blocks until a message for this thread
        // arrives and returns 0 for WM_QUIT, -1 on error.
        let result = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if result == -1 || result == 0 {
            break;
        }
        // Keyboard navigation (Tab, Enter -> IDOK, Esc -> IDCANCEL) for the
        // settings window is handled by the dialog manager.
        // SAFETY: short read borrow of the settings window handle.
        let settings_hwnd = unsafe { (*app_ptr).settings_hwnd };
        if !settings_hwnd.is_null()
            && unsafe { IsWindow(settings_hwnd) } != 0
            && (msg.hwnd == settings_hwnd || unsafe { IsChild(settings_hwnd, msg.hwnd) } != 0)
            && unsafe { IsDialogMessageW(settings_hwnd, &msg) } != 0
        {
            continue;
        }
        // SAFETY: standard translation and dispatch for this thread's windows.
        // No borrow of `App` is held across DispatchMessageW.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // Safety net: remove the tray icon and destroy remaining windows if the
    // loop ended without a regular shutdown (idempotent).
    // SAFETY: `app_ptr` is still owned by `run`; `shutdown` is idempotent.
    unsafe {
        (*app_ptr).shutdown();
        drop(Box::from_raw(app_ptr));
    }
    drop(single_instance);
    Ok(())
}

/// Shows a blocking error message for fatal start-up failures.
pub fn report_fatal_error(message: &str) {
    let text = win32::to_wide(&format!(
        "ClearMind konnte nicht gestartet werden:\n\n{message}"
    ));
    let caption = win32::to_wide("ClearMind");
    // SAFETY: both strings are NUL-terminated and alive for the call; a null
    // owner creates a standalone message box.
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

fn load_app_icon(hinstance: HINSTANCE) -> HICON {
    // SAFETY: resource id 1 (embedded icon group). Integer resource ids below 0x10000 are passed as
    // MAKEINTRESOURCE-style pointers and are not dereferenced by Windows.
    let icon = unsafe { LoadIconW(hinstance, 1 as *const u16) };
    if icon.is_null() {
        // SAFETY: falls back to the shared system application icon.
        unsafe { LoadIconW(ptr::null_mut(), IDI_APPLICATION) }
    } else {
        icon
    }
}

type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn register_window_classes(hinstance: HINSTANCE, icon: HICON) -> Result<(), io::Error> {
    // SAFETY: IDC_ARROW is a shared system cursor.
    let cursor = unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) };
    let classes: [(&str, WndProc, HICON); 3] = [
        (CONTROLLER_CLASS, controller_proc, ptr::null_mut()),
        (
            overlay::window::OVERLAY_CLASS,
            overlay::window::overlay_proc,
            ptr::null_mut(),
        ),
        (
            settings::window::SETTINGS_CLASS,
            settings::window::settings_proc,
            icon,
        ),
    ];
    for (name, proc_fn, class_icon) in classes {
        let wide = win32::to_wide(name);
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(proc_fn),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: class_icon,
            hCursor: cursor,
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: wide.as_ptr(),
            hIconSm: class_icon,
        };
        // SAFETY: `class` is fully initialised with cbSize set and `lpszClassName` points to a
        // NUL-terminated buffer alive during the call. Windows copies the class information.
        let atom = unsafe { RegisterClassExW(&class) };
        if atom == 0 {
            // SAFETY: reads the last error of the failed RegisterClassExW call.
            let code = unsafe { GetLastError() };
            if code != windows_sys::Win32::Foundation::ERROR_CLASS_ALREADY_EXISTS {
                return Err(io::Error::from_raw_os_error(code as i32));
            }
        }
    }
    Ok(())
}

/// Window procedure of the hidden controller window.
unsafe extern "system" fn controller_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            // SAFETY: during WM_NCCREATE lParam is a valid CREATESTRUCTW
            // pointer; lpCreateParams is the Box<App> pointer from `run`.
            let create = lparam as *const CREATESTRUCTW;
            let app = unsafe { (*create).lpCreateParams };
            win32::set_user_data(hwnd, app);
            return 1;
        }
        WM_NCDESTROY => {
            win32::set_user_data(hwnd, ptr::null_mut());
            // SAFETY: default processing after clearing the user data.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_DESTROY => {
            // SAFETY: posts WM_QUIT to this thread's queue; does not touch App.
            unsafe {
                PostQuitMessage(0);
            }
            return 0;
        }
        _ => {}
    }

    // SAFETY: read-only, short-lived access to the taskbar message id.
    let taskbar_msg = unsafe {
        win32::user_data::<App>(hwnd)
            .as_ref()
            .map_or(0, |app| app.taskbar_created_msg)
    };

    match msg {
        WM_TIMER => {
            if let Some(app) = unsafe { app_mut(hwnd) } {
                app.on_timer(wparam);
            }
            0
        }
        messages::TRAY_CALLBACK => {
            match tray::classify_callback(lparam) {
                Some(TrayEvent::Open) => handle_show_settings(hwnd),
                Some(TrayEvent::ContextMenu) => handle_tray_menu(hwnd),
                None => {}
            }
            0
        }
        messages::SHOW_SETTINGS => {
            handle_show_settings(hwnd);
            0
        }
        messages::SETTINGS_CLOSED => {
            if let Some(app) = unsafe { app_mut(hwnd) } {
                app.settings_hwnd = ptr::null_mut();
            }
            0
        }
        messages::OVERLAY_HOLD_COMPLETE => {
            if let Some(app) = unsafe { app_mut(hwnd) } {
                app.on_hold_complete();
            }
            0
        }
        messages::OVERLAY_FOCUS_CHANGED => {
            if let Some(app) = unsafe { app_mut(hwnd) } {
                app.refresh_overlay_focus();
            }
            0
        }
        messages::GET_STATUS => {
            if lparam != 0 {
                if let Some(app) = unsafe { app_mut(hwnd) } {
                    // SAFETY: lParam is the live StatusSnapshot out-pointer
                    // supplied by the settings window on this thread.
                    unsafe {
                        *(lparam as *mut StatusSnapshot) = app.core.status(Instant::now());
                    }
                }
            }
            0
        }
        messages::GET_SETTINGS => {
            if lparam != 0 {
                if let Some(app) = unsafe { app_mut(hwnd) } {
                    // SAFETY: lParam is the live Settings out-pointer supplied
                    // by the settings window on this thread.
                    unsafe {
                        *(lparam as *mut Settings) = app.core.settings().clone();
                    }
                }
            }
            0
        }
        messages::SAVE_SETTINGS => {
            if lparam == 0 {
                return 2;
            }
            // SAFETY: lParam points to a Settings value owned by the caller's
            // stack frame for the duration of this synchronous SendMessageW.
            let new_settings = unsafe { (*(lparam as *const Settings)).clone() };
            match unsafe { app_mut(hwnd) } {
                Some(app) => app.save_settings(new_settings),
                None => 2,
            }
        }
        messages::SET_PAUSED => match unsafe { app_mut(hwnd) } {
            Some(app) => app.set_paused(wparam != 0),
            None => 1,
        },
        messages::TEST_OVERLAY => {
            if lparam == 0 {
                return 1;
            }
            // SAFETY: lParam points to a TestRequest owned by the caller's
            // stack frame for the duration of this synchronous SendMessageW.
            let request = unsafe { &*(lparam as *const TestRequest) };
            let duration = Duration::from_secs(u64::from(request.duration_secs));
            match unsafe { app_mut(hwnd) } {
                Some(app) => {
                    if app.start_test_overlay(&request.text, duration) {
                        0
                    } else {
                        1
                    }
                }
                None => 1,
            }
        }
        session::MESSAGE => {
            if let Some(app) = unsafe { app_mut(hwnd) } {
                app.on_session_change(wparam);
            }
            0
        }
        power::MESSAGE => {
            if let Some(app) = unsafe { app_mut(hwnd) } {
                app.on_power_broadcast(wparam);
            }
            1
        }
        WM_DISPLAYCHANGE => {
            if let Some(app) = unsafe { app_mut(hwnd) } {
                app.on_display_change();
            }
            0
        }
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if wparam != 0 {
                if let Some(app) = unsafe { app_mut(hwnd) } {
                    app.shutdown();
                }
            }
            0
        }
        WM_CLOSE => {
            if let Some(app) = unsafe { app_mut(hwnd) } {
                app.shutdown();
            }
            0
        }
        other if taskbar_msg != 0 && other == taskbar_msg => {
            if let Some(app) = unsafe { app_mut(hwnd) } {
                app.on_taskbar_created();
            }
            0
        }
        _ => {
            // SAFETY: default processing for all unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Opens (or brings to front) the settings window. Creating the window
/// dispatches messages back into the controller, therefore no `App` borrow is
/// held while the window is created.
fn handle_show_settings(hwnd: HWND) {
    let Some((controller, hinstance, existing)) =
        (unsafe { app_mut(hwnd) }).map(|app| (app.controller, app.hinstance, app.settings_hwnd))
    else {
        return;
    };
    if !existing.is_null() && unsafe { IsWindow(existing) } != 0 {
        // SAFETY: `existing` is a live window of this thread.
        unsafe {
            if IsIconic(existing) != 0 {
                ShowWindow(existing, SW_RESTORE);
            }
            ShowWindow(existing, SW_SHOW);
            SetForegroundWindow(existing);
        }
        return;
    }
    let created = settings::window::open_settings_window(controller, hinstance);
    if !created.is_null() {
        if let Some(app) = unsafe { app_mut(hwnd) } {
            app.settings_hwnd = created;
        }
    }
}

/// Shows the tray context menu. `TrackPopupMenu` runs a modal message loop in
/// which timers and notifications are dispatched to the controller, so the
/// paused state is read before and the command is applied after the menu.
fn handle_tray_menu(hwnd: HWND) {
    let Some(paused) = (unsafe { app_mut(hwnd) }).map(|app| app.core.scheduler().is_paused())
    else {
        return;
    };
    let Some(command) = tray::show_context_menu(hwnd, paused) else {
        return;
    };
    match command {
        MenuCommand::Open | MenuCommand::Settings => handle_show_settings(hwnd),
        other => {
            if let Some(app) = unsafe { app_mut(hwnd) } {
                app.handle_menu_command(other);
            }
        }
    }
}

/// Converts a timer delay to Win32 milliseconds, rounding up so the timer
/// never fires before the deadline.
fn timer_millis(wait: Duration) -> u32 {
    let millis = wait.as_nanos().div_ceil(1_000_000);
    millis.clamp(1, u32::MAX as u128) as u32
}

impl App {
    fn new(
        hinstance: HINSTANCE,
        settings: Settings,
        config_path: Option<PathBuf>,
        taskbar_created_msg: u32,
    ) -> Self {
        let saved = settings.clone();
        let core = AppCore::new(settings, Instant::now());
        Self {
            hinstance,
            controller: ptr::null_mut(),
            tray: None,
            core,
            config_path,
            saved,
            overlay_windows: Vec::new(),
            last_overlay_seconds: None,
            active_overlay_plan: None,
            settings_hwnd: ptr::null_mut(),
            taskbar_created_msg,
            shutting_down: false,
        }
    }

    fn tooltip(&self) -> String {
        if self.core.scheduler().is_paused() {
            "ClearMind – Erinnerungen pausiert".to_string()
        } else {
            "ClearMind – Kurz innehalten. Klar weiter.".to_string()
        }
    }

    fn update_tray_tooltip(&mut self) {
        let tooltip = self.tooltip();
        if let Some(tray) = self.tray.as_mut() {
            tray.update_tooltip(&tooltip);
        }
    }

    fn on_timer(&mut self, id: usize) {
        match id {
            TIMER_REMINDER => {
                // One-shot semantics: stop the timer before handling it.
                win32::kill_timer(self.controller, TIMER_REMINDER);
                let now = Instant::now();
                if let Some(plan) = self.core.reminder_timer_fired(now) {
                    self.show_overlay(plan, now);
                }
                self.sync_schedule();
            }
            TIMER_OVERLAY_COUNTDOWN => {
                let now = Instant::now();
                match self.core.overlay_tick(now) {
                    OverlayTick::Remaining(seconds) => {
                        if self.last_overlay_seconds != Some(seconds) {
                            self.last_overlay_seconds = Some(seconds);
                            self.broadcast_remaining(seconds);
                        }
                    }
                    OverlayTick::Closed(_) => {
                        self.close_overlay_windows();
                        self.sync_schedule();
                    }
                    OverlayTick::Idle => {
                        self.last_overlay_seconds = None;
                        win32::kill_timer(self.controller, TIMER_OVERLAY_COUNTDOWN);
                    }
                }
            }
            _ => {}
        }
    }

    /// Arms, re-arms or disarms the single reminder timer so that it always
    /// matches the scheduler state. An overdue reminder is shown immediately.
    fn sync_schedule(&mut self) {
        let now = Instant::now();
        match self.core.timer_wait(now) {
            Some(wait) if wait.is_zero() => {
                win32::kill_timer(self.controller, TIMER_REMINDER);
                if let Some(plan) = self.core.reminder_timer_fired(now) {
                    if !self.show_overlay(plan, now) {
                        // `show_overlay` dismissed the failed overlay and
                        // scheduled a fresh interval; arm the timer for it
                        // without recursing into `sync_schedule`.
                        if let Some(next) = self.core.timer_wait(now) {
                            self.arm_reminder_timer(next);
                        }
                    }
                }
            }
            Some(wait) => self.arm_reminder_timer(wait),
            None => win32::kill_timer(self.controller, TIMER_REMINDER),
        }
    }

    fn arm_reminder_timer(&mut self, wait: Duration) {
        let millis = timer_millis(wait);
        win32::kill_timer(self.controller, TIMER_REMINDER);
        win32::set_timer(self.controller, TIMER_REMINDER, millis);
    }

    fn refresh_overlay_focus(&self) {
        if self.overlay_windows.is_empty() {
            return;
        }
        // SAFETY: reads the foreground window of this desktop; no ownership.
        let foreground = unsafe { GetForegroundWindow() };
        let has_focus = !foreground.is_null() && self.overlay_windows.contains(&foreground);
        for &hwnd in &self.overlay_windows {
            // SAFETY: each handle is a live overlay window of this thread. The
            // handler only updates its focus flag and invalidates its rect.
            unsafe {
                SendMessageW(
                    hwnd,
                    messages::OVERLAY_FOCUS_STATE,
                    usize::from(has_focus),
                    0,
                );
            }
        }
    }

    fn broadcast_remaining(&self, seconds: u64) {
        for &hwnd in &self.overlay_windows {
            // SAFETY: each handle is a live overlay window of this thread.
            unsafe {
                SendMessageW(hwnd, messages::OVERLAY_REMAINING, seconds as WPARAM, 0);
            }
        }
    }

    /// Creates the overlay windows for `plan`. On failure the overlay state is
    /// dismissed so no stale "overlay active" state can block reminders.
    fn show_overlay(&mut self, plan: OverlayPlan, now: Instant) -> bool {
        let remaining_secs = plan.duration.as_secs();
        self.create_overlay_windows_for(&plan, now, remaining_secs)
    }

    fn create_overlay_windows_for(
        &mut self,
        plan: &OverlayPlan,
        now: Instant,
        remaining_secs: u64,
    ) -> bool {
        let mut monitors = monitors::enumerate_monitors();
        if monitors.is_empty() {
            // Defensive fallback; a normal interactive desktop always reports
            // at least one monitor.
            // SAFETY: GetSystemMetrics only reads system metrics.
            let width = unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                    windows_sys::Win32::UI::WindowsAndMessaging::SM_CXSCREEN,
                )
            };
            // SAFETY: as above.
            let height = unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                    windows_sys::Win32::UI::WindowsAndMessaging::SM_CYSCREEN,
                )
            };
            let rect = Rect {
                left: 0,
                top: 0,
                right: width.max(1),
                bottom: height.max(1),
            };
            monitors.push(MonitorInfo {
                rect,
                is_primary: true,
                dpi: 96,
            });
        }
        let windows = overlay::window::create_overlay_windows(
            self.controller,
            self.hinstance,
            &monitors,
            plan,
            remaining_secs,
        );
        if windows.is_empty() {
            self.core.dismiss_overlay(now);
            return false;
        }
        self.overlay_windows = windows;
        self.last_overlay_seconds = Some(remaining_secs);
        self.active_overlay_plan = Some(plan.clone());
        self.refresh_overlay_focus();
        win32::set_timer(
            self.controller,
            TIMER_OVERLAY_COUNTDOWN,
            OVERLAY_COUNTDOWN_INTERVAL_MS,
        );
        true
    }

    fn close_overlay_windows(&mut self) {
        win32::kill_timer(self.controller, TIMER_OVERLAY_COUNTDOWN);
        self.last_overlay_seconds = None;
        self.active_overlay_plan = None;
        let windows = std::mem::take(&mut self.overlay_windows);
        overlay::window::destroy_overlay_windows(&windows);
    }

    /// Monitor layout changed: rebuild the visible overlay on the new monitors
    /// while keeping the remaining display time.
    fn on_display_change(&mut self) {
        if !self.core.is_overlay_active() {
            return;
        }
        let Some(plan) = self.active_overlay_plan.clone() else {
            return;
        };
        let now = Instant::now();
        let Some(remaining) = self.core.overlay_remaining(now) else {
            return;
        };
        if remaining.is_zero() {
            if self.core.dismiss_overlay(now).is_some() {
                self.close_overlay_windows();
                self.sync_schedule();
            }
            return;
        }
        let remaining_secs = countdown_seconds(remaining);
        self.close_overlay_windows();
        if !self.create_overlay_windows_for(&plan, now, remaining_secs) {
            self.sync_schedule();
        }
    }

    /// The user held the space bar for 10 seconds.
    fn on_hold_complete(&mut self) {
        let now = Instant::now();
        if self.core.dismiss_overlay(now).is_some() {
            self.close_overlay_windows();
            self.sync_schedule();
        }
    }

    fn start_test_overlay(&mut self, text: &str, duration: Duration) -> bool {
        let now = Instant::now();
        let Some(plan) = self.core.show_test_overlay(now, text.to_string(), duration) else {
            return false;
        };
        if self.show_overlay(plan, now) {
            true
        } else {
            self.sync_schedule();
            false
        }
    }

    fn handle_menu_command(&mut self, command: MenuCommand) {
        match command {
            MenuCommand::TestReminder => {
                let text = self.core.settings().reminder_text.clone();
                let duration = self.core.settings().overlay_duration();
                self.start_test_overlay(&text, duration);
            }
            MenuCommand::Pause => {
                self.set_paused(true);
            }
            MenuCommand::Resume => {
                self.set_paused(false);
            }
            MenuCommand::Exit => self.shutdown(),
            // Open / Settings need the controller window handle and are
            // handled by `handle_tray_menu` before this borrow is taken.
            MenuCommand::Open | MenuCommand::Settings => {}
        }
    }

    /// Writes the current settings if they differ from the last persisted
    /// state. Returns `Ok(true)` when a write happened.
    fn persist_if_changed(&mut self) -> Result<bool, SaveError> {
        if self.core.settings() == &self.saved {
            return Ok(false);
        }
        let Some(path) = self.config_path.as_ref() else {
            return Err(SaveError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "APPDATA ist nicht verfügbar",
            )));
        };
        config::save_to(path, self.core.settings())?;
        self.saved = self.core.settings().clone();
        Ok(true)
    }

    /// Applies and persists settings from the settings window. Returns 0 on
    /// success, 1 if the autostart entry could not be changed, 2 if writing
    /// settings.json failed.
    fn save_settings(&mut self, mut new_settings: Settings) -> LRESULT {
        new_settings.paused = self.core.settings().paused;
        let old_autostart = self.core.settings().start_with_windows;
        let old_settings = self.core.settings().clone();
        if new_settings.start_with_windows != old_autostart
            && startup::sync(new_settings.start_with_windows).is_err()
        {
            return 1;
        }
        let outcome = self.core.apply_settings(new_settings, Instant::now());
        if outcome.settings_changed && self.persist_if_changed().is_err() {
            // Roll back registry and in-memory state so they do not diverge
            // from the unchanged settings file after a failed save.
            if old_autostart != self.core.settings().start_with_windows {
                let _ = startup::sync(old_autostart);
            }
            self.core.apply_settings(old_settings, Instant::now());
            return 2;
        }
        self.update_tray_tooltip();
        self.sync_schedule();
        0
    }

    /// Pauses or resumes reminders. Returns 0 on success, 1 if persisting the
    /// new state failed (the in-memory state is still updated).
    fn set_paused(&mut self, paused: bool) -> LRESULT {
        let now = Instant::now();
        let changed = if paused {
            self.core.pause(now)
        } else {
            self.core.resume(now)
        };
        let mut code = 0;
        if changed {
            self.update_tray_tooltip();
            if self.persist_if_changed().is_err() {
                code = 1;
            }
        }
        self.sync_schedule();
        code
    }

    fn on_session_change(&mut self, wparam: usize) {
        if session::is_lock(wparam) {
            let now = Instant::now();
            self.core.on_session_lock(now);
            // No overlay may stay visible over the lock screen; the core
            // already dismissed it (which restarts the interval).
            self.close_overlay_windows();
            self.sync_schedule();
        } else if session::is_unlock(wparam) {
            self.core.on_session_unlock(Instant::now());
            // Shows an overdue reminder exactly once or re-arms the timer.
            self.sync_schedule();
        }
    }

    fn on_power_broadcast(&mut self, wparam: usize) {
        let now = Instant::now();
        if power::is_suspend(wparam) {
            self.core.on_suspend(now);
            return;
        }
        if !power::is_resume(wparam) {
            return;
        }
        self.core.on_resume(now);
        if self.core.is_overlay_active() {
            // Re-evaluate an overlay that was visible when the system slept.
            match self.core.overlay_tick(now) {
                OverlayTick::Closed(_) => self.close_overlay_windows(),
                OverlayTick::Remaining(seconds) => self.broadcast_remaining(seconds),
                OverlayTick::Idle => {}
            }
        }
        // Re-evaluates the deadline: shows a missed reminder once or re-arms
        // the timer for the remaining time.
        self.sync_schedule();
    }

    fn on_taskbar_created(&mut self) {
        let tooltip = self.tooltip();
        if let Some(tray) = self.tray.as_mut() {
            tray.add(&tooltip);
        }
    }

    /// Releases the tray icon, timers and windows. Idempotent.
    fn shutdown(&mut self) {
        if self.shutting_down {
            return;
        }
        self.shutting_down = true;

        self.close_overlay_windows();
        win32::kill_timer(self.controller, TIMER_REMINDER);

        let settings_hwnd = self.settings_hwnd;
        self.settings_hwnd = ptr::null_mut();
        if !settings_hwnd.is_null() && unsafe { IsWindow(settings_hwnd) } != 0 {
            // SAFETY: destroying our own settings window; its WM_NCDESTROY drops the context and
            // posts SETTINGS_CLOSED (ignored while shutting down).
            unsafe {
                DestroyWindow(settings_hwnd);
            }
        }

        if let Some(mut tray) = self.tray.take() {
            tray.remove();
        }
        session::unregister(self.controller);

        if !self.controller.is_null() && unsafe { IsWindow(self.controller) } != 0 {
            // SAFETY: destroys the controller window; WM_DESTROY only posts
            // WM_QUIT without touching App.
            unsafe {
                DestroyWindow(self.controller);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_millis_rounds_up() {
        assert_eq!(timer_millis(Duration::ZERO), 1);
        assert_eq!(timer_millis(Duration::from_nanos(1)), 1);
        assert_eq!(timer_millis(Duration::from_millis(1)), 1);
        assert_eq!(timer_millis(Duration::from_micros(1001)), 2);
        assert_eq!(timer_millis(Duration::from_millis(2000)), 2000);
        assert_eq!(timer_millis(Duration::from_secs(3600)), 3_600_000);
        assert_eq!(timer_millis(Duration::from_secs(u64::MAX / 2)), u32::MAX);
    }
}
