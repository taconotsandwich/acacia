//! C ABI exports for `Animator2D` properties, asset/skin bindings, tag and
//! skeleton entity queries, 2D checkpoints, and 2D ragdoll transitions.

use acacia_animation_core::{AnimationUpdateMode, RagdollPhase, RagdollTransitionError};
use acacia_animation_ffi::checkpoints::issue_domain;
use acacia_animation2d::skeleton::RuntimeSkinTable2D;
use acacia_animation2d::{Animator2D, CHECKPOINT_DOMAIN_2D, RagdollMapping2D, engine};
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, IdIn, Out};
use acacia_loader::AssetServer;
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{no_world_status, read_world, write_world};
use acacia_scripting_core::ffi::clock::{parse_clock_id, write_clock_name};
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_get_value, overlay_record_value, push_world_command,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_scripting_ffi::domain_commands::push_domain_command;

use crate::commands::Animation2dCommand;
use crate::ffi_helpers::{invalid_argument, parse_asset_id, parse_bool_byte, read_utf8_arg};
use crate::runtime_skin2d::{map_runtime_skin_err, resolve_owner};

pub(crate) const ANIMATOR2D_OVERLAY: &str = "acacia.animation2d.animator2d";
pub(crate) const MISSING_ANIMATOR2D: &str = "entity has no Animator2D";

fn parse_update_mode(raw: u8) -> Result<AnimationUpdateMode, StatusCode> {
    match raw {
        0 => Ok(AnimationUpdateMode::Frame),
        1 => Ok(AnimationUpdateMode::Fixed),
        _ => Err(invalid_argument("unknown AnimationUpdateMode")),
    }
}

fn ragdoll_error(refused: RagdollTransitionError) -> StatusCode {
    let status = match refused {
        RagdollTransitionError::MissingAnimator | RagdollTransitionError::MissingMapping => {
            StatusCode::ComponentNotFound
        }
        RagdollTransitionError::UpdateMode | RagdollTransitionError::Duration => StatusCode::InvalidArgument,
    };
    set_last_error(&refused.to_string());
    status
}

pub(crate) fn write_ragdoll_transition_2d(
    world: &mut World,
    entity: Entity,
    simulate: bool,
    seconds: f32,
) -> StatusCode {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return StatusCode::EntityDead;
    }
    let checked = engine::check_ragdoll_2d_transition(
        world.get_component::<Animator2D>(entity).as_deref(),
        world.get_component::<RagdollMapping2D>(entity).as_deref(),
        seconds,
    );
    match checked {
        Ok(seconds) => {
            if let Some(mut mapping) = world.get_component_mut::<RagdollMapping2D>(entity) {
                engine::apply_ragdoll_2d_transition(&mut mapping, simulate, seconds);
            }
            StatusCode::Ok
        }
        Err(refused) => ragdoll_error(refused),
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_skeleton(entity: FfiEntity, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let id = match parse_asset_id("asset_id_ptr", asset_id_ptr) {
            Ok(id) => id,
            Err(status) => return status,
        };
        if id == AssetId::NIL {
            return invalid_argument("skeleton AssetId must not be nil");
        }
        let e = Entity::from(entity);
        if is_deferred() {
            return read_world(|world| {
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                let mut current = match overlay_get_value::<Animator2D>(e, ANIMATOR2D_OVERLAY)
                    .or_else(|| world.get_component::<Animator2D>(e).map(|a| a.clone()))
                {
                    Some(a) => a,
                    None => {
                        set_last_error(MISSING_ANIMATOR2D);
                        return StatusCode::ComponentNotFound;
                    }
                };
                engine::animator_2d_set_skeleton(&mut current, engine::skeleton_handle(None, id));
                overlay_record_value(e, ANIMATOR2D_OVERLAY, current);
                push_world_command(move |world| {
                    if world.is_alive(e) {
                        let handle = engine::skeleton_handle(world.get_resource::<AssetServer>().as_deref(), id);
                        if let Some(mut animator) = world.get_component_mut::<Animator2D>(e) {
                            engine::animator_2d_set_skeleton(&mut animator, handle);
                        }
                    }
                });
                StatusCode::Ok
            })
            .unwrap_or_else(no_world_status);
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
            let handle = engine::skeleton_handle(world.get_resource::<AssetServer>().as_deref(), id);
            if let Some(mut animator) = world.get_component_mut::<Animator2D>(e) {
                engine::animator_2d_set_skeleton(&mut animator, handle);
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_skin(entity: FfiEntity, has_skin: u8, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let has_skin = match parse_bool_byte(has_skin, "has_skin") {
            Ok(v) => v,
            Err(status) => return status,
        };
        let id = if has_skin {
            match parse_asset_id("asset_id_ptr", asset_id_ptr) {
                Ok(id) => id,
                Err(status) => return status,
            }
        } else {
            AssetId::NIL
        };
        let e = Entity::from(entity);
        if is_deferred() {
            return read_world(|world| {
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                let mut current = match overlay_get_value::<Animator2D>(e, ANIMATOR2D_OVERLAY)
                    .or_else(|| world.get_component::<Animator2D>(e).map(|a| a.clone()))
                {
                    Some(a) => a,
                    None => {
                        set_last_error(MISSING_ANIMATOR2D);
                        return StatusCode::ComponentNotFound;
                    }
                };
                engine::animator_2d_set_skin(&mut current, engine::skin_handle(None, id));
                overlay_record_value(e, ANIMATOR2D_OVERLAY, current);
                push_world_command(move |world| {
                    if world.is_alive(e) {
                        let handle = engine::skin_handle(world.get_resource::<AssetServer>().as_deref(), id);
                        if let Some(mut animator) = world.get_component_mut::<Animator2D>(e) {
                            engine::animator_2d_set_skin(&mut animator, handle);
                        }
                    }
                });
                StatusCode::Ok
            })
            .unwrap_or_else(no_world_status);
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
            let handle = engine::skin_handle(world.get_resource::<AssetServer>().as_deref(), id);
            if let Some(mut animator) = world.get_component_mut::<Animator2D>(e) {
                engine::animator_2d_set_skin(&mut animator, handle);
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_runtime_skin(entity: FfiEntity, handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let e = Entity::from(entity);
        let owner = if handle == 0 {
            None
        } else {
            match resolve_owner(handle) {
                Ok(owner) => Some(owner),
                Err(status) => return status,
            }
        };
        if is_deferred() {
            return read_world(|world| {
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                let binding = match owner {
                    Some(ref owner) => {
                        let Some(table) = world.get_resource::<RuntimeSkinTable2D>() else {
                            return map_runtime_skin_err(acacia_animation2d::skeleton::RuntimeSkin2DError::NoSkinStore);
                        };
                        if !owner.belongs_to_table(&table) {
                            return invalid_argument("runtime skin belongs to another world");
                        }
                        match owner.pin_binding() {
                            Ok(pair) => Some(pair),
                            Err(err) => return map_runtime_skin_err(err),
                        }
                    }
                    None => None,
                };
                let mut current = match overlay_get_value::<Animator2D>(e, ANIMATOR2D_OVERLAY)
                    .or_else(|| world.get_component::<Animator2D>(e).map(|a| a.clone()))
                {
                    Some(a) => a,
                    None => {
                        set_last_error(MISSING_ANIMATOR2D);
                        return StatusCode::ComponentNotFound;
                    }
                };
                engine::animator_2d_bind_runtime_skin(&mut current, binding.clone());
                overlay_record_value(e, ANIMATOR2D_OVERLAY, current);
                push_world_command(move |world| {
                    if world.is_alive(e)
                        && let Some(mut animator) = world.get_component_mut::<Animator2D>(e)
                    {
                        engine::animator_2d_bind_runtime_skin(&mut animator, binding);
                    }
                });
                StatusCode::Ok
            })
            .unwrap_or_else(no_world_status);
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
            let binding = match owner {
                Some(ref owner) => {
                    let Some(table) = world.get_resource::<RuntimeSkinTable2D>() else {
                        return map_runtime_skin_err(acacia_animation2d::skeleton::RuntimeSkin2DError::NoSkinStore);
                    };
                    if !owner.belongs_to_table(&table) {
                        return invalid_argument("runtime skin belongs to another world");
                    }
                    match owner.pin_binding() {
                        Ok(pair) => Some(pair),
                        Err(err) => return map_runtime_skin_err(err),
                    }
                }
                None => None,
            };
            if let Some(mut animator) = world.get_component_mut::<Animator2D>(e) {
                engine::animator_2d_bind_runtime_skin(&mut animator, binding);
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_clear_skin(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(()),
            |animator, ()| animator.clear_skin(),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_clip(entity: FfiEntity, has_clip: u8, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let has_clip = match parse_bool_byte(has_clip, "has_clip") {
            Ok(v) => v,
            Err(status) => return status,
        };
        let id = if has_clip {
            match parse_asset_id("asset_id_ptr", asset_id_ptr) {
                Ok(id) => id,
                Err(status) => return status,
            }
        } else {
            AssetId::NIL
        };
        let e = Entity::from(entity);
        if is_deferred() {
            return read_world(|world| {
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                let mut current = match overlay_get_value::<Animator2D>(e, ANIMATOR2D_OVERLAY)
                    .or_else(|| world.get_component::<Animator2D>(e).map(|a| a.clone()))
                {
                    Some(a) => a,
                    None => {
                        set_last_error(MISSING_ANIMATOR2D);
                        return StatusCode::ComponentNotFound;
                    }
                };
                engine::animator_2d_set_clip(&mut current, engine::clip_2d_handle(None, id));
                overlay_record_value(e, ANIMATOR2D_OVERLAY, current);
                push_world_command(move |world| {
                    if world.is_alive(e) {
                        let handle = engine::clip_2d_handle(world.get_resource::<AssetServer>().as_deref(), id);
                        if let Some(mut animator) = world.get_component_mut::<Animator2D>(e) {
                            engine::animator_2d_set_clip(&mut animator, handle);
                        }
                    }
                });
                StatusCode::Ok
            })
            .unwrap_or_else(no_world_status);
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
            let handle = engine::clip_2d_handle(world.get_resource::<AssetServer>().as_deref(), id);
            if let Some(mut animator) = world.get_component_mut::<Animator2D>(e) {
                engine::animator_2d_set_clip(&mut animator, handle);
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_auto_play(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                out.write(u8::from(animator.auto_play()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_auto_play(entity: FfiEntity, auto_play: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let value = match parse_bool_byte(auto_play, "auto_play") {
            Ok(v) => v,
            Err(status) => return status,
        };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(value),
            engine::apply_animator_2d_auto_play,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_speed(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                out.write(animator.speed());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_speed(entity: FfiEntity, speed: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| engine::check_animator_2d_speed(speed),
            engine::apply_animator_2d_speed,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_update_mode(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                out.write(animator.update_mode() as u8);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_update_mode(entity: FfiEntity, mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let mode = match parse_update_mode(mode) {
            Ok(m) => m,
            Err(status) => return status,
        };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(mode),
            engine::apply_animator_2d_update_mode,
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_get_clock(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let animator = match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D)
        {
            Ok(a) => a,
            Err(status) => return status,
        };
        // SAFETY: Caller guarantees `out_ptr` points to `out_cap` writable bytes.
        unsafe { write_clock_name(Some(engine::animator_2d_clock_id(&animator)), out_ptr, out_cap, out_len) }
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_set_clock(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let clock = match unsafe { parse_clock_id(name_ptr, name_len) } {
            Ok(c) => c,
            Err(status) => return status,
        };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(clock),
            engine::apply_animator_2d_clock,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_flip_x(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                out.write(u8::from(animator.flip_x()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_flip_x(entity: FfiEntity, flip_x: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let value = match parse_bool_byte(flip_x, "flip_x") {
            Ok(v) => v,
            Err(status) => return status,
        };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(value),
            engine::apply_animator_2d_flip_x,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_get_flip_y(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                out.write(u8::from(animator.flip_y()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_flip_y(entity: FfiEntity, flip_y: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let value = match parse_bool_byte(flip_y, "flip_y") {
            Ok(v) => v,
            Err(status) => return status,
        };
        write_component::<Animator2D, _, _>(
            Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok::<_, &str>(value),
            engine::apply_animator_2d_flip_y,
        )
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_is_tag_active(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        if name.is_empty() {
            return invalid_argument("tag name must not be empty");
        }
        match read_component::<Animator2D>(Entity::from(entity), ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D) {
            Ok(animator) => {
                out.write(u8::from(engine::animator_2d_is_tag_active_named(&animator, name)));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_capture_checkpoint(entity: FfiEntity, mut out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        out.reborrow().write(0);
        let e = Entity::from(entity);
        read_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<Animator2D>(e).is_none() {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            }
            match issue_domain(world, e, CHECKPOINT_DOMAIN_2D) {
                Ok(id) => {
                    out.write(id);
                    StatusCode::Ok
                }
                Err(status) => status,
            }
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton2d_bone_count(entity: FfiEntity, out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let e = Entity::from(entity);
        read_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(animator) = world.get_component::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            let Some(count) = engine::animator_2d_bone_count(&animator) else {
                set_last_error("Skeleton2D is not loaded");
                return StatusCode::NotReady;
            };
            out.write(u32::from(count));
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton2d_get_bone_index(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        if name.is_empty() {
            return invalid_argument("bone name must not be empty");
        }
        let e = Entity::from(entity);
        read_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(animator) = world.get_component::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            if engine::animator_2d_bone_count(&animator).is_none() {
                set_last_error("Skeleton2D is not loaded");
                return StatusCode::NotReady;
            }
            let idx = engine::animator_2d_bone_index(&animator, name).map_or(-1, i32::from);
            out.write(idx);
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton2d_slot_count(entity: FfiEntity, out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let e = Entity::from(entity);
        read_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(animator) = world.get_component::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            let Some(count) = engine::animator_2d_slot_count(&animator) else {
                set_last_error("Skeleton2D is not loaded");
                return StatusCode::NotReady;
            };
            out.write(u32::from(count));
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton2d_get_slot_index(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        if name.is_empty() {
            return invalid_argument("slot name must not be empty");
        }
        let e = Entity::from(entity);
        read_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(animator) = world.get_component::<Animator2D>(e) else {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            };
            if engine::animator_2d_slot_count(&animator).is_none() {
                set_last_error("Skeleton2D is not loaded");
                return StatusCode::NotReady;
            }
            let idx = engine::animator_2d_slot_index(&animator, name).map_or(-1, i32::from);
            out.write(idx);
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_ragdoll_transition(entity: FfiEntity, simulate: u8, seconds: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !engine::HAS_PHYSICS_2D {
            set_last_error("acacia-physics2d is not enabled in this build");
            return StatusCode::MissingRequiredComponent;
        }
        let simulate = match parse_bool_byte(simulate, "simulate") {
            Ok(v) => v,
            Err(status) => return status,
        };
        let e = Entity::from(entity);
        if is_deferred() {
            return read_world(|world| {
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                let checked = engine::check_ragdoll_2d_transition(
                    world.get_component::<Animator2D>(e).as_deref(),
                    world.get_component::<RagdollMapping2D>(e).as_deref(),
                    seconds,
                );
                match checked {
                    Ok(seconds) => {
                        push_domain_command(Animation2dCommand::TransitionRagdoll2D {
                            entity: e,
                            simulate,
                            seconds,
                        });
                        StatusCode::Ok
                    }
                    Err(refused) => ragdoll_error(refused),
                }
            })
            .unwrap_or_else(no_world_status);
        }
        write_world(|world| write_ragdoll_transition_2d(world, e, simulate, seconds)).unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_ragdoll_state(
    entity: FfiEntity,
    phase: Out<'_, u8>,
    weight: Out<'_, f32>,
    owns_root_motion: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if phase.is_null() {
            return report("phase", ArgError::Null { len: None });
        }
        if weight.is_null() {
            return report("weight", ArgError::Null { len: None });
        }
        if owns_root_motion.is_null() {
            return report("owns_root_motion", ArgError::Null { len: None });
        }
        let e = Entity::from(entity);
        read_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<Animator2D>(e).is_none() {
                set_last_error(MISSING_ANIMATOR2D);
                return StatusCode::ComponentNotFound;
            }
            let Some(state) = engine::ragdoll_2d_state(world.get_component::<RagdollMapping2D>(e).as_deref()) else {
                set_last_error("entity has no RagdollMapping2D");
                return StatusCode::ComponentNotFound;
            };
            phase.write(match state.phase {
                RagdollPhase::Animated => 0,
                RagdollPhase::Entering => 1,
                RagdollPhase::Simulated => 2,
                RagdollPhase::Recovering => 3,
            });
            weight.write(state.weight);
            owns_root_motion.write(u8::from(state.owns_root_motion));
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}
