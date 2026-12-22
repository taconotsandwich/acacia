use super::{
    TweenIdFfi,
    error::{boundary, status},
};
use acacia_ffi_abi::{ArgError, Out, SyncHandleTable, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, ffi::access::write_world, report};
use acacia_tween::{TweenClip, TweenError, wire};

static DEFINITIONS: SyncHandleTable<TweenClip> = SyncHandleTable::new();

/// Prepare a reusable symbolic definition independently of a world or playback.
///
/// # Safety
/// bytes must contain length readable bytes. Release each successful definition
/// handle exactly once.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_definition_create(
    bytes: *const u8,
    length: u32,
    mut output: Out<'_, u64>,
) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if length == 0 || length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        output.reborrow().write(0);

        // SAFETY: caller guarantees length readable bytes for this call.
        let bytes = match unsafe { slice(bytes, length) } {
            Ok(bytes) => bytes,
            Err(err) => return report("bytes", err),
        };
        let clip = match acacia_tween::engine::clip_deserialize(bytes) {
            Ok(clip) => clip,
            Err(error) => return status(error),
        };
        if let Err(error) = acacia_tween::engine::clip_prepare(&clip) {
            return status(error);
        }
        let Some(handle) = DEFINITIONS.insert(clip) else {
            return status(TweenError::CapacityExceeded);
        };
        output.write(handle);
        StatusCode::Ok
    })
}

/// Instantiate prepared structure with fresh targets and callback IDs.
///
/// # Safety
/// bytes contains length readable bytes (or is null when length is zero).
/// Callback ownership transfers only on success; a definition never owns
/// managed callback IDs.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_definition_play(
    definition: u64,
    bytes: *const u8,
    length: u32,
    mut output: Out<'_, TweenIdFfi>,
) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        output.reborrow().write(TweenIdFfi::default());

        let bytes = if length == 0 {
            &[]
        } else {
            // SAFETY: caller guarantees the bounded readable slice.
            match unsafe { slice(bytes, length) } {
                Ok(bytes) => bytes,
                Err(err) => return report("bytes", err),
            }
        };
        let clip = match DEFINITIONS.with_checked(definition, "tween definition", Clone::clone) {
            Ok(clip) => clip,
            Err(err) => return err.into(),
        };
        let bindings = match wire::bindings::decode(bytes, &clip) {
            Ok(bindings) => bindings,
            Err(error) => return status(error),
        };
        if let Err(error) = wire::bindings::validate_usage(&clip, &bindings) {
            return status(error);
        }
        write_world(
            |world| match acacia_tween::engine::clip_play_with(&clip, world, &bindings) {
                Ok(handle) => {
                    output.write(handle.id().into());
                    StatusCode::Ok
                }
                Err(error) => status(error),
            },
        )
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Release one prepared definition without affecting its running playbacks.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_definition_release(definition: u64) -> StatusCode {
    boundary(|| {
        if definition == 0 {
            set_last_error("null tween definition handle");
            return StatusCode::InvalidArgument;
        }
        if DEFINITIONS.remove(definition).is_some() {
            StatusCode::Ok
        } else {
            set_last_error(&format!("tween definition handle {definition} is not live"));
            StatusCode::InvalidHandle
        }
    })
}
