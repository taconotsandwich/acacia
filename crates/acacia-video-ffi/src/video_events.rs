use std::cell::RefCell;
use std::mem::MaybeUninit;

use crate::ffi_types::{FfiVideoBackend, FfiVideoErrorCategory, FfiVideoEvent, FfiVideoEventType};
use acacia_scripting_core::abi::{copy_exact, out_slice, query_out_slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource_optional;
use acacia_scripting_core::{FfiEntity, report};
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

/// Copy `message` and a null terminator into `buf` when both fit, writing
/// nothing otherwise, and return the size they take.
pub(super) fn copy_terminated(buf: &mut [MaybeUninit<u8>], message: &str) -> i32 {
    let mut terminated = Vec::with_capacity(message.len() + 1);
    terminated.extend_from_slice(message.as_bytes());
    terminated.push(0);
    copy_exact(buf, &terminated).required as i32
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
/// `out_events` points to `out_capacity` writable events, or is null with a
/// zero capacity. The function drains the events it copies.
///
/// A negative `out_capacity`, or a null or misaligned `out_events` with a
/// nonzero `out_capacity`, is refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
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
    // SAFETY: C# passes `out_events` as `out_capacity` writable events.
    let out_events = match unsafe { out_slice(out_events, out_capacity) } {
        Ok(out_events) => out_events,
        Err(err) => {
            report("out_events", err);
            park_messages(Vec::new());
            return -1;
        }
    };
    if out_events.is_empty() {
        park_messages(Vec::new());
        return 0;
    }

    let drained = write_resource_optional::<VideoState, _>(|state| {
        let count = out_events.len().min(state.events.len());
        let mut messages = Vec::with_capacity(count);
        for (slot, event) in out_events.iter_mut().zip(state.events.drain_front(count)) {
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
            slot.write(ffi);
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
/// `buf` is null, in which case only the required size is returned, or points
/// to `buf_len` writable bytes.
///
/// A negative `buf_len` is refused with the last error set; a null `buf` is a
/// size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_video_event_message(index: i32, buf: *mut u8, buf_len: i32) -> i32 {
    // SAFETY: C# passes `buf` as `buf_len` writable bytes, or null to query the size.
    let buf = unsafe { query_out_slice(buf, buf_len) };
    DRAINED_MESSAGES.with(|parked| {
        let parked = parked.borrow();
        let Some(message) = usize::try_from(index).ok().and_then(|i| parked.get(i)) else {
            set_last_error("video event index is outside the last drain");
            return -1;
        };

        match buf {
            Ok(buf) => copy_terminated(buf, message),
            Err(err) => {
                report("buf", err);
                message.len() as i32 + 1
            }
        }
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
/// `id` points to `id_len` readable bytes, or is null with a zero length.
///
/// A negative `id_len`, or a null `id` with a nonzero `id_len`, is refused with
/// the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_video_surface_token(
    entity: u64,
    id: *const u8,
    id_len: i32,
) -> u64 {
    // SAFETY: C# passes `id` as `id_len` readable bytes.
    let id = match unsafe { utf8(id, id_len) } {
        Ok(id) => id,
        Err(err) => {
            report("id", err);
            return 0;
        }
    };
    if id.is_empty() {
        set_last_error("video surface id is empty");
        return 0;
    }
    VideoSurfaceId::authored(FfiEntity(entity).into(), id)
        .token()
        .get()
}

#[cfg(test)]
#[path = "tests/video_events/mod.rs"]
mod tests;
