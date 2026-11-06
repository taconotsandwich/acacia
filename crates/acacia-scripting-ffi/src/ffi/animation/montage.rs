use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, FfiMontageHandle, StatusCode};

use super::str_from_raw;

fn resolve_montage_asset(
    ffi_handle: u64,
) -> Option<(
    std::sync::Arc<acacia_animation3d::montage::Montage>,
    acacia_core::AssetId,
)> {
    let untyped = acacia_scripting_core::assets::asset_handles().get(&ffi_handle)?;
    let typed: acacia_loader::Handle<acacia_animation3d::montage::Montage> =
        untyped.value().handle().typed()?;
    let id = typed.id();
    let arc = typed.get()?;
    Some((arc, id))
}

// ===========================================================================
// Montage control
// ===========================================================================

/// Play a montage on the entity's Animator3D.
///
/// `montage_handle` is the asset handle (u64) for the Montage asset.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_play_montage(
    entity: FfiEntity,
    montage_handle: u64,
    speed: f32,
    out: *mut FfiMontageHandle,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    // Look up the montage asset via the FFI handle table.
    let montage_result = resolve_montage_asset(montage_handle);
    let (montage_arc, montage_id) = match montage_result {
        Some(pair) => pair,
        None => {
            set_last_error("montage asset not loaded or invalid handle");
            return StatusCode::InvalidArgument;
        }
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        // When deferred, we can't return a handle synchronously. Write a
        // placeholder handle of 0 and queue the command.
        unsafe { *out = FfiMontageHandle { id: 0 } };
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::PlayMontage {
                entity: acacia_core::Entity::from(entity),
                montage_id,
                speed,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let handle = animator.play_montage(&montage_arc, montage_id, speed);
        unsafe { *out = FfiMontageHandle { id: handle.id() } };
        StatusCode::Ok
    })
}

/// Stop a playing montage, initiating its blend-out phase.
///
/// # Safety
///
/// Caller must ensure a valid world pointer is set.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_stop_montage(
    entity: FfiEntity,
    handle: FfiMontageHandle,
) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::StopMontage {
                entity: acacia_core::Entity::from(entity),
                handle: handle.id,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        animator.montage_stop(acacia_animation3d::MontageHandle::from_raw(handle.id));
        StatusCode::Ok
    })
}

/// Check if a montage is active on the given slot.
///
/// # Safety
///
/// `slot_ptr` must point to `slot_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer. Writes 0 or 1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_is_montage_active(
    entity: FfiEntity,
    slot_ptr: *const u8,
    slot_len: i32,
    out: *mut u8,
) -> StatusCode {
    let slot = match unsafe { str_from_raw(slot_ptr, slot_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    with_animator!(entity, |animator| {
        unsafe { *out = animator.is_montage_active(slot) as u8 };
        StatusCode::Ok
    })
}

/// Jump to a named section within an active montage.
///
/// # Safety
///
/// `section_ptr` must point to `section_len` valid UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_montage_jump(
    entity: FfiEntity,
    handle: FfiMontageHandle,
    section_ptr: *const u8,
    section_len: i32,
) -> StatusCode {
    let section = match unsafe { str_from_raw(section_ptr, section_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    // montage_jump_to_section needs the Montage asset to look up section indices.
    // For deferred, just queue it.
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::MontageJumpToSection {
                entity: acacia_core::Entity::from(entity),
                handle: handle.id,
                section: section.to_string(),
            },
        );
        return StatusCode::Ok;
    }

    // Non-deferred path: need the Montage asset. Find which montage asset is
    // active for this handle by looking at the animator's montage instances.
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let mh = acacia_animation3d::MontageHandle::from_raw(handle.id);

        // First pass (read-only): find the montage asset ID.
        let montage_id = match world.get_component::<acacia_animation3d::components::Animator3D>(e)
        {
            Some(a) => a
                .montage_instances()
                .values()
                .find(|inst| inst.handle == mh)
                .map(|inst| inst.montage_id),
            None => {
                set_last_error("entity has no Animator3D");
                return StatusCode::ComponentNotFound;
            }
        };

        let Some(montage_id) = montage_id else {
            set_last_error("montage handle not found");
            return StatusCode::InvalidArgument;
        };

        // Resolve montage asset from the asset server.
        let montage_arc = world
            .get_resource::<acacia_loader::AssetServer>()
            .and_then(|srv| srv.get_handle::<acacia_animation3d::montage::Montage>(montage_id))
            .and_then(|h| h.get());

        let Some(montage_arc) = montage_arc else {
            set_last_error("montage asset not loaded");
            return StatusCode::InvalidArgument;
        };

        // Second pass (mutable): perform the jump.
        match world.get_component_mut::<acacia_animation3d::components::Animator3D>(e) {
            Some(animator) => {
                animator.montage_jump_to_section(mh, &montage_arc, section);
                StatusCode::Ok
            }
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
}
