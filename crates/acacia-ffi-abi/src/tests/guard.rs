use super::{ExportReturn, guard, guard_or};

#[test]
fn guard_returns_body_value_without_touching_last_error() {
    #[cfg(feature = "std")]
    crate::last_error::set("previous error");

    let value: i32 = guard(|| 42);
    assert_eq!(value, 42);

    #[cfg(feature = "std")]
    assert_eq!(crate::last_error::peek(), "previous error");
}

#[cfg(feature = "std")]
#[test]
fn guard_catches_str_panic_and_records_last_error() {
    crate::last_error::clear();
    let value: i32 = guard(|| panic!("boom str"));
    assert_eq!(value, -1);
    assert_eq!(crate::last_error::peek(), "FFI panic: boom str");
}

#[cfg(feature = "std")]
#[test]
fn guard_catches_string_panic_and_records_last_error() {
    crate::last_error::clear();
    let code = 7;
    let value: u64 = guard(|| panic!("boom string {code}"));
    assert_eq!(value, 0);
    assert_eq!(crate::last_error::peek(), "FFI panic: boom string 7");
}

#[cfg(feature = "std")]
#[test]
fn guard_catches_non_string_panic_payload() {
    crate::last_error::clear();
    let value: bool = guard(|| std::panic::panic_any(1234_u32));
    assert!(!value);
    assert_eq!(crate::last_error::peek(), "FFI panic: non-string panic payload");
}

#[cfg(feature = "std")]
#[test]
fn guard_or_returns_custom_failure_status_and_records_last_error() {
    crate::last_error::clear();
    let status: u32 = guard_or(|| 5, || panic!("custom status"));
    assert_eq!(status, 5);
    assert_eq!(crate::last_error::peek(), "FFI panic: custom status");
}

#[test]
fn default_export_return_panic_values_match_abi_sentinels() {
    assert_eq!(<()>::panic_value(), ());
    assert!(!bool::panic_value());
    assert_eq!(i32::panic_value(), -1);
    assert_eq!(u8::panic_value(), 0);
    assert_eq!(u16::panic_value(), 0);
    assert_eq!(u32::panic_value(), 0);
    assert_eq!(u64::panic_value(), 0);
    assert_eq!(usize::panic_value(), 0);
    assert_eq!(f32::panic_value(), 0.0);
    assert_eq!(f64::panic_value(), 0.0);
    assert!(<*const u8>::panic_value().is_null());
    assert!(<*mut u8>::panic_value().is_null());
}
