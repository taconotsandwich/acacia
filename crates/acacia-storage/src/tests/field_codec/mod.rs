use super::*;
use acacia_binary::binary_io::write_u16;

mod golden;
mod tags;

#[test]
fn field_buffer_round_trips_nested_values() {
    let stats = PersistenceFields::from([
        ("health".to_owned(), PersistenceValue::Integer(100)),
        ("xp".to_owned(), PersistenceValue::Float(42.5)),
    ]);
    let fields = PersistenceFields::from([
        (
            "current_level".to_owned(),
            PersistenceValue::String("forest".to_owned()),
        ),
        ("hard_mode".to_owned(), PersistenceValue::Bool(true)),
        (
            "unlocked".to_owned(),
            PersistenceValue::Array(vec![
                PersistenceValue::Integer(1),
                PersistenceValue::Integer(2),
            ]),
        ),
        ("stats".to_owned(), PersistenceValue::Object(stats)),
    ]);

    assert_eq!(
        decode_fields(&encode_fields(&fields).unwrap()).unwrap(),
        fields
    );
}

#[test]
fn narrow_numbers_canonicalize_to_wide_wire_tags() {
    let mut managed = Vec::new();
    write_u32(&mut managed, 1);
    write_u16(&mut managed, 4);
    managed.extend_from_slice(b"seed");
    managed.push(FieldType::Int32 as u8);
    write_u32(&mut managed, 4);
    managed.extend_from_slice(&1337i32.to_le_bytes());

    let fields = decode_fields(&managed).unwrap();
    assert_eq!(fields.get("seed"), Some(&PersistenceValue::Integer(1337)));

    let reencoded = encode_fields(&fields).unwrap();
    assert_eq!(reencoded[10], FieldType::Int64 as u8);
}

#[test]
fn field_buffer_rejects_trailing_bytes() {
    let mut encoded = encode_fields(&PersistenceFields::new()).unwrap();
    encoded.push(1);

    assert!(matches!(
        decode_fields(&encoded),
        Err(PersistenceError::InvalidData(_))
    ));
}

#[test]
fn field_buffer_rejects_noncanonical_bool() {
    let mut encoded = Vec::new();
    write_u32(&mut encoded, 1);
    write_u16(&mut encoded, 1);
    encoded.push(b'b');
    encoded.push(FieldType::Bool as u8);
    write_u32(&mut encoded, 1);
    encoded.push(2);

    assert!(matches!(
        decode_fields(&encoded),
        Err(PersistenceError::InvalidData(_))
    ));
}
