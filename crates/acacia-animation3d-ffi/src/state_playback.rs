use acacia_animation3d::engine;
use acacia_animation3d::graph::eval::{
    AnimationRestart, AnimationSeekEvents, AnimationSync, FollowOnOptions, PlayStateOptions, StateTarget,
};
use acacia_core::__private::playback::{handle_from_raw, handle_value};
use acacia_core::Entity;
use acacia_core::playback::PlaybackOwner;
use acacia_curve::engine::ease_from_wire;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, StatusCode};
use acacia_scripting_ffi::ffi::curve::FfiEase;

use crate::commands::AnimationCommand;
use acacia_scripting_ffi::domain_commands::push_domain_command;

fn invalid_argument(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

fn is_valid_seconds(seconds: f32) -> bool {
    seconds.is_finite() && seconds >= 0.0
}

/// Ask a playback channel node to show one of its states. The channel applies the
/// request in its next evaluation; the handle written to `out` is valid at once.
/// A request that cannot apply still gets a handle, whose result reads `Rejected`.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_animator3d_play_state(
    entity: FfiEntity,
    channel: u32,
    state: u16,
    fade: f32,
    curve: FfiEase,
    restart: u8,
    sync: u8,
    owner: u64,
    out: *mut FfiPlaybackHandle,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return invalid_argument("null output pointer");
        }
        if !is_valid_seconds(fade) {
            return invalid_argument("fade must be finite and not negative");
        }
        let Ok(curve) = ease_from_wire(curve.into()) else {
            return invalid_argument("unknown blend curve");
        };
        let Some(restart) = AnimationRestart::from_raw(restart) else {
            return invalid_argument("unknown restart mode");
        };
        let Some(sync) = AnimationSync::from_raw(sync) else {
            return invalid_argument("unknown sync mode");
        };
        let target = StateTarget { channel, state };
        let options = PlayStateOptions {
            fade,
            curve,
            restart,
            sync,
            owner: PlaybackOwner::from_raw(owner),
        };

        if is_deferred() {
            return with_animator!(entity, |animator| {
                let handle = engine::animator_issue_playback(animator);
                // SAFETY: `out` was checked non-null and C# passes it as one writable handle.
                unsafe {
                    *out = FfiPlaybackHandle {
                        id: handle_value(handle),
                    }
                };
                push_domain_command(AnimationCommand::PlayState {
                    entity: Entity::from(entity),
                    handle,
                    target,
                    options,
                });
                StatusCode::Ok
            });
        }

        with_animator_mut!(entity, |animator| {
            let handle = engine::animator_play_state(animator, target, options);
            // SAFETY: `out` was checked non-null and C# passes it as one writable handle.
            unsafe {
                *out = FfiPlaybackHandle {
                    id: handle_value(handle),
                }
            };
            StatusCode::Ok
        })
    })
}

/// Ask a state to follow a playback on the update its clip ends, starting
/// `early_fade` seconds sooner. A follow-on belongs to its predecessor's owner.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_animator3d_then_state(
    entity: FfiEntity,
    predecessor: FfiPlaybackHandle,
    channel: u32,
    state: u16,
    fade: f32,
    curve: FfiEase,
    early_fade: f32,
    sync: u8,
    out: *mut FfiPlaybackHandle,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return invalid_argument("null output pointer");
        }
        if !is_valid_seconds(fade) || !is_valid_seconds(early_fade) {
            return invalid_argument("fade times must be finite and not negative");
        }
        let Ok(curve) = ease_from_wire(curve.into()) else {
            return invalid_argument("unknown blend curve");
        };
        let Some(sync) = AnimationSync::from_raw(sync) else {
            return invalid_argument("unknown sync mode");
        };
        let predecessor = handle_from_raw(predecessor.id);
        let target = StateTarget { channel, state };
        let options = FollowOnOptions {
            fade,
            curve,
            early_fade,
            sync,
        };

        if is_deferred() {
            return with_animator!(entity, |animator| {
                let handle = engine::animator_issue_playback(animator);
                // SAFETY: `out` was checked non-null and C# passes it as one writable handle.
                unsafe {
                    *out = FfiPlaybackHandle {
                        id: handle_value(handle),
                    }
                };
                push_domain_command(AnimationCommand::ThenState {
                    entity: Entity::from(entity),
                    handle,
                    predecessor,
                    target,
                    options,
                });
                StatusCode::Ok
            });
        }

        with_animator_mut!(entity, |animator| {
            let handle = engine::animator_then_state(animator, predecessor, target, options);
            // SAFETY: `out` was checked non-null and C# passes it as one writable handle.
            unsafe {
                *out = FfiPlaybackHandle {
                    id: handle_value(handle),
                }
            };
            StatusCode::Ok
        })
    })
}

/// Move the shown state's clips to `normalized` of their duration, when the
/// channel next evaluates. A seek naming a state not shown by then does nothing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_seek_state(
    entity: FfiEntity,
    channel: u32,
    state: u16,
    normalized: f32,
    events: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !normalized.is_finite() {
            return invalid_argument("seek time must be finite");
        }
        let Some(events) = AnimationSeekEvents::from_raw(events) else {
            return invalid_argument("unknown seek event mode");
        };
        let target = StateTarget { channel, state };

        if is_deferred() {
            push_domain_command(AnimationCommand::SeekState {
                entity: Entity::from(entity),
                target,
                normalized,
                events,
            });
            return StatusCode::Ok;
        }

        with_animator_mut!(entity, |animator| {
            engine::animator_seek_state(animator, target, normalized, events);
            StatusCode::Ok
        })
    })
}

#[cfg(test)]
#[path = "tests/state_playback.rs"]
mod tests;
