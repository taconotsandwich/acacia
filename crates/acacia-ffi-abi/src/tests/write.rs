use core::mem::MaybeUninit;
use core::ptr;

use crate::{Copied, copy_exact, copy_truncating, out_slice};

/// Runs `write` over an output view of `buf`, the way an export sees a C#
/// buffer, and returns what it copied with the buffer afterwards.
fn through_out<const N: usize>(
    mut buf: [u8; N],
    write: impl FnOnce(&mut [MaybeUninit<u8>]) -> Copied,
) -> (Copied, [u8; N]) {
    // SAFETY: `buf` holds N writable bytes that only `out` touches while it is
    // live.
    let out = unsafe { out_slice(buf.as_mut_ptr(), N) }.expect("a valid buffer");
    (write(out), buf)
}

#[test]
fn copy_truncating_copies_what_fits_and_reports_the_full_length() {
    let (copied, buf) = through_out([0; 4], |out| copy_truncating(out, b"acacia"));
    assert_eq!((copied.written, copied.required), (4, 6));
    assert!(!copied.is_complete());
    assert_eq!(&buf, b"acac");
}

#[test]
fn copy_truncating_leaves_the_rest_of_the_buffer_untouched() {
    let (copied, buf) = through_out([9; 5], |out| copy_truncating(out, &[1, 2]));
    assert_eq!((copied.written, copied.required), (2, 2));
    assert!(copied.is_complete());
    assert_eq!(buf, [1, 2, 9, 9, 9]);
}

#[test]
fn copy_truncating_into_an_empty_buffer_only_sizes() {
    let copied = copy_truncating(&mut [], b"abc");
    assert_eq!((copied.written, copied.required), (0, 3));
}

#[test]
fn copy_exact_copies_a_source_that_fits() {
    let (copied, buf) = through_out([9; 4], |out| copy_exact(out, &[1, 2, 3]));
    assert_eq!((copied.written, copied.required), (3, 3));
    assert_eq!(buf, [1, 2, 3, 9]);
}

#[test]
fn copy_exact_writes_nothing_when_the_source_does_not_fit() {
    let (copied, buf) = through_out([9; 2], |out| copy_exact(out, &[1, 2, 3]));
    assert_eq!((copied.written, copied.required), (0, 3));
    assert!(!copied.is_complete());
    assert_eq!(buf, [9, 9]);
}

#[test]
fn a_sizing_query_with_a_null_buffer_reports_the_required_length() {
    // SAFETY: A zero length is empty without reading the null pointer.
    let out = unsafe { out_slice(ptr::null_mut::<u8>(), 0i32) }.expect("an empty buffer");
    assert_eq!(copy_truncating(out, "h\u{e9}llo".as_bytes()).required, 6);
}
