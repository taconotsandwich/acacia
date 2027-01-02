//! C ABI exports for `Animator2D` graph binding, typed parameters, owned
//! parameter overrides, and state playback channels.

use acacia_animation_core::engine::{
    animation_parameter_kind_raw, animation_restart_from_raw, animation_seek_events_from_raw, animation_sync_from_raw,
    check_fade_seconds, check_play_state, check_seek_state, parameter_layout_kind_of,
};
use acacia_animation_core::{AnimationFade, AnimationParameterName, FollowOnOptions, StateTarget};
use acacia_animation_ffi::parameter_access::ParameterValue;
use acacia_animation_ffi::refusal::refuse;
use acacia_animation2d::graph::AnimationGraph2D;
use acacia_animation2d::{Animator2D, engine};
use acacia_core::__private::playback::{handle_from_raw, handle_value};
use acacia_core::playback::PlaybackOwner;
use acacia_core::{AssetId, Entity};
use acacia_curve::engine::ease_from_wire;
use acacia_ffi_abi::{ArgError, IdIn, IdOut, Out, required, utf8};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component_or_report, read_world, write_world};
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, StatusCode, report};
use acacia_scripting_ffi::domain_commands::push_domain_command;
use acacia_scripting_ffi::ffi::curve::FfiEase;
use acacia_value::Value;

use crate::animator2d_access::{
    MISSING_ANIMATOR2D, read_animator, read_parameter, show_animator_change, write_parameter,
};
use crate::commands::Animation2dCommand;
use crate::ffi_helpers::{invalid_argument, parse_bool_byte};

pub(crate) fn write_graph_2d(world: &mut acacia_ecs::World, entity: Entity, id: AssetId) {
    let handle = match world.get_resource::<AssetServer>() {
        Some(server) => server.load::<AnimationGraph2D>(id),
        None => acacia_loader::Handle::<AnimationGraph2D>::new(id),
    };
    if let Some(mut animator) = world.get_component_mut::<Animator2D>(entity) {
        engine::animator_2d_set_graph_handle(&mut animator, handle);
        engine::animator_2d_reset_graph_state(&mut animator);
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_graph(entity: FfiEntity, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let id = match required(asset_id_ptr) {
            Ok(bytes) => AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes)),
            Err(err) => return report("asset_id_ptr", err),
        };
        if id == AssetId::NIL {
            return invalid_argument("animation graph AssetId must not be nil");
        }
        let e = Entity::from(entity);
        if is_deferred() {
            let shown = show_animator_change(e, |animator| {
                engine::animator_2d_set_graph_handle(animator, acacia_loader::Handle::new(id));
                engine::animator_2d_reset_graph_state(animator);
            });
            if let Err(status) = shown {
                return status;
            }
            push_domain_command(Animation2dCommand::SetGraph2D {
                entity: e,
                graph_id: id,
            });
            return StatusCode::Ok;
        }
        write_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<Animator2D>(e).is_none() {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            }
            write_graph_2d(world, e, id);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_graph(entity: FfiEntity, out_asset_id_ptr: IdOut<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }
        read_animator(Entity::from(entity), |animator| {
            out_asset_id_ptr.write(*animator.graph_instance().id().value().as_bytes());
            StatusCode::Ok
        })
    })
}

/// Set the float parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_float(entity: FfiEntity, parameter: u32, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        write_parameter(
            Entity::from(entity),
            |animator| engine::check_animator_2d_set_float(animator, name, value),
            engine::apply_animator_2d_set_float,
            |(name, value)| Some((*name, ParameterValue::Float(*value))),
        )
    })
}

/// Set the bool parameter whose interned name is `parameter`; `value` is 0 or 1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_bool(entity: FfiEntity, parameter: u32, value: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        let b = match parse_bool_byte(value, "value") {
            Ok(b) => b,
            Err(status) => return status,
        };
        write_parameter(
            Entity::from(entity),
            |animator| engine::check_animator_2d_set_bool(animator, name, b),
            engine::apply_animator_2d_set_bool,
            |(name, value)| Some((*name, ParameterValue::Bool(*value))),
        )
    })
}

/// Set the int parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_int(entity: FfiEntity, parameter: u32, value: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        write_parameter(
            Entity::from(entity),
            |animator| engine::check_animator_2d_set_int(animator, name, value),
            engine::apply_animator_2d_set_int,
            |(name, value)| Some((*name, ParameterValue::Int(*value))),
        )
    })
}

/// Fire the trigger parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_trigger(entity: FfiEntity, parameter: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        write_parameter(
            Entity::from(entity),
            |animator| engine::check_animator_2d_set_trigger(animator, name),
            engine::apply_animator_2d_set_trigger,
            |_| None,
        )
    })
}

/// Read how the loaded graph `handle` holds declares the parameter `name`, as
/// the animator's own lookup names kinds. `NotReady` while the graph is not
/// loaded and `InvalidArgument` when it has none of that name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animation_graph2d_parameter_kind(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let graph = acacia_scripting_core::assets::asset_handles()
            .get(&handle)
            .and_then(|untyped| untyped.value().handle().typed::<AnimationGraph2D>())
            .and_then(|graph| graph.get());
        let Some(graph) = graph else {
            set_last_error("animation graph is not loaded");
            return StatusCode::NotReady;
        };
        let Some(kind) = parameter_layout_kind_of(engine::graph_2d_parameter_layout(&graph), name) else {
            set_last_error("unknown parameter");
            return StatusCode::InvalidArgument;
        };
        out.write(animation_parameter_kind_raw(kind));
        StatusCode::Ok
    })
}

/// # Safety
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_parameter_kind(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(animator) = world.get_component::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            if let Some(kind) = parameter_layout_kind_of(engine::animator_2d_parameter_layout(&animator), name) {
                out.write(animation_parameter_kind_raw(kind));
                return StatusCode::Ok;
            }
            let server = world.get_resource::<AssetServer>();
            if server.is_some_and(|server| engine::animator_2d_is_graph_pending(&animator, &server)) {
                return StatusCode::NotReady;
            }
            invalid_argument("unknown parameter")
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Read the float parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_float(entity: FfiEntity, parameter: u32, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_parameter(
            Entity::from(entity),
            name,
            ParameterValue::float,
            engine::animator_2d_float_named,
            "unknown float parameter",
        ) {
            Ok(value) => {
                out.write(value);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Read the bool parameter whose interned name is `parameter`, writing 0 or 1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_bool(entity: FfiEntity, parameter: u32, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_parameter(
            Entity::from(entity),
            name,
            ParameterValue::bool,
            engine::animator_2d_bool_named,
            "unknown bool parameter",
        ) {
            Ok(value) => {
                out.write(u8::from(value));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Read the int parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_int(entity: FfiEntity, parameter: u32, out: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_parameter(
            Entity::from(entity),
            name,
            ParameterValue::int,
            engine::animator_2d_int_named,
            "unknown int parameter",
        ) {
            Ok(value) => {
                out.write(value);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

fn set_owned_2d(entity: FfiEntity, owner: u64, name: &str, value: Value) -> StatusCode {
    let owner = acacia_core::engine::playback_owner_from_raw(owner);
    if owner == PlaybackOwner::NONE {
        return invalid_argument("a parameter override needs an owner");
    }
    let e = Entity::from(entity);
    if is_deferred() {
        let shown = show_animator_change(e, |animator| {
            engine::animator_2d_set_owned_parameter(animator, owner, name, value.clone())
        });
        return match shown {
            Ok(true) => {
                push_domain_command(Animation2dCommand::SetOwnedParameter2D {
                    entity: e,
                    owner,
                    name: name.to_owned(),
                    value,
                });
                StatusCode::Ok
            }
            Ok(false) => invalid_argument("unknown parameter, wrong kind, non-finite value or too many overrides"),
            Err(status) => status,
        };
    }
    write_world(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(mut animator) = world.get_component_mut::<Animator2D>(e) else {
            set_last_error(MISSING_ANIMATOR2D);
            return StatusCode::ComponentNotFound;
        };
        if engine::animator_2d_set_owned_parameter(&mut animator, owner, name, value) {
            StatusCode::Ok
        } else {
            invalid_argument("unknown parameter, wrong kind, non-finite value or too many overrides")
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_set_owned_float(
    entity: FfiEntity,
    owner: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        set_owned_2d(entity, owner, name, Value::from_f32(value))
    })
}

/// # Safety
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_set_owned_bool(
    entity: FfiEntity,
    owner: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        let b = match parse_bool_byte(value, "value") {
            Ok(b) => b,
            Err(status) => return status,
        };
        set_owned_2d(entity, owner, name, Value::Bool(b))
    })
}

/// # Safety
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_set_owned_int(
    entity: FfiEntity,
    owner: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        set_owned_2d(entity, owner, name, Value::Int(i64::from(value)))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_animator2d_play_state(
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

        let e = Entity::from(entity);
        if is_deferred() {
            return read_component_or_report::<Animator2D, _>(e, MISSING_ANIMATOR2D, |animator| {
                let handle = engine::animator_2d_issue_playback(animator);
                out.write(FfiPlaybackHandle {
                    id: handle_value(handle),
                });
                push_domain_command(Animation2dCommand::PlayState2D {
                    entity: e,
                    handle,
                    target,
                    options,
                });
                StatusCode::Ok
            })
            .unwrap_or_else(|status| status);
        }

        write_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(mut animator) = world.get_component_mut::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            let handle = engine::animator_2d_play_state(&mut animator, target, options);
            out.write(FfiPlaybackHandle {
                id: handle_value(handle),
            });
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_animator2d_then_state(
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

        let e = Entity::from(entity);
        if is_deferred() {
            return read_component_or_report::<Animator2D, _>(e, MISSING_ANIMATOR2D, |animator| {
                let handle = engine::animator_2d_issue_playback(animator);
                out.write(FfiPlaybackHandle {
                    id: handle_value(handle),
                });
                push_domain_command(Animation2dCommand::ThenState2D {
                    entity: e,
                    handle,
                    predecessor,
                    target,
                    options,
                });
                StatusCode::Ok
            })
            .unwrap_or_else(|status| status);
        }

        write_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(mut animator) = world.get_component_mut::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            let handle = engine::animator_2d_then_state(&mut animator, predecessor, target, options);
            out.write(FfiPlaybackHandle {
                id: handle_value(handle),
            });
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_seek_state(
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
        let e = Entity::from(entity);
        if is_deferred() {
            return read_world(|world| {
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                if world.get_component::<Animator2D>(e).is_none() {
                    set_last_error(MISSING_ANIMATOR2D);
                    return StatusCode::ComponentNotFound;
                }
                push_domain_command(Animation2dCommand::SeekState2D {
                    entity: e,
                    target,
                    normalized,
                    events,
                });
                StatusCode::Ok
            })
            .unwrap_or_else(|| {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            });
        }
        write_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(mut animator) = world.get_component_mut::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            engine::animator_2d_seek_state(&mut animator, target, normalized, events);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
