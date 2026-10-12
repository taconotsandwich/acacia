/// Decode authored sRGB channels for the linear, unpremultiplied colors used
/// by paint instances. Alpha is coverage and must not pass through the transfer.
pub fn srgb_to_linear(mut color: [f32; 4]) -> [f32; 4] {
    for channel in &mut color[..3] {
        *channel = if *channel <= 0.04045 {
            *channel / 12.92
        } else {
            ((*channel + 0.055) / 1.055).powf(2.4)
        };
    }
    color
}

/// Store linear ramp colors in sRGB texels to preserve precision near black.
/// Sampling an sRGB texture decodes them before filtering and shading.
pub(crate) fn linear_to_srgb(mut color: [f32; 4]) -> [f32; 4] {
    for channel in &mut color[..3] {
        *channel = if *channel <= 0.0031308 {
            *channel * 12.92
        } else {
            1.055 * channel.powf(1.0 / 2.4) - 0.055
        };
    }
    color
}

#[cfg(test)]
#[path = "tests/color/mod.rs"]
mod tests;
