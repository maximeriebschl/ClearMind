//! GDI rendering and layout of the fullscreen overlay.

// `HDC` is an opaque GDI handle validated by Windows; Rust never dereferences it.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, GetStockObject, GradientFill,
    RoundRect, SelectObject, SetBkMode, SetTextColor, DT_CALCRECT, DT_CENTER, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, GRADIENT_FILL_RECT_V, GRADIENT_RECT, HDC, HFONT,
    HGDIOBJ, NULL_PEN, PS_SOLID, TRANSPARENT, TRIVERTEX,
};

use crate::platform::win32::{create_font, to_wide, FONT_WEIGHT_REGULAR, FONT_WEIGHT_SEMIBOLD};
use crate::theme::{
    ACCENT, OVERLAY_BOTTOM, OVERLAY_KEY_BG, OVERLAY_KEY_BORDER, OVERLAY_TEXT,
    OVERLAY_TEXT_SECONDARY, OVERLAY_TOP, OVERLAY_TRACK,
};

/// Small heading above the reminder text.
pub const HEADING: &str = "Zeit für eine Pause";
/// Label of the key cap shown under the countdown.
pub const KEY_LABEL: &str = "Leertaste";
/// Hint shown next to the key cap while an overlay has focus.
pub const HOLD_HINT: &str = "10 s halten zum Überspringen";
/// Hint shown when no overlay has keyboard focus.
pub const NO_FOCUS_HINT: &str = "Einmal klicken, dann Leertaste halten";

/// Rectangles of all overlay elements in client coordinates.
#[derive(Clone, Copy)]
pub struct OverlayLayout {
    pub heading: RECT,
    pub text: RECT,
    pub countdown: RECT,
    pub key: RECT,
    pub hint: RECT,
    pub progress: RECT,
}

impl OverlayLayout {
    /// Computes the centred vertical stack for a client area of `width` x
    /// `height` pixels at `dpi`. `text_height` is the measured height of the
    /// wrapped reminder text, `text_width` its widest line and `hint_width`
    /// the measured width of the hint next to the key cap; they come from the
    /// GDI text measurement in [`paint_overlay`].
    pub fn compute(
        width: i32,
        height: i32,
        dpi: u32,
        text_height: i32,
        text_width: i32,
        hint_width: i32,
    ) -> Self {
        let scale = dpi.max(48) as f32 / 96.0;
        let px = |value: f32| -> i32 { (value * scale).round().max(1.0) as i32 };

        let column_width =
            ((width as f32 - 2.0 * 48.0 * scale).min(980.0 * scale)).max(120.0 * scale) as i32;
        let column_left = (width - column_width) / 2;

        let heading_height = px(30.0);
        let gap_heading = px(16.0);
        let gap_before_countdown = px(20.0);
        let countdown_height = px(84.0);
        let gap_before_key = px(28.0);
        let key_height = px(36.0);
        let gap_bar_above = px(14.0);
        let bar_height = px(8.0);
        let fixed_height = heading_height
            + gap_heading
            + gap_before_countdown
            + countdown_height
            + gap_before_key
            + key_height
            + gap_bar_above
            + bar_height;

        let max_text_height = (height - fixed_height - px(32.0)).max(px(16.0));
        let text_height = text_height.clamp(1, max_text_height);
        let text_width = text_width.clamp(1, column_width);
        let total = fixed_height + text_height;
        let mut y = ((height - total) / 2).max(px(16.0));

        let heading = RECT {
            left: column_left,
            top: y,
            right: column_left + column_width,
            bottom: y + heading_height,
        };
        y += heading_height + gap_heading;

        let text_left = (width - text_width) / 2;
        let text = RECT {
            left: text_left,
            top: y,
            right: text_left + text_width,
            bottom: y + text_height,
        };
        y += text_height + gap_before_countdown;

        let countdown = RECT {
            left: column_left,
            top: y,
            right: column_left + column_width,
            bottom: y + countdown_height,
        };
        y += countdown_height + gap_before_key;

        let key_width = px(132.0);
        let key_gap = px(14.0);
        let hint_width = hint_width.clamp(1, (column_width - key_width - key_gap).max(1));
        let row_width = key_width + key_gap + hint_width;
        let row_left = (width - row_width) / 2;
        let key = RECT {
            left: row_left,
            top: y,
            right: row_left + key_width,
            bottom: y + key_height,
        };
        let hint = RECT {
            left: row_left + key_width + key_gap,
            top: y,
            right: row_left + row_width,
            bottom: y + key_height,
        };
        y += key_height + gap_bar_above;

        let bar_width = px(320.0).min(column_width);
        let bar_left = (width - bar_width) / 2;
        let progress = RECT {
            left: bar_left,
            top: y,
            right: bar_left + bar_width,
            bottom: y + bar_height,
        };

        Self {
            heading,
            text,
            countdown,
            key,
            hint,
            progress,
        }
    }

    /// True when the rectangle lies completely inside a `width` x `height`
    /// client area.
    pub fn fits(&self, width: i32, height: i32) -> bool {
        let inside = |rect: &RECT| {
            rect.left >= 0 && rect.top >= 0 && rect.right <= width && rect.bottom <= height
        };
        inside(&self.heading)
            && inside(&self.text)
            && inside(&self.countdown)
            && inside(&self.key)
            && inside(&self.hint)
            && inside(&self.progress)
    }
}

/// One frame of overlay content.
pub struct OverlayView<'a> {
    pub width: i32,
    pub height: i32,
    pub dpi: u32,
    pub text: &'a str,
    pub hint: &'a str,
    pub countdown: &'a str,
    /// Hold progress in `0.0..=1.0` while the space bar is held; `None` when
    /// no hold is active. The track is drawn in both cases.
    pub hold_fraction: Option<f32>,
}

/// Paints the overlay into `hdc` and returns the layout that was used.
pub fn paint_overlay(hdc: HDC, view: &OverlayView<'_>) -> Option<OverlayLayout> {
    if view.width <= 0 || view.height <= 0 {
        return None;
    }
    let scale = view.dpi.max(48) as f32 / 96.0;
    let px = |value: f32| -> i32 { (value * scale).round().max(1.0) as i32 };

    // SAFETY: `hdc` is a valid device context supplied by the overlay's paint
    // handler; all GDI objects created here are restored and deleted.
    unsafe {
        paint_background(hdc, view.width, view.height);

        let text_wide = to_wide(view.text);
        let column_width =
            ((view.width as f32 - 2.0 * 48.0 * scale).min(980.0 * scale)).max(120.0 * scale) as i32;
        let fixed_height =
            px(30.0) + px(16.0) + px(20.0) + px(84.0) + px(28.0) + px(36.0) + px(14.0) + px(8.0);
        let max_text_height = (view.height - fixed_height - px(32.0)).max(px(16.0));

        // Pick the largest font size (from 48 px down to 12 px at 96 DPI) at
        // which the wrapped reminder text fits into the available height.
        let max_size = px(48.0);
        let min_size = px(12.0);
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
            return None;
        }

        // Measure the wrapped text and the hint next to the key cap.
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
        let hint_width = measure_single_line(hdc, view.hint, px(20.0), FONT_WEIGHT_REGULAR)
            .map(|(width, _)| width)
            .unwrap_or(px(160.0));

        let layout = OverlayLayout::compute(
            view.width,
            view.height,
            view.dpi,
            text_height,
            text_width,
            hint_width,
        );

        SetBkMode(hdc, TRANSPARENT as i32);

        draw_single_line(
            hdc,
            HEADING,
            &layout.heading,
            px(22.0),
            FONT_WEIGHT_SEMIBOLD,
            OVERLAY_TEXT_SECONDARY,
        );

        let previous_font = SelectObject(hdc, chosen_font);
        SetTextColor(hdc, OVERLAY_TEXT);
        let mut text_rect = layout.text;
        DrawTextW(hdc, text_wide.as_ptr(), -1, &mut text_rect, wrap_format);
        SelectObject(hdc, previous_font);
        DeleteObject(chosen_font);

        draw_single_line(
            hdc,
            view.countdown,
            &layout.countdown,
            px(72.0),
            FONT_WEIGHT_SEMIBOLD,
            OVERLAY_TEXT,
        );

        paint_key_cap(hdc, &layout, px(18.0));

        draw_single_line(
            hdc,
            view.hint,
            &layout.hint,
            px(20.0),
            FONT_WEIGHT_REGULAR,
            OVERLAY_TEXT_SECONDARY,
        );

        paint_progress(hdc, &layout.progress, view.hold_fraction);

        Some(layout)
    }
}

/// Fills the client area with the vertical top-to-bottom gradient.
unsafe fn paint_background(hdc: HDC, width: i32, height: i32) {
    let vertex = |x: i32, y: i32, color: COLORREF| TRIVERTEX {
        x,
        y,
        Red: ((color & 0xFF) as u16) * 0x101,
        Green: (((color >> 8) & 0xFF) as u16) * 0x101,
        Blue: (((color >> 16) & 0xFF) as u16) * 0x101,
        Alpha: 0x0000,
    };
    let vertices = [
        vertex(0, 0, OVERLAY_TOP),
        vertex(width, height, OVERLAY_BOTTOM),
    ];
    let gradient = GRADIENT_RECT {
        UpperLeft: 0,
        LowerRight: 1,
    };
    // SAFETY: vertex and mesh pointers are valid for the duration of the call;
    // `hdc` is valid per the caller contract.
    let ok = unsafe {
        GradientFill(
            hdc,
            vertices.as_ptr(),
            2,
            &gradient as *const GRADIENT_RECT as *const c_void,
            1,
            GRADIENT_FILL_RECT_V,
        )
    };
    if ok == 0 {
        // SAFETY: fallback solid fill when gradient rendering is unavailable.
        unsafe {
            let brush = CreateSolidBrush(OVERLAY_BOTTOM);
            if !brush.is_null() {
                let client = RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                };
                FillRect(hdc, &client, brush);
                DeleteObject(brush);
            }
        }
    }
}

/// Paints the rounded key cap with its "Leertaste" label.
unsafe fn paint_key_cap(hdc: HDC, layout: &OverlayLayout, label_size: i32) {
    let key = layout.key;
    // SAFETY: `hdc` is valid per the caller contract; GDI objects are deleted
    // before returning.
    unsafe {
        let brush = CreateSolidBrush(OVERLAY_KEY_BG);
        let pen = CreatePen(PS_SOLID, 1, OVERLAY_KEY_BORDER);
        if !brush.is_null() && !pen.is_null() {
            let previous_brush = SelectObject(hdc, brush);
            let previous_pen = SelectObject(hdc, pen);
            let height = (key.bottom - key.top).max(1);
            RoundRect(
                hdc, key.left, key.top, key.right, key.bottom, height, height,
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
    draw_single_line(
        hdc,
        KEY_LABEL,
        &layout.key,
        label_size,
        FONT_WEIGHT_SEMIBOLD,
        OVERLAY_TEXT,
    );
}

/// Always paints the track; paints the accent fill only while holding.
unsafe fn paint_progress(hdc: HDC, bar: &RECT, fraction: Option<f32>) {
    // SAFETY: `hdc` is valid per the caller contract; GDI objects are restored
    // and deleted before returning.
    unsafe {
        let track = CreateSolidBrush(OVERLAY_TRACK);
        let accent = CreateSolidBrush(ACCENT);
        if track.is_null() || accent.is_null() {
            if !track.is_null() {
                DeleteObject(track);
            }
            if !accent.is_null() {
                DeleteObject(accent);
            }
            return;
        }
        let radius = (bar.bottom - bar.top).max(1);
        let stock_pen = GetStockObject(NULL_PEN);
        let previous_pen = SelectObject(hdc, stock_pen);
        let previous_brush = SelectObject(hdc, track);
        RoundRect(
            hdc, bar.left, bar.top, bar.right, bar.bottom, radius, radius,
        );
        if let Some(fraction) = fraction {
            let fraction = fraction.clamp(0.0, 1.0);
            let total_width = bar.right - bar.left;
            let fill = ((total_width as f32 * fraction).round() as i32)
                .clamp(radius.min(total_width), total_width);
            SelectObject(hdc, accent);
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
        DeleteObject(track);
        DeleteObject(accent);
    }
}

/// Measures a single-line text with a temporary font. Returns `None` when the
/// font could not be created.
unsafe fn measure_single_line(
    hdc: HDC,
    text: &str,
    size_px: i32,
    weight: i32,
) -> Option<(i32, i32)> {
    let wide = to_wide(text);
    // SAFETY: `hdc` is valid per the caller contract; the temporary font is
    // restored and deleted before returning.
    unsafe {
        let font = create_font(size_px, weight);
        if font.is_null() {
            return None;
        }
        let previous: HGDIOBJ = SelectObject(hdc, font);
        let mut area = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        DrawTextW(
            hdc,
            wide.as_ptr(),
            -1,
            &mut area,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(hdc, previous);
        DeleteObject(font);
        Some((area.right - area.left, area.bottom - area.top))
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
        let layout = OverlayLayout::compute(w, h, 96, 110, 700, 280);
        assert!(layout.fits(w, h));
        assert!(layout.heading.bottom <= layout.text.top);
        assert!(layout.text.bottom <= layout.countdown.top);
        assert!(layout.countdown.bottom < layout.key.top);
        assert_eq!(layout.key.top, layout.hint.top);
        assert!(layout.key.right < layout.hint.left);
        assert!(layout.key.bottom < layout.progress.top);
        // Every element is horizontally centred.
        assert_eq!(area(&layout.heading).0, w / 2);
        assert_eq!(area(&layout.text).0, w / 2);
        assert_eq!(area(&layout.countdown).0, w / 2);
        assert_eq!(area(&layout.progress).0, w / 2);
        let row_center = (layout.key.left + layout.hint.right) / 2;
        assert!((row_center - w / 2).abs() <= 1);
        // The progress bar is 320 x 8 logical pixels.
        assert_eq!(layout.progress.right - layout.progress.left, 320);
        assert_eq!(layout.progress.bottom - layout.progress.top, 8);
    }

    #[test]
    fn layout_scales_with_dpi() {
        let at_96 = OverlayLayout::compute(1920, 1080, 96, 100, 600, 260);
        let at_144 = OverlayLayout::compute(2880, 1620, 144, 150, 900, 390);
        let bar_96 = at_96.progress.bottom - at_96.progress.top;
        let bar_144 = at_144.progress.bottom - at_144.progress.top;
        assert_eq!(bar_96, 8);
        assert_eq!(bar_144, 12);
        assert_eq!(at_96.progress.right - at_96.progress.left, 320);
        assert_eq!(at_144.progress.right - at_144.progress.left, 480);
        assert!(at_144.fits(2880, 1620));
        assert!(at_96.fits(1920, 1080));
    }

    #[test]
    fn layout_centres_content_vertically() {
        let (w, h) = (1920, 1080);
        let layout = OverlayLayout::compute(w, h, 96, 100, 600, 260);
        let top_gap = layout.heading.top;
        let bottom_gap = h - layout.progress.bottom;
        assert!((top_gap - bottom_gap).abs() <= 2);
    }

    #[test]
    fn long_text_at_small_window_stays_within_horizontal_bounds() {
        let (w, h) = (800, 600);
        let layout = OverlayLayout::compute(w, h, 96, 240, 5000, 5000);
        assert!(layout.fits(w, h));
        assert_eq!(
            layout.text.right - layout.text.left,
            layout.heading.right - layout.heading.left
        );
        assert_eq!(
            layout.hint.right - layout.hint.left,
            layout.heading.right
                - layout.heading.left
                - (layout.key.right - layout.key.left)
                - (layout.hint.left - layout.key.right)
        );
    }

    #[test]
    fn layout_fits_1280x720_at_200_percent() {
        let (w, h) = (1280, 720);
        for text_height in [40, 120, 400] {
            let layout = OverlayLayout::compute(w, h, 192, text_height, 900, 700);
            assert!(layout.fits(w, h), "text height {text_height}");
            assert_eq!(layout.progress.right - layout.progress.left, 640);
            assert_eq!(layout.progress.bottom - layout.progress.top, 16);
            assert!(layout.key.bottom < layout.progress.top);
        }
    }
}
