use super::BitReader;

#[test]
fn uvlc_decodes_zero_one_two_and_four() {
    let mut reader = BitReader::new(&[0b1010_0110, 0b0101_0000]);
    assert_eq!(reader.uvlc("zero").expect("uvlc 0"), 0);
    assert_eq!(reader.uvlc("one").expect("uvlc 1"), 1);
    assert_eq!(reader.uvlc("two").expect("uvlc 2"), 2);
    assert_eq!(reader.uvlc("four").expect("uvlc 4"), 4);
}
