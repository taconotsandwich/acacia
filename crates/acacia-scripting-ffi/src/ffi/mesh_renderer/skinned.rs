use acacia_render3d::{SkinInfluence, SkinnedMeshRenderer3D};
use acacia_scripting_core::abi::{ArgError, Out, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component_or_report, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

#[cfg(feature = "acacia-animation3d")]
pub(super) const FFI_ERROR_I32: i32 = i32::MIN;

/// FFI-safe four-bone influence data for one skinned vertex.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiSkinInfluence {
    pub joint0: u16,
    pub joint1: u16,
    pub joint2: u16,
    pub joint3: u16,
    pub weight0: f32,
    pub weight1: f32,
    pub weight2: f32,
    pub weight3: f32,
}

impl From<FfiSkinInfluence> for SkinInfluence {
    fn from(ffi: FfiSkinInfluence) -> Self {
        SkinInfluence {
            joints: [ffi.joint0, ffi.joint1, ffi.joint2, ffi.joint3],
            weights: [ffi.weight0, ffi.weight1, ffi.weight2, ffi.weight3],
        }
    }
}

/// # Safety
///
/// `matrices` points to `matrix_count * 16` readable `f32` values in column-major order, or
/// `matrix_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_skin_matrices(
    entity: FfiEntity,
    matrices: *const f32,
    matrix_count: u32,
) -> StatusCode {
    // SAFETY: C# passes `matrices` as `matrix_count` readable column-major 4x4 matrices.
    let values = match unsafe { slice(matrices.cast::<[f32; 16]>(), matrix_count) } {
        Ok(values) => values,
        Err(err) => return report("matrices", err),
    };
    let skin_matrices: Vec<glam::Mat4> = values.iter().map(glam::Mat4::from_cols_array).collect();

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        if let Some(renderer) = world.get_component_mut::<SkinnedMeshRenderer3D>(e) {
            renderer.set_skin_matrices(skin_matrices);
        } else {
            let mut renderer = SkinnedMeshRenderer3D::default();
            renderer.set_skin_matrices(skin_matrices);
            world.add_component(e, renderer);
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_get_skin_matrix_count(
    entity: FfiEntity,
    out_count: Out<'_, u32>,
) -> StatusCode {
    if out_count.is_null() {
        return report("out_count", ArgError::Null { len: None });
    }

    let e = acacia_core::Entity::from(entity);
    read_component_or_report::<SkinnedMeshRenderer3D, _>(
        e,
        "entity has no SkinnedMeshRenderer",
        |renderer| {
            out_count.write(renderer.skin_matrices().len() as u32);
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
}

/// # Safety
///
/// `influences` points to `influence_count` readable `FfiSkinInfluence` values, or
/// `influence_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_skin_influences(
    entity: FfiEntity,
    influences: *const FfiSkinInfluence,
    influence_count: u32,
) -> StatusCode {
    // SAFETY: C# passes `influences` as `influence_count` readable `FfiSkinInfluence` values.
    let values = match unsafe { slice(influences, influence_count) } {
        Ok(values) => values,
        Err(err) => return report("influences", err),
    };
    let skin_influences = values.iter().copied().map(SkinInfluence::from).collect();

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        if let Some(renderer) = world.get_component_mut::<SkinnedMeshRenderer3D>(e) {
            renderer.set_influences(skin_influences);
        } else {
            let mut renderer = SkinnedMeshRenderer3D::default();
            renderer.set_influences(skin_influences);
            world.add_component(e, renderer);
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_get_skin_influence_count(
    entity: FfiEntity,
    out_count: Out<'_, u32>,
) -> StatusCode {
    if out_count.is_null() {
        return report("out_count", ArgError::Null { len: None });
    }

    let e = acacia_core::Entity::from(entity);
    read_component_or_report::<SkinnedMeshRenderer3D, _>(
        e,
        "entity has no SkinnedMeshRenderer",
        |renderer| {
            out_count.write(renderer.influences().len() as u32);
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
}

#[cfg(feature = "acacia-animation3d")]
mod blend_shapes;
#[cfg(feature = "acacia-animation3d")]
pub use blend_shapes::{
    acacia_skinned_mesh_renderer_clear_blend_shape_weights,
    acacia_skinned_mesh_renderer_find_blend_shape,
    acacia_skinned_mesh_renderer_get_blend_shape_count,
    acacia_skinned_mesh_renderer_get_blend_shape_name,
    acacia_skinned_mesh_renderer_get_blend_shape_state,
    acacia_skinned_mesh_renderer_get_blend_shape_weight,
    acacia_skinned_mesh_renderer_get_blend_shape_weight_index,
    acacia_skinned_mesh_renderer_get_morph_binding_weight,
    acacia_skinned_mesh_renderer_set_blend_shape_weight,
    acacia_skinned_mesh_renderer_set_blend_shape_weight_index,
    acacia_skinned_mesh_renderer_set_morph_binding_weight,
};
