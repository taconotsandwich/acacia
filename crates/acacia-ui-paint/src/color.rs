/// Decode authored sRGB channels for the linear, unpremultiplied colors used
/// by paint instances. Alpha is coverage and must not pass through the transfer.
pub fn srgb_to_linear(color: [f32; 4]) -> [f32; 4] {
    acacia_core::engine::color(color[0], color[1], color[2], color[3])
        .to_linear()
        .to_array()
}

/// Store linear ramp colors in sRGB texels to preserve precision near black.
/// Sampling an sRGB texture decodes them before filtering and shading.
pub fn linear_to_srgb(color: [f32; 4]) -> [f32; 4] {
    let encoded = acacia_core::Color::from_linear(acacia_core::Vector4::from_array(color));
    [encoded.r(), encoded.g(), encoded.b(), color[3]]
}

#[cfg(test)]
#[path = "tests/color/mod.rs"]
mod tests;
