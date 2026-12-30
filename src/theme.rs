//! ClearMind colour palette and small colour helpers.

use windows_sys::Win32::Foundation::COLORREF;

/// `#EAF6FF` – settings surface.
pub const BG: COLORREF = rgb(0xEA, 0xF6, 0xFF);
/// `#2563EB` – accent colour (progress bar, primary button, focus accents).
pub const ACCENT: COLORREF = rgb(0x25, 0x63, 0xEB);
/// `#17324D` – settings primary text colour.
pub const TEXT: COLORREF = rgb(0x17, 0x32, 0x4D);
/// Neutral white for input fields.
pub const WHITE: COLORREF = 0x00FF_FFFF;
/// `#B42318` – validation and save errors.
pub const ERROR: COLORREF = rgb(0xB4, 0x23, 0x18);
/// Light accent tint used as the unfilled progress track (`#C5E4FB`).
pub const TRACK: COLORREF = rgb(0xC5, 0xE4, 0xFB);

/// `#0B1F33` – top of the overlay background gradient.
pub const OVERLAY_TOP: COLORREF = rgb(0x0B, 0x1F, 0x33);
/// `#17324D` – bottom of the overlay background gradient.
pub const OVERLAY_BOTTOM: COLORREF = rgb(0x17, 0x32, 0x4D);
/// `#F8FAFC` – overlay primary text.
pub const OVERLAY_TEXT: COLORREF = rgb(0xF8, 0xFA, 0xFC);
/// `#B6C6D8` – overlay secondary text.
pub const OVERLAY_TEXT_SECONDARY: COLORREF = rgb(0xB6, 0xC6, 0xD8);
/// Key cap fill on the overlay (`#1A3550`).
pub const OVERLAY_KEY_BG: COLORREF = rgb(0x1A, 0x35, 0x50);
/// Key cap border on the overlay (`#3B5A78`).
pub const OVERLAY_KEY_BORDER: COLORREF = rgb(0x3B, 0x5A, 0x78);
/// Unfilled progress bar track on the overlay (`#2C4660`).
pub const OVERLAY_TRACK: COLORREF = rgb(0x2C, 0x46, 0x60);

/// Builds a Win32 `COLORREF` (`0x00BBGGRR`) from RGB components.
pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

/// Linear blend between two colours; `t = 0.0` returns `a`, `t = 1.0` returns `b`.
pub fn mix(a: COLORREF, b: COLORREF, t: f32) -> COLORREF {
    let t = t.clamp(0.0, 1.0);
    let blend = |shift: u32| -> u32 {
        let ca = (a >> shift) & 0xFF;
        let cb = (b >> shift) & 0xFF;
        let value = ca as f32 + (cb as f32 - ca as f32) * t;
        (value.round().clamp(0.0, 255.0) as u32) << shift
    };
    blend(0) | blend(8) | blend(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_uses_bbggrr_byte_order() {
        assert_eq!(rgb(0x12, 0x34, 0x56), 0x0056_3412);
        assert_eq!(BG, 0x00FF_F6EA);
        assert_eq!(ACCENT, 0x00EB_6325);
        assert_eq!(TEXT, 0x004D_3217);
    }

    #[test]
    fn overlay_palette_matches_the_design_tokens() {
        assert_eq!(OVERLAY_TOP, 0x0033_1F0B);
        assert_eq!(OVERLAY_BOTTOM, 0x004D_3217);
        assert_eq!(OVERLAY_TEXT, 0x00FC_FAF8);
        assert_eq!(OVERLAY_TEXT_SECONDARY, 0x00D8_C6B6);
        assert_eq!(ERROR, 0x0018_23B4);
    }

    #[test]
    fn mix_interpolates_channels() {
        assert_eq!(mix(TEXT, BG, 0.0), TEXT);
        assert_eq!(mix(TEXT, BG, 1.0), BG);
        let half = mix(rgb(0, 0, 0), rgb(100, 200, 40), 0.5);
        assert_eq!(half, rgb(50, 100, 20));
        // Out-of-range factors are clamped.
        assert_eq!(mix(TEXT, BG, 2.0), BG);
        assert_eq!(mix(TEXT, BG, -1.0), TEXT);
    }
}
