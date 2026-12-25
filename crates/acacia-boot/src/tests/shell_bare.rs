use alloc::string::String;
use alloc::vec;

use spin::Mutex;

use crate::shell_bare::{
    __format_panic_message_for_tests, __record_panic_for_tests, __request_exit_for_tests, __reset_for_tests,
    ACACIA_HOST_ERR_ALREADY_INIT, ACACIA_HOST_ERR_NOT_INIT, ACACIA_HOST_ERR_NULL, ACACIA_HOST_OK,
    acacia_host_exit_code, acacia_host_init, acacia_host_shutdown, acacia_host_tick,
};

use super::fixtures::empty_image;

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn init(image: &[u8]) -> i32 {
    // SAFETY: image names image.len() readable bytes for the call, and a null
    // seed needs none.
    unsafe { acacia_host_init(image.as_ptr(), image.len(), core::ptr::null()) }
}

#[test]
fn init_twice_is_an_error() {
    let _guard = TEST_LOCK.lock();
    __reset_for_tests();
    let image = empty_image();
    assert_eq!(init(&image), ACACIA_HOST_OK);
    assert_eq!(init(&image), ACACIA_HOST_ERR_ALREADY_INIT);
    assert_eq!(acacia_host_shutdown(), ACACIA_HOST_OK);
    __reset_for_tests();
}

#[test]
fn tick_before_init_is_an_error() {
    let _guard = TEST_LOCK.lock();
    __reset_for_tests();
    assert_eq!(acacia_host_tick(0), ACACIA_HOST_ERR_NOT_INIT);
}

#[test]
fn shutdown_before_init_is_an_error() {
    let _guard = TEST_LOCK.lock();
    __reset_for_tests();
    assert_eq!(acacia_host_shutdown(), ACACIA_HOST_ERR_NOT_INIT);
}

#[test]
fn init_null_content_is_an_error() {
    let _guard = TEST_LOCK.lock();
    __reset_for_tests();
    // SAFETY: a null content pointer is rejected before any read.
    let null_content = unsafe { acacia_host_init(core::ptr::null(), 1, core::ptr::null()) };
    assert_eq!(null_content, ACACIA_HOST_ERR_NULL);
    let byte = 0u8;
    // SAFETY: a zero content length is rejected before any read.
    let empty_content = unsafe { acacia_host_init(&byte, 0, core::ptr::null()) };
    assert_eq!(empty_content, ACACIA_HOST_ERR_NULL);
}

#[test]
fn init_rejects_a_content_length_past_isize_max() {
    let _guard = TEST_LOCK.lock();
    __reset_for_tests();
    let byte = 0u8;
    // SAFETY: a length past isize::MAX is rejected before any read.
    let status = unsafe { acacia_host_init(&byte, usize::MAX, core::ptr::null()) };
    assert_eq!(status, ACACIA_HOST_ERR_NULL);
}

#[test]
fn init_reads_the_sixteen_seed_bytes() {
    let _guard = TEST_LOCK.lock();
    __reset_for_tests();
    let image = empty_image();
    let seed = [0x5a_u8; 16];
    // SAFETY: image and seed name image.len() and 16 readable bytes for the call.
    let status = unsafe { acacia_host_init(image.as_ptr(), image.len(), seed.as_ptr()) };
    assert_eq!(status, ACACIA_HOST_OK);
    assert_eq!(acacia_host_shutdown(), ACACIA_HOST_OK);
    __reset_for_tests();
}

#[test]
fn init_tick_shutdown_round_trip_returns_ok() {
    let _guard = TEST_LOCK.lock();
    __reset_for_tests();
    let image = empty_image();
    assert_eq!(init(&image), ACACIA_HOST_OK);
    assert_eq!(acacia_host_tick(16_000_000), ACACIA_HOST_OK);
    assert_eq!(acacia_host_exit_code(), 0);
    assert_eq!(acacia_host_shutdown(), ACACIA_HOST_OK);
    __reset_for_tests();
}

#[test]
fn tick_reports_exit_request() {
    let _guard = TEST_LOCK.lock();
    __reset_for_tests();
    let image = empty_image();
    assert_eq!(init(&image), ACACIA_HOST_OK);
    __request_exit_for_tests(23);
    assert_eq!(acacia_host_tick(0), 1);
    assert_eq!(acacia_host_exit_code(), 23);
    assert_eq!(acacia_host_shutdown(), ACACIA_HOST_OK);
    __reset_for_tests();
}

#[test]
fn format_panic_message_truncates() {
    let _guard = TEST_LOCK.lock();
    __reset_for_tests();
    let message = String::from_utf8(vec![b'x'; 300]).expect("fixture should be valid UTF-8");
    let formatted = __format_panic_message_for_tests(&message);
    assert_eq!(formatted.len(), 256);
    assert!(formatted.iter().all(|byte| *byte == b'x'));
    let recorded = __record_panic_for_tests(&formatted);
    assert_eq!(recorded, vec!["x".repeat(256)]);
    __reset_for_tests();
}

#[test]
fn header_names_every_exported_symbol() {
    let header = include_str!("../../include/acacia_host.h");
    for symbol in [
        "acacia_host_init",
        "acacia_host_tick",
        "acacia_host_shutdown",
        "acacia_host_exit_code",
        "acacia_host_on_panic",
        "acacia_host_log",
    ] {
        assert!(header.contains(symbol), "header is missing {symbol}");
    }
    // rust_eh_personality is not a callable entry point and is not always
    // exported: only the no_std link that owns it defines it. The header has to
    // state that condition instead of listing it beside the C ABI.
    assert!(
        header.contains("rust_eh_personality is defined only by the no_std link"),
        "header must record when rust_eh_personality exists"
    );
}
