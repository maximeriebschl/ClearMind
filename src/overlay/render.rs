//! GDI rendering of the fullscreen overlay.
//!
//! The design is intentionally static: a light background, one centred
//! reminder text, a hint line, a thin progress bar that is only shown while
//! the space bar is held, a subtle auto-close hint and a countdown. There are
//! no animations. The layout is computed
//! separately ([`OverlayLayout`]) and the actual drawing happens in
//! [`paint_overlay`] using plain GDI.

// `HDC` is an opaque GDI handle validated by Windows; Rust never dereferences it.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, DrawTextW, FillRect, GetStockObject, RoundRect, SelectObject,
    SetBkMode, SetTextColor, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, HDC, HFONT, HGDIOBJ, NULL_PEN, TRANSPARENT,
};

use crate::platform::win32::{create_font, to_wide, FONT_WEIGHT_REGULAR, FONT_WEIGHT_SEMIBOLD};
use crate::theme::{self, ACCENT, BG, TEXT, TRACK};

/// Hint shown under the reminder text.
pub const HOLD_HINT: &str = "Leertaste 10 Sekunden gedrückt halten";
/// Subtle hint that the overlay closes on its own.
pub const AUTO_CLOSE_HINT: &str = "Schließt sich automatisch";

/// Rectangles of all overlay elements in client coordinates.
#[derive(Clone, Copy)]
pub struct OverlayLayout {
    pub text: RECT,
    pub hint: RECT,
    pub progress: RECT,
    pub auto_close: RECT,
    pub countdown: RECT,
}

impl OverlayLayout {
    /// Computes the centred vertical stack for a client area of `width` x
    /// `height` pixels at `dpi`. `text_height` is the measured height of the
    /// wrapped reminder text and `text_width` its widest line; both come from
    /// the GDI text measurement in [`paint_overlay`].
    pub fn compute(width: i32, height: i32, dpi: u32, text_height: i32, text_width: i32) -> Self {
        let scale = dpi.max(48) as f32 / 96.0;
        let px = |value: f32| -> i32 { (value * scale).round().max(1.0) as i32 };

        let column_width =
            ((width as f32 - 2.0 * 48.0 * scale).min(980.0 * scale)).max(120.0 * scale) as i32;
        let column_left = (width - column_width) / 2;

        let text_height = text_height.max(1);
        let text_width = text_width.clamp(1, column_width);
        let text_left = (width - text_width) / 2;

        let gap_text = px(28.0);
        let hint_height = px(34.0);
        let gap_bar_above = px(18.0);
        let bar_height = px(6.0);
        let bar_width = ((column_width as f32 * 0.55).round() as i32)
            .min(px(380.0))
            .max(px(160.0));
        let gap_bar_below = px(26.0);
        let auto_close_height = px(24.0);
        let gap_countdown = px(4.0);
        let countdown_height = px(24.0);

        let total = text_height
            + gap_text
            + hint_height
            + gap_bar_above
            + bar_height
            + gap_bar_below
            + auto_close_height
            + gap_countdown
            + countdown_height;
        let mut y = ((height - total) / 2).max(px(24.0));

        let text = RECT {
            left: text_left,
            top: y,
            right: text_left + text_width,
            bottom: y + text_height,
        };
        y += text_height + gap_text;

        let hint = RECT {
            left: column_left,
            top: y,
            right: column_left + column_width,
            bottom: y + hint_height,
        };
        y += hint_height + gap_bar_above;

        let bar_left = (width - bar_width) / 2;
        let progress = RECT {
            left: bar_left,
            top: y,
            right: bar_left + bar_width,
            bottom: y + bar_height,
        };
        y += bar_height + gap_bar_below;

        let auto_close = RECT {
            left: column_left,
            top: y,
            right: column_left + column_width,
            bottom: y + auto_close_height,
        };
        y += auto_close_height + gap_countdown;

        let countdown = RECT {
            left: column_left,
            top: y,
            right: column_left + column_width,
            bottom: y + countdown_height,
        };

        Self {
            text,
            hint,
            progress,
            auto_close,
            countdown,
        }
    }

    /// True when the rectangle lies completely inside a `width` x `height`
    /// client area.
    pub fn fits(&self, width: i32, height: i32) -> bool {
        let inside = |rect: &RECT| {
            rect.left >= 0 && rect.top >= 0 && rect.right <= width && rect.bottom <= height
        };
        inside(&self.text)
            && inside(&self.hint)
            && inside(&self.progress)
            && inside(&self.auto_close)
            && inside(&self.countdown)
    }
}

/// One frame of overlay content.
pub struct OverlayView<'a> {
    pub width: i32,
    pub height: i32,
    pub dpi: u32,
    pub text: &'a str,
    pub hint: &'a str,
    pub auto_close: &'a str,
    pub countdown: &'a str,
    /// Hold progress in `0.0..=1.0` while the space bar is held; `None` when
    /// no hold is active (the progress indicator is hidden then).
    pub hold_fraction: Option<f32>,
}

/// Paints the overlay into `hdc`. GDI clips all drawing to the invalid region,
/// so updating only the countdown or the progress bar repaints just that
/// small area. Returns the layout that was used.
pub fn paint_overlay(hdc: HDC, view: &OverlayView<'_>) -> Option<OverlayLayout> {
    if view.width <= 0 || view.height <= 0 {
        return None;
    }
    let scale = view.dpi.max(48) as f32 / 96.0;
    let px = |value: f32| -> i32 { (value * scale).round().max(1.0) as i32 };

    // SAFETY: `hdc` is a valid device context supplied by the caller (the
    // overlay's WM_PAINT handler). Every GDI object created below is deleted
    // before returning and every selected object is restored. The wide string
    // buffers stay alive for the duration of each DrawTextW call.
    unsafe {
        let bg_brush = CreateSolidBrush(BG);
        let accent_brush = CreateSolidBrush(ACCENT);
        let track_brush = CreateSolidBrush(TRACK);
        if bg_brush.is_null() || accent_brush.is_null() || track_brush.is_null() {
            if !bg_brush.is_null() {
                DeleteObject(bg_brush);
            }
            if !accent_brush.is_null() {
                DeleteObject(accent_brush);
            }
            if !track_brush.is_null() {
                DeleteObject(track_brush);
            }
            return None;
        }

        let client = RECT {
            left: 0,
            top: 0,
            right: view.width,
            bottom: view.height,
        };
        FillRect(hdc, &client, bg_brush);

        let text_wide = to_wide(view.text);
        let column_width =
            ((view.width as f32 - 2.0 * 48.0 * scale).min(980.0 * scale)).max(120.0 * scale) as i32;
        let fixed_height =
            px(28.0) + px(34.0) + px(18.0) + px(6.0) + px(26.0) + px(24.0) + px(4.0) + px(24.0);
        let max_text_height = (view.height - fixed_height - px(80.0)).max(px(40.0));

        // Pick the largest font size (from 46 px down to 18 px at 96 DPI) at
        // which the wrapped reminder text fits into the available height.
        let max_size = px(46.0);
        let min_size = px(18.0);
        let step = px(2.0).max(1);
        let wrap_format = DT_CENTER | DT_WORDBREAK | DT_NOPREFIX;
        let mut size = max_size;
        let mut chosen_font: HFONT = std::ptr::null_mut();
        while size >= min_size {
            let font = create_font(size, FONT_WEIGHT_SEMIBOLD);
            if font.is_null() {
                break;
            }
            let previous = SelectObject(hdc, font);
            let mut measure = RECT {
                left: 0,
                top: 0,
                right: column_width,
                bottom: 0,
            };
            DrawTextW(
                hdc,
                text_wide.as_ptr(),
                -1,
                &mut measure,
                DT_CALCRECT | wrap_format,
            );
            SelectObject(hdc, previous);
            let text_height = measure.bottom - measure.top;
            if text_height <= max_text_height || size == min_size {
                chosen_font = font;
                break;
            }
            DeleteObject(font);
            size -= step;
        }
        if chosen_font.is_null() {
            DeleteObject(bg_brush);
            DeleteObject(accent_brush);
            DeleteObject(track_brush);
            return None;
        }

        // Measure the widest line so the text rectangle can be centred.
        let previous = SelectObject(hdc, chosen_font);
        let mut measure = RECT {
            left: 0,
            top: 0,
            right: column_width,
            bottom: 0,
        };
        DrawTextW(
            hdc,
            text_wide.as_ptr(),
            -1,
            &mut measure,
            DT_CALCRECT | wrap_format,
        );
        SelectObject(hdc, previous);
        let text_width = measure.right - measure.left;
        let text_height = measure.bottom - measure.top;

        let layout =
            OverlayLayout::compute(view.width, view.height, view.dpi, text_height, text_width);

        SetBkMode(hdc, TRANSPARENT as i32);

        // 1. Reminder text.
        let previous_font = SelectObject(hdc, chosen_font);
        SetTextColor(hdc, TEXT);
        let mut text_rect = layout.text;
        DrawTextW(hdc, text_wide.as_ptr(), -1, &mut text_rect, wrap_format);
        SelectObject(hdc, previous_font);
        DeleteObject(chosen_font);

        // 2. Hint line.
        draw_single_line(
            hdc,
            view.hint,
            &layout.hint,
            px(20.0),
            FONT_WEIGHT_SEMIBOLD,
            TEXT,
        );

        // 3. Progress bar: track + accent fill, drawn only while the space bar
        // is held. The layout keeps the reserved space so nothing jumps.
        if let Some(fraction) = view.hold_fraction {
            let bar = layout.progress;
            let radius = (bar.bottom - bar.top).max(1);
            let stock_pen = GetStockObject(NULL_PEN);
            let previous_pen = SelectObject(hdc, stock_pen);
            let previous_brush = SelectObject(hdc, track_brush);
            RoundRect(
                hdc, bar.left, bar.top, bar.right, bar.bottom, radius, radius,
            );
            let fraction = fraction.clamp(0.0, 1.0);
            if fraction > 0.0 {
                let total_width = bar.right - bar.left;
                let fill =
                    ((total_width as f32 * fraction).round() as i32).clamp(radius, total_width);
                SelectObject(hdc, accent_brush);
                RoundRect(
                    hdc,
                    bar.left,
                    bar.top,
                    bar.left + fill,
                    bar.bottom,
                    radius,
                    radius,
                );
            }
            SelectObject(hdc, previous_brush);
            SelectObject(hdc, previous_pen);
        }

        // 4. Auto-close hint and 5. countdown, both in a subtler text tone.
        let subtle = theme::mix(TEXT, BG, 0.30);
        draw_single_line(
            hdc,
            view.auto_close,
            &layout.auto_close,
            px(15.0),
            FONT_WEIGHT_REGULAR,
            subtle,
        );
        draw_single_line(
            hdc,
            view.countdown,
            &layout.countdown,
            px(15.0),
            FONT_WEIGHT_REGULAR,
            subtle,
        );

        DeleteObject(bg_brush);
        DeleteObject(accent_brush);
        DeleteObject(track_brush);
        Some(layout)
    }
}

/// Draws a centred single line with a temporary font.
///
/// # Safety
/// `hdc` must be a valid device context.
unsafe fn draw_single_line(
    hdc: HDC,
    text: &str,
    rect: &RECT,
    size_px: i32,
    weight: i32,
    color: COLORREF,
) {
    let wide = to_wide(text);
    // SAFETY: `hdc` is valid (caller contract); the created font is selected,
    // used, restored and deleted within this function.
    unsafe {
        let font = create_font(size_px, weight);
        if font.is_null() {
            return;
        }
        let previous: HGDIOBJ = SelectObject(hdc, font);
        SetTextColor(hdc, color);
        let mut area = *rect;
        DrawTextW(
            hdc,
            wide.as_ptr(),
            -1,
            &mut area,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
        );
        SelectObject(hdc, previous);
        DeleteObject(font);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(rect: &RECT) -> (i32, i32) {
        ((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2)
    }

    #[test]
    fn layout_stacks_elements_in_order_and_fits_the_screen() {
        let (w, h) = (1920, 1080);
        let layout = OverlayLayout::compute(w, h, 96, 110, 700);
        assert!(layout.fits(w, h));
        assert!(layout.text.bottom <= layout.hint.top);
        assert!(layout.hint.bottom < layout.progress.top);
        assert!(layout.progress.bottom < layout.auto_close.top);
        assert!(layout.auto_close.bottom <= layout.countdown.top);
        // Every element is horizontally centred.
        assert_eq!(area(&layout.hint).0, w / 2);
        assert_eq!(area(&layout.progress).0, w / 2);
        assert_eq!(area(&layout.auto_close).0, w / 2);
        assert_eq!(area(&layout.countdown).0, w / 2);
        assert_eq!(area(&layout.text).0, w / 2);
        // Progress bar is wide but not as wide as the text column.
        let bar_width = layout.progress.right - layout.progress.left;
        let hint_width = layout.hint.right - layout.hint.left;
        assert!(bar_width < hint_width);
        assert!(bar_width >= 160);
    }

    #[test]
    fn layout_scales_with_dpi() {
        let at_96 = OverlayLayout::compute(1920, 1080, 96, 100, 600);
        let at_144 = OverlayLayout::compute(2880, 1620, 144, 150, 900);
        let bar_96 = at_96.progress.bottom - at_96.progress.top;
        let bar_144 = at_144.progress.bottom - at_144.progress.top;
        assert_eq!(bar_96, 6);
        assert_eq!(bar_144, 9);
        assert!(at_144.fits(2880, 1620));
        assert!(at_96.fits(1920, 1080));
    }

    #[test]
    fn layout_centres_content_vertically() {
        let (w, h) = (1920, 1080);
        let layout = OverlayLayout::compute(w, h, 96, 100, 600);
        let top_gap = layout.text.top;
        let bottom_gap = h - layout.countdown.bottom;
        assert!((top_gap - bottom_gap).abs() <= 2);
    }

    #[test]
    fn long_text_at_small_window_stays_within_horizontal_bounds() {
        let (w, h) = (800, 600);
        let layout = OverlayLayout::compute(w, h, 96, 240, 5000);
        assert!(layout.fits(w, h));
        assert_eq!(
            layout.text.right - layout.text.left,
            layout.hint.right - layout.hint.left
        );
    }
}
