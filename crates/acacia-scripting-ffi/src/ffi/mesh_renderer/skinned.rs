#[cfg(feature = "acacia-animation")]
use acacia_animation::{MorphTargetData, MorphTargetRef, MorphWeights};
#[cfg(feature = "acacia-animation")]
use acacia_ecs::World;
#[cfg(feature = "acacia-animation")]
use acacia_loader::AssetServer;
use acacia_render::{SkinInfluence, SkinnedMeshRenderer};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode};

#[cfg(feature = "acacia-animation")]
use super::AssetId;

#[cfg(feature = "acacia-animation")]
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

#[cfg(feature = "acacia-animation")]
unsafe fn read_utf8<'a>(ptr: *const u8, len: i32, field: &str) -> Result<&'a str, StatusCode> {
    if ptr.is_null() || len < 0 {
        set_last_error(&format!("null or negative-length {field} pointer"));
        return Err(StatusCode::InvalidArgument);
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    std::str::from_utf8(bytes).map_err(|_| {
        set_last_error(&format!("invalid UTF-8 in {field}"));
        StatusCode::InvalidArgument
    })
}

#[cfg(feature = "acacia-animation")]
fn require_blend_shape_entity(
    world: &World,
    entity: acacia_core::Entity,
) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if world.get_component::<SkinnedMeshRenderer>(entity).is_none() {
        set_last_error("entity has no SkinnedMeshRenderer");
        return Err(StatusCode::ComponentNotFound);
    }
    if world.get_component::<MorphTargetRef>(entity).is_none() {
        set_last_error("entity has no blend shape target data");
        return Err(StatusCode::ComponentNotFound);
    }
    Ok(())
}

#[cfg(feature = "acacia-animation")]
fn loaded_morph_targets(
    world: &mut World,
    entity: acacia_core::Entity,
) -> Result<std::sync::Arc<MorphTargetData>, StatusCode> {
    require_blend_shape_entity(world, entity)?;
    let morph_id = world
        .get_component::<MorphTargetRef>(entity)
        .map(|morph_ref| morph_ref.morphs.id())
        .unwrap_or(AssetId::NIL);
    if morph_id == AssetId::NIL {
        set_last_error("blend shape target asset is not assigned");
        return Err(StatusCode::ComponentNotFound);
    }
    if let Some(morphs) = world
        .get_component::<MorphTargetRef>(entity)
        .and_then(|morph_ref| morph_ref.morphs.get())
    {
        return Ok(morphs);
    }

    let replacement = world.get_resource::<AssetServer>().and_then(|server| {
        server.get_handle::<MorphTargetData>(morph_id).or_else(|| {
            server
                .has_catalog_entry(morph_id)
                .then(|| server.load::<MorphTargetData>(morph_id))
        })
    });
    if let Some(handle) = replacement {
        if let Some(morph_ref) = world.get_component_mut::<MorphTargetRef>(entity) {
            morph_ref.morphs = handle;
        }
    }

    world
        .get_component::<MorphTargetRef>(entity)
        .and_then(|morph_ref| morph_ref.morphs.get())
        .ok_or_else(|| {
            set_last_error("blend shape target asset is not loaded");
            StatusCode::InternalError
        })
}

#[cfg(feature = "acacia-animation")]
fn copy_utf8_result(text: &str, out_ptr: *mut u8, out_len: i32) -> i32 {
    let bytes = text.as_bytes();
    if out_ptr.is_null() || out_len < bytes.len() as i32 {
        return -(bytes.len() as i32);
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, bytes.len());
    }
    bytes.len() as i32
}

#[cfg(feature = "acacia-animation")]
fn set_blend_shape_weight_on_world(
    world: &mut World,
    entity: acacia_core::Entity,
    name: &str,
    weight: f32,
) -> StatusCode {
    if let Err(status) = require_blend_shape_entity(world, entity) {
        return status;
    }
    if !weight.is_finite() || !(0.0..=1.0).contains(&weight) {
        set_last_error("blend shape weight must be finite and in [0, 1]");
        return StatusCode::InvalidArgument;
    }
    if let Some(weights) = world.get_component_mut::<MorphWeights>(entity) {
        weights.set_weight(name, weight);
    } else {
        let mut weights = MorphWeights::new();
        weights.set_weight(name, weight);
        world.add_component(entity, weights);
    }
    StatusCode::Ok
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

/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
#[cfg(feature = "acacia-animation")]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_blend_shape_weight(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    weight: f32,
) -> StatusCode {
    let name = match unsafe { read_utf8(name_ptr, name_len, "blend shape name") } {
        Ok(name) => name,
        Err(status) => return status,
    };
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        set_blend_shape_weight_on_world(world, e, name, weight)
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
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out_weight` must
/// point to a valid, writable `f32`.
#[no_mangle]
#[cfg(feature = "acacia-animation")]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_weight(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_weight: *mut f32,
) -> StatusCode {
    if out_weight.is_null() {
        set_last_error("null blend shape weight output pointer");
        return StatusCode::InvalidArgument;
    }
    let name = match unsafe { read_utf8(name_ptr, name_len, "blend shape name") } {
        Ok(name) => name,
        Err(status) => return status,
    };
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Err(status) = require_blend_shape_entity(world, e) {
            return status;
        }
        let weight = world
            .get_component::<MorphWeights>(e)
            .map(|weights| weights.get_weight(name))
            .unwrap_or(0.0);
        unsafe { *out_weight = weight };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
#[cfg(feature = "acacia-animation")]
pub extern "C" fn acacia_skinned_mesh_renderer_clear_blend_shape_weights(
    entity: FfiEntity,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Err(status) = require_blend_shape_entity(world, e) {
            return status;
        }
        if let Some(weights) = world.get_component_mut::<MorphWeights>(e) {
            weights.weights.clear();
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
#[cfg(feature = "acacia-animation")]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null blend shape count output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let morphs = match loaded_morph_targets(world, e) {
            Ok(morphs) => morphs,
            Err(status) => return status,
        };
        unsafe { *out_count = morphs.targets.len().min(u32::MAX as usize) as u32 };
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
/// `out_buf` must point to at least `out_len` writable bytes, or be null.
#[no_mangle]
#[cfg(feature = "acacia-animation")]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_name(
    entity: FfiEntity,
    index: u32,
    out_buf: *mut u8,
    out_len: i32,
) -> i32 {
    if out_len < 0 {
        set_last_error("negative blend shape name buffer length");
        return FFI_ERROR_I32;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let morphs = match loaded_morph_targets(world, e) {
            Ok(morphs) => morphs,
            Err(_) => return FFI_ERROR_I32,
        };
        let Some(target) = morphs.targets.get(index as usize) else {
            return 0;
        };
        copy_utf8_result(&target.name, out_buf, out_len)
    }) {
        Some(len) => len,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_I32
        }
    }
}

/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out_index` must
/// point to a valid, writable `i32`.
#[no_mangle]
#[cfg(feature = "acacia-animation")]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_find_blend_shape(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_index: *mut i32,
) -> StatusCode {
    if out_index.is_null() {
        set_last_error("null blend shape index output pointer");
        return StatusCode::InvalidArgument;
    }
    let name = match unsafe { read_utf8(name_ptr, name_len, "blend shape name") } {
        Ok(name) => name,
        Err(status) => return status,
    };
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let morphs = match loaded_morph_targets(world, e) {
            Ok(morphs) => morphs,
            Err(status) => return status,
        };
        let index = morphs
            .targets
            .iter()
            .position(|target| target.name == name)
            .map(|index| index as i32)
            .unwrap_or(-1);
        unsafe { *out_index = index };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
#[cfg(feature = "acacia-animation")]
pub extern "C" fn acacia_skinned_mesh_renderer_set_blend_shape_weight_index(
    entity: FfiEntity,
    index: u32,
    weight: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let morphs = match loaded_morph_targets(world, e) {
            Ok(morphs) => morphs,
            Err(status) => return status,
        };
        let Some(target) = morphs.targets.get(index as usize) else {
            set_last_error("blend shape index is out of range");
            return StatusCode::InvalidArgument;
        };
        let name = target.name.clone();
        set_blend_shape_weight_on_world(world, e, &name, weight)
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
/// `out_weight` must point to a valid, writable `f32`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-animation")]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_weight_index(
    entity: FfiEntity,
    index: u32,
    out_weight: *mut f32,
) -> StatusCode {
    if out_weight.is_null() {
        set_last_error("null blend shape weight output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let morphs = match loaded_morph_targets(world, e) {
            Ok(morphs) => morphs,
            Err(status) => return status,
        };
        let Some(target) = morphs.targets.get(index as usize) else {
            set_last_error("blend shape index is out of range");
            return StatusCode::InvalidArgument;
        };
        let weight = world
            .get_component::<MorphWeights>(e)
            .map(|weights| weights.get_weight(&target.name))
            .unwrap_or(0.0);
        unsafe { *out_weight = weight };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
