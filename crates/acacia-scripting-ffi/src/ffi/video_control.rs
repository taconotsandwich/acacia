use std::cell::RefCell;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource_optional;
use acacia_scripting_core::status::StatusCode;
use acacia_scripting_core::{
    FfiVideoBackend, FfiVideoErrorCategory, FfiVideoFit, FfiVideoPlaybackState, FfiVideoReadiness,
    FfiVideoSnapshot,
};
use acacia_video::{PlaybackError, VideoFit, VideoState, VideoSurface, VideoSurfaceToken};

const _: () = {
    assert!(std::mem::size_of::<FfiVideoSnapshot>() == 72);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, surface) == 0);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, position) == 8);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, duration) == 16);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, speed) == 24);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, width) == 28);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, height) == 32);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, generation) == 36);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, readiness) == 40);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, state) == 41);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, looping) == 42);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, has_audio) == 43);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, surface_stable) == 44);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, backend) == 45);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, error_category) == 46);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, error_backend) == 47);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, error_retryable) == 48);
    // The mixer settings, appended so that everything above keeps the offset it
    // already had. Three of them fit padding the record already carried.
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_muted) == 49);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_enabled) == 50);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_priority) == 51);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_volume) == 52);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_bus) == 56);
    // The presentation, appended after them for the same reason. The record had
    // no padding left by then, so these three take fresh space rather than
    // filling any.
    assert!(std::mem::offset_of!(FfiVideoSnapshot, fit) == 60);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, align_x) == 64);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, align_y) == 68);
};

thread_local! {
    /// The failure message from the most recent [`acacia_video_read_snapshot`].
    ///
    /// The text is variable-length and the snapshot is a fixed-layout record
    /// copied into the caller's memory, so it cannot travel inside it. Parked
    /// here and fetched separately, the shape the event drain already uses. A
    /// snapshot with no failure parks an empty string, so a stale message from
    /// an earlier surface is never reachable.
    static SNAPSHOT_MESSAGE: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Run `f` against the surface a token names.
///
/// Resolving is the check: a token for a surface the document no longer holds
/// reports `InvalidHandle` rather than doing nothing quietly, because a game
/// holding a stale token has a bug and should hear about it.
fn with_surface(surface: u64, f: impl FnOnce(VideoSurface<'_>)) -> StatusCode {
    let token = VideoSurfaceToken::from_raw(surface);
    if token == VideoSurfaceToken::NONE {
        set_last_error("video surface token names no surface");
        return StatusCode::InvalidArgument;
    }

    let found = write_resource_optional::<VideoState, _>(|state| match state.surface(token) {
        Some(surface) => {
            f(surface);
            true
        }
        None => false,
    });

    match found {
        Some(Some(true)) => StatusCode::Ok,
        Some(Some(false)) | Some(None) => {
            set_last_error("no video surface answers to this token");
            StatusCode::InvalidHandle
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read everything known about one surface at a single instant.
///
/// The fields are read together because reading them one call at a time can
/// pair a position from before a seek with a state from after it, describing a
/// moment the engine was never in.
///
/// Each call replaces the message [`acacia_video_snapshot_message`] reads, so a
/// caller wanting the text of a failure must fetch it before reading another
/// surface.
///
/// # Safety
///
/// `out_snapshot` must point to one writable snapshot.
#[no_mangle]
pub unsafe extern "C" fn acacia_video_read_snapshot(
    surface: u64,
    out_snapshot: *mut FfiVideoSnapshot,
) -> StatusCode {
    if out_snapshot.is_null() {
        set_last_error("invalid video snapshot output pointer");
        park_message(String::new());
        return StatusCode::InvalidArgument;
    }
    let token = VideoSurfaceToken::from_raw(surface);
    if token == VideoSurfaceToken::NONE {
        set_last_error("video surface token names no surface");
        park_message(String::new());
        return StatusCode::InvalidArgument;
    }

    let read = write_resource_optional::<VideoState, _>(|state| {
        let snapshot = state.snapshot(token)?;
        let error = snapshot.last_error.as_ref();
        let message = error.map_or_else(String::new, |error| error.message().to_owned());
        let ffi = FfiVideoSnapshot {
            surface: snapshot.surface.get(),
            position: snapshot.position,
            duration: snapshot.duration,
            speed: snapshot.speed,
            width: snapshot.width,
            height: snapshot.height,
            generation: snapshot.generation,
            readiness: FfiVideoReadiness(snapshot.readiness.code()),
            state: FfiVideoPlaybackState(snapshot.state.code()),
            looping: u8::from(snapshot.looping),
            has_audio: u8::from(snapshot.has_audio),
            surface_stable: u8::from(snapshot.surface_is_stable),
            // The backend that is decoding, which a surface with no clip does
            // not have. It is the selection's rather than the failure's: a
            // failure carries its own below, and the two answer different
            // questions.
            backend: FfiVideoBackend(
                snapshot
                    .selection
                    .as_ref()
                    .map_or(0, |selection| selection.chosen.code()),
            ),
            error_category: FfiVideoErrorCategory(error.map_or(0, |error| error.category().code())),
            error_backend: FfiVideoBackend(
                error
                    .and_then(PlaybackError::backend)
                    .map_or(0, |backend| backend.code()),
            ),
            error_retryable: u8::from(error.is_some_and(PlaybackError::is_retryable)),
            audio_muted: u8::from(snapshot.audio.muted()),
            audio_enabled: u8::from(snapshot.audio.enabled()),
            audio_priority: snapshot.audio.priority(),
            audio_volume: snapshot.audio.volume(),
            audio_bus: snapshot.audio.bus(),
            fit: FfiVideoFit(snapshot.presentation.fit().code()),
            align_x: snapshot.presentation.alignment()[0],
            align_y: snapshot.presentation.alignment()[1],
        };
        Some((ffi, message))
    });

    let (ffi, message) = match read {
        Some(Some(Some(read))) => read,
        Some(Some(None)) | Some(None) => {
            set_last_error("no video surface answers to this token");
            park_message(String::new());
            return StatusCode::InvalidHandle;
        }
        None => {
            set_last_error("no world pointer set");
            park_message(String::new());
            return StatusCode::InternalError;
        }
    };

    park_message(message);
    unsafe { out_snapshot.write(ffi) };
    StatusCode::Ok
}

/// Replace the parked message. Every return path does this, so a call that read
/// nothing leaves no earlier surface's text reachable.
fn park_message(message: String) {
    SNAPSHOT_MESSAGE.with(|parked| *parked.borrow_mut() = message);
}

/// Copy the failure message from the most recent [`acacia_video_read_snapshot`] into
/// `buf` as UTF-8 with a null terminator.
///
/// Returns the number of bytes written including the terminator, or -- when
/// `buf` is null or `buf_len` is too small -- the required size without writing
/// anything. A surface with no failure writes a single null byte and returns 1.
///
/// # Safety
///
/// `buf` must point to a writable buffer of at least `buf_len` bytes, or be
/// null, in which case only the required size is returned.
#[no_mangle]
pub unsafe extern "C" fn acacia_video_snapshot_message(buf: *mut u8, buf_len: i32) -> i32 {
    SNAPSHOT_MESSAGE.with(|parked| {
        let message = parked.borrow();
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

/// Play the surface, restarting from zero when it had reached the end.
#[no_mangle]
pub extern "C" fn acacia_video_play(surface: u64) -> StatusCode {
    with_surface(surface, |mut surface| surface.play())
}

/// Hold the surface on the frame it is showing.
#[no_mangle]
pub extern "C" fn acacia_video_pause(surface: u64) -> StatusCode {
    with_surface(surface, |mut surface| surface.pause())
}

/// Stop the surface and reset its position to zero.
#[no_mangle]
pub extern "C" fn acacia_video_stop(surface: u64) -> StatusCode {
    with_surface(surface, |mut surface| surface.stop())
}

/// Ask the surface to move to `seconds`.
///
/// The move happens on the next update rather than here, and successive asks
/// before then collapse to the last one.
#[no_mangle]
pub extern "C" fn acacia_video_seek(surface: u64, seconds: f64) -> StatusCode {
    with_surface(surface, |mut surface| surface.seek(seconds))
}

/// Set whether the surface restarts when it reaches the end.
#[no_mangle]
pub extern "C" fn acacia_video_set_looping(surface: u64, looping: u8) -> StatusCode {
    with_surface(surface, |mut surface| surface.set_looping(looping != 0))
}

/// Set the rate the surface plays at.
#[no_mangle]
pub extern "C" fn acacia_video_set_speed(surface: u64, speed: f32) -> StatusCode {
    with_surface(surface, |mut surface| surface.set_speed(speed))
}

/// Set the surface's linear gain. One is the clip as authored, and it is not
/// capped there; negative and non-finite values are refused.
#[no_mangle]
pub extern "C" fn acacia_video_set_volume(surface: u64, volume: f32) -> StatusCode {
    with_surface(surface, |mut surface| surface.set_volume(volume))
}

/// Silence the surface without giving up its mixer voice.
///
/// A muted surface keeps a voice running at zero gain, so the sample cursor the
/// video clock follows keeps running. `acacia_video_set_audio_enabled` is the
/// one that gives the voice back.
#[no_mangle]
pub extern "C" fn acacia_video_set_muted(surface: u64, muted: u8) -> StatusCode {
    with_surface(surface, |mut surface| surface.set_muted(muted != 0))
}

/// Set whether the surface routes audio to the mixer at all.
#[no_mangle]
pub extern "C" fn acacia_video_set_audio_enabled(surface: u64, enabled: u8) -> StatusCode {
    with_surface(surface, |mut surface| {
        surface.set_audio_enabled(enabled != 0)
    })
}

/// Set the mixer bus the surface's voice plays on; zero is the master bus.
///
/// A bus is chosen when a voice starts, so this restarts a running one on the
/// next update.
#[no_mangle]
pub extern "C" fn acacia_video_set_audio_bus(surface: u64, bus: u32) -> StatusCode {
    with_surface(surface, |mut surface| surface.set_audio_bus(bus))
}

/// Set what the surface's voice is worth when the mixer runs out of them.
/// Restarts a running voice the way the bus does.
#[no_mangle]
pub extern "C" fn acacia_video_set_audio_priority(surface: u64, priority: u8) -> StatusCode {
    with_surface(surface, |mut surface| surface.set_audio_priority(priority))
}

/// Set how the surface scales its picture into the box it was laid out in.
///
/// Takes a `VideoFit` code; one naming no fit is refused rather than rounded to
/// a fit nobody asked for.
#[no_mangle]
pub extern "C" fn acacia_video_set_fit(surface: u64, fit: u8) -> StatusCode {
    let Some(fit) = VideoFit::from_code(fit) else {
        set_last_error("video fit code names no fit");
        return StatusCode::InvalidArgument;
    };
    with_surface(surface, |mut surface| surface.set_fit(fit))
}

/// Set where the picture sits on each axis when the fit leaves slack, from zero
/// at the left and top edge to one at the right and bottom.
#[no_mangle]
pub extern "C" fn acacia_video_set_alignment(surface: u64, x: f32, y: f32) -> StatusCode {
    with_surface(surface, |mut surface| surface.set_alignment(x, y))
}

/// Play `src` on the surface instead of the source its markup names.
///
/// The clip opens on the next update, the same boundary a markup `src` change
/// is honoured on, and the request holds until the markup names a different
/// source.
///
/// # Safety
///
/// `src` must point to `src_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_video_set_source(
    surface: u64,
    src: *const u8,
    src_len: i32,
) -> StatusCode {
    let Ok(len) = usize::try_from(src_len) else {
        set_last_error("video source length is negative");
        return StatusCode::InvalidArgument;
    };
    if src.is_null() || len == 0 {
        set_last_error("video source is empty");
        return StatusCode::InvalidArgument;
    }

    let bytes = unsafe { std::slice::from_raw_parts(src, len) };
    let Ok(src) = std::str::from_utf8(bytes) else {
        set_last_error("video source is not UTF-8");
        return StatusCode::InvalidArgument;
    };
    with_surface(surface, |mut surface| surface.set_source(src))
}

/// Show nothing on the surface, whatever its markup says.
///
/// The surface stays addressable and keeps its history, so a game can hand it
/// another source afterwards.
#[no_mangle]
pub extern "C" fn acacia_video_clear_source(surface: u64) -> StatusCode {
    with_surface(surface, |mut surface| surface.clear_source())
}

#[cfg(test)]
#[path = "../tests/ffi/video_control/mod.rs"]
mod tests;
