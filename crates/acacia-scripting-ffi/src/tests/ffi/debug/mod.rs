use acacia_core::engine::EntityBits;
use acacia_scripting_core::error_buffer::{acacia_error_clear, acacia_error_get_last, peek_last_error};

use super::*;

unsafe fn log_simple(level: u8, msg: &[u8]) {
    let cat = b"Test";
    let file = b"test.cs";
    // SAFETY: `msg` is a borrowed slice and `cat` and `file` are static literals, each passed with
    // its own `len()`, so every pointer covers its length as `acacia_debug_log` requires; the test
    // strings are far below `i32::MAX` bytes.
    unsafe {
        acacia_debug_log(
            level,
            msg.as_ptr(),
            msg.len() as i32,
            cat.as_ptr(),
            cat.len() as i32,
            file.as_ptr(),
            file.len() as i32,
            1,
            0,
        );
    }
}

#[test]
fn debug_log_valid_utf8_does_not_panic() {
    // SAFETY: `log_simple` has no precondition beyond `acacia_debug_log`'s, which it meets by
    // passing each slice with its own length; this static literal is such a slice.
    unsafe { log_simple(0, b"hello from script") };
}

#[test]
fn debug_log_warn_level() {
    // SAFETY: `log_simple` forwards the static `b"warning message"` literal with its own length, so
    // each pointer it passes covers its length.
    unsafe { log_simple(1, b"warning message") };
}

#[test]
fn debug_log_error_level() {
    // SAFETY: the static `b"error message"` slice reaches `acacia_debug_log` through `log_simple`
    // with its exact length, meeting the covers-its-length contract.
    unsafe { log_simple(2, b"error message") };
}

#[test]
fn debug_log_unknown_level_sets_last_error() {
    acacia_error_clear();
    // SAFETY: `log_simple` passes this static literal with its exact length, and level 99 is
    // refused before any pointer is read.
    unsafe { log_simple(99, b"unknown level") };
    let mut buf = [0u8; 128];
    // SAFETY: `buf` is a live 128-byte array on this frame and `buf.len()` is passed, meeting
    // `acacia_error_get_last`'s at-least-`buf_len`-writable-bytes contract.
    let len = unsafe { acacia_error_get_last(buf.as_mut_ptr(), buf.len() as i32) };
    let error = std::str::from_utf8(&buf[..len as usize - 1]).unwrap();
    assert!(error.contains("debug log level"), "error: {error}");
}

#[test]
fn debug_log_null_ptr_does_not_panic() {
    // SAFETY: every string pointer is null with length 0, which the doc treats as an empty string,
    // so no pointer is read.
    unsafe {
        acacia_debug_log(0, std::ptr::null(), 0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0);
    }
}

#[test]
fn debug_log_negative_len_does_not_panic() {
    // SAFETY: `b"test"` is a static literal, but a negative `msg_len` is outside the covers-its-
    // length contract; `utf8` refuses it in `Len::to_usize` before reading, and category and file
    // are null with length 0.
    unsafe {
        acacia_debug_log(0, b"test".as_ptr(), -1, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0);
    }
    assert_eq!(peek_last_error(), "msg_ptr: negative length -1");
}

#[test]
fn debug_log_null_category_with_length_names_the_pointer() {
    // SAFETY: `b"test"` is a static literal covering the 4 bytes passed, while the null category
    // with length 3 does not cover its length; `utf8` calls `checked_len`, which returns
    // `ArgError::Null` for it before any read.
    unsafe {
        acacia_debug_log(0, b"test".as_ptr(), 4, std::ptr::null(), 3, std::ptr::null(), 0, 0, 0);
    }
    assert_eq!(peek_last_error(), "category_ptr: null pointer with length 3");
}

#[test]
fn debug_log_zero_len_does_not_panic() {
    // SAFETY: `b"test"` is passed with length 0, which it trivially covers, and the other pointers
    // are null with length 0, so no byte is read.
    unsafe {
        acacia_debug_log(0, b"test".as_ptr(), 0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0);
    }
}

#[test]
fn debug_log_invalid_utf8_does_not_panic() {
    let bad = [0xFF, 0xFE, 0xFD];
    // SAFETY: `bad` is a live 3-byte `u8` array on this frame and `bad.len()` is passed, so the
    // message pointer covers its length; category and file are null with length 0.
    unsafe {
        acacia_debug_log(
            0,
            bad.as_ptr(),
            bad.len() as i32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            0,
            0,
        );
    }
    assert_eq!(peek_last_error(), "msg_ptr: invalid UTF-8 at byte 0");
}

/// A Rust script's line reaches the console collector as managed lines do,
/// with the script's file and line as its source and its node as context; an
/// error carries a stack trace slot, and an empty category is `General`.
#[test]
fn a_script_log_line_reaches_the_collector_with_a_rust_source() {
    let receiver = init_log_collector();
    let node = acacia_core::Entity::new(3, 1);

    set_current_frame(0);
    write_script_log(2, "script error reaches the collector", "", "src/player.rs", 12, node);
    set_current_frame(7);
    write_script_log(
        0,
        "script line reaches the collector",
        "Gameplay",
        "src/player.rs",
        13,
        node,
    );

    let entries: Vec<_> = receiver
        .drain(usize::MAX)
        .into_iter()
        .filter(|entry| entry.message.starts_with("script "))
        .collect();
    assert_eq!(entries.len(), 2);
    let (error, line) = (&entries[0], &entries[1]);
    assert_eq!(error.level, acacia_console::LogLevel::Error);
    assert_eq!(error.frame_number, Some(0));
    assert_eq!(error.message, "script error reaches the collector");
    assert_eq!(error.category, "General");
    assert!(matches!(
        &error.source,
        acacia_console::LogSource::Rust { module, file, line: 12 } if module.is_empty() && file == "src/player.rs"
    ));
    assert_eq!(error.stack_trace.as_deref(), Some(""));
    assert_eq!(error.context_entity, Some(node));
    assert_eq!(line.level, acacia_console::LogLevel::Log);
    assert_eq!(line.frame_number, Some(7));
    assert_eq!(line.category, "Gameplay");
    assert!(matches!(&line.source, acacia_console::LogSource::Rust { line: 13, .. }));
    assert_eq!(line.stack_trace, None);
}
