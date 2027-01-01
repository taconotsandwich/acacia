//! C ABI exports for `Animator2D` montage playback, slot queries, and section
//! jumps.

use std::sync::Arc;

use acacia_animation_core::MontageSectionError;
use acacia_animation_core::engine::slot_replacement_from_raw;
use acacia_animation2d::montage::{Montage2D, MontagePlayOptions2D};
use acacia_animation2d::{Animator2D, engine};
use acacia_core::__private::playback::{handle_from_raw, handle_value};
use acacia_core::playback::PlaybackHandle;
use acacia_core::{AssetId, Entity};
use acacia_ffi_abi::{ArgError, Out, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component_or_report, read_world, write_world};
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, StatusCode, report};
use acacia_scripting_ffi::domain_commands::push_domain_command;

use crate::animator2d_access::MISSING_ANIMATOR2D;
use crate::commands::Animation2dCommand;
use crate::ffi_helpers::invalid_argument;

fn resolve_montage_2d_asset(ffi_handle: u64) -> Option<(Arc<Montage2D>, AssetId)> {
    let untyped = acacia_scripting_core::assets::asset_handles().get(&ffi_handle)?;
    let typed: acacia_loader::Handle<Montage2D> = untyped.value().handle().typed()?;
    let id = typed.id();
    let arc = typed.get()?;
    Some((arc, id))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_play_montage(
    entity: FfiEntity,
    montage_handle: u64,
    speed: f32,
    owner: u64,
    replacement: u8,
    on_owner_exit: u8,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let Some(replacement) = slot_replacement_from_raw(replacement) else {
            return invalid_argument("unknown slot replacement policy");
        };
        let Some(on_owner_exit) = acacia_core::engine::playback_stop_from_raw(on_owner_exit) else {
            return invalid_argument("unknown playback stop mode");
        };
        let owner = acacia_core::engine::playback_owner_from_raw(owner);
        let options = match engine::check_play_montage_2d(speed, owner, replacement, on_owner_exit) {
            Ok(options) => options,
            Err(error) => return invalid_argument(&error.to_string()),
        };
        let Some((montage, montage_id)) = resolve_montage_2d_asset(montage_handle) else {
            return invalid_argument("montage asset not loaded or invalid handle");
        };
        play_montage_2d(entity, montage, montage_id, options, out)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_play_montage_authored(
    entity: FfiEntity,
    montage_handle: u64,
    speed: f32,
    owner: u64,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let Some((montage, montage_id)) = resolve_montage_2d_asset(montage_handle) else {
            return invalid_argument("montage asset not loaded or invalid handle");
        };
        let owner = acacia_core::engine::playback_owner_from_raw(owner);
        let options = match engine::check_play_montage_2d_authored(&montage, speed, owner) {
            Ok(options) => options,
            Err(error) => return invalid_argument(&error.to_string()),
        };
        play_montage_2d(entity, montage, montage_id, options, out)
    })
}

fn play_montage_2d(
    entity: FfiEntity,
    montage: Arc<Montage2D>,
    montage_id: AssetId,
    options: MontagePlayOptions2D,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    let e = Entity::from(entity);
    if is_deferred() {
        return read_component_or_report::<Animator2D, _>(e, MISSING_ANIMATOR2D, |animator| {
            let handle = engine::animator_2d_issue_playback(animator);
            out.write(FfiPlaybackHandle {
                id: handle_value(handle),
            });
            push_domain_command(Animation2dCommand::PlayMontage2D {
                entity: e,
                handle,
                montage: Arc::clone(&montage),
                montage_id,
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
        let handle = engine::animator_2d_play_montage(&mut animator, &montage, montage_id, options);
        out.write(FfiPlaybackHandle {
            id: handle_value(handle),
        });
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
/// `slot_ptr` points to `slot_len` readable bytes, or `slot_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_is_montage_active(
    entity: FfiEntity,
    slot_ptr: *const u8,
    slot_len: i32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller passes `slot_ptr` as `slot_len` readable UTF-8 bytes.
        let slot = match unsafe { utf8(slot_ptr, slot_len) } {
            Ok(slot) => slot,
            Err(err) => return report("slot_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_or_report::<Animator2D, _>(Entity::from(entity), MISSING_ANIMATOR2D, |animator| {
            out.write(u8::from(engine::animator_2d_is_montage_active(animator, slot)));
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// # Safety
/// `section_ptr` points to `section_len` readable bytes, or `section_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_montage_jump(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
    section_ptr: *const u8,
    section_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller passes `section_ptr` as `section_len` readable UTF-8 bytes.
        let section = match unsafe { utf8(section_ptr, section_len) } {
            Ok(section) => section,
            Err(err) => return report("section_ptr", err),
        };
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
                push_domain_command(Animation2dCommand::MontageJump2D {
                    entity: e,
                    handle: handle_from_raw(handle.id),
                    section: section.to_owned(),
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
            match jump_to_section_2d(world, e, handle_from_raw(handle.id), section) {
                Some(Ok(())) => StatusCode::Ok,
                Some(Err(MontageSectionError::NotActive)) => {
                    invalid_argument("playback is not the active montage of any slot")
                }
                Some(Err(MontageSectionError::UnknownSection)) => invalid_argument("montage has no such section"),
                None => {
                    set_last_error(MISSING_ANIMATOR2D);
                    StatusCode::ComponentNotFound
                }
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

pub(crate) fn jump_to_section_2d(
    world: &mut acacia_ecs::World,
    entity: Entity,
    handle: PlaybackHandle,
    section: &str,
) -> Option<Result<(), MontageSectionError>> {
    let montage_id = {
        let animator = world.get_component::<Animator2D>(entity)?;
        engine::animator_2d_active_montage_id(&animator, handle)
    };
    let montage = montage_id.and_then(|id| {
        world
            .get_resource::<acacia_loader::AssetServer>()?
            .get_handle::<Montage2D>(id)?
            .get()
    });
    let mut animator = world.get_component_mut::<Animator2D>(entity)?;
    Some(match montage {
        Some(montage) => engine::animator_2d_jump_to_montage_section(&mut animator, handle, &montage, section),
        None => Err(MontageSectionError::NotActive),
    })
}
