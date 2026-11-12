use core::ptr;

use crate::{ArgError, c_str, copy_truncating, out_slice, query_out_slice, slice, slice_mut, utf8};

/// A `u32` pointer one byte past the start of `buf`.
fn misaligned(buf: &mut [u32; 2]) -> *mut u32 {
    buf.as_mut_ptr().cast::<u8>().wrapping_add(1).cast::<u32>()
}

#[test]
fn a_zero_length_is_empty_for_any_pointer() {
    let mut buf = [7u32; 2];
    let pointers = [
        ptr::null_mut(),
        ptr::dangling_mut(),
        misaligned(&mut buf),
        ptr::without_provenance_mut(0x1000),
    ];
    for ptr in pointers {
        // SAFETY: A zero length is empty without reading `ptr`.
        let read = unsafe { slice(ptr.cast_const(), 0i32) };
        // SAFETY: As above.
        let read_mut = unsafe { slice_mut(ptr, 0u64) };
        // SAFETY: As above.
        let out = unsafe { out_slice(ptr, 0usize) };
        assert_eq!(read.map(|values| values.len()), Ok(0));
        assert_eq!(read_mut.map(|values| values.len()), Ok(0));
        assert_eq!(out.map(|slots| slots.len()), Ok(0));
    }
    // SAFETY: A zero length is empty without reading the null pointer.
    assert_eq!(unsafe { utf8(ptr::null(), 0i64) }, Ok(""));
}

#[test]
fn a_null_pointer_with_a_length_is_rejected() {
    // SAFETY: The reader rejects the null pointer before reading it.
    let read = unsafe { slice(ptr::null::<u16>(), 3i32) };
    // SAFETY: As above.
    let read_mut = unsafe { slice_mut(ptr::null_mut::<u16>(), 3u32) };
    // SAFETY: As above.
    let out = unsafe { out_slice(ptr::null_mut::<u16>(), 3isize) };
    // SAFETY: As above.
    let text = unsafe { utf8(ptr::null(), 3usize) };
    let null = Some(ArgError::Null { len: Some(3) });
    assert_eq!(read.err(), null);
    assert_eq!(read_mut.err(), null);
    assert_eq!(out.err(), null);
    assert_eq!(text.err(), null);
}

#[test]
fn a_negative_length_is_rejected_before_the_pointer() {
    let mut buf = [1u32, 2];
    let ptr = buf.as_mut_ptr();
    // SAFETY: The reader rejects the length before reading `ptr`.
    let read = unsafe { slice(ptr.cast_const(), -1i32) };
    // SAFETY: As above.
    let read_mut = unsafe { slice_mut(ptr, i64::MIN) };
    // SAFETY: As above.
    let out = unsafe { out_slice(ptr::null_mut::<u32>(), -5isize) };
    // SAFETY: As above.
    let text = unsafe { utf8(ptr::null(), -2i32) };
    assert_eq!(read.err(), Some(ArgError::NegativeLength { len: -1 }));
    assert_eq!(
        read_mut.err(),
        Some(ArgError::NegativeLength { len: i64::MIN })
    );
    assert_eq!(out.err(), Some(ArgError::NegativeLength { len: -5 }));
    assert_eq!(text.err(), Some(ArgError::NegativeLength { len: -2 }));
}

#[test]
fn a_length_past_isize_max_bytes_is_rejected_before_the_pointer() {
    let mut buf = [1u32, 2];
    let ptr = buf.as_mut_ptr();
    let just_over = isize::MAX.unsigned_abs() / size_of::<u32>() + 1;
    // SAFETY: The reader rejects the length before reading `ptr`.
    let read = unsafe { slice(ptr.cast_const(), just_over) };
    // SAFETY: As above; the byte size overflows `usize`.
    let read_mut = unsafe { slice_mut(ptr, usize::MAX) };
    // SAFETY: As above, with a null pointer.
    let out = unsafe { out_slice(ptr::null_mut::<u64>(), usize::MAX / 2) };
    // SAFETY: As above.
    let text = unsafe { utf8(buf.as_ptr().cast::<u8>(), usize::MAX) };
    assert_eq!(
        read.err(),
        Some(ArgError::TooLarge {
            len: just_over as u64
        })
    );
    assert_eq!(
        read_mut.err(),
        Some(ArgError::TooLarge {
            len: usize::MAX as u64
        })
    );
    assert_eq!(
        out.err(),
        Some(ArgError::TooLarge {
            len: (usize::MAX / 2) as u64
        })
    );
    assert_eq!(
        text.err(),
        Some(ArgError::TooLarge {
            len: usize::MAX as u64
        })
    );
}

#[test]
fn a_misaligned_pointer_is_rejected() {
    let mut buf = [1u32, 2];
    let ptr = misaligned(&mut buf);
    let misaligned = Some(ArgError::Misaligned { align: 4 });
    // SAFETY: The reader rejects the misaligned pointer before reading it.
    assert_eq!(unsafe { slice(ptr.cast_const(), 1i32) }.err(), misaligned);
    // SAFETY: As above.
    assert_eq!(unsafe { slice_mut(ptr, 1i32) }.err(), misaligned);
    // SAFETY: As above.
    assert_eq!(unsafe { out_slice(ptr, 1i32) }.err(), misaligned);
}

#[test]
fn readers_borrow_the_callers_buffer() {
    let mut buf = [1u32, 2, 3];
    // SAFETY: `buf` holds 3 initialized values that nothing mutates while
    // `read` is live.
    let read = unsafe { slice(buf.as_ptr(), 3i32) };
    assert_eq!(read, Ok(&[1, 2, 3][..]));

    // SAFETY: `buf` holds 3 initialized values that only `values` touches
    // while it is live.
    let values = unsafe { slice_mut(buf.as_mut_ptr(), 3u32) }.expect("a valid buffer");
    values[1] = 9;
    assert_eq!(buf, [1, 9, 3]);

    // SAFETY: `buf` holds 2 writable slots that only `out` touches while it is
    // live.
    let out = unsafe { out_slice(buf.as_mut_ptr(), 2i64) }.expect("a valid buffer");
    let copied = copy_truncating(out, &[5, 6, 7]);
    assert_eq!((copied.written, copied.required), (2, 3));
    assert_eq!(buf, [5, 6, 3]);
}

#[test]
fn utf8_borrows_valid_text_and_reports_the_valid_prefix() {
    let text = "h\u{e9}llo";
    // SAFETY: `text` holds `text.len()` initialized, immutable bytes.
    let read = unsafe { utf8(text.as_ptr(), text.len()) };
    assert_eq!(read, Ok(text));

    let bytes = b"ab\xffc";
    // SAFETY: `bytes` holds 4 initialized, immutable bytes.
    let invalid = unsafe { utf8(bytes.as_ptr(), 4i32) };
    assert_eq!(invalid, Err(ArgError::InvalidUtf8 { valid_up_to: 2 }));
}

#[test]
fn a_null_query_buffer_is_empty_for_any_valid_length() {
    for len in [0usize, 3, usize::MAX] {
        // SAFETY: A null pointer is a size query and is never touched.
        let out = unsafe { query_out_slice(ptr::null_mut::<u8>(), len) };
        let slots = out.expect("a size query");
        assert_eq!(copy_truncating(slots, b"acacia").required, 6);
        assert!(slots.is_empty());
    }
}

#[test]
fn a_query_buffer_still_rejects_a_negative_length() {
    // SAFETY: The reader rejects the length before looking at the pointer.
    let out = unsafe { query_out_slice(ptr::null_mut::<u8>(), -1i32) };
    assert_eq!(out.err(), Some(ArgError::NegativeLength { len: -1 }));
}

#[test]
fn a_non_null_query_buffer_is_checked_like_an_output_buffer() {
    let mut buf = [0u32; 2];
    let ptr = misaligned(&mut buf);
    // SAFETY: The reader rejects the misaligned pointer before writing.
    let out = unsafe { query_out_slice(ptr, 1i32) };
    assert_eq!(
        out.err(),
        Some(ArgError::Misaligned {
            align: align_of::<u32>()
        })
    );
    let mut bytes = [0u8; 4];
    // SAFETY: `bytes` is a live, unaliased buffer of four writable bytes.
    let out = unsafe { query_out_slice(bytes.as_mut_ptr(), 4i32) }.expect("a valid buffer");
    assert_eq!(copy_truncating(out, b"acacia").written, 4);
    assert_eq!(&bytes, b"acac");
}

#[test]
fn c_str_borrows_the_text_before_the_nul() {
    // SAFETY: The literal is NUL-terminated and lives for the whole program.
    assert_eq!(unsafe { c_str(c"h\u{e9}llo".as_ptr()) }, Ok("h\u{e9}llo"));
    // SAFETY: As above.
    assert_eq!(unsafe { c_str(c"".as_ptr()) }, Ok(""));
    let bytes = *b"ab\0cd\0";
    // SAFETY: `bytes` is a live, immutable buffer whose first NUL is at index 2.
    assert_eq!(unsafe { c_str(bytes.as_ptr().cast()) }, Ok("ab"));
}

/// Under Miri this pins that the scan stops at the terminator in the last
/// byte of its allocation and reads nothing past it.
#[test]
fn c_str_reads_a_terminator_at_the_end_of_its_allocation() {
    let bytes = *b"acacia\0";
    // SAFETY: `bytes` is a live, immutable buffer ending in its only NUL.
    assert_eq!(unsafe { c_str(bytes.as_ptr().cast()) }, Ok("acacia"));
}

#[test]
fn c_str_rejects_a_null_pointer_and_invalid_utf8() {
    // SAFETY: The reader rejects the null pointer before reading it.
    let null = unsafe { c_str(ptr::null()) };
    assert_eq!(null, Err(ArgError::Null { len: None }));
    let bytes = *b"ab\xffc\0";
    // SAFETY: `bytes` is a live, immutable buffer ending in its only NUL.
    let invalid = unsafe { c_str(bytes.as_ptr().cast()) };
    assert_eq!(invalid, Err(ArgError::InvalidUtf8 { valid_up_to: 2 }));
}
