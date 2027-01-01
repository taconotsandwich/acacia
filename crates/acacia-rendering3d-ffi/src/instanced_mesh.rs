//! C ABI exports for [`InstancedMeshRenderer`]: authored scalar fields,
//! transform array/range/single updates, visible prefix count, clear, and
//! thread-local typed error reporting.

use acacia_core::engine::ToGlam;
use core::cell::Cell;
use std::collections::HashMap;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::mesh_ref_from_wire;
use acacia_core::{AssetId, Entity, Matrix4x4};
use acacia_ffi_abi::{ArgError, In, Out, copy_exact, out_slice, required, slice};
use acacia_render3d::engine::{
    InstancedMeshHeader, MAX_INSTANCED_MESH_INSTANCES, apply_clear_instanced_mesh, apply_set_instanced_mesh_header,
    apply_set_instanced_mesh_transform, apply_set_instanced_mesh_transforms, apply_set_instanced_mesh_transforms_range,
    apply_set_instanced_mesh_visible_count, check_set_instanced_mesh_header, check_set_instanced_mesh_transform,
    check_set_instanced_mesh_transforms, check_set_instanced_mesh_transforms_range,
    check_set_instanced_mesh_visible_count, instanced_mesh_error_code,
};
use acacia_render3d::{InstanceSpace, InstancedMeshError, InstancedMeshRenderer, MaterialId};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::ffi::validation::bool_from_u8;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_read_value, overlay_update_value, push_world_command,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::ffi_types::{FfiInstanceSpace, FfiInstancedMeshRenderer, FfiMeshRef};
use crate::mesh_renderer::{decode_shadow_casting_mode, encode_shadow_casting_mode};

const OVERLAY_KEY: &str = "acacia.render3d.InstancedMeshRenderer";
const MISSING: &str = "entity has no InstancedMeshRenderer";

thread_local! {
    static REFUSED: Cell<Option<InstancedMeshError>> = const { Cell::new(None) };
}

fn clear_refused() {
    REFUSED.set(None);
}

fn fail_domain(error: InstancedMeshError) -> StatusCode {
    REFUSED.set(Some(error));
    set_last_error(&error.to_string());
    StatusCode::InvalidArgument
}

#[derive(Default)]
struct PendingInstancedMesh {
    header: Option<InstancedMeshHeader>,
    /// Present when `set_transforms` or `clear` replaced the full transform
    /// list during this deferred dispatch.
    transforms_replaced: Option<Vec<Matrix4x4>>,
    /// Per-slot overwrites applied on top of the live list when
    /// `transforms_replaced` is `None`.
    transform_edits: HashMap<usize, Matrix4x4>,
    visible_count: Option<usize>,
}

fn encode_header(header: InstancedMeshHeader) -> FfiInstancedMeshRenderer {
    FfiInstancedMeshRenderer {
        mesh: FfiMeshRef::from(header.mesh),
        material: *header.material.0.value().as_bytes(),
        sort_order: header.sort_order.value(),
        sort_layer: header.sort_layer.index(),
        shadow_casting_mode: encode_shadow_casting_mode(header.shadow_casting_mode),
        receive_shadows: u8::from(header.receive_shadows),
        space: match header.space {
            InstanceSpace::Local => FfiInstanceSpace::LOCAL,
            InstanceSpace::World => FfiInstanceSpace::WORLD,
        },
    }
}

fn decode_header(ffi: &FfiInstancedMeshRenderer) -> Result<InstancedMeshHeader, StatusCode> {
    let asset_id = AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.mesh.asset_id));
    let mesh = mesh_ref_from_wire(ffi.mesh.kind, ffi.mesh.handle, asset_id).map_err(|err| {
        set_last_error(&format!("mesh: {err}"));
        StatusCode::InvalidArgument
    })?;
    let shadow_casting_mode = decode_shadow_casting_mode(ffi.shadow_casting_mode)?;
    let receive_shadows = bool_from_u8(ffi.receive_shadows, "receive_shadows")?;
    let space = match ffi.space {
        FfiInstanceSpace::LOCAL => InstanceSpace::Local,
        FfiInstanceSpace::WORLD => InstanceSpace::World,
        other => {
            set_last_error(&format!("invalid InstanceSpace value: {}", other.0));
            return Err(StatusCode::InvalidArgument);
        }
    };
    Ok(InstancedMeshHeader {
        mesh,
        material: MaterialId(AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.material))),
        shadow_casting_mode,
        receive_shadows,
        sort_layer: SortLayer::new(ffi.sort_layer),
        sort_order: SortOrder::new(ffi.sort_order),
        space,
    })
}

fn read_live<T>(entity: Entity, f: impl FnOnce(&InstancedMeshRenderer) -> T) -> Result<T, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let Some(renderer) = world.get_component::<InstancedMeshRenderer>(entity) else {
            set_last_error(MISSING);
            return Err(StatusCode::ComponentNotFound);
        };
        Ok(f(&renderer))
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

fn current_header(entity: Entity) -> Result<InstancedMeshHeader, StatusCode> {
    let live = read_live(entity, InstancedMeshHeader::from_renderer)?;
    if is_deferred()
        && let Some(Some(header)) = overlay_read_value::<PendingInstancedMesh, _>(entity, OVERLAY_KEY, |p| p.header)
    {
        return Ok(header);
    }
    Ok(live)
}

fn current_instance_count(entity: Entity) -> Result<usize, StatusCode> {
    let live = read_live(entity, InstancedMeshRenderer::instance_count)?;
    if is_deferred()
        && let Some(Some(count)) = overlay_read_value::<PendingInstancedMesh, _>(entity, OVERLAY_KEY, |p| {
            p.transforms_replaced.as_ref().map(Vec::len)
        })
    {
        return Ok(count);
    }
    Ok(live)
}

fn current_visible_count(entity: Entity) -> Result<usize, StatusCode> {
    let live = read_live(entity, InstancedMeshRenderer::visible_count)?;
    if is_deferred()
        && let Some(Some(count)) = overlay_read_value::<PendingInstancedMesh, _>(entity, OVERLAY_KEY, |p| {
            p.visible_count.or_else(|| p.transforms_replaced.as_ref().map(Vec::len))
        })
    {
        return Ok(count);
    }
    Ok(live)
}

fn decode_matrices(matrices: *const f32, count: u32) -> Result<Vec<Matrix4x4>, StatusCode> {
    let count_usize = count as usize;
    if count_usize > MAX_INSTANCED_MESH_INSTANCES {
        return Err(fail_domain(InstancedMeshError::InstanceLimitExceeded {
            count: count_usize,
            limit: MAX_INSTANCED_MESH_INSTANCES,
        }));
    }
    let Some(float_count) = count_usize.checked_mul(16) else {
        return Err(report("count", ArgError::TooLarge { len: count as u64 }));
    };
    // SAFETY: C# passes `matrices` as `count * 16` contiguous readable f32s,
    // or null when `count == 0`.
    let floats = match unsafe { slice(matrices, float_count) } {
        Ok(floats) => floats,
        Err(err) => return Err(report("matrices", err)),
    };
    let mut out = Vec::with_capacity(count_usize);
    for chunk in floats.as_chunks::<16>().0 {
        out.push(Matrix4x4::from_array(*chunk));
    }
    Ok(out)
}

fn decode_single_matrix(matrix: *const f32) -> Result<Matrix4x4, StatusCode> {
    // SAFETY: C# passes `matrix` as 16 contiguous readable f32s.
    let floats = match unsafe { slice(matrix, 16) } {
        Ok(floats) => floats,
        Err(err) => return Err(report("matrix", err)),
    };
    Ok(Matrix4x4::from_array(std::array::from_fn(|at| floats[at])))
}

/// Read the authored scalar fields of an [`InstancedMeshRenderer`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_instanced_mesh_renderer_get(
    entity: FfiEntity,
    out: Out<'_, FfiInstancedMeshRenderer>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match current_header(entity.into()) {
            Ok(header) => {
                out.write(encode_header(header));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Write the authored scalar fields of an existing [`InstancedMeshRenderer`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_instanced_mesh_renderer_set(
    entity: FfiEntity,
    data: In<'_, FfiInstancedMeshRenderer>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        let data = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        let next = match decode_header(&data) {
            Ok(header) => header,
            Err(status) => return status,
        };
        let entity: Entity = entity.into();
        if is_deferred() {
            let current = match current_header(entity) {
                Ok(header) => header,
                Err(status) => return status,
            };
            let validated = match check_set_instanced_mesh_header(current, next) {
                Ok(validated) => validated,
                Err(error) => return fail_domain(error),
            };
            overlay_update_value::<PendingInstancedMesh>(entity, OVERLAY_KEY, |pending| {
                pending.header = Some(validated);
            });
            push_world_command(move |world| {
                if world.is_alive(entity)
                    && let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity)
                {
                    apply_set_instanced_mesh_header(&mut renderer, validated);
                }
            });
            return StatusCode::Ok;
        }
        write_world(|world| {
            if !world.is_alive(entity) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let validated = {
                let Some(renderer) = world.get_component::<InstancedMeshRenderer>(entity) else {
                    set_last_error(MISSING);
                    return StatusCode::ComponentNotFound;
                };
                match check_set_instanced_mesh_header(InstancedMeshHeader::from_renderer(&renderer), next) {
                    Ok(validated) => validated,
                    Err(error) => return fail_domain(error),
                }
            };
            if let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity) {
                apply_set_instanced_mesh_header(&mut renderer, validated);
            }
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Replace all instance transforms on an [`InstancedMeshRenderer`].
///
/// # Safety
/// `matrices` must point to `count * 16` readable floats, or be null when
/// `count == 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_instanced_mesh_renderer_set_transforms(
    entity: FfiEntity,
    matrices: *const f32,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        let entity: Entity = entity.into();
        if let Err(status) = read_live(entity, |_| ()) {
            return status;
        }
        let decoded = match decode_matrices(matrices, count) {
            Ok(decoded) => decoded,
            Err(status) => return status,
        };
        if let Err(error) = check_set_instanced_mesh_transforms(&decoded) {
            return fail_domain(error);
        }
        if is_deferred() {
            let visible = decoded.len();
            let for_command = decoded.clone();
            overlay_update_value::<PendingInstancedMesh>(entity, OVERLAY_KEY, |pending| {
                pending.transforms_replaced = Some(decoded);
                pending.transform_edits.clear();
                pending.visible_count = Some(visible);
            });
            push_world_command(move |world| {
                if world.is_alive(entity)
                    && let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity)
                {
                    apply_set_instanced_mesh_transforms(&mut renderer, for_command);
                }
            });
            return StatusCode::Ok;
        }
        write_world(|world| {
            if !world.is_alive(entity) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity) else {
                set_last_error(MISSING);
                return StatusCode::ComponentNotFound;
            };
            apply_set_instanced_mesh_transforms(&mut renderer, decoded);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Overwrite a contiguous slice of instance transforms starting at `start`.
///
/// # Safety
/// `matrices` must point to `count * 16` readable floats, or be null when
/// `count == 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_instanced_mesh_renderer_set_transforms_range(
    entity: FfiEntity,
    start: u32,
    matrices: *const f32,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        let entity: Entity = entity.into();
        let current_count = match current_instance_count(entity) {
            Ok(count) => count,
            Err(status) => return status,
        };
        let start_usize = start as usize;
        let len_usize = count as usize;
        if start_usize.checked_add(len_usize).is_none_or(|end| end > current_count) {
            return fail_domain(InstancedMeshError::RangeOutOfBounds {
                start: start_usize,
                len: len_usize,
                count: current_count,
            });
        }
        let decoded = match decode_matrices(matrices, count) {
            Ok(decoded) => decoded,
            Err(status) => return status,
        };
        if let Err(error) = check_set_instanced_mesh_transforms_range(current_count, start_usize, &decoded) {
            return fail_domain(error);
        }
        if is_deferred() {
            let for_command = decoded.clone();
            overlay_update_value::<PendingInstancedMesh>(entity, OVERLAY_KEY, |pending| {
                if let Some(replaced) = pending.transforms_replaced.as_mut() {
                    if let Some(slot) = replaced.get_mut(start_usize..start_usize + decoded.len()) {
                        slot.copy_from_slice(&decoded);
                    }
                } else {
                    for (offset, mat) in decoded.iter().copied().enumerate() {
                        pending.transform_edits.insert(start_usize + offset, mat);
                    }
                }
            });
            push_world_command(move |world| {
                if world.is_alive(entity)
                    && let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity)
                {
                    apply_set_instanced_mesh_transforms_range(&mut renderer, start_usize, &for_command);
                }
            });
            return StatusCode::Ok;
        }
        write_world(|world| {
            if !world.is_alive(entity) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity) else {
                set_last_error(MISSING);
                return StatusCode::ComponentNotFound;
            };
            apply_set_instanced_mesh_transforms_range(&mut renderer, start_usize, &decoded);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Overwrite one instance transform at `index`.
///
/// # Safety
/// `matrix` must point to 16 readable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_instanced_mesh_renderer_set_transform(
    entity: FfiEntity,
    index: u32,
    matrix: *const f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        let entity: Entity = entity.into();
        let current_count = match current_instance_count(entity) {
            Ok(count) => count,
            Err(status) => return status,
        };
        let mat = match decode_single_matrix(matrix) {
            Ok(mat) => mat,
            Err(status) => return status,
        };
        let index_usize = index as usize;
        let validated = match check_set_instanced_mesh_transform(current_count, index_usize, mat) {
            Ok(validated) => validated,
            Err(error) => return fail_domain(error),
        };
        if is_deferred() {
            overlay_update_value::<PendingInstancedMesh>(entity, OVERLAY_KEY, |pending| {
                if let Some(replaced) = pending.transforms_replaced.as_mut() {
                    if let Some(slot) = replaced.get_mut(index_usize) {
                        *slot = validated;
                    }
                } else {
                    pending.transform_edits.insert(index_usize, validated);
                }
            });
            push_world_command(move |world| {
                if world.is_alive(entity)
                    && let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity)
                {
                    apply_set_instanced_mesh_transform(&mut renderer, index_usize, validated);
                }
            });
            return StatusCode::Ok;
        }
        write_world(|world| {
            if !world.is_alive(entity) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity) else {
                set_last_error(MISSING);
                return StatusCode::ComponentNotFound;
            };
            apply_set_instanced_mesh_transform(&mut renderer, index_usize, validated);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Read one instance transform at `index` into 16 floats.
///
/// # Safety
/// `out_matrix` must point to 16 writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_instanced_mesh_renderer_get_transform(
    entity: FfiEntity,
    index: u32,
    out_matrix: *mut f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        // SAFETY: C# passes `out_matrix` as 16 writable f32s.
        let out = match unsafe { out_slice(out_matrix, 16) } {
            Ok(out) => out,
            Err(err) => return report("out_matrix", err),
        };
        let entity: Entity = entity.into();
        let index_usize = index as usize;
        if is_deferred() {
            let count = match current_instance_count(entity) {
                Ok(count) => count,
                Err(status) => return status,
            };
            if index_usize >= count {
                return fail_domain(InstancedMeshError::IndexOutOfBounds {
                    index: index_usize,
                    count,
                });
            }
            if let Some(Some(mat)) = overlay_read_value::<PendingInstancedMesh, _>(entity, OVERLAY_KEY, |pending| {
                pending
                    .transforms_replaced
                    .as_ref()
                    .and_then(|v| v.get(index_usize).copied())
                    .or_else(|| pending.transform_edits.get(&index_usize).copied())
            }) {
                let _ = copy_exact(out, &mat.to_glam().to_cols_array());
                return StatusCode::Ok;
            }
        }
        match read_live(entity, |renderer| renderer.get_transform(index_usize)) {
            Ok(Ok(mat)) => {
                let _ = copy_exact(out, &mat.to_array());
                StatusCode::Ok
            }
            Ok(Err(error)) => fail_domain(error),
            Err(status) => status,
        }
    })
}

/// Read the total allocated instance count of an [`InstancedMeshRenderer`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_instanced_mesh_renderer_get_instance_count(
    entity: FfiEntity,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        match current_instance_count(entity.into()) {
            Ok(count) => {
                out_count.write(count as u32);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Read the drawn prefix count of an [`InstancedMeshRenderer`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_instanced_mesh_renderer_get_visible_count(
    entity: FfiEntity,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        match current_visible_count(entity.into()) {
            Ok(count) => {
                out_count.write(count as u32);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set the drawn prefix count of an [`InstancedMeshRenderer`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_instanced_mesh_renderer_set_visible_count(entity: FfiEntity, count: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        let entity: Entity = entity.into();
        let current_count = match current_instance_count(entity) {
            Ok(count) => count,
            Err(status) => return status,
        };
        let validated = match check_set_instanced_mesh_visible_count(current_count, count as usize) {
            Ok(validated) => validated,
            Err(error) => return fail_domain(error),
        };
        if is_deferred() {
            overlay_update_value::<PendingInstancedMesh>(entity, OVERLAY_KEY, |pending| {
                pending.visible_count = Some(validated);
            });
            push_world_command(move |world| {
                if world.is_alive(entity)
                    && let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity)
                {
                    apply_set_instanced_mesh_visible_count(&mut renderer, validated);
                }
            });
            return StatusCode::Ok;
        }
        write_world(|world| {
            if !world.is_alive(entity) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity) else {
                set_last_error(MISSING);
                return StatusCode::ComponentNotFound;
            };
            apply_set_instanced_mesh_visible_count(&mut renderer, validated);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Remove all instances from an [`InstancedMeshRenderer`] and reset visible
/// count to zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_instanced_mesh_renderer_clear(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        let entity: Entity = entity.into();
        if let Err(status) = read_live(entity, |_| ()) {
            return status;
        }
        if is_deferred() {
            overlay_update_value::<PendingInstancedMesh>(entity, OVERLAY_KEY, |pending| {
                pending.transforms_replaced = Some(Vec::new());
                pending.transform_edits.clear();
                pending.visible_count = Some(0);
            });
            push_world_command(move |world| {
                if world.is_alive(entity)
                    && let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity)
                {
                    apply_clear_instanced_mesh(&mut renderer);
                }
            });
            return StatusCode::Ok;
        }
        write_world(|world| {
            if !world.is_alive(entity) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity) else {
                set_last_error(MISSING);
                return StatusCode::ComponentNotFound;
            };
            apply_clear_instanced_mesh(&mut renderer);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Return the [`InstancedMeshError`] ordinal from the last failed
/// [`InstancedMeshRenderer`] call on this thread, or 255 when none.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_instanced_mesh_renderer_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| 255, || REFUSED.get().map_or(255, instanced_mesh_error_code))
}

#[cfg(test)]
#[path = "tests/instanced_mesh.rs"]
mod tests;
