use super::*;

/// Read one canvas's retained semantic actions from `cursor` as an
/// `ActionBatch` wire message.
///
/// The read never drains: every language surface reads the same records with
/// its own cursor. The batch reports the cursor to resume from, and a cursor
/// that has fallen out of retention comes back as an explicit read error
/// inside the batch rather than as silence.
///
/// Returns the number of bytes written, `-(required byte length)` when
/// `out_capacity` is too small to hold the message (nothing is written and
/// the caller should retry with a buffer that size), or `-1` on failure. The
/// smallest possible batch is larger than one byte, so `-1` is never a length.
///
/// # Safety
///
/// `out_message` points to `out_capacity` writable bytes.
///
/// A negative `out_capacity`, or a null `out_message` with a nonzero
/// `out_capacity`, is refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_presentation_actions_read(
    canvas_entity: FfiEntity,
    cursor: u64,
    out_message: *mut u8,
    out_capacity: i32,
) -> i32 {
    // SAFETY: C# passes `out_message` as `out_capacity` writable bytes.
    let out = match unsafe { out_slice(out_message, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_message", err);
            return -1;
        }
    };
    let canvas = acacia_core::Entity::from(canvas_entity);
    let cursor = acacia_ui_api::UiActionCursor::new(cursor);
    // Deliberately not gated on the canvas still being mounted: the last
    // action a canvas publishes is its own `Unmounted`, and a consumer has to
    // be able to read it.
    let read = with_world(
        |world| match world.get_resource::<acacia_ui_mount::UiActionStream>() {
            Some(stream) => stream
                .read(cursor, Some(canvas))
                .map_err(|error| error.to_string()),
            None => Err("UI action stream is unavailable".to_owned()),
        },
    )
    .or_else(|| {
        acacia_ui::script::UiPresentationProxy::bound().map(|proxy| {
            proxy
                .read_actions(cursor, Some(canvas))
                .map_err(|error| error.to_string())
        })
    });
    let message = match read {
        Some(Ok(message)) => message,
        Some(Err(error)) => {
            set_last_error(&format!("UI action read failed: {error}"));
            return -1;
        }
        None => {
            set_last_error("no world pointer set");
            return -1;
        }
    };
    let Ok(len) = i32::try_from(message.len()) else {
        set_last_error("UI action batch is larger than the FFI can report");
        return -1;
    };
    if !copy_exact(out, &message).is_complete() {
        return -len;
    }
    len
}

/// Whether presentation calls can reach `canvas_entity` from this thread: it
/// is alive in the world entered here, or, on a thread that enters none, the
/// bound presentation proxy presents it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_presentation_canvas_alive(
    canvas_entity: FfiEntity,
) -> acacia_scripting_core::FfiBool {
    let canvas = acacia_core::Entity::from(canvas_entity);
    with_world(|world| world.is_alive(canvas))
        .or_else(|| {
            acacia_ui::script::UiPresentationProxy::bound().map(|proxy| proxy.presents(canvas))
        })
        .map(acacia_scripting_core::FfiBool::from)
        .unwrap_or(acacia_scripting_core::FfiBool::FALSE)
}
