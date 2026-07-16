
use super::*;

#[test]
fn short_reason_passes_through_unchanged() {
    let s = "session expired";
    let out = truncate_reason(s.as_bytes());
    assert_eq!(out, s);
}

#[test]
fn long_reason_is_capped_with_ellipsis() {
    let s = "a".repeat(1024);
    let out = truncate_reason(s.as_bytes());
    // 256 chars + '…'
    assert!(out.ends_with('…'));
    // bytes_len(out) <= 256 + 3 (utf-8 of '…')
    assert!(out.len() <= MAX_REJECT_REASON_BYTES + 3);
}

#[test]
fn multibyte_boundary_is_respected() {
    // Each '✓' is 3 bytes in UTF-8; 100 of them = 300 bytes,
    // exceeding the 256-byte cap. The truncation must land on a
    // char boundary, not split a multibyte scalar.
    let s = "✓".repeat(100);
    let out = truncate_reason(s.as_bytes());
    assert!(out.is_char_boundary(out.len()));
    assert!(out.ends_with('…'));
}

#[test]
fn non_utf8_is_sanitised() {
    let bytes = [0xff, 0xfe, 0xfd, 0xfc];
    let out = truncate_reason(&bytes);
    assert_eq!(out, "<non-utf8 reject reason>");
}
