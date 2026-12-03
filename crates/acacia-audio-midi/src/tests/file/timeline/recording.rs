use super::*;

#[test]
fn the_canonical_file_may_fill_the_whole_parser_byte_budget() {
    let budget = MidiFileOptions::default().max_bytes as usize;
    let mut bytes = Bytes {
        data: None,
        length: budget - 3,
    };
    assert!(bytes.append(&[1, 2, 3]).is_ok());
    assert_eq!(bytes.length, budget);
    assert!(bytes.append(&[]).is_ok());
    assert!(bytes.append(&[4]).is_err());
    assert!(bytes.variable(0).is_err());
    assert_eq!(bytes.length, budget);
}
