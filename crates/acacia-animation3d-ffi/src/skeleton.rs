use acacia_animation3d::engine;
use acacia_ffi_abi::{ArgError, Out, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_component_or_report;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

// ===========================================================================
// Skeleton queries
// ===========================================================================

/// Get the number of bones in the entity's skeleton.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton3d_bone_count(entity: FfiEntity, out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        let e = acacia_core::Entity::from(entity);
        read_component_or_report::<acacia_animation3d::components::SkeletonRef, _>(
            e,
            "entity has no SkeletonRef",
            |skel_ref| {
                if let Some(skel_arc) = skel_ref.skeleton.get() {
                    out.write(engine::skeleton_bone_count(&skel_arc) as u32);
                    StatusCode::Ok
                } else {
                    set_last_error("skeleton asset not loaded");
                    StatusCode::InvalidArgument
                }
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Get the index of a bone by name. Writes -1 if not found.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton3d_get_bone_index(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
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

        let e = acacia_core::Entity::from(entity);
        read_component_or_report::<acacia_animation3d::components::SkeletonRef, _>(
            e,
            "entity has no SkeletonRef",
            |skel_ref| {
                if let Some(skel_arc) = skel_ref.skeleton.get() {
                    let idx = engine::skeleton_bone_index(&skel_arc, name)
                        .map(|i| i as i32)
                        .unwrap_or(-1);
                    out.write(idx);
                    StatusCode::Ok
                } else {
                    set_last_error("skeleton asset not loaded");
                    StatusCode::InvalidArgument
                }
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg(test)]
#[path = "tests/skeleton.rs"]
mod tests;
