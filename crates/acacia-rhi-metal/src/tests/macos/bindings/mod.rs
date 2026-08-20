use super::*;

#[test]
fn immediate_writes_preserve_unwritten_bytes() {
    let mut data = Vec::new();
    write_immediate_data(&mut data, 4, &[1, 2, 3, 4]);
    assert_eq!(data, [0, 0, 0, 0, 1, 2, 3, 4]);
}
