use glam::Vec4;
use serde::{Deserialize, Serialize};

/// An authored RGBA color with sRGB-encoded floating-point channels in `0..=1`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    /// Solid white `(1, 1, 1, 1)`.
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0, 1.0);
    /// Solid black `(0, 0, 0, 1)`.
    pub const BLACK: Self = Self::new(0.0, 0.0, 0.0, 1.0);
    /// Solid red `(1, 0, 0, 1)`.
    pub const RED: Self = Self::new(1.0, 0.0, 0.0, 1.0);
    /// Solid green `(0, 1, 0, 1)`.
    pub const GREEN: Self = Self::new(0.0, 1.0, 0.0, 1.0);
    /// Solid blue `(0, 0, 1, 1)`.
    pub const BLUE: Self = Self::new(0.0, 0.0, 1.0, 1.0);
    /// Solid yellow `(1, 1, 0, 1)`.
    pub const YELLOW: Self = Self::new(1.0, 1.0, 0.0, 1.0);
    /// Solid cyan `(0, 1, 1, 1)`.
    pub const CYAN: Self = Self::new(0.0, 1.0, 1.0, 1.0);
    /// Solid magenta `(1, 0, 1, 1)`.
    pub const MAGENTA: Self = Self::new(1.0, 0.0, 1.0, 1.0);
    /// Fully transparent black `(0, 0, 0, 0)`.
    pub const CLEAR: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    /// Creates a color from RGBA float channels without range checking.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Decodes sRGB RGB channels to linear light in `Vec4::xyz` while passing alpha through unchanged.
    pub fn to_linear(self) -> Vec4 {
        Vec4::new(
            decode_channel(self.r),
            decode_channel(self.g),
            decode_channel(self.b),
            self.a,
        )
    }

    /// Clamps each linear-light channel to `0..=1` and encodes RGB back to sRGB; alpha passes through clamped.
    pub fn from_linear(linear: Vec4) -> Self {
        Self {
            r: encode_channel(linear.x),
            g: encode_channel(linear.y),
            b: encode_channel(linear.z),
            a: linear.w.clamp(0.0, 1.0),
        }
    }
}

/// An RGBA color with byte channels in `0..=255`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color32 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color32 {
    /// Creates a color from RGBA byte channels.
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

// IEC 61966-2-1 transfer functions evaluated in `f64` so a decode/encode round trip stays
// within one ulp and white encodes back to exact `1.0`. Negative values are extended by
// symmetry so wide-gamut colors survive unclamped conversion.
/// Decodes an sRGB-encoded channel to linear light in `f64`, extending negative values by symmetry.
pub fn srgb_to_linear_f64(encoded: f64) -> f64 {
    let abs = encoded.abs();
    if abs <= 0.04045 {
        encoded / 12.92
    } else {
        libm::pow((abs + 0.055) / 1.055, 2.4).copysign(encoded)
    }
}

/// Encodes a linear-light channel to sRGB in `f64`, extending negative values by symmetry.
pub fn linear_to_srgb_f64(linear: f64) -> f64 {
    let abs = linear.abs();
    if abs <= 0.0031308 {
        linear * 12.92
    } else {
        (1.055 * libm::pow(abs, 1.0 / 2.4) - 0.055).copysign(linear)
    }
}

/// Decodes an sRGB-encoded channel to linear light in `f32`, extending negative values by symmetry.
pub fn srgb_to_linear(encoded: f32) -> f32 {
    srgb_to_linear_f64(f64::from(encoded)) as f32
}

/// Encodes a linear-light channel to sRGB in `f32`, extending negative values by symmetry.
pub fn linear_to_srgb(linear: f32) -> f32 {
    linear_to_srgb_f64(f64::from(linear)) as f32
}

/// Converts linear-light sRGB channels to Oklab `(L, a, b)`.
pub fn linear_srgb_to_oklab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let l = libm::cbrtf(0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b);
    let m = libm::cbrtf(0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b);
    let s = libm::cbrtf(0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b);
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// Converts Oklab `(L, a, b)` to unclamped linear-light sRGB channels.
pub fn oklab_to_linear_srgb(l: f32, a: f32, b: f32) -> [f32; 3] {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let lc = l_ * l_ * l_;
    let mc = m_ * m_ * m_;
    let sc = s_ * s_ * s_;
    [
        4.076_741_7 * lc - 3.307_711_6 * mc + 0.230_969_94 * sc,
        -1.268_438 * lc + 2.609_757_4 * mc - 0.341_319_4 * sc,
        -0.004_196_086 * lc - 0.703_418_6 * mc + 1.707_614_7 * sc,
    ]
}

/// Converts sRGB-encoded channels to Oklab `(L, a, b)`.
pub fn srgb_to_oklab(r: f32, g: f32, b: f32) -> [f32; 3] {
    linear_srgb_to_oklab(srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b))
}

fn decode_channel(encoded: f32) -> f32 {
    srgb_to_linear_f64(f64::from(encoded)) as f32
}

fn encode_channel(linear: f32) -> f32 {
    linear_to_srgb_f64(f64::from(linear.clamp(0.0, 1.0))) as f32
}

#[cfg(test)]
#[path = "tests/color/mod.rs"]
mod tests;
