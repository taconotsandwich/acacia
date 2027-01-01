use crate::ffi_types::FfiSkinInfluence;
use acacia_core::{Matrix4x4, SkinInfluence, SkinInfluences};
use acacia_ffi_abi::{ArgError, Out, slice};
use acacia_render3d::SkinnedMeshRenderer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component_or_report, with_alive_entity_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

fn to_skin_influence(ffi: FfiSkinInfluence) -> SkinInfluence {
    SkinInfluence {
        joint: ffi.joint,
        weight: ffi.weight,
    }
}

fn write_skinned_renderer(entity: FfiEntity, update: impl FnOnce(&mut SkinnedMeshRenderer)) -> StatusCode {
    with_alive_entity_mut(acacia_core::Entity::from(entity), |world, e| {
        if let Some(mut renderer) = world.get_component_mut::<SkinnedMeshRenderer>(e) {
            update(&mut renderer);
        } else {
            let mut renderer = SkinnedMeshRenderer::default();
            update(&mut renderer);
            world.add_component(e, renderer);
        }
        Ok(StatusCode::Ok)
    })
    .unwrap_or_else(|status| status)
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `matrices` as `matrix_count` readable column-major 4x4 matrices.
        let values = match unsafe { slice(matrices.cast::<[f32; 16]>(), matrix_count) } {
            Ok(values) => values,
            Err(err) => return report("matrices", err),
        };
        let skin_matrices: Vec<Matrix4x4> = values.iter().copied().map(Matrix4x4::from_array).collect();

        write_skinned_renderer(entity, |renderer| renderer.set_skin_matrices(skin_matrices))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_get_skin_matrix_count(
    entity: FfiEntity,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }

        let e = acacia_core::Entity::from(entity);
        read_component_or_report::<SkinnedMeshRenderer, _>(e, "entity has no SkinnedMeshRenderer", |renderer| {
            out_count.write(renderer.skin_matrices().len() as u32);
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// Sets the renderer's skin influences: `counts[v]` of `influences`, in
/// order, belong to vertex `v`. Refuses with `InvalidArgument`, leaving the
/// renderer as it was, the influences [`SkinInfluences::new`] refuses.
///
/// # Safety
///
/// `counts` points to `vertex_count` readable bytes, or `vertex_count` is 0;
/// `influences` points to `influence_count` readable `FfiSkinInfluence` values, or
/// `influence_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_skin_influences(
    entity: FfiEntity,
    counts: *const u8,
    vertex_count: u32,
    influences: *const FfiSkinInfluence,
    influence_count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `counts` as `vertex_count` readable bytes.
        let counts = match unsafe { slice(counts, vertex_count) } {
            Ok(counts) => counts.to_vec(),
            Err(err) => return report("counts", err),
        };
        // SAFETY: C# passes `influences` as `influence_count` readable `FfiSkinInfluence` values.
        let values = match unsafe { slice(influences, influence_count) } {
            Ok(values) => values,
            Err(err) => return report("influences", err),
        };
        let skin_influences = match SkinInfluences::new(counts, values.iter().copied().map(to_skin_influence).collect())
        {
            Ok(skin_influences) => skin_influences,
            Err(err) => {
                set_last_error(&format!("influences: {err}"));
                return StatusCode::InvalidArgument;
            }
        };

        write_skinned_renderer(entity, |renderer| renderer.set_skin_influences(skin_influences))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_get_skin_influence_count(
    entity: FfiEntity,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }

        let e = acacia_core::Entity::from(entity);
        read_component_or_report::<SkinnedMeshRenderer, _>(e, "entity has no SkinnedMeshRenderer", |renderer| {
            let influences = renderer.influences();
            let count: usize = (0..influences.vertex_count())
                .map(|vertex| influences.vertex(vertex).map_or(0, <[SkinInfluence]>::len))
                .sum();
            out_count.write(count as u32);
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_clear_skinning(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_alive_entity_mut(acacia_core::Entity::from(entity), |world, e| {
            let Some(mut renderer) = world.get_component_mut::<SkinnedMeshRenderer>(e) else {
                set_last_error("entity has no SkinnedMeshRenderer");
                return Err(StatusCode::ComponentNotFound);
            };
            renderer.clear_skinning();
            Ok(StatusCode::Ok)
        })
        .unwrap_or_else(|status| status)
    })
}
