//! C ABI exports for `Animator2D` multi-track playback, follow-on chaining,
//! directed crossfade mix table, track tuning, and owned playback lifecycle.

use acacia_animation_core::AnimationFade;
use acacia_animation2d::tracks::{TrackPlayOptions, TrackPlayOptions2D};
use acacia_animation2d::{Animator2D, engine};
use acacia_core::__private::playback::{handle_from_raw, handle_value};
use acacia_core::playback::{PlaybackHandle, PlaybackStop};
use acacia_core::{AssetId, AssetRef, Entity};
use acacia_curve::engine::ease_from_wire;
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, IdIn, Out};
use acacia_loader::AssetServer;
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    dispatch_component_command, no_world_status, query_owned_playback, read_world, write_world,
};
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, FfiPlaybackStatus, StatusCode, report};
use acacia_scripting_ffi::domain_commands::push_domain_command;
use acacia_scripting_ffi::ffi::curve::FfiEase;

use crate::animator2d::{ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D};
use crate::commands::Animation2dCommand;
use crate::ffi_helpers::{invalid_argument, parse_asset_id, parse_bool_byte};

fn parse_playback_stop(raw: u8) -> Result<PlaybackStop, StatusCode> {
    match raw {
        0 => Ok(PlaybackStop::BlendOut),
        1 => Ok(PlaybackStop::Immediate),
        _ => Err(invalid_argument("unknown PlaybackStop")),
    }
}

fn parse_fade(fade_seconds: f32, curve: FfiEase) -> Result<AnimationFade, StatusCode> {
    let Ok(curve) = ease_from_wire(curve.into()) else {
        return Err(invalid_argument("unknown blend curve"));
    };
    engine::check_animator_2d_fade(AnimationFade {
        seconds: fade_seconds,
        curve,
    })
    .map_err(|err| invalid_argument(&err.to_string()))
}

#[allow(clippy::too_many_arguments)]
fn parse_track_options(
    looped: u8,
    mix_blend: u8,
    alpha: f32,
    speed: f32,
    fade_seconds: f32,
    curve: FfiEase,
    hold_previous: u8,
    shortest_rotation: u8,
    event_threshold: f32,
    attachment_threshold: f32,
    draw_order_threshold: f32,
    owner: u64,
) -> Result<TrackPlayOptions2D, StatusCode> {
    let looped = parse_bool_byte(looped, "looped")?;
    let hold_previous = parse_bool_byte(hold_previous, "hold_previous")?;
    let shortest_rotation = parse_bool_byte(shortest_rotation, "shortest_rotation")?;
    let Some(mix_blend) = engine::track_mix_blend_from_raw(mix_blend) else {
        return Err(invalid_argument("unknown TrackMixBlend"));
    };
    let fade = parse_fade(fade_seconds, curve)?;
    let options = TrackPlayOptions {
        looped,
        fade,
        mix_blend,
        alpha,
        speed,
        hold_previous,
        shortest_rotation,
        event_threshold,
        attachment_threshold,
        draw_order_threshold,
        owner: acacia_core::engine::playback_owner_from_raw(owner),
    };
    engine::check_track_play_options(options).map_err(|err| invalid_argument(&err.to_string()))
}

fn issue_animator2d_playback(world: &World, entity: Entity) -> Result<PlaybackHandle, StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    let Some(animator) = world.get_component::<Animator2D>(entity) else {
        set_last_error(MISSING_ANIMATOR2D);
        return Err(StatusCode::ComponentNotFound);
    };
    Ok(engine::animator_2d_issue_playback(&animator))
}

pub(crate) fn write_play_track_2d(
    world: &mut World,
    entity: Entity,
    handle: PlaybackHandle,
    track: usize,
    clip_id: AssetId,
    options: TrackPlayOptions2D,
) {
    let clip = engine::clip_2d_handle(world.get_resource::<AssetServer>().as_deref(), clip_id);
    if let Some(mut animator) = world.get_component_mut::<Animator2D>(entity) {
        engine::animator_2d_play_track_owned_as(&mut animator, handle, track, clip, options);
    }
}

pub(crate) fn write_then_track_2d(
    world: &mut World,
    entity: Entity,
    handle: PlaybackHandle,
    predecessor: PlaybackHandle,
    clip_id: AssetId,
    options: TrackPlayOptions2D,
    delay: f32,
) -> Result<(), StatusCode> {
    let clip = engine::clip_2d_handle(world.get_resource::<AssetServer>().as_deref(), clip_id);
    if let Some(mut animator) = world.get_component_mut::<Animator2D>(entity) {
        engine::animator_2d_then_track_owned_as(&mut animator, handle, predecessor, clip, options, delay)
            .map_err(|err| invalid_argument(&err.to_string()))?;
    }
    Ok(())
}

pub(crate) fn write_then_empty_track_2d(
    world: &mut World,
    entity: Entity,
    handle: PlaybackHandle,
    predecessor: PlaybackHandle,
    fade: AnimationFade,
    delay: f32,
) -> Result<(), StatusCode> {
    if let Some(mut animator) = world.get_component_mut::<Animator2D>(entity) {
        engine::animator_2d_then_empty_track_as(&mut animator, handle, predecessor, fade, delay)
            .map_err(|err| invalid_argument(&err.to_string()))?;
    }
    Ok(())
}

fn dispatch_play_track(
    entity: FfiEntity,
    track: u32,
    asset_id_ptr: IdIn<'_>,
    options: TrackPlayOptions2D,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let track = track as usize;
    if let Err(err) = engine::check_animator_2d_track(track) {
        return invalid_argument(&err.to_string());
    }
    let clip_id = match parse_asset_id("asset_id_ptr", asset_id_ptr) {
        Ok(id) => id,
        Err(status) => return status,
    };
    if clip_id == AssetId::NIL {
        return invalid_argument("clip AssetId must not be nil");
    }
    let entity = Entity::from(entity);
    if is_deferred() {
        return read_world(|world| {
            let handle = match issue_animator2d_playback(world, entity) {
                Ok(handle) => handle,
                Err(status) => return status,
            };
            out.write(FfiPlaybackHandle {
                id: handle_value(handle),
            });
            push_domain_command(Animation2dCommand::PlayTrack2D {
                entity,
                handle,
                track,
                clip: clip_id,
                options,
            });
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status);
    }
    write_world(|world| {
        let handle = match issue_animator2d_playback(world, entity) {
            Ok(handle) => handle,
            Err(status) => return status,
        };
        write_play_track_2d(world, entity, handle, track, clip_id, options);
        out.write(FfiPlaybackHandle {
            id: handle_value(handle),
        });
        StatusCode::Ok
    })
    .unwrap_or_else(no_world_status)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_animator2d_play_track(
    entity: FfiEntity,
    track: u32,
    asset_id_ptr: IdIn<'_>,
    looped: u8,
    mix_blend: u8,
    speed: f32,
    fade_seconds: f32,
    curve: FfiEase,
    owner: u64,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let options = match parse_track_options(
            looped,
            mix_blend,
            1.0,
            speed,
            fade_seconds,
            curve,
            0,
            1,
            0.0,
            0.0,
            0.0,
            owner,
        ) {
            Ok(o) => o,
            Err(status) => return status,
        };
        dispatch_play_track(entity, track, asset_id_ptr, options, out)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_animator2d_play_track_options(
    entity: FfiEntity,
    track: u32,
    asset_id_ptr: IdIn<'_>,
    looped: u8,
    mix_blend: u8,
    alpha: f32,
    speed: f32,
    fade_seconds: f32,
    curve: FfiEase,
    hold_previous: u8,
    shortest_rotation: u8,
    event_threshold: f32,
    attachment_threshold: f32,
    draw_order_threshold: f32,
    owner: u64,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let options = match parse_track_options(
            looped,
            mix_blend,
            alpha,
            speed,
            fade_seconds,
            curve,
            hold_previous,
            shortest_rotation,
            event_threshold,
            attachment_threshold,
            draw_order_threshold,
            owner,
        ) {
            Ok(o) => o,
            Err(status) => return status,
        };
        dispatch_play_track(entity, track, asset_id_ptr, options, out)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_animator2d_then_track(
    entity: FfiEntity,
    predecessor: FfiPlaybackHandle,
    asset_id_ptr: IdIn<'_>,
    looped: u8,
    mix_blend: u8,
    alpha: f32,
    speed: f32,
    fade_seconds: f32,
    curve: FfiEase,
    hold_previous: u8,
    shortest_rotation: u8,
    event_threshold: f32,
    attachment_threshold: f32,
    draw_order_threshold: f32,
    owner: u64,
    delay: f32,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let clip_id = match parse_asset_id("asset_id_ptr", asset_id_ptr) {
            Ok(id) => id,
            Err(status) => return status,
        };
        if clip_id == AssetId::NIL {
            return invalid_argument("clip AssetId must not be nil");
        }
        if !delay.is_finite() || delay < 0.0 {
            return invalid_argument("delay must be finite and not negative");
        }
        let options = match parse_track_options(
            looped,
            mix_blend,
            alpha,
            speed,
            fade_seconds,
            curve,
            hold_previous,
            shortest_rotation,
            event_threshold,
            attachment_threshold,
            draw_order_threshold,
            owner,
        ) {
            Ok(o) => o,
            Err(status) => return status,
        };
        let predecessor = handle_from_raw(predecessor.id);
        let entity = Entity::from(entity);
        if is_deferred() {
            return read_world(|world| {
                let handle = match issue_animator2d_playback(world, entity) {
                    Ok(h) => h,
                    Err(status) => return status,
                };
                out.write(FfiPlaybackHandle {
                    id: handle_value(handle),
                });
                push_domain_command(Animation2dCommand::ThenTrack2D {
                    entity,
                    handle,
                    predecessor,
                    clip: clip_id,
                    options,
                    delay,
                });
                StatusCode::Ok
            })
            .unwrap_or_else(no_world_status);
        }
        write_world(|world| {
            let handle = match issue_animator2d_playback(world, entity) {
                Ok(h) => h,
                Err(status) => return status,
            };
            if let Err(status) = write_then_track_2d(world, entity, handle, predecessor, clip_id, options, delay) {
                return status;
            }
            out.write(FfiPlaybackHandle {
                id: handle_value(handle),
            });
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_then_empty_track(
    entity: FfiEntity,
    predecessor: FfiPlaybackHandle,
    fade_seconds: f32,
    curve: FfiEase,
    delay: f32,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let fade = match parse_fade(fade_seconds, curve) {
            Ok(f) => f,
            Err(status) => return status,
        };
        if !delay.is_finite() || delay < 0.0 {
            return invalid_argument("delay must be finite and not negative");
        }
        let predecessor = handle_from_raw(predecessor.id);
        let entity = Entity::from(entity);
        if is_deferred() {
            return read_world(|world| {
                let handle = match issue_animator2d_playback(world, entity) {
                    Ok(h) => h,
                    Err(status) => return status,
                };
                out.write(FfiPlaybackHandle {
                    id: handle_value(handle),
                });
                push_domain_command(Animation2dCommand::ThenEmptyTrack2D {
                    entity,
                    handle,
                    predecessor,
                    fade,
                    delay,
                });
                StatusCode::Ok
            })
            .unwrap_or_else(no_world_status);
        }
        write_world(|world| {
            let handle = match issue_animator2d_playback(world, entity) {
                Ok(h) => h,
                Err(status) => return status,
            };
            if let Err(status) = write_then_empty_track_2d(world, entity, handle, predecessor, fade, delay) {
                return status;
            }
            out.write(FfiPlaybackHandle {
                id: handle_value(handle),
            });
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_mix(
    entity: FfiEntity,
    from_id_ptr: IdIn<'_>,
    to_id_ptr: IdIn<'_>,
    fade_seconds: f32,
    curve: FfiEase,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let from_id = match parse_asset_id("from_id_ptr", from_id_ptr) {
            Ok(id) => id,
            Err(status) => return status,
        };
        let to_id = match parse_asset_id("to_id_ptr", to_id_ptr) {
            Ok(id) => id,
            Err(status) => return status,
        };
        if from_id == AssetId::NIL || to_id == AssetId::NIL {
            return invalid_argument("clip AssetId must not be nil");
        }
        let fade = match parse_fade(fade_seconds, curve) {
            Ok(f) => f,
            Err(status) => return status,
        };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>((AssetRef::new(from_id), AssetRef::new(to_id), fade)),
            |animator, (from, to, fade)| engine::apply_animator_2d_mix(animator, from, to, fade),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_empty_track(
    entity: FfiEntity,
    track: u32,
    fade_seconds: f32,
    curve: FfiEase,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let track = track as usize;
        if let Err(err) = engine::check_animator_2d_track(track) {
            return invalid_argument(&err.to_string());
        }
        let fade = match parse_fade(fade_seconds, curve) {
            Ok(fade) => fade,
            Err(status) => return status,
        };
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(Animation2dCommand::SetEmptyTrack2D { entity, track, fade });
            },
            |animator: &mut Animator2D| {
                let _ = engine::animator_2d_set_empty_track(animator, track, fade);
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_track(entity: FfiEntity, track: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let track = track as usize;
        if let Err(err) = engine::check_animator_2d_track(track) {
            return invalid_argument(&err.to_string());
        }
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(Animation2dCommand::ClearTrack2D { entity, track });
            },
            |animator: &mut Animator2D| animator.clear_track(track),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_tracks(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(Animation2dCommand::ClearTracks2D { entity });
            },
            |animator: &mut Animator2D| animator.clear_tracks(),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_track_playback(
    entity: FfiEntity,
    track: u32,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                let handle = animator.get_track_playback(track as usize);
                out.write(FfiPlaybackHandle {
                    id: handle_value(handle),
                });
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_track_alpha(
    entity: FfiEntity,
    track: u32,
    out_has: Out<'_, u8>,
    out_alpha: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() {
            return report("out_has", ArgError::Null { len: None });
        }
        if out_alpha.is_null() {
            return report("out_alpha", ArgError::Null { len: None });
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                match animator.get_track_alpha(track as usize) {
                    Some(v) => {
                        out_has.write(1);
                        out_alpha.write(v);
                    }
                    None => {
                        out_has.write(0);
                        out_alpha.write(0.0);
                    }
                }
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_track_alpha(entity: FfiEntity, track: u32, alpha: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let track = track as usize;
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |animator| {
                engine::check_animator_2d_track(track)?;
                let alpha = engine::check_animator_2d_unit_weight(alpha)?;
                if animator.get_track_alpha(track).is_none() {
                    return Err(acacia_animation2d::Animator2DError::TrackNotActive);
                }
                Ok::<_, acacia_animation2d::Animator2DError>((track, alpha))
            },
            |animator, (track, alpha)| engine::apply_animator_2d_track_alpha(animator, track, alpha),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_track_speed(
    entity: FfiEntity,
    track: u32,
    out_has: Out<'_, u8>,
    out_speed: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() {
            return report("out_has", ArgError::Null { len: None });
        }
        if out_speed.is_null() {
            return report("out_speed", ArgError::Null { len: None });
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                match animator.get_track_speed(track as usize) {
                    Some(v) => {
                        out_has.write(1);
                        out_speed.write(v);
                    }
                    None => {
                        out_has.write(0);
                        out_speed.write(0.0);
                    }
                }
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_track_speed(entity: FfiEntity, track: u32, speed: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let track = track as usize;
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |animator| {
                engine::check_animator_2d_track(track)?;
                let speed = engine::check_animator_2d_speed_err(speed)?;
                if animator.get_track_speed(track).is_none() {
                    return Err(acacia_animation2d::Animator2DError::TrackNotActive);
                }
                Ok::<_, acacia_animation2d::Animator2DError>((track, speed))
            },
            |animator, (track, speed)| engine::apply_animator_2d_track_speed(animator, track, speed),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_track_time(
    entity: FfiEntity,
    track: u32,
    out_has: Out<'_, u8>,
    out_seconds: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has.is_null() {
            return report("out_has", ArgError::Null { len: None });
        }
        if out_seconds.is_null() {
            return report("out_seconds", ArgError::Null { len: None });
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                match animator.get_track_time(track as usize) {
                    Some(v) => {
                        out_has.write(1);
                        out_seconds.write(v);
                    }
                    None => {
                        out_has.write(0);
                        out_seconds.write(0.0);
                    }
                }
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_seek_track(entity: FfiEntity, track: u32, seconds: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let track = track as usize;
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |animator| {
                engine::check_animator_2d_track(track)?;
                if !seconds.is_finite() {
                    return Err(acacia_animation2d::Animator2DError::InvalidParameter);
                }
                if animator.get_track_time(track).is_none() {
                    return Err(acacia_animation2d::Animator2DError::TrackNotActive);
                }
                Ok::<_, acacia_animation2d::Animator2DError>((track, seconds))
            },
            |animator, (track, seconds)| engine::apply_animator_2d_seek_track(animator, track, seconds),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_stop_playback(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
    stop: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let stop = match parse_playback_stop(stop) {
            Ok(s) => s,
            Err(status) => return status,
        };
        let handle = handle_from_raw(handle.id);
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(Animation2dCommand::StopPlayback2D { entity, handle, stop });
            },
            |animator: &mut Animator2D| animator.stop_playback(handle, stop),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_query_playback(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
    out: Out<'_, FfiPlaybackStatus>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| query_owned_playback::<Animator2D>(entity, handle, out, Animator2D::query_playback))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_release_playback(entity: FfiEntity, handle: FfiPlaybackHandle) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let handle = handle_from_raw(handle.id);
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(Animation2dCommand::ReleasePlayback2D { entity, handle });
            },
            |animator: &mut Animator2D| animator.release_playback(handle),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_release_playback_owner(entity: FfiEntity, owner: u64, stop: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let stop = match parse_playback_stop(stop) {
            Ok(s) => s,
            Err(status) => return status,
        };
        let owner = acacia_core::engine::playback_owner_from_raw(owner);
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(Animation2dCommand::ReleaseOwner2D { entity, owner, stop });
            },
            |animator: &mut Animator2D| animator.release_owner(owner, stop),
        )
    })
}
