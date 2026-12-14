use super::BitReader;

#[test]
fn uvlc_decodes_zero_one_two_and_four() {
    let mut reader = BitReader::new(&[0b1010_0110, 0b0101_0000]);
    assert_eq!(reader.uvlc("zero").expect("uvlc 0"), 0);
    assert_eq!(reader.uvlc("one").expect("uvlc 1"), 1);
    assert_eq!(reader.uvlc("two").expect("uvlc 2"), 2);
    assert_eq!(reader.uvlc("four").expect("uvlc 4"), 4);
}

#[test]
fn signed_bits_decodes_positive_negative_and_zero_widths() {
    let mut reader = BitReader::new(&[0b0111_1000, 0b1111_0000]);
    assert_eq!(reader.signed_bits(0, "zero_width").expect("0 bits"), 0);
    assert_eq!(reader.signed_bits(4, "pos").expect("4-bit positive"), 7);
    assert_eq!(reader.signed_bits(4, "min").expect("4-bit min negative"), -8);
    assert_eq!(reader.signed_bits(4, "neg_one").expect("4-bit -1"), -1);
    assert_eq!(reader.signed_bits(4, "zero").expect("4-bit 0"), 0);
}
