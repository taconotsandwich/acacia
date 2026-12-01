use alloc::boxed::Box;
use alloc::sync::Arc;
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::{ArgError, raw_arc, raw_box};

struct DropFlag<'a>(&'a AtomicBool, u64);

impl Drop for DropFlag<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn raw_box_roundtrip_borrow_and_null_and_unaligned_release() {
    let dropped = AtomicBool::new(false);
    let raw = raw_box::into_raw(DropFlag(&dropped, 42));

    // SAFETY: `raw` points to a live unreleased `DropFlag` box.
    let borrowed = unsafe { raw_box::borrow::<DropFlag<'_>>(raw) }.expect("aligned box");
    assert_eq!(borrowed.1, 42);
    assert!(!dropped.load(Ordering::Acquire));

    // SAFETY: null is always a valid no-op for release.
    assert_eq!(unsafe { raw_box::release::<DropFlag<'_>>(ptr::null_mut()) }, Ok(()));
    let unaligned = raw.wrapping_add(1);
    // SAFETY: unaligned pointers are rejected before casting or freeing.
    assert!(unsafe { raw_box::borrow::<DropFlag<'_>>(unaligned) }.is_none());
    // SAFETY: unaligned pointers are rejected before freeing.
    let err = unsafe { raw_box::release::<DropFlag<'_>>(unaligned) };
    assert_eq!(
        err,
        Err(ArgError::Misaligned {
            align: align_of::<DropFlag<'_>>()
        })
    );
    assert!(!dropped.load(Ordering::Acquire));

    // SAFETY: `raw` is still live and released once here.
    assert_eq!(unsafe { raw_box::release::<DropFlag<'_>>(raw) }, Ok(()));
    assert!(dropped.load(Ordering::Acquire));
}

#[test]
fn raw_box_slice_release_handles_empty_and_non_empty() {
    let slice: Box<[u8]> = Box::from([1_u8, 2, 3, 4]);
    let raw = raw_box::slice_into_raw(slice);
    // SAFETY: zero length and null are ignored safely.
    assert_eq!(unsafe { raw_box::release_slice::<u8>(raw, 0) }, Ok(()));
    // SAFETY: matching pointer and length from `slice_into_raw`, freed once.
    assert_eq!(unsafe { raw_box::release_slice::<u8>(raw, 4) }, Ok(()));
}

#[test]
fn raw_arc_retain_borrow_take_and_release() {
    let dropped = AtomicBool::new(false);
    let arc = Arc::new(DropFlag(&dropped, 99));
    let raw = raw_arc::into_raw(arc);

    // SAFETY: `raw` is live throughout this call.
    let retained = unsafe { raw_arc::retain::<DropFlag<'_>>(raw) }.expect("retained arc");
    assert_eq!(retained.1, 99);
    // SAFETY: `raw` is live throughout the borrow.
    assert_eq!(unsafe { raw_arc::borrow::<DropFlag<'_>>(raw) }.map(|v| v.1), Some(99));

    let unaligned = raw.wrapping_add(1);
    // SAFETY: unaligned pointer rejected safely without dereferencing.
    assert!(unsafe { raw_arc::retain::<DropFlag<'_>>(unaligned) }.is_none());
    // SAFETY: unaligned pointer rejected safely without dereferencing.
    let err = unsafe { raw_arc::release::<DropFlag<'_>>(unaligned) };
    assert_eq!(
        err,
        Err(ArgError::Misaligned {
            align: align_of::<DropFlag<'_>>()
        })
    );

    drop(retained);
    assert!(!dropped.load(Ordering::Acquire));

    // SAFETY: transfers final strong reference once.
    let taken = unsafe { raw_arc::take::<DropFlag<'_>>(raw) }.expect("valid take");
    assert!(taken.is_some());
    drop(taken);
    assert!(dropped.load(Ordering::Acquire));
}
