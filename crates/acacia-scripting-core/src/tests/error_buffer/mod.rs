use super::*;

fn read_error() -> String {
    let mut buf = vec![0u8; 256];
    // SAFETY: each pointer is a live local buffer of the length passed with it.
    let len = unsafe { acacia_error_get_last(buf.as_mut_ptr(), buf.len() as i32) };
    assert!(len > 0);
    let s = std::str::from_utf8(&buf[..len as usize - 1]).unwrap();
    s.to_owned()
}

#[test]
fn set_and_read_error() {
    set_last_error("something broke");
    assert_eq!(read_error(), "something broke");
}

#[test]
fn clear_error() {
    set_last_error("error");
    acacia_error_clear();
    assert_eq!(read_error(), "");
}

#[test]
fn empty_error_returns_one() {
    acacia_error_clear();
    let mut buf = [0u8; 16];
    // SAFETY: each pointer is a live local buffer of the length passed with it.
    let len = unsafe { acacia_error_get_last(buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 1);
    assert_eq!(buf[0], 0);
}

#[test]
fn null_buffer_returns_required_size() {
    set_last_error("hello");
    // SAFETY: a null buffer only queries the required size.
    let len = unsafe { acacia_error_get_last(std::ptr::null_mut(), 0) };
    assert_eq!(len, 6);
}

#[test]
fn negative_length_returns_required_size_and_keeps_the_message() {
    set_last_error("kept");
    let mut buf = [0xAAu8; 16];
    // SAFETY: the negative length is rejected before the buffer is touched.
    let len = unsafe { acacia_error_get_last(buf.as_mut_ptr(), -1) };
    assert_eq!(len, 5);
    assert_eq!(buf, [0xAA; 16]);
    assert_eq!(read_error(), "kept");
}

#[test]
fn null_buffer_with_length_returns_required_size() {
    set_last_error("hello");
    // SAFETY: a null buffer only queries the required size.
    let len = unsafe { acacia_error_get_last(std::ptr::null_mut(), 64) };
    assert_eq!(len, 6);
    assert_eq!(read_error(), "hello");
}

#[test]
fn buffer_too_small_returns_required_size() {
    set_last_error("hello world");
    let mut buf = [0u8; 4];
    // SAFETY: each pointer is a live local buffer of the length passed with it.
    let len = unsafe { acacia_error_get_last(buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 12);
}

#[test]
fn overwrite_previous_error() {
    set_last_error("first");
    set_last_error("second");
    assert_eq!(read_error(), "second");
}

#[test]
fn peek_returns_message_without_clearing() {
    set_last_error("detail");
    assert_eq!(peek_last_error(), "detail");
    // Peeking does not clear, so a subsequent read still sees it.
    assert_eq!(peek_last_error(), "detail");
    assert_eq!(read_error(), "detail");
}

#[test]
fn peek_empty_returns_empty_string() {
    acacia_error_clear();
    assert_eq!(peek_last_error(), "");
}

#[test]
fn report_names_the_argument_and_returns_invalid_argument() {
    acacia_error_clear();
    let status = report("name", acacia_ffi_abi::ArgError::Null { len: Some(3) });
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(read_error(), "name: null pointer with length 3");
}

#[test]
fn a_typed_refusal_is_taken_once_and_leaves_its_message() {
    set_refusal(2, 3, "the clip is not loaded");
    assert_eq!(acacia_error_take_refusal(), 2 * 256 + 3);
    assert_eq!(acacia_error_take_refusal(), u32::MAX);
    assert_eq!(read_error(), "the clip is not loaded");
}

#[test]
fn a_later_error_or_a_clear_drops_the_typed_refusal() {
    set_refusal(0, 0, "typed");
    set_last_error("plain");
    assert_eq!(acacia_error_take_refusal(), u32::MAX);

    set_refusal(0, 0, "typed");
    acacia_error_clear();
    assert_eq!(acacia_error_take_refusal(), u32::MAX);
}
