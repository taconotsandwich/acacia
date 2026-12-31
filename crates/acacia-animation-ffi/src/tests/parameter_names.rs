use acacia_animation_core::AnimationParameterName;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;

use crate::acacia_animation_intern_parameter_name;

/// The number `name` is interned as, as a managed parameter handle asks for it.
fn raw(name: &str) -> u32 {
    let mut out = 0;
    // SAFETY: `name` holds `name.len()` readable bytes and `out` is writable.
    let status =
        unsafe { acacia_animation_intern_parameter_name(name.as_ptr(), name.len() as i32, Out::from(&mut out)) };
    assert_eq!(status, StatusCode::Ok);
    out
}

#[test]
fn parameter_name_null_with_length_reports_the_argument() {
    let mut out = 0;
    // SAFETY: a null name with a non-zero length is rejected before any read.
    let status = unsafe { acacia_animation_intern_parameter_name(std::ptr::null(), 4, Out::from(&mut out)) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: null pointer with length 4");
    assert_eq!(out, 0);
}

#[test]
fn parameter_name_negative_length_reports_the_argument() {
    let name = b"speed";
    let mut out = 0;
    // SAFETY: a negative length is rejected before the pointer is read.
    let status = unsafe { acacia_animation_intern_parameter_name(name.as_ptr(), -1, Out::from(&mut out)) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: negative length -1");
    assert_eq!(out, 0);
}

#[test]
fn parameter_name_that_is_not_utf8_reports_the_argument() {
    let name = [0xff_u8, 0xfe];
    let mut out = 0;
    // SAFETY: `name` holds two readable bytes and `out` is writable.
    let status = unsafe { acacia_animation_intern_parameter_name(name.as_ptr(), 2, Out::from(&mut out)) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(out, 0);
}

#[test]
fn parameter_name_null_out_reports_the_argument() {
    let name = b"speed";
    // SAFETY: `name` holds `name.len()` readable bytes; the null output is what is under test.
    let status = unsafe { acacia_animation_intern_parameter_name(name.as_ptr(), name.len() as i32, Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out: null pointer");
}

#[test]
fn parameter_name_null_with_zero_length_reads_as_empty() {
    let mut empty = 0;
    // SAFETY: a null name with length 0 is an empty name.
    let status = unsafe { acacia_animation_intern_parameter_name(std::ptr::null(), 0, Out::from(&mut empty)) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(empty, raw(""));
}

#[test]
fn one_name_interns_to_one_number_and_two_names_to_two() {
    let speed = raw("interned-speed");
    let lean = raw("interned-lean");
    assert_ne!(speed, 0);
    assert_ne!(lean, 0);
    assert_ne!(speed, lean);
    assert_eq!(raw("interned-speed"), speed);
    assert_eq!(raw("interned-lean"), lean);
    assert_eq!(AnimationParameterName::new("interned-speed").raw(), speed);
}
