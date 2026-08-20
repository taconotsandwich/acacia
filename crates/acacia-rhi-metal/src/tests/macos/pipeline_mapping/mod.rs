use super::*;

#[test]
fn color_masks_are_translated_by_semantics_not_bit_pattern() {
    let mask = color_write_mask(ColorWrites::RED | ColorWrites::ALPHA);
    assert!(mask.contains(MTLColorWriteMask::Red));
    assert!(mask.contains(MTLColorWriteMask::Alpha));
    assert!(!mask.contains(MTLColorWriteMask::Green));
}
