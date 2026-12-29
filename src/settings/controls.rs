//! Control identifiers and owner-draw button rendering for the settings
//! window.

use windows_sys::Win32::Graphics::Gdi::{
    CreatePen, CreateSolidBrush, DeleteObject, DrawFocusRect, DrawTextW, FillRect, InflateRect,
    RoundRect, SelectObject, SetBkMode, SetTextColor, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, PS_SOLID, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED};

use crate::platform::win32::{self, create_font, to_wide, FONT_WEIGHT_SEMIBOLD};
use crate::theme::{self, ACCENT, BG, TEXT, WHITE};

// Control IDs (child window identifiers).
pub const ID_INTERVAL_COMBO: i32 = 101;
pub const ID_INTERVAL_EDIT: i32 = 102;
pub const ID_DURATION_EDIT: i32 = 103;
pub const ID_TEXT_EDIT: i32 = 104;
pub const ID_AUTOSTART_CHECK: i32 = 105;
pub const ID_SAVE_BUTTON: i32 = 106;
pub const ID_TEST_BUTTON: i32 = 107;
pub const ID_PAUSE_BUTTON: i32 = 108;
pub const ID_ERROR_LABEL: i32 = 109;
pub const ID_NEXT_LABEL: i32 = 110;

/// Paints an owner-draw push button in the ClearMind palette.
///
/// The "Speichern" button is the primary action (accent fill); the other
/// buttons use a light surface with an accent border. Pressed, focused and
/// disabled states are represented without animation.
pub fn draw_button(dis: &DRAWITEMSTRUCT) {
    // SAFETY: `dis.hDC` is a device context supplied by Windows for the
    // duration of WM_DRAWITEM; all GDI objects created here are restored and
    // deleted before returning. `dis.hwndItem` is the button control of this
    // process and `dis.rcItem` its bounding rectangle.
    unsafe {
        let pressed = dis.itemState & ODS_SELECTED != 0;
        let disabled = dis.itemState & ODS_DISABLED != 0;
        let focused = dis.itemState & ODS_FOCUS != 0;
        let primary = dis.CtlID == ID_SAVE_BUTTON as u32;
        let rc = dis.rcItem;
        let height = (rc.bottom - rc.top).max(1);

        // Clear the button area with the window background (rounded corners).
        let background = CreateSolidBrush(BG);
        if !background.is_null() {
            FillRect(dis.hDC, &rc, background);
            DeleteObject(background);
        }

        let (fill, border, label) = if primary {
            if disabled {
                (
                    theme::mix(ACCENT, BG, 0.55),
                    theme::mix(ACCENT, BG, 0.55),
                    theme::mix(TEXT, BG, 0.45),
                )
            } else if pressed {
                (
                    theme::mix(ACCENT, TEXT, 0.12),
                    theme::mix(ACCENT, TEXT, 0.12),
                    TEXT,
                )
            } else {
                (ACCENT, ACCENT, TEXT)
            }
        } else if disabled {
            (BG, theme::mix(ACCENT, BG, 0.5), theme::mix(TEXT, BG, 0.5))
        } else if pressed {
            (ACCENT, ACCENT, TEXT)
        } else {
            (WHITE, ACCENT, TEXT)
        };

        let brush = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, 1, border);
        if !brush.is_null() && !pen.is_null() {
            let previous_brush = SelectObject(dis.hDC, brush);
            let previous_pen = SelectObject(dis.hDC, pen);
            RoundRect(
                dis.hDC,
                rc.left + 1,
                rc.top + 1,
                rc.right - 1,
                rc.bottom - 1,
                height,
                height,
            );
            SelectObject(dis.hDC, previous_pen);
            SelectObject(dis.hDC, previous_brush);
        }
        if !brush.is_null() {
            DeleteObject(brush);
        }
        if !pen.is_null() {
            DeleteObject(pen);
        }

        // Centred label.
        let text = win32::window_text(dis.hwndItem);
        let wide = to_wide(&text);
        let font_height = ((height as f32) * 0.38).round().clamp(12.0, 30.0) as i32;
        let font = create_font(font_height, FONT_WEIGHT_SEMIBOLD);
        if !font.is_null() {
            let previous_font = SelectObject(dis.hDC, font);
            SetBkMode(dis.hDC, TRANSPARENT as i32);
            SetTextColor(dis.hDC, label);
            let mut text_rc = rc;
            DrawTextW(
                dis.hDC,
                wide.as_ptr(),
                -1,
                &mut text_rc,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );
            SelectObject(dis.hDC, previous_font);
            DeleteObject(font);
        }

        // Keyboard focus indicator (dotted frame) only when focused.
        if focused && !disabled {
            let mut focus_rc = rc;
            InflateRect(&mut focus_rc, -5, -5);
            DrawFocusRect(dis.hDC, &focus_rc);
        }
    }
}
