use super::*;

#[test]
fn scalar_encoding_is_little_endian_and_preserves_float_bits() {
    let mut bytes = Vec::new();
    write_u16(&mut bytes, 0x1234);
    write_u32(&mut bytes, 0x89ab_cdef);
    write_u64(&mut bytes, 0x0123_4567_89ab_cdef);
    write_i64(&mut bytes, -2);
    write_f32(&mut bytes, f32::from_bits(0x7fc0_1234));
    write_f64(&mut bytes, f64::from_bits(0xfff8_0000_1234_5678));
    assert_eq!(
        bytes,
        [
            0x34, 0x12, 0xef, 0xcd, 0xab, 0x89, 0xef, 0xcd, 0xab, 0x89, 0x67, 0x45, 0x23, 0x01,
            0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x34, 0x12, 0xc0, 0x7f, 0x78, 0x56,
            0x34, 0x12, 0x00, 0x00, 0xf8, 0xff,
        ]
    );
    let mut pos = 0;
    assert_eq!(read_u16(&bytes, &mut pos).unwrap(), 0x1234);
    assert_eq!(read_u32(&bytes, &mut pos).unwrap(), 0x89ab_cdef);
    assert_eq!(read_u64(&bytes, &mut pos).unwrap(), 0x0123_4567_89ab_cdef);
    assert_eq!(read_i64(&bytes, &mut pos).unwrap(), -2);
    assert_eq!(read_f32(&bytes, &mut pos).unwrap().to_bits(), 0x7fc0_1234);
    assert_eq!(
        read_f64(&bytes, &mut pos).unwrap().to_bits(),
        0xfff8_0000_1234_5678
    );
    assert_eq!(pos, bytes.len());
}

#[test]
fn short_scalar_reads_preserve_the_cursor_and_error_context() {
    let bytes = [0xaa];
    let mut pos = 1;
    assert!(
        read_u16(&bytes, &mut pos)
            .unwrap_err()
            .to_string()
            .contains("u16")
    );
    assert!(
        read_u32(&bytes, &mut pos)
            .unwrap_err()
            .to_string()
            .contains("u32")
    );
    assert!(
        read_u64(&bytes, &mut pos)
            .unwrap_err()
            .to_string()
            .contains("u64")
    );
    assert!(
        read_i64(&bytes, &mut pos)
            .unwrap_err()
            .to_string()
            .contains("i64")
    );
    assert!(
        read_f32(&bytes, &mut pos)
            .unwrap_err()
            .to_string()
            .contains("f32")
    );
    assert!(
        read_f64(&bytes, &mut pos)
            .unwrap_err()
            .to_string()
            .contains("f64")
    );
    assert_eq!(pos, 1);
}

#[test]
fn string_reads_borrow_the_original_bytes_and_allow_embedded_nuls() {
    let bytes = [3, 0, b'a', 0, b'b', 0xff];
    let mut pos = 0;
    let value = read_str(&bytes, &mut pos).unwrap();
    assert_eq!(value, "a\0b");
    assert!(core::ptr::eq(value.as_ptr(), bytes[2..].as_ptr()));
    assert_eq!(pos, 5);

    let bytes = [3, 0, 0, 0, b'a', 0, b'b', 0xff];
    pos = 0;
    let value = read_str32(&bytes, &mut pos).unwrap();
    assert_eq!(value, "a\0b");
    assert!(core::ptr::eq(value.as_ptr(), bytes[4..].as_ptr()));
    assert_eq!(pos, 7);
}

#[test]
fn out_of_range_scalar_offsets_return_errors_without_advancing() {
    let mut pos = usize::MAX;
    assert!(read_u16(&[], &mut pos).is_err());
    assert!(read_u32(&[], &mut pos).is_err());
    assert!(read_u64(&[], &mut pos).is_err());
    assert!(read_i64(&[], &mut pos).is_err());
    assert!(read_f32(&[], &mut pos).is_err());
    assert!(read_f64(&[], &mut pos).is_err());
    assert_eq!(pos, usize::MAX);
}

#[test]
fn malformed_string_bodies_consume_only_the_length_prefix() {
    for bytes in [&[2, 0, b'a'][..], &[1, 0, 0xff][..]] {
        let mut pos = 0;
        assert!(read_str(bytes, &mut pos).is_err());
        assert_eq!(pos, 2);
    }
    for bytes in [&[2, 0, 0, 0, b'a'][..], &[1, 0, 0, 0, 0xff][..]] {
        let mut pos = 0;
        assert!(read_str32(bytes, &mut pos).is_err());
        assert_eq!(pos, 4);
    }
    let mut pos = 0;
    assert!(read_str(&[1], &mut pos).is_err());
    assert_eq!(pos, 0);
    assert!(read_str32(&[1, 0, 0], &mut pos).is_err());
    assert_eq!(pos, 0);
}

#[test]
fn invalid_booleans_do_not_advance_and_option_payload_errors_keep_presence() {
    for byte in [2, 127, 255] {
        let mut pos = 0;
        assert!(read_bool(&[byte], &mut pos).is_err());
        assert_eq!(pos, 0);
    }
    let mut pos = 0;
    assert!(read_opt_u32(&[1, 0, 0], &mut pos).is_err());
    assert_eq!(pos, 1);
    pos = 0;
    assert!(read_opt_str(&[1, 1, 0, 0xff], &mut pos).is_err());
    assert_eq!(pos, 3);
}

#[test]
fn string_prefix_widths_preserve_their_boundaries() {
    let short = "x".repeat(u16::MAX as usize);
    let mut bytes = Vec::new();
    write_str(&mut bytes, &short);
    assert_eq!(&bytes[..2], &[0xff, 0xff]);
    let mut pos = 0;
    assert_eq!(read_str(&bytes, &mut pos).unwrap(), short);
    assert_eq!(pos, bytes.len());

    let long = "x".repeat(u16::MAX as usize + 1);
    bytes.clear();
    write_str32(&mut bytes, &long);
    assert_eq!(&bytes[..4], &[0, 0, 1, 0]);
    pos = 0;
    assert_eq!(read_str32(&bytes, &mut pos).unwrap(), long);
    assert_eq!(pos, bytes.len());
}
