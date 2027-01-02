use acacia_animation_core::engine::{
    animation_restart_from_raw, animation_seek_events_from_raw, animation_sync_from_raw, check_fade_seconds,
    check_play_state, check_seek_state,
};
use acacia_animation_core::{AnimationFade, FollowOnOptions, StateTarget};
use acacia_animation_ffi::refusal::refuse;
use acacia_animation3d::engine;
use acacia_core::__private::playback::{handle_from_raw, handle_value};
use acacia_core::Entity;
use acacia_curve::engine::ease_from_wire;
use acacia_ffi_abi::Out;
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

/// Ask a playback channel node to show one of its states. The channel applies the
/// request in its next evaluation; the handle written to `out` is valid at once.
/// A request that cannot apply still gets a handle, whose result reads `Rejected`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_animator3d_play_state(
    entity: FfiEntity,
    channel: u32,
    state: u16,
    fade: f32,
    curve: FfiEase,
    restart: u8,
    sync: u8,
    owner: u64,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return invalid_argument("null output pointer");
        }
        let Ok(curve) = ease_from_wire(curve.into()) else {
            return invalid_argument("unknown blend curve");
        };
        let Some(restart) = animation_restart_from_raw(restart) else {
            return invalid_argument("unknown restart mode");
        };
        let Some(sync) = animation_sync_from_raw(sync) else {
            return invalid_argument("unknown sync mode");
        };
        let target = StateTarget { channel, state };
        let fade = AnimationFade::new(fade, curve);
        let owner = acacia_core::engine::playback_owner_from_raw(owner);
        let options = match check_play_state(fade, restart, sync, owner) {
            Ok(options) => options,
            Err(error) => return refuse(&error),
        };

        if is_deferred() {
            return with_animator!(entity, |animator| {
                let handle = engine::animator_issue_playback(animator);
                out.write(FfiPlaybackHandle {
                    id: handle_value(handle),
                });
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
            let handle = engine::animator_play_state(&mut animator, target, options);
            out.write(FfiPlaybackHandle {
                id: handle_value(handle),
            });
            StatusCode::Ok
        })
    })
}

/// Ask a state to follow a playback on the update its clip ends, starting
/// `early_fade` seconds sooner. A follow-on belongs to its predecessor's owner.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_animator3d_then_state(
    entity: FfiEntity,
    predecessor: FfiPlaybackHandle,
    channel: u32,
    state: u16,
    fade: f32,
    curve: FfiEase,
    early_fade: f32,
    sync: u8,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return invalid_argument("null output pointer");
        }
        if check_fade_seconds(fade).is_err() || check_fade_seconds(early_fade).is_err() {
            return invalid_argument("fade times must be finite and not negative");
        }
        let Ok(curve) = ease_from_wire(curve.into()) else {
            return invalid_argument("unknown blend curve");
        };
        let Some(sync) = animation_sync_from_raw(sync) else {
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
                out.write(FfiPlaybackHandle {
                    id: handle_value(handle),
                });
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
            let handle = engine::animator_then_state(&mut animator, predecessor, target, options);
            out.write(FfiPlaybackHandle {
                id: handle_value(handle),
            });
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
        let normalized = match check_seek_state(normalized) {
            Ok(normalized) => normalized,
            Err(message) => return invalid_argument(message),
        };
        let Some(events) = animation_seek_events_from_raw(events) else {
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
            engine::animator_seek_state(&mut animator, target, normalized, events);
            StatusCode::Ok
        })
    })
}

#[cfg(test)]
#[path = "tests/state_playback.rs"]
mod tests;
