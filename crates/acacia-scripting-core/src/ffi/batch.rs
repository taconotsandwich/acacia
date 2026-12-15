//! The shared loops behind the `*_batch` exports. Each export reads its
//! buffers once through [`acacia_ffi_abi`] and hands the slices to one of these.

use std::mem::MaybeUninit;

use acacia_ecs::World;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ffi_abi::Out;

use crate::error_buffer::set_last_error;
use crate::ffi::world_ptr::with_world;
use crate::status::StatusCode;

/// Run `apply` on each item in order and return the first failing status, or
/// `Ok`. Item `i`'s status goes to `statuses[i]`; an empty `statuses` (the
/// caller passed null) records none.
pub(crate) fn each_status<I>(
    items: impl IntoIterator<Item = I>,
    statuses: &mut [MaybeUninit<StatusCode>],
    mut apply: impl FnMut(I) -> StatusCode,
) -> StatusCode {
    let mut first_failure = StatusCode::Ok;
    let mut slots = statuses.iter_mut();
    for item in items {
        let status = apply(item);
        if let Some(slot) = slots.next() {
            slot.write(status);
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }
    first_failure
}

/// Write a successful read into `out` and return `Ok`, or return the read's
/// failure and leave `out` untouched.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) fn write_result<T>(out: Out<'_, T>, result: Result<T, StatusCode>) -> StatusCode {
    match result {
        Ok(value) => {
            out.write(value);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Fill `out[i]` with `read` of item `i`, all under one shared world borrow.
/// An empty batch succeeds without a world.
pub(crate) fn fill_in_world<I, T>(
    items: impl IntoIterator<Item = I>,
    out: &mut [MaybeUninit<T>],
    mut read: impl FnMut(&World, I) -> T,
) -> StatusCode {
    if out.is_empty() {
        return StatusCode::Ok;
    }
    match with_world(|world| {
        for (item, slot) in items.into_iter().zip(out) {
            slot.write(read(world, item));
        }
    }) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
