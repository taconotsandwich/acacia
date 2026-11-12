use super::*;
use alloc::vec;

mod contracts;

#[test]
fn primitive_round_trip() {
    let mut buf = Vec::new();
    write_u16(&mut buf, 0x1234);
    write_u32(&mut buf, 0x89AB_CDEF);
    write_u64(&mut buf, 0x0123_4567_89AB_CDEF);
    write_str(&mut buf, "primitive").unwrap();

    let mut pos = 0;
    assert_eq!(read_u16(&buf, &mut pos).unwrap(), 0x1234);
    assert_eq!(read_u32(&buf, &mut pos).unwrap(), 0x89AB_CDEF);
    assert_eq!(read_u64(&buf, &mut pos).unwrap(), 0x0123_4567_89AB_CDEF);
    assert_eq!(read_str(&buf, &mut pos).unwrap(), "primitive");
    assert_eq!(pos, buf.len());
}

#[test]
fn bool_round_trip() {
    let mut buf = Vec::new();
    write_bool(&mut buf, true);
    write_bool(&mut buf, false);

    let mut pos = 0;
    assert!(read_bool(&buf, &mut pos).unwrap());
    assert!(!read_bool(&buf, &mut pos).unwrap());
    assert_eq!(pos, buf.len());
}

#[test]
fn bool_rejects_invalid_byte() {
    let buf = [2u8];
    let mut pos = 0;
    let err = read_bool(&buf, &mut pos).expect_err("invalid bool byte must fail");
    assert!(err.to_string().contains("invalid bool"));
}

#[test]
fn f32_round_trip() {
    let mut buf = Vec::new();
    write_f32(&mut buf, 42.5);
    let mut pos = 0;
    assert_eq!(read_f32(&buf, &mut pos).unwrap(), 42.5);
    assert_eq!(pos, buf.len());
}

#[test]
fn f32_truncated_errors() {
    let buf = [0u8, 0u8];
    let mut pos = 0;
    let err = read_f32(&buf, &mut pos).expect_err("short f32 must fail");
    assert!(err.to_string().contains("f32"));
}

#[test]
fn i64_round_trip() {
    let mut buf = Vec::new();
    write_i64(&mut buf, 0);
    write_i64(&mut buf, -1);
    write_i64(&mut buf, 1234567890);
    write_i64(&mut buf, i64::MIN);
    write_i64(&mut buf, i64::MAX);

    let mut pos = 0;
    assert_eq!(read_i64(&buf, &mut pos).unwrap(), 0);
    assert_eq!(read_i64(&buf, &mut pos).unwrap(), -1);
    assert_eq!(read_i64(&buf, &mut pos).unwrap(), 1234567890);
    assert_eq!(read_i64(&buf, &mut pos).unwrap(), i64::MIN);
    assert_eq!(read_i64(&buf, &mut pos).unwrap(), i64::MAX);
    assert_eq!(pos, buf.len());
}

#[test]
fn i64_truncated_errors() {
    let buf = [0u8, 0u8, 0u8];
    let mut pos = 0;
    let err = read_i64(&buf, &mut pos).expect_err("short i64 must fail");
    assert!(err.to_string().contains("i64"));
}

#[test]
fn f64_round_trip() {
    let mut buf = Vec::new();
    write_f64(&mut buf, 0.0);
    write_f64(&mut buf, -2.5);
    write_f64(&mut buf, core::f64::consts::PI);

    let mut pos = 0;
    assert_eq!(read_f64(&buf, &mut pos).unwrap(), 0.0);
    assert_eq!(read_f64(&buf, &mut pos).unwrap(), -2.5);
    assert_eq!(read_f64(&buf, &mut pos).unwrap(), core::f64::consts::PI);
    assert_eq!(pos, buf.len());
}

#[test]
fn f64_truncated_errors() {
    let buf = [0u8; 4];
    let mut pos = 0;
    let err = read_f64(&buf, &mut pos).expect_err("short f64 must fail");
    assert!(err.to_string().contains("f64"));
}

#[test]
fn str32_round_trip() {
    let big = "z".repeat(70_000);
    let mut buf = Vec::new();
    write_str32(&mut buf, "").unwrap();
    write_str32(&mut buf, "str32 value").unwrap();
    write_str32(&mut buf, &big).unwrap();

    let mut pos = 0;
    assert_eq!(read_str32(&buf, &mut pos).unwrap(), "");
    assert_eq!(read_str32(&buf, &mut pos).unwrap(), "str32 value");
    assert_eq!(read_str32(&buf, &mut pos).unwrap(), big);
    assert_eq!(pos, buf.len());
}

#[test]
fn str32_truncated_errors() {
    let mut buf = Vec::new();
    write_str32(&mut buf, "truncated").unwrap();
    buf.truncate(buf.len() - 1);

    let mut pos = 0;
    let err = read_str32(&buf, &mut pos).expect_err("truncated str32 must fail");
    assert!(err.to_string().contains("buffer"));
}

#[test]
fn opt_str_round_trip() {
    let mut buf = Vec::new();
    write_opt_str(&mut buf, Some("hello")).unwrap();
    write_opt_str(&mut buf, None).unwrap();

    let mut pos = 0;
    assert_eq!(
        read_opt_str(&buf, &mut pos).unwrap(),
        Some("hello".to_string())
    );
    assert_eq!(read_opt_str(&buf, &mut pos).unwrap(), None);
    assert_eq!(pos, buf.len());
}

#[test]
fn opt_f32_round_trip() {
    let mut buf = Vec::new();
    write_opt_f32(&mut buf, Some(1.25));
    write_opt_f32(&mut buf, None);

    let mut pos = 0;
    assert_eq!(read_opt_f32(&buf, &mut pos).unwrap(), Some(1.25));
    assert_eq!(read_opt_f32(&buf, &mut pos).unwrap(), None);
    assert_eq!(pos, buf.len());
}

#[test]
fn opt_u32_round_trip() {
    let mut buf = Vec::new();
    write_opt_u32(&mut buf, Some(7));
    write_opt_u32(&mut buf, None);

    let mut pos = 0;
    assert_eq!(read_opt_u32(&buf, &mut pos).unwrap(), Some(7));
    assert_eq!(read_opt_u32(&buf, &mut pos).unwrap(), None);
    assert_eq!(pos, buf.len());
}

#[test]
fn str_vec_round_trip() {
    let values = vec!["a".to_string(), "bb".to_string(), "ccc".to_string()];
    let mut buf = Vec::new();
    write_str_vec(&mut buf, &values).unwrap();

    let mut pos = 0;
    assert_eq!(read_str_vec(&buf, &mut pos).unwrap(), values);
    assert_eq!(pos, buf.len());
}

#[test]
fn str_vec_truncated_errors() {
    let mut buf = Vec::new();
    write_str_vec(&mut buf, &["only".to_string()]).unwrap();
    buf.truncate(buf.len() - 1);

    let mut pos = 0;
    let err = read_str_vec(&buf, &mut pos).expect_err("truncated str vec must fail");
    assert!(err.to_string().contains("buffer"));
}
