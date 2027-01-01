use std::sync::Arc;

use acacia_animation_core::MontageSectionError;
use acacia_animation_core::engine::slot_replacement_from_raw;
use acacia_animation3d::engine;
use acacia_animation3d::montage::{Montage3D, MontagePlayOptions};
use acacia_core::__private::playback::{handle_from_raw, handle_value};
use acacia_core::playback::PlaybackHandle;
use acacia_ffi_abi::{ArgError, Out, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, StatusCode, report};

fn resolve_montage_asset(ffi_handle: u64) -> Option<(Arc<Montage3D>, acacia_core::AssetId)> {
    let untyped = acacia_scripting_core::assets::asset_handles().get(&ffi_handle)?;
    let typed: acacia_loader::Handle<Montage3D> = untyped.value().handle().typed()?;
    let id = typed.id();
    let arc = typed.get()?;
    Some((arc, id))
}

fn invalid_argument(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

// ===========================================================================
// Montage control
// ===========================================================================

/// Play a montage on the entity's Animator3D.
///
/// `montage_handle` is the asset handle (u64) for the Montage asset. The
/// handle written to `out` is valid at once, for a deferred call too. A refused
/// request still gets a handle, whose result reads `Rejected`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_play_montage(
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
        let options = match engine::check_play_montage(speed, owner, replacement, on_owner_exit) {
            Ok(options) => options,
            Err(error) => return invalid_argument(&error.to_string()),
        };

        // Look up the montage asset via the FFI handle table.
        let Some((montage, montage_id)) = resolve_montage_asset(montage_handle) else {
            return invalid_argument("montage asset not loaded or invalid handle");
        };
        play_montage(entity, montage, montage_id, options, out)
    })
}

/// Play a montage on the entity's Animator3D under the interruption policy
/// authored on it. Everything else matches `acacia_animator3d_play_montage`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_play_montage_authored(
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
        let Some((montage, montage_id)) = resolve_montage_asset(montage_handle) else {
            return invalid_argument("montage asset not loaded or invalid handle");
        };
        let owner = acacia_core::engine::playback_owner_from_raw(owner);
        let options = match engine::check_play_montage_authored(&montage, speed, owner) {
            Ok(options) => options,
            Err(error) => return invalid_argument(&error.to_string()),
        };
        play_montage(entity, montage, montage_id, options, out)
    })
}

fn play_montage(
    entity: FfiEntity,
    montage: Arc<Montage3D>,
    montage_id: acacia_core::AssetId,
    options: MontagePlayOptions,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        return with_animator!(entity, |animator| {
            let handle = engine::animator_issue_playback(animator);
            out.write(FfiPlaybackHandle {
                id: handle_value(handle),
            });
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::AnimationCommand::PlayMontage {
                    entity: acacia_core::Entity::from(entity),
                    handle,
                    montage: Arc::clone(&montage),
                    montage_id,
                    options,
                },
            );
            StatusCode::Ok
        });
    }

    with_animator_mut!(entity, |animator| {
        let handle = engine::animator_play_montage(&mut animator, &montage, montage_id, options);
        out.write(FfiPlaybackHandle {
            id: handle_value(handle),
        });
        StatusCode::Ok
    })
}

/// Check if a montage holds the given slot. A playback that has ended and is
/// only fading does not.
///
/// # Safety
///
/// `slot_ptr` points to `slot_len` readable bytes, or `slot_len` is 0. Writes
/// 0 or 1 to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_is_montage_active(
    entity: FfiEntity,
    slot_ptr: *const u8,
    slot_len: i32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `slot_ptr` as `slot_len` readable UTF-8 bytes.
        let slot = match unsafe { utf8(slot_ptr, slot_len) } {
            Ok(slot) => slot,
            Err(err) => return report("slot_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        with_animator!(entity, |animator| {
            out.write(engine::animator_is_montage_active(animator, slot) as u8);
            StatusCode::Ok
        })
    })
}

/// Jump to a named section within an active montage. The playback stays active
/// and completes when the section chain it now follows ends.
///
/// # Safety
///
/// `section_ptr` points to `section_len` readable bytes, or `section_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_montage_jump(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
    section_ptr: *const u8,
    section_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `section_ptr` as `section_len` readable UTF-8 bytes.
        let section = match unsafe { utf8(section_ptr, section_len) } {
            Ok(section) => section,
            Err(err) => return report("section_ptr", err),
        };

        // jump_to_montage_section needs the Montage asset to look up section indices.
        // For deferred, just queue it.
        if acacia_scripting_core::script_commands::is_deferred() {
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::AnimationCommand::MontageJumpToSection {
                    entity: acacia_core::Entity::from(entity),
                    handle: handle_from_raw(handle.id),
                    section: section.to_string(),
                },
            );
            return StatusCode::Ok;
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match jump_to_section(world, e, handle_from_raw(handle.id), section) {
                Some(Ok(())) => StatusCode::Ok,
                Some(Err(MontageSectionError::NotActive)) => {
                    invalid_argument("playback is not the active montage of any slot")
                }
                Some(Err(MontageSectionError::UnknownSection)) => invalid_argument("montage has no such section"),
                None => {
                    set_last_error("entity has no Animator3D");
                    StatusCode::ComponentNotFound
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Jump `handle` to `section`, or `None` when the entity has no Animator3D. A
/// playback whose asset is gone holds no sections to jump to.
pub(crate) fn jump_to_section(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    handle: PlaybackHandle,
    section: &str,
) -> Option<Result<(), MontageSectionError>> {
    type Animator = acacia_animation3d::components::Animator3D;
    let montage_id = {
        let animator = world.get_component::<Animator>(entity)?;
        engine::animator_active_montage_id(&animator, handle)
    };
    let montage = montage_id.and_then(|id| {
        world
            .get_resource::<acacia_loader::AssetServer>()?
            .get_handle::<Montage3D>(id)?
            .get()
    });
    let mut animator = world.get_component_mut::<Animator>(entity)?;
    Some(match montage {
        Some(montage) => engine::animator_jump_to_montage_section(&mut animator, handle, &montage, section),
        None => Err(MontageSectionError::NotActive),
    })
}
