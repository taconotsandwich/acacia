use acacia_render3d::{SkinInfluence, SkinnedMeshRenderer};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode};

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
/// `matrices` must point to `matrix_count * 16` readable `f32` values in column-major order,
/// or be null when `matrix_count` is zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_skin_matrices(
    entity: FfiEntity,
    matrices: *const f32,
    matrix_count: u32,
) -> StatusCode {
    if matrix_count > 0 && matrices.is_null() {
        set_last_error("null skin matrix pointer");
        return StatusCode::InvalidArgument;
    }
    let Some(float_count) = (matrix_count as usize).checked_mul(16) else {
        set_last_error("skin matrix count overflow");
        return StatusCode::InvalidArgument;
    };

    let values = if float_count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(matrices, float_count) }
    };
    let mut skin_matrices = Vec::with_capacity(matrix_count as usize);
    for chunk in values.chunks_exact(16) {
        let mut cols = [0.0f32; 16];
        cols.copy_from_slice(chunk);
        skin_matrices.push(glam::Mat4::from_cols_array(&cols));
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        if let Some(renderer) = world.get_component_mut::<SkinnedMeshRenderer>(e) {
            renderer.skin_matrices = skin_matrices;
        } else {
            world.add_component(
                e,
                SkinnedMeshRenderer {
                    skin_matrices,
                    influences: Vec::new(),
                    morph_position_deltas: Vec::new(),
                    morph_normal_deltas: Vec::new(),
                },
            );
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

/// # Safety
///
/// `out_count` must point to a valid, writable `u32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_skin_matrix_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<SkinnedMeshRenderer>(e) {
            Some(renderer) => {
                unsafe { *out_count = renderer.skin_matrices.len() as u32 };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no SkinnedMeshRenderer");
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

/// # Safety
///
/// `influences` must point to `influence_count` readable `FfiSkinInfluence` values,
/// or be null when `influence_count` is zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_skin_influences(
    entity: FfiEntity,
    influences: *const FfiSkinInfluence,
    influence_count: u32,
) -> StatusCode {
    if influence_count > 0 && influences.is_null() {
        set_last_error("null skin influence pointer");
        return StatusCode::InvalidArgument;
    }
    let values = if influence_count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(influences, influence_count as usize) }
    };
    let skin_influences = values.iter().copied().map(SkinInfluence::from).collect();

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        if let Some(renderer) = world.get_component_mut::<SkinnedMeshRenderer>(e) {
            renderer.influences = skin_influences;
        } else {
            world.add_component(
                e,
                SkinnedMeshRenderer {
                    skin_matrices: Vec::new(),
                    influences: skin_influences,
                    morph_position_deltas: Vec::new(),
                    morph_normal_deltas: Vec::new(),
                },
            );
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

/// # Safety
///
/// `out_count` must point to a valid, writable `u32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_skin_influence_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<SkinnedMeshRenderer>(e) {
            Some(renderer) => {
                unsafe { *out_count = renderer.influences.len() as u32 };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no SkinnedMeshRenderer");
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

#[cfg(feature = "acacia-animation3d")]
mod blend_shapes;
#[cfg(feature = "acacia-animation3d")]
pub use blend_shapes::{
    acacia_skinned_mesh_renderer_clear_blend_shape_weights,
    acacia_skinned_mesh_renderer_find_blend_shape,
    acacia_skinned_mesh_renderer_get_blend_shape_count,
    acacia_skinned_mesh_renderer_get_blend_shape_name,
    acacia_skinned_mesh_renderer_get_blend_shape_weight,
    acacia_skinned_mesh_renderer_get_blend_shape_weight_index,
    acacia_skinned_mesh_renderer_set_blend_shape_weight,
    acacia_skinned_mesh_renderer_set_blend_shape_weight_index,
};
