use super::*;

#[test]
fn boolean_property_rejects_noncanonical_encoding() {
    let mut reader = ByteReader::new(&[2]);
    let error = parse_property_value(&mut reader, 0x0001, 0).unwrap_err();
    assert!(matches!(
        error,
        AsepriteError::Invalid {
            offset: 0,
            message
        } if message == "boolean property value must be 0 or 1, got 2"
    ));
}
