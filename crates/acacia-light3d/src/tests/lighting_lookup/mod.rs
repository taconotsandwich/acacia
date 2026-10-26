use super::*;

#[test]
fn brdf_lut_size_constant() {
    assert_eq!(BRDF_LUT_SIZE, 256);
}

#[test]
fn ltc_layers_preserve_original_blocks_and_define_padding() {
    let layers = ltc_layers();
    let original: Vec<_> = ltc::CHANNELS
        .iter()
        .flat_map(|part| part.iter())
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let side = BRDF_LUT_SIZE as usize;
    assert_eq!(layers.len(), side * side * 2 * TEXEL_BYTES);
    for layer in 0..2 {
        for y in 0..side {
            for x in 0..side {
                let at = ((layer * side + y) * side + x) * TEXEL_BYTES;
                let actual = &layers[at..at + TEXEL_BYTES];
                if x < LTC_SIZE && y < LTC_SIZE {
                    let source = ((layer * LTC_SIZE + y) * LTC_SIZE + x) * TEXEL_BYTES;
                    assert_eq!(actual, &original[source..source + TEXEL_BYTES]);
                } else {
                    assert_eq!(actual, [0; TEXEL_BYTES]);
                }
            }
        }
    }
}
