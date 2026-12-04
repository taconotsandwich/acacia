use super::*;

#[test]
fn a_reader_reads_back_what_a_writer_wrote() {
    let mut writer = ByteWriter::new();
    writer.write_u8(0x12);
    writer.write_u16(0x3456);
    writer.write_u32(0x789a_bcde);
    writer.write_u64(0x0123_4567_89ab_cdef);
    writer.write_bool(true);
    writer.write_bytes(&(-5_i32).to_le_bytes());
    writer.write_bytes(&(-6_i64).to_le_bytes());
    writer.write_bytes(&1.5_f32.to_le_bytes());
    writer.write_bytes(&(-2.25_f64).to_le_bytes());
    writer.write_count(2, "pairs").unwrap();
    writer.write_sized_bytes_u64(&[7, 8, 9], "blob").unwrap();
    writer.write_str("short").unwrap();
    writer.write_str32("long").unwrap();
    writer.write_bytes(&[0, 0, 0xee]);
    let bytes = writer.clone().into_vec();
    assert_eq!(writer.as_slice(), bytes.as_slice());

    let mut reader = ByteReader::new(&bytes);
    assert_eq!(reader.read_u8().unwrap(), 0x12);
    assert_eq!(reader.read_u16().unwrap(), 0x3456);
    assert_eq!(reader.read_u32().unwrap(), 0x789a_bcde);
    assert_eq!(reader.read_u64().unwrap(), 0x0123_4567_89ab_cdef);
    assert!(reader.read_bool().unwrap());
    assert_eq!(reader.read_i32().unwrap(), -5);
    assert_eq!(reader.read_i64().unwrap(), -6);
    assert_eq!(reader.read_f32().unwrap(), 1.5);
    assert_eq!(reader.read_f64().unwrap(), -2.25);
    assert_eq!(reader.read_count(0, "pairs").unwrap(), 2);
    assert_eq!(reader.read_sized_bytes_u64("blob").unwrap(), [7, 8, 9]);
    assert_eq!(reader.read_str().unwrap(), "short");
    assert_eq!(reader.read_str32().unwrap(), "long");
    reader.read_zero(2, "padding").unwrap();
    assert_eq!(reader.position(), bytes.len() - 1);
    assert_eq!(reader.remaining(), 1);
    assert!(!reader.is_empty());
    assert_eq!(reader.take_rest(), [0xee]);
    assert!(reader.is_empty());
    reader.finish().unwrap();
}

#[test]
fn a_count_must_fit_the_remaining_bytes_at_its_minimum_element_size() {
    let mut writer = ByteWriter::new();
    writer.write_count(3, "items").unwrap();
    writer.write_bytes(&[0; 12]);
    let bytes = writer.into_vec();

    assert_eq!(ByteReader::new(&bytes).read_count(4, "items").unwrap(), 3);
    for (len, minimum) in [(bytes.len(), 5), (bytes.len() - 1, 4)] {
        let error = ByteReader::new(&bytes[..len]).read_count(minimum, "items").unwrap_err();
        assert_eq!(error.to_string(), "binary io: items exceeds remaining input");
    }
}

#[test]
fn a_short_read_fails_and_leaves_the_cursor() {
    let bytes = [1, 2, 3];
    let mut reader = ByteReader::new(&bytes);
    assert_eq!(reader.read_array::<2>().unwrap(), [1, 2]);
    assert_eq!(
        reader.read_bytes(2).unwrap_err().to_string(),
        "binary io: 2 byte(s) extend past end of buffer"
    );
    assert!(matches!(
        reader.read_bytes(usize::MAX),
        Err(crate::BinaryError::Length { .. })
    ));
    assert_eq!(reader.position(), 2);
    assert_eq!(
        reader.clone().finish().unwrap_err().to_string(),
        "binary io: 1 trailing byte(s)"
    );
    assert_eq!(reader.read_bytes(1).unwrap(), [3]);
    reader.finish().unwrap();

    assert_eq!(
        ByteReader::new(&[0, 1])
            .read_zero(2, "padding")
            .unwrap_err()
            .to_string(),
        "binary io: padding is not zero"
    );
}
