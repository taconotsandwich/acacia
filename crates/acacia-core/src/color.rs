use alloc::format;
use alloc::string::String;

use serde::{Deserialize, Serialize};

use crate::{Vector3, Vector4};

/// A color with sRGB-encoded red, green and blue and an alpha, each in `0..=1`.
///
/// Light adds up in linear values, not encoded ones: [`Color::to_linear`]
/// decodes the color for that, and [`Color::from_linear`] encodes the result.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "ColorRepr")]
pub struct Color {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

// C# reads and writes a color as four floats in this order.
const _: () = {
    assert!(core::mem::size_of::<Color>() == 16);
    assert!(core::mem::offset_of!(Color, r) == 0);
    assert!(core::mem::offset_of!(Color, g) == 4);
    assert!(core::mem::offset_of!(Color, b) == 8);
    assert!(core::mem::offset_of!(Color, a) == 12);
};

#[derive(Deserialize)]
#[serde(rename = "Color")]
struct ColorRepr {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl TryFrom<ColorRepr> for Color {
    type Error = &'static str;

    fn try_from(repr: ColorRepr) -> Result<Self, Self::Error> {
        Self::try_new(repr.r, repr.g, repr.b, repr.a).ok_or(OUT_OF_RANGE)
    }
}

const OUT_OF_RANGE: &str = "Color channels must be in 0..=1";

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

    /// Creates a color from sRGB-encoded channels and an alpha.
    ///
    /// # Panics
    ///
    /// When a channel is outside `0..=1` or NaN; [`Self::try_new`] reports the
    /// same cases as `None`.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        match Self::try_new(r, g, b, a) {
            Some(color) => color,
            None => panic!("{}", OUT_OF_RANGE),
        }
    }

    /// Creates a color from sRGB-encoded channels and an alpha, or `None` when
    /// one is outside `0..=1` or NaN.
    pub const fn try_new(r: f32, g: f32, b: f32, a: f32) -> Option<Self> {
        if in_range(r) && in_range(g) && in_range(b) && in_range(a) {
            Some(Self { r, g, b, a })
        } else {
            None
        }
    }

    /// The color nearest to the channels: each is clamped to `0..=1`, and a
    /// NaN is 0.
    pub(crate) const fn clamped(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            r: clamp_channel(r),
            g: clamp_channel(g),
            b: clamp_channel(b),
            a: clamp_channel(a),
        }
    }

    /// The red channel, sRGB-encoded.
    pub const fn r(self) -> f32 {
        self.r
    }

    /// The green channel, sRGB-encoded.
    pub const fn g(self) -> f32 {
        self.g
    }

    /// The blue channel, sRGB-encoded.
    pub const fn b(self) -> f32 {
        self.b
    }

    /// The alpha: 0 is transparent, 1 opaque.
    pub const fn a(self) -> f32 {
        self.a
    }

    /// Decodes red, green and blue to linear light in `x`, `y` and `z`; the alpha is `w` as it is.
    pub fn to_linear(self) -> Vector4 {
        Vector4::new(
            decode_channel(self.r),
            decode_channel(self.g),
            decode_channel(self.b),
            self.a,
        )
    }

    /// Clamps each linear-light channel to `0..=1` and encodes RGB back to sRGB; alpha passes through clamped.
    /// NaN becomes 0.
    pub fn from_linear(linear: Vector4) -> Self {
        Self::clamped(
            encode_channel(linear.x),
            encode_channel(linear.y),
            encode_channel(linear.z),
            linear.w,
        )
    }

    /// Interpolates each channel from `a` to `b` by `t` clamped to `0..=1`.
    pub fn lerp(a: Color, b: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let channel = |from: f32, to: f32| from + (to - from) * t;
        Self::clamped(
            channel(a.r, b.r),
            channel(a.g, b.g),
            channel(a.b, b.b),
            channel(a.a, b.a),
        )
    }

    /// The opaque color of `hue`, `saturation` and `value`, each in `0..=1`
    /// over the sRGB channels; the hue wraps, so `1.0` is red again.
    pub fn from_hsv(hue: f32, saturation: f32, value: f32) -> Color {
        let saturation = saturation.clamp(0.0, 1.0);
        let value = value.clamp(0.0, 1.0);
        let sector = (hue - libm::floorf(hue)) * 6.0;
        let chroma = value * saturation;
        let rising = chroma * (1.0 - ((sector - 2.0 * libm::floorf(sector * 0.5)) - 1.0).abs());
        let (r, g, b) = match sector as u32 {
            0 => (chroma, rising, 0.0),
            1 => (rising, chroma, 0.0),
            2 => (0.0, chroma, rising),
            3 => (0.0, rising, chroma),
            4 => (rising, 0.0, chroma),
            _ => (chroma, 0.0, rising),
        };
        let floor = value - chroma;
        Self::clamped(r + floor, g + floor, b + floor, 1.0)
    }

    /// Hue, saturation and value of the sRGB channels in `x`, `y` and `z`,
    /// each in `0..=1`; a gray has hue and saturation 0.
    pub fn to_hsv(self) -> Vector3 {
        let max = self.r.max(self.g).max(self.b);
        let min = self.r.min(self.g).min(self.b);
        let delta = max - min;
        let sector = if delta <= 0.0 {
            0.0
        } else if max == self.r {
            let sector = (self.g - self.b) / delta;
            if sector < 0.0 { sector + 6.0 } else { sector }
        } else if max == self.g {
            (self.b - self.r) / delta + 2.0
        } else {
            (self.r - self.g) / delta + 4.0
        };
        let saturation = if max <= 0.0 { 0.0 } else { delta / max };
        Vector3::new(sector / 6.0, saturation, max)
    }

    /// The byte color: each channel scaled to `0..=255` and rounded half away
    /// from zero.
    pub fn to_color32(self) -> Color32 {
        let byte = |channel: f32| libm::roundf(channel * 255.0) as u8;
        Color32::new(byte(self.r), byte(self.g), byte(self.b), byte(self.a))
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

    /// The float color: each channel divided by 255.
    pub fn to_color(self) -> Color {
        let channel = |byte: u8| f32::from(byte) / 255.0;
        Color::new(channel(self.r), channel(self.g), channel(self.b), channel(self.a))
    }

    /// Parses `RGB`, `RGBA`, `RRGGBB` or `RRGGBBAA` hex digits, with or without
    /// a leading `#`, in either case; alpha is 255 when left out. `None` for
    /// any other text.
    pub fn from_hex(hex: &str) -> Option<Color32> {
        let digits = hex.strip_prefix('#').unwrap_or(hex).as_bytes();
        let nibble = |index: usize| char::from(digits[index]).to_digit(16).map(|value| value as u8);
        let short = |index: usize| nibble(index).map(|value| value * 17);
        let long = |index: usize| Some(nibble(index)? * 16 + nibble(index + 1)?);
        let [r, g, b, a] = match digits.len() {
            3 => [short(0)?, short(1)?, short(2)?, 255],
            4 => [short(0)?, short(1)?, short(2)?, short(3)?],
            6 => [long(0)?, long(2)?, long(4)?, 255],
            8 => [long(0)?, long(2)?, long(4)?, long(6)?],
            _ => return None,
        };
        Some(Color32::new(r, g, b, a))
    }

    /// `#RRGGBBAA` in upper-case hex digits.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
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

const fn in_range(channel: f32) -> bool {
    channel >= 0.0 && channel <= 1.0
}

const fn clamp_channel(channel: f32) -> f32 {
    // `max` takes the number over a NaN.
    channel.max(0.0).min(1.0)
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
