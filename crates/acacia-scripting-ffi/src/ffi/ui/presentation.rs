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
/// `out_message` must point to `out_capacity` writable bytes when the capacity
/// is greater than zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_actions_read(
    canvas_entity: FfiEntity,
    cursor: u64,
    out_message: *mut u8,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 || (out_capacity > 0 && out_message.is_null()) {
        set_last_error("invalid UI action message output buffer");
        return -1;
    }
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        // Deliberately not gated on the canvas still being mounted: the last
        // action a canvas publishes is its own `Unmounted`, and a consumer has
        // to be able to read it.
        let Some(stream) = world.get_resource::<acacia_ui::UiActionStream>() else {
            set_last_error("UI action stream is unavailable");
            return -1;
        };
        let message = match stream.read(acacia_ui::UiActionCursor::new(cursor), Some(canvas)) {
            Ok(message) => message,
            Err(error) => {
                set_last_error(&format!("UI action read failed: {error}"));
                return -1;
            }
        };
        let Ok(len) = i32::try_from(message.len()) else {
            set_last_error("UI action batch is larger than the FFI can report");
            return -1;
        };
        if len > out_capacity {
            return -len;
        }
        unsafe {
            core::ptr::copy_nonoverlapping(message.as_ptr(), out_message, message.len());
        }
        len
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        -1
    })
}
