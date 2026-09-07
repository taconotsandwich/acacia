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
mod tests {
    use super::*;

    #[test]
    fn authored_rgb_decodes_without_changing_coverage() {
        let decoded = srgb_to_linear([16.0 / 255.0, 0.5, 1.0, 0.25]);
        assert!((decoded[0] - 0.0051815).abs() < 0.000001);
        assert!((decoded[1] - 0.214041).abs() < 0.000001);
        assert_eq!(decoded[2..], [1.0, 0.25]);
        assert_eq!(srgb_to_linear([0.0, 0.04045, 0.0, 0.0])[3], 0.0);
        for byte in 0..=255 {
            let color = [byte as f32 / 255.0; 4];
            let stored = linear_to_srgb(srgb_to_linear(color));
            assert_eq!((stored[0] * 255.0).round() as u8, byte);
            assert_eq!(stored[3], color[3]);
        }
    }
}
