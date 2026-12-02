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
// within one ulp and white encodes back to exact `1.0`.
fn decode_channel(encoded: f32) -> f32 {
    let c = f64::from(encoded);
    let linear = if c <= 0.04045 {
        c / 12.92
    } else {
        libm::pow((c + 0.055) / 1.055, 2.4)
    };
    linear as f32
}

fn encode_channel(linear: f32) -> f32 {
    let c = f64::from(linear.clamp(0.0, 1.0));
    let encoded = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * libm::pow(c, 1.0 / 2.4) - 0.055
    };
    encoded as f32
}

#[cfg(test)]
#[path = "tests/color/mod.rs"]
mod tests;
