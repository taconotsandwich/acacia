use std::cell::RefCell;
use std::mem::MaybeUninit;

use crate::ffi_types::{
    FfiVideoBackend, FfiVideoErrorCategory, FfiVideoPlaybackState, FfiVideoReadiness, FfiVideoSnapshot,
};
use acacia_ffi_abi::{ArgError, IdIn, Out, copy_exact, query_out_slice, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional};
use acacia_scripting_core::status::StatusCode;
use acacia_scripting_core::{FfiEntity, report};
use acacia_video::{VideoPlaybackError, VideoState, VideoSurface, VideoSurfaceToken};

use super::video_abi::{VIDEO_ABI_VERSION, require_video_abi};

const _: () = {
    assert!(std::mem::size_of::<FfiVideoSnapshot>() == 72);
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
    // The mixer settings: three bytes in the space after `error_retryable`,
    // then the two four-byte fields.
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_muted) == 49);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_enabled) == 50);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_priority) == 51);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_volume) == 52);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_bus) == 56);
    // The record is 8-aligned: the ABI version fills the four bytes before the
    // underrun count, which starts at 64 where a u64 has to.
    assert!(std::mem::offset_of!(FfiVideoSnapshot, abi_version) == 60);
    assert!(std::mem::offset_of!(FfiVideoSnapshot, audio_underrun_frames) == 64);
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

    let found =
        write_resource_optional::<VideoState, _>(|state| match acacia_video::engine::video_surface(state, token) {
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
            let snapshot = acacia_video::engine::video_snapshot(state, token)?;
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
                audio_priority: snapshot.audio.priority().value(),
                audio_volume: snapshot.audio.volume(),
                audio_bus: acacia_video::engine::audio_bus_code(snapshot.audio.bus()),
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
    acacia_ffi_abi::guard(|| {
        with_surface(surface, |mut surface| {
            surface.set_audio_bus(acacia_video::engine::audio_bus(bus))
        })
    })
}

/// Set what the surface's voice is worth when the mixer runs out of them, by
/// its `AudioPriority` value. Restarts a running voice the way the bus does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_audio_priority(surface: u64, priority: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_surface(surface, |mut surface| {
            surface.set_audio_priority(acacia_video::engine::audio_priority(priority))
        })
    })
}

/// Play the clip whose asset id `asset_id_ptr` holds, as 16 big-endian bytes,
/// on the surface instead of the source its markup names.
///
/// The clip opens on the next update, the same boundary a markup `src` change
/// is honoured on, and the request holds until the markup names a different
/// source. A null pointer and the nil id name no clip and are refused with the
/// last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_set_source(surface: u64, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let clip = match required(asset_id_ptr) {
            Ok(bytes) => acacia_video::engine::video_clip_ref(*bytes),
            Err(err) => return report("asset_id_ptr", err),
        };
        if clip.is_nil() {
            set_last_error("video source names no clip");
            return StatusCode::InvalidArgument;
        }
        with_surface(surface, |mut surface| surface.set_source(clip))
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

/// Write the token of the surface the UI element `element` presents to
/// `out_surface`: the token every other export here and every video event
/// takes.
///
/// An element presenting no surface -- not a `<video>`, or one the video
/// system has not reached since it was mounted -- is `InvalidHandle`, and
/// nothing is written.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_video_surface_of(element: FfiEntity, out_surface: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_surface.is_null() {
            return report("out_surface", ArgError::Null { len: None });
        }
        let found = read_resource_optional::<VideoState, _>(|state| {
            acacia_video::engine::video_surface_of_element(state, element.into())
        });
        match found {
            Some(Some(Some(token))) => {
                out_surface.write(token.value());
                StatusCode::Ok
            }
            Some(Some(None)) | Some(None) => {
                set_last_error("no video surface is presented by this element");
                StatusCode::InvalidHandle
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
