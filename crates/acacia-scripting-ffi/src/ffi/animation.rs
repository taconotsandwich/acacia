use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::{
    FfiEntity, FfiMontageHandle, FfiRootMotionDelta, FfiRootMotionMode, FfiVec3,
};

// ---------------------------------------------------------------------------
// Helper: read a UTF-8 string from raw pointer + length
// ---------------------------------------------------------------------------

unsafe fn str_from_raw(ptr: *const u8, len: i32) -> Result<&'static str, StatusCode> {
    if ptr.is_null() || len < 0 {
        set_last_error("null or negative-length string pointer");
        return Err(StatusCode::InvalidArgument);
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    std::str::from_utf8(bytes).map_err(|_| {
        set_last_error("invalid UTF-8 in parameter name");
        StatusCode::InvalidArgument
    })
}

// ---------------------------------------------------------------------------
// Helper: get Animator3D component (read-only)
// ---------------------------------------------------------------------------

macro_rules! with_animator {
    ($entity:expr, |$animator:ident| $body:expr) => {
        match with_world(|world| {
            let e = acacia_core::Entity::from($entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component::<acacia_animation::components::Animator3D>(e) {
                Some($animator) => $body,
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
    };
}

macro_rules! with_animator_mut {
    ($entity:expr, |$animator:ident| $body:expr) => {
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from($entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component_mut::<acacia_animation::components::Animator3D>(e) {
                Some($animator) => $body,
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
    };
}

// ---------------------------------------------------------------------------
// Helper: resolve a Montage asset from the FFI handle table
// ---------------------------------------------------------------------------

fn resolve_montage_asset(
    ffi_handle: u64,
) -> Option<(
    std::sync::Arc<acacia_animation::montage::Montage>,
    acacia_core::AssetId,
)> {
    let untyped = crate::ffi::asset::asset_handles().get(&ffi_handle)?;
    let typed: acacia_loader::Handle<acacia_animation::montage::Montage> =
        untyped.value().handle().typed()?;
    let id = typed.id();
    let arc = typed.get()?;
    Some((arc, id))
}

// ===========================================================================
// Parameter setters
// ===========================================================================

/// Set a float animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_float(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: f32,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DFloat {
                entity: acacia_core::Entity::from(entity),
                name: name.to_string(),
                value,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let layout = animator.parameter_layout.clone();
        if animator.set_float(&layout, name, value) {
            StatusCode::Ok
        } else {
            set_last_error("unknown float parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Set a bool animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_bool(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: u8,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DBool {
                entity: acacia_core::Entity::from(entity),
                name: name.to_string(),
                value: value != 0,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let layout = animator.parameter_layout.clone();
        if animator.set_bool(&layout, name, value != 0) {
            StatusCode::Ok
        } else {
            set_last_error("unknown bool parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Set an int animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_int(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: i32,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DInt {
                entity: acacia_core::Entity::from(entity),
                name: name.to_string(),
                value,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let layout = animator.parameter_layout.clone();
        if animator.set_int(&layout, name, value) {
            StatusCode::Ok
        } else {
            set_last_error("unknown int parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Fire a trigger animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_trigger(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DTrigger {
                entity: acacia_core::Entity::from(entity),
                name: name.to_string(),
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let layout = animator.parameter_layout.clone();
        if animator.set_trigger(&layout, name) {
            StatusCode::Ok
        } else {
            set_last_error("unknown trigger parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Set a Vec3 animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `value` must be a
/// valid pointer to a `FfiVec3`.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_vec3(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: *const FfiVec3,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if value.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let v = unsafe { *value };
    let vec3 = glam::Vec3::new(v.x, v.y, v.z);

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DVec3 {
                entity: acacia_core::Entity::from(entity),
                name: name.to_string(),
                value: [vec3.x, vec3.y, vec3.z],
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let layout = animator.parameter_layout.clone();
        if animator.parameters.set_vec3(&layout, name, vec3) {
            StatusCode::Ok
        } else {
            set_last_error("unknown vec3 parameter");
            StatusCode::InvalidArgument
        }
    })
}

// ===========================================================================
// Parameter getters
// ===========================================================================

/// Read a float animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_float(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: *mut f32,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    with_animator!(entity, |animator| {
        if let Some(idx) = animator.parameter_layout.float_index(name) {
            unsafe { *out = animator.parameters.float(idx) };
            StatusCode::Ok
        } else {
            set_last_error("unknown float parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Read a bool animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer. Writes 0 or 1.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_bool(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: *mut u8,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    with_animator!(entity, |animator| {
        if let Some(idx) = animator.parameter_layout.bool_index(name) {
            unsafe { *out = animator.parameters.bool_val(idx) as u8 };
            StatusCode::Ok
        } else {
            set_last_error("unknown bool parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Read an int animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_int(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: *mut i32,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    with_animator!(entity, |animator| {
        if let Some(idx) = animator.parameter_layout.int_index(name) {
            unsafe { *out = animator.parameters.int(idx) };
            StatusCode::Ok
        } else {
            set_last_error("unknown int parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Read a Vec3 animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_vec3(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: *mut FfiVec3,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    with_animator!(entity, |animator| {
        if let Some(idx) = animator.parameter_layout.vec3_index(name) {
            let v = animator.parameters.vec3(idx);
            unsafe {
                *out = FfiVec3 {
                    x: v.x,
                    y: v.y,
                    z: v.z,
                }
            };
            StatusCode::Ok
        } else {
            set_last_error("unknown vec3 parameter");
            StatusCode::InvalidArgument
        }
    })
}

// ===========================================================================
// Animator3D properties
// ===========================================================================

/// Get the playback speed multiplier of the Animator3D.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_speed(
    entity: FfiEntity,
    out: *mut f32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    with_animator!(entity, |animator| {
        unsafe { *out = animator.speed };
        StatusCode::Ok
    })
}

/// Set the playback speed multiplier of the Animator3D.
///
/// # Safety
///
/// Caller must ensure a valid world pointer is set.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_speed(entity: FfiEntity, speed: f32) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DSpeed {
                entity: acacia_core::Entity::from(entity),
                speed,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        animator.speed = speed;
        StatusCode::Ok
    })
}

/// Get whether the Animator3D is enabled.
///
/// # Safety
///
/// `out` must be a valid writable pointer. Writes 0 or 1.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_enabled(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    with_animator!(entity, |animator| {
        unsafe { *out = animator.enabled as u8 };
        StatusCode::Ok
    })
}

/// Enable or disable the Animator3D.
///
/// # Safety
///
/// Caller must ensure a valid world pointer is set.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_enabled(
    entity: FfiEntity,
    enabled: u8,
) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DEnabled {
                entity: acacia_core::Entity::from(entity),
                enabled: enabled != 0,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        animator.enabled = enabled != 0;
        StatusCode::Ok
    })
}

/// Get the root motion mode as a RootMotionMode enum value.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_root_motion_mode(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    with_animator!(entity, |animator| {
        unsafe { *out = crate::conversions::root_motion_mode_to_ffi(animator.root_motion_mode).0 };
        StatusCode::Ok
    })
}

/// Set the root motion mode from a RootMotionMode enum value.
///
/// # Safety
///
/// Caller must ensure a valid world pointer is set.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_root_motion_mode(
    entity: FfiEntity,
    mode: u8,
) -> StatusCode {
    let rm_mode = crate::conversions::root_motion_mode_from_ffi(FfiRootMotionMode(mode));

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DRootMotionMode {
                entity: acacia_core::Entity::from(entity),
                mode: rm_mode,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        animator.root_motion_mode = rm_mode;
        StatusCode::Ok
    })
}

/// Read the root motion delta (translation + rotation) from the current frame.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_root_motion_delta(
    entity: FfiEntity,
    out: *mut FfiRootMotionDelta,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<acacia_animation::root_motion::RootMotionDelta>(e) {
            Some(delta) => {
                unsafe {
                    *out = crate::conversions::root_motion_delta_to_ffi(*delta);
                };
                StatusCode::Ok
            }
            None => {
                // No RootMotionDelta component — write zero delta.
                unsafe {
                    *out = FfiRootMotionDelta {
                        translation: glam::Vec3::ZERO,
                        rotation: glam::Quat::IDENTITY,
                    };
                };
                StatusCode::Ok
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

// ===========================================================================
// Tag queries
// ===========================================================================

/// Check if a named animation tag is currently active.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer. Writes 0 or 1.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_is_tag_active(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: *mut u8,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    with_animator!(entity, |animator| {
        unsafe { *out = animator.is_tag_active(name) as u8 };
        StatusCode::Ok
    })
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
#[no_mangle]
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
#[no_mangle]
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
        animator.montage_stop(acacia_animation::MontageHandle::from_raw(handle.id));
        StatusCode::Ok
    })
}

/// Check if a montage is active on the given slot.
///
/// # Safety
///
/// `slot_ptr` must point to `slot_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer. Writes 0 or 1.
#[no_mangle]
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
#[no_mangle]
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

        let mh = acacia_animation::MontageHandle::from_raw(handle.id);

        // First pass (read-only): find the montage asset ID.
        let montage_id = match world.get_component::<acacia_animation::components::Animator3D>(e) {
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
            .and_then(|srv| srv.get_handle::<acacia_animation::montage::Montage>(montage_id))
            .and_then(|h| h.get());

        let Some(montage_arc) = montage_arc else {
            set_last_error("montage asset not loaded");
            return StatusCode::InvalidArgument;
        };

        // Second pass (mutable): perform the jump.
        match world.get_component_mut::<acacia_animation::components::Animator3D>(e) {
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

// ===========================================================================
// Skeleton queries
// ===========================================================================

/// Get the number of bones in the entity's skeleton.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_skeleton_bone_count(
    entity: FfiEntity,
    out: *mut u32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<acacia_animation::components::SkeletonRef>(e) {
            Some(skel_ref) => {
                if let Some(skel_arc) = skel_ref.skeleton.get() {
                    unsafe { *out = skel_arc.bone_count as u32 };
                    StatusCode::Ok
                } else {
                    set_last_error("skeleton asset not loaded");
                    StatusCode::InvalidArgument
                }
            }
            None => {
                set_last_error("entity has no SkeletonRef");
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

/// Get the index of a bone by name. Writes -1 if not found.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_skeleton_get_bone_index(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: *mut i32,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<acacia_animation::components::SkeletonRef>(e) {
            Some(skel_ref) => {
                if let Some(skel_arc) = skel_ref.skeleton.get() {
                    let idx = skel_arc.bone_index(name).map(|i| i as i32).unwrap_or(-1);
                    unsafe { *out = idx };
                    StatusCode::Ok
                } else {
                    set_last_error("skeleton asset not loaded");
                    StatusCode::InvalidArgument
                }
            }
            None => {
                set_last_error("entity has no SkeletonRef");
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
