use super::*;

#[test]
fn rejects_failed_oversized_and_changed_snapshots() {
    unsafe extern "C" fn failed(_: *mut u8, _: i32) -> i32 {
        -1
    }
    unsafe extern "C" fn oversized(_: *mut u8, _: i32) -> i32 {
        MAX_RESPONSE_BYTES + 1
    }
    unsafe extern "C" fn changed(output: *mut u8, _: i32) -> i32 {
        if output.is_null() { 2 } else { 3 }
    }
    for read in [failed as ReadInputHandlers, oversized, changed] {
        assert!(read_snapshot(read).is_err());
    }
}

#[test]
fn copies_the_bounded_snapshot_and_rejects_invalid_json() {
    unsafe extern "C" fn empty(output: *mut u8, _: i32) -> i32 {
        if !output.is_null() {
            // SAFETY: `read_snapshot` makes this non-null call only after the size query returned
            // 2, passing a fresh `vec![0; 2]` and capacity 2, so `output` has 2 writable bytes; the
            // source is a static 2-byte literal, so the regions cannot overlap.
            unsafe { std::ptr::copy_nonoverlapping(b"[]".as_ptr(), output, 2) };
        }
        2
    }
    unsafe extern "C" fn invalid(_: *mut u8, _: i32) -> i32 {
        2
    }
    assert!(read_snapshot(empty).unwrap().is_empty());
    assert!(read_snapshot(invalid).is_err());
}
