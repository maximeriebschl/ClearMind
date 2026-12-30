//! Control identifiers and owner-draw rendering for the settings window.

use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, GetStockObject, RoundRect,
    SelectObject, SetBkMode, SetTextColor, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HDC,
    HOLLOW_BRUSH, NULL_PEN, PS_SOLID, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED};

use crate::platform::win32::{self, create_font, to_wide, FONT_WEIGHT_SEMIBOLD};
use crate::theme::{self, ACCENT, ACCENT_HOVER, BG, BORDER, CARD, CHIP_BG, TEXT, WHITE};

// Control IDs (child window identifiers).
pub const ID_INTERVAL_EDIT: i32 = 102;
pub const ID_DURATION_EDIT: i32 = 103;
pub const ID_TEXT_EDIT: i32 = 104;
pub const ID_AUTOSTART_CHECK: i32 = 105;
pub const ID_SAVE_BUTTON: i32 = 106;
pub const ID_TEST_BUTTON: i32 = 107;
pub const ID_PAUSE_BUTTON: i32 = 108;
pub const ID_ERROR_LABEL: i32 = 109;
pub const ID_STATUS_CHIP: i32 = 110;
pub const ID_MESSAGE_LABEL: i32 = 111;
pub const ID_CHAR_COUNTER: i32 = 112;
/// First of six interval buttons: 5, 15, 30, 45, 60, Eigene.
pub const ID_INTERVAL_PRESET_BASE: i32 = 120;
pub const INTERVAL_PRESET_COUNT: usize = 6;

/// Visual inputs for an owner-draw push button.
pub struct ButtonStyle {
    /// Accent-filled primary action ("Speichern").
    pub primary: bool,
    /// Selected state of a segmented choice button.
    pub selected: bool,
    /// Mouse cursor is over the button.
    pub hovered: bool,
    /// Colour behind the rounded corners.
    pub background: COLORREF,
}

fn clear_with(hdc: HDC, rc: &RECT, color: COLORREF) {
    // SAFETY: caller supplies a valid device context; the brush is deleted here.
    unsafe {
        let brush = CreateSolidBrush(color);
        if !brush.is_null() {
            FillRect(hdc, rc, brush);
            DeleteObject(brush);
        }
    }
}

/// Paints an owner-draw push button in the ClearMind palette.
///
/// Hover, pressed, focused and disabled states are drawn without animation.
pub fn draw_button(dis: &DRAWITEMSTRUCT, style: ButtonStyle) {
    // SAFETY: `dis.hDC` is a device context supplied by Windows for the
    // duration of WM_DRAWITEM; every GDI object is restored and deleted here.
    unsafe {
        let pressed = dis.itemState & ODS_SELECTED != 0;
        let disabled = dis.itemState & ODS_DISABLED != 0;
        let focused = dis.itemState & ODS_FOCUS != 0;
        let rc = dis.rcItem;
        let height = (rc.bottom - rc.top).max(1);

        clear_with(dis.hDC, &rc, style.background);

        let filled = style.primary || style.selected;
        let (fill, border, label) = if style.primary || style.selected {
            if disabled {
                let grey = theme::mix(ACCENT, CARD, 0.55);
                (grey, grey, theme::mix(WHITE, grey, 0.35))
            } else if pressed || style.hovered {
                (ACCENT_HOVER, ACCENT_HOVER, WHITE)
            } else {
                (ACCENT, ACCENT, WHITE)
            }
        } else if disabled {
            (
                theme::mix(CARD, BG, 0.6),
                BORDER,
                theme::mix(TEXT, BG, 0.55),
            )
        } else if pressed {
            (theme::mix(CARD, ACCENT, 0.22), ACCENT, TEXT)
        } else if style.hovered {
            (theme::mix(CARD, ACCENT, 0.10), ACCENT, TEXT)
        } else {
            (CARD, BORDER, TEXT)
        };

        let corner = (height / 2).max(2);
        let brush = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, 1, border);
        if !brush.is_null() && !pen.is_null() {
            let previous_brush = SelectObject(dis.hDC, brush);
            let previous_pen = SelectObject(dis.hDC, pen);
            RoundRect(
                dis.hDC, rc.left, rc.top, rc.right, rc.bottom, corner, corner,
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
        let font_height = ((height as f32) * 0.36).round().clamp(11.0, 34.0) as i32;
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

        // Visible keyboard focus ring in the accent or inverse colour.
        if focused && !disabled {
            let ring = CreatePen(PS_SOLID, 2, if filled { WHITE } else { ACCENT });
            let null_brush = GetStockObject(HOLLOW_BRUSH);
            if !ring.is_null() {
                let previous_pen = SelectObject(dis.hDC, ring);
                let previous_brush = SelectObject(dis.hDC, null_brush);
                let inset = 3;
                RoundRect(
                    dis.hDC,
                    rc.left + inset,
                    rc.top + inset,
                    rc.right - inset,
                    rc.bottom - inset,
                    corner.saturating_sub(inset * 2).max(2),
                    corner.saturating_sub(inset * 2).max(2),
                );
                SelectObject(dis.hDC, previous_brush);
                SelectObject(dis.hDC, previous_pen);
                DeleteObject(ring);
            }
        }
    }
}

/// Paints the rounded status chip in the settings header.
pub fn draw_chip(dis: &DRAWITEMSTRUCT, highlighted: bool) {
    // SAFETY: `dis.hDC` is valid for the duration of WM_DRAWITEM; every GDI
    // object is restored and deleted here.
    unsafe {
        let rc = dis.rcItem;
        let height = (rc.bottom - rc.top).max(1);
        clear_with(dis.hDC, &rc, BG);

        let (fill, label) = if highlighted {
            (ACCENT, WHITE)
        } else {
            (CHIP_BG, ACCENT)
        };
        let brush = CreateSolidBrush(fill);
        if !brush.is_null() {
            let previous_brush = SelectObject(dis.hDC, brush);
            let previous_pen = SelectObject(dis.hDC, GetStockObject(NULL_PEN));
            RoundRect(
                dis.hDC, rc.left, rc.top, rc.right, rc.bottom, height, height,
            );
            SelectObject(dis.hDC, previous_pen);
            SelectObject(dis.hDC, previous_brush);
            DeleteObject(brush);
        }

        let text = win32::window_text(dis.hwndItem);
        let wide = to_wide(&text);
        let font_height = ((height as f32) * 0.42).round().clamp(11.0, 22.0) as i32;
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
    }
}
