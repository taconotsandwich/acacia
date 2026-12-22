use std::cell::RefCell;
use std::mem::MaybeUninit;

use crate::ffi_types::{
    FfiVideoBackend, FfiVideoErrorCategory, FfiVideoFit, FfiVideoPlaybackState, FfiVideoReadiness, FfiVideoSnapshot,
};
use acacia_ffi_abi::{ArgError, Out, copy_exact, query_out_slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource_optional;
use acacia_scripting_core::status::StatusCode;
use acacia_scripting_core::{FfiEntity, report};
use acacia_video::{VideoPlaybackError, VideoState, VideoSurface, VideoSurfaceId, VideoSurfaceToken};

use super::video_abi::{VIDEO_ABI_VERSION, require_video_abi};

const _: () = {
    assert!(std::mem::size_of::<FfiVideoSnapshot>() == 88);
    assert!(std::mem::align_of::<FfiVideoSnapshot>() == 8);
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
    // Whether a stop shows the poster, appended after the alignment because the
    // record had no padding left to fill. The record is 8-aligned, so that byte
    // sits at 72; the ABI version fills the four bytes it would have wasted, and
    // the underrun count starts at 80 where a u64 has to.
    assert!(std::mem::offset_of!(FfiVideoSnapshot, poster_when_stopped) == 72);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, abi_version) == 76);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_underrun_frames) == 80);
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_read_snapshot(
    abi_version: u32,
    surface: u64,
    out_snapshot: Out<'_, FfiVideoSnapshot>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_video_abi(abi_version) {
            park_message(String::new());
            return status;
        }
        if out_snapshot.is_null() {
            park_message(String::new());
            return report("out_snapshot", ArgError::Null { len: None });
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
                surface: snapshot.surface.value(),
                position: snapshot.position,
                duration: snapshot.duration,
                speed: snapshot.speed,
                width: snapshot.width,
                height: snapshot.height,
                generation: snapshot.generation,
                readiness: FfiVideoReadiness(acacia_video::engine::video_readiness_code(snapshot.readiness)),
                state: FfiVideoPlaybackState(acacia_video::engine::video_playback_state_code(snapshot.state)),
                looping: u8::from(snapshot.looping),
                has_audio: u8::from(snapshot.has_audio),
                surface_stable: u8::from(snapshot.surface_is_stable),
                // The backend that is decoding, which a surface with no clip does
                // not have. It is the selection's rather than the failure's: a
                // failure carries its own below, and the two answer different
                // questions.
                backend: FfiVideoBackend(
                    acacia_video::engine::video_snapshot_selection(&snapshot)
                        .map_or(0, |selection| selection.chosen.code()),
                ),
                error_category: FfiVideoErrorCategory(error.map_or(0, |error| {
                    acacia_video::engine::video_error_category_code(error.category())
                })),
                error_backend: FfiVideoBackend(
                    error
                        .and_then(acacia_video::engine::video_playback_error_backend)
                        .map_or(0, |backend| backend.code()),
                ),
                error_retryable: u8::from(error.is_some_and(VideoPlaybackError::is_retryable)),
                audio_muted: u8::from(snapshot.audio.muted()),
                audio_enabled: u8::from(snapshot.audio.enabled()),
                audio_priority: snapshot.audio.priority().0,
                audio_volume: snapshot.audio.volume(),
                audio_bus: snapshot.audio.bus().0,
                fit: FfiVideoFit(acacia_video::engine::video_fit_code(snapshot.presentation.fit())),
                align_x: snapshot.presentation.alignment()[0],
                align_y: snapshot.presentation.alignment()[1],
                poster_when_stopped: u8::from(snapshot.presentation.poster_when_stopped()),
                abi_version: VIDEO_ABI_VERSION,
                audio_underrun_frames: snapshot.audio_underrun_frames,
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
        out_snapshot.write(ffi);
        StatusCode::Ok
    })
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
/// `buf` is null, in which case only the required size is returned, or points
/// to `buf_len` writable bytes.
///
/// A negative `buf_len` is refused with the last error set; a null `buf` is a
/// size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_video_snapshot_message(buf: *mut u8, buf_len: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `buf` as `buf_len` writable bytes, or null to query the size.
        let buf = unsafe { query_out_slice(buf, buf_len) };
        SNAPSHOT_MESSAGE.with(|parked| {
            let message = parked.borrow();
            match buf {
                Ok(buf) => copy_terminated(buf, &message),
                Err(err) => {
                    report("buf", err);
                    message.len() as i32 + 1
                }
            }
        })
    })
}

/// Play the surface, restarting from zero when it had reached the end.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_play(surface: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.play()))
}

/// Hold the surface on the frame it is showing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_pause(surface: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.pause()))
}

/// Stop the surface and reset its position to zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_stop(surface: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.stop()))
}

/// Ask the surface to move to `seconds`.
///
/// The move happens on the next update rather than here, and successive asks
/// before then collapse to the last one.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_seek(surface: u64, seconds: f64) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.seek(seconds)))
}

/// Set whether the surface restarts when it reaches the end.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_looping(surface: u64, looping: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.set_looping(looping != 0)))
}

/// Set the rate the surface plays at.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_speed(surface: u64, speed: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.set_speed(speed)))
}

/// Set the surface's linear gain. One is the clip as authored, and it is not
/// capped there; negative and non-finite values are refused.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_volume(surface: u64, volume: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.set_volume(volume)))
}

/// Silence the surface without giving up its mixer voice.
///
/// A muted surface keeps a voice running at zero gain, so the sample cursor the
/// video clock follows keeps running. `acacia_video_set_audio_enabled` is the
/// one that gives the voice back.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_muted(surface: u64, muted: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.set_muted(muted != 0)))
}

/// Set whether the surface routes audio to the mixer at all.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_audio_enabled(surface: u64, enabled: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.set_audio_enabled(enabled != 0)))
}

/// Set the mixer bus the surface's voice plays on, by its `AudioBusId` value.
///
/// A bus is chosen when a voice starts, so this restarts a running one on the
/// next update.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_audio_bus(surface: u64, bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.set_audio_bus(bus.into())))
}

/// Set what the surface's voice is worth when the mixer runs out of them, by
/// its `AudioPriority` value. Restarts a running voice the way the bus does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_audio_priority(surface: u64, priority: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.set_audio_priority(priority.into())))
}

/// Set how the surface scales its picture into the box it was laid out in.
///
/// Takes a `VideoFit` code; one naming no fit is refused rather than rounded to
/// a fit nobody asked for.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_fit(surface: u64, fit: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(fit) = acacia_video::engine::video_fit_from_code(fit) else {
            set_last_error("video fit code names no fit");
            return StatusCode::InvalidArgument;
        };
        with_surface(surface, |mut surface| surface.set_fit(fit))
    })
}

/// Set where the picture sits on each axis when the fit leaves slack, from zero
/// at the left and top edge to one at the right and bottom.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_alignment(surface: u64, x: f32, y: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.set_alignment(x, y)))
}

/// Set whether stopping returns the surface to its poster rather than leaving a
/// picture on it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_poster_when_stopped(surface: u64, poster_when_stopped: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_surface(surface, |mut surface| {
            surface.set_poster_when_stopped(poster_when_stopped != 0);
        })
    })
}

/// Show `path` whenever the surface has no picture.
///
/// An empty path shows whatever the element's own style says, which is how a
/// poster is taken away: a still is one value rather than a value and a flag.
///
/// # Safety
///
/// `path` is null, naming no still, or points to `path_len` readable bytes.
///
/// A negative `path_len` is refused with the last error set, and so is text
/// that is not UTF-8; a null `path` names no still whatever its length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_video_set_poster(surface: u64, path: *const u8, path_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `path` as `path_len` readable bytes, or null for no still.
        let poster = match poster_path(unsafe { utf8(path, path_len) }) {
            Ok(poster) => poster,
            Err(status) => return status,
        };
        with_surface(surface, |mut surface| surface.set_poster(poster))
    })
}

/// Show `path` instead when the surface's source failed. An empty path falls
/// back to the ordinary poster.
///
/// # Safety
///
/// `path` is null, naming no still, or points to `path_len` readable bytes.
///
/// A negative `path_len` is refused with the last error set, and so is text
/// that is not UTF-8; a null `path` names no still whatever its length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_video_set_error_poster(surface: u64, path: *const u8, path_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `path` as `path_len` readable bytes, or null for no still.
        let poster = match poster_path(unsafe { utf8(path, path_len) }) {
            Ok(poster) => poster,
            Err(status) => return status,
        };
        with_surface(surface, |mut surface| surface.set_error_poster(poster))
    })
}

/// A poster path from the caller's `path` read, or `None` where it named no
/// still.
///
/// A null pointer and an empty string both mean none, so a caller with nothing
/// to point at need not invent a pointer to point with. A null pointer means
/// none whatever length came with it; a negative length or text that is not
/// UTF-8 is refused.
fn poster_path(read: Result<&str, ArgError>) -> Result<Option<String>, StatusCode> {
    match read {
        Ok("") | Err(ArgError::Null { .. }) => Ok(None),
        Ok(path) => Ok(Some(path.to_owned())),
        Err(err) => Err(report("path", err)),
    }
}

/// Play `src` on the surface instead of the source its markup names.
///
/// The clip opens on the next update, the same boundary a markup `src` change
/// is honoured on, and the request holds until the markup names a different
/// source.
///
/// # Safety
///
/// `src` points to `src_len` readable bytes, or is null with a zero length.
///
/// A negative `src_len`, or a null `src` with a nonzero `src_len`, is refused
/// with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_video_set_source(surface: u64, src: *const u8, src_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `src` as `src_len` readable bytes.
        let src = match unsafe { utf8(src, src_len) } {
            Ok(src) => src,
            Err(err) => return report("src", err),
        };
        if src.is_empty() {
            set_last_error("video source is empty");
            return StatusCode::InvalidArgument;
        }
        with_surface(surface, |mut surface| surface.set_source(src))
    })
}

/// Show nothing on the surface, whatever its markup says.
///
/// The surface stays addressable and keeps its history, so a game can hand it
/// another source afterwards.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_clear_source(surface: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| with_surface(surface, |mut surface| surface.clear_source()))
}

#[cfg(test)]
#[path = "tests/video_control/mod.rs"]
mod tests;

fn copy_terminated(buf: &mut [MaybeUninit<u8>], message: &str) -> i32 {
    let mut terminated = Vec::with_capacity(message.len() + 1);
    terminated.extend_from_slice(message.as_bytes());
    terminated.push(0);
    copy_exact(buf, &terminated).required as i32
}

/// The token naming the element that carries `id` on the canvas `entity`.
///
/// # Safety
///
/// `id` points to `id_len` readable bytes, or is null with a zero length.
///
/// A negative `id_len`, or a null `id` with a nonzero `id_len`, is refused with
/// the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_video_surface_token(entity: u64, id: *const u8, id_len: i32) -> u64 {
    acacia_ffi_abi::guard(|| {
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
        VideoSurfaceId::authored(FfiEntity(entity).into(), id).token().value()
    })
}
