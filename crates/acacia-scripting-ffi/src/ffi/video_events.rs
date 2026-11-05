use std::cell::RefCell;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource_optional;
use acacia_scripting_core::{
    FfiEntity, FfiVideoBackend, FfiVideoErrorCategory, FfiVideoEvent, FfiVideoEventType,
};
use acacia_video::{PlaybackError, VideoEventKind, VideoState, VideoSurfaceId};

use super::video_abi::{VIDEO_ABI_V1, require_video_abi};

const _: () = {
    assert!(std::mem::size_of::<FfiVideoEvent>() == 32);
    assert!(std::mem::align_of::<FfiVideoEvent>() == 8);
    assert!(std::mem::offset_of!(FfiVideoEvent, entity) == 0);
    assert!(std::mem::offset_of!(FfiVideoEvent, surface) == 8);
    assert!(std::mem::offset_of!(FfiVideoEvent, event_type) == 16);
    assert!(std::mem::offset_of!(FfiVideoEvent, error_category) == 17);
    assert!(std::mem::offset_of!(FfiVideoEvent, error_backend) == 18);
    assert!(std::mem::offset_of!(FfiVideoEvent, error_retryable) == 19);
    assert!(std::mem::offset_of!(FfiVideoEvent, surface_stable) == 20);
    assert!(std::mem::offset_of!(FfiVideoEvent, generation) == 24);
    assert!(std::mem::offset_of!(FfiVideoEvent, abi_version) == 28);
};

thread_local! {
    /// The message of every event written by the most recent
    /// [`acacia_video_events_read`], in the order it wrote them.
    ///
    /// A failure message is a variable-length string and the event struct is a
    /// fixed-layout record copied into the caller's array, so the text cannot
    /// travel inside it. It is parked here instead and fetched by index, the
    /// same shape `acacia_get_last_error` uses for the one string it carries.
    /// Non-error events park an empty string so the indices line up with the
    /// events the caller was just handed.
    static DRAINED_MESSAGES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Replace the parked messages. Every return path does this, so a call that
/// drained nothing leaves no earlier batch's text reachable by index.
fn park_messages(messages: Vec<String>) {
    DRAINED_MESSAGES.with(|parked| *parked.borrow_mut() = messages);
}

fn playback_error(kind: &VideoEventKind) -> Option<&PlaybackError> {
    match kind {
        VideoEventKind::Error(error) => Some(error),
        _ => None,
    }
}

/// Drain queued video lifecycle events.
///
/// Each call replaces the message buffer that [`acacia_video_event_message`]
/// reads, so a caller that wants the text of a failure must fetch it before
/// draining again.
///
/// # Safety
///
/// `out_events` must point to `out_capacity` writable events when capacity is
/// greater than zero. The function drains the events it copies.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_video_events_read(
    abi_version: u32,
    out_events: *mut FfiVideoEvent,
    out_capacity: i32,
) -> i32 {
    if require_video_abi(abi_version).is_err() {
        park_messages(Vec::new());
        return -1;
    }
    if out_capacity < 0 || (out_events.is_null() && out_capacity > 0) {
        set_last_error("invalid video event output buffer");
        park_messages(Vec::new());
        return -1;
    }
    if out_capacity == 0 {
        park_messages(Vec::new());
        return 0;
    }

    let drained = write_resource_optional::<VideoState, _>(|state| {
        let count = (out_capacity as usize).min(state.events.len());
        let mut messages = Vec::with_capacity(count);
        for (index, event) in state.events.drain_front(count).enumerate() {
            // A non-error event reports the zero category, which the contract
            // leaves unused for exactly this, and parks an empty message so the
            // indices line up with the events the caller was handed.
            let error = playback_error(&event.kind);
            messages.push(error.map_or_else(String::new, |error| error.message().to_owned()));
            let ffi = FfiVideoEvent {
                entity: FfiEntity::from(event.entity()).0,
                surface: event.token().get(),
                event_type: FfiVideoEventType(event.kind.code()),
                error_category: FfiVideoErrorCategory(
                    error.map_or(0, |error| error.category().code()),
                ),
                error_backend: FfiVideoBackend(
                    error
                        .and_then(PlaybackError::backend)
                        .map_or(0, |backend| backend.code()),
                ),
                error_retryable: u8::from(error.is_some_and(PlaybackError::is_retryable)),
                surface_stable: u8::from(event.surface.is_stable()),
                generation: event.generation,
                abi_version: VIDEO_ABI_V1,
            };
            unsafe {
                out_events.add(index).write(ffi);
            }
        }
        (count as i32, messages)
    });

    let (count, messages) = match drained {
        Some(Some(drained)) => drained,
        Some(None) => (0, Vec::new()),
        None => {
            set_last_error("no world pointer set");
            (-1, Vec::new())
        }
    };
    park_messages(messages);
    count
}

/// Copy the message of one event from the most recent drain into `buf` as UTF-8
/// with a null terminator.
///
/// `index` is the event's position in the array the last
/// [`acacia_video_events_read`] filled. Returns the number of bytes written
/// including the terminator, or -- when `buf` is null or `buf_len` is too small
/// -- the required size without writing anything. An event carrying no message
/// writes a single null byte and returns 1. An index outside the last drain
/// returns -1.
///
/// # Safety
///
/// `buf` must point to a writable buffer of at least `buf_len` bytes, or be
/// null, in which case only the required size is returned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_video_event_message(index: i32, buf: *mut u8, buf_len: i32) -> i32 {
    DRAINED_MESSAGES.with(|parked| {
        let parked = parked.borrow();
        let Some(message) = usize::try_from(index).ok().and_then(|i| parked.get(i)) else {
            set_last_error("video event index is outside the last drain");
            return -1;
        };

        let required = message.len() as i32 + 1;
        if buf.is_null() || buf_len < required {
            return required;
        }

        unsafe {
            std::ptr::copy_nonoverlapping(message.as_ptr(), buf, message.len());
            *buf.add(message.len()) = 0;
        }
        required
    })
}

/// The token naming the element that carries `id` on the canvas `entity`.
///
/// A game holds authored ids, and events carry tokens, so this is what turns
/// one into the other. Computing the digest here rather than mirroring it in
/// every binding is what keeps the two spellings from drifting apart.
///
/// Returns zero -- which names no surface -- when `id` is empty, null, has a
/// negative length, or is not UTF-8. Only an element with an authored `id` can
/// be named this way: one without is keyed by its position in the document,
/// and a position is not something a game can hold on to.
///
/// # Safety
///
/// `id` must point to `id_len` readable bytes, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_video_surface_token(
    entity: u64,
    id: *const u8,
    id_len: i32,
) -> u64 {
    let Ok(len) = usize::try_from(id_len) else {
        set_last_error("video surface id length is negative");
        return 0;
    };
    if id.is_null() || len == 0 {
        set_last_error("video surface id is empty");
        return 0;
    }

    let bytes = unsafe { std::slice::from_raw_parts(id, len) };
    let Ok(id) = std::str::from_utf8(bytes) else {
        set_last_error("video surface id is not UTF-8");
        return 0;
    };
    VideoSurfaceId::authored(FfiEntity(entity).into(), id)
        .token()
        .get()
}

#[cfg(test)]
#[path = "../tests/ffi/video_events/mod.rs"]
mod tests;
