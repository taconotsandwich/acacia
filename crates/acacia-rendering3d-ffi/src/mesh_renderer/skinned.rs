use crate::ffi_types::FfiSkinInfluence;
use acacia_core::SkinInfluence;
use acacia_render3d::SkinnedMeshRenderer;
use acacia_scripting_core::abi::{ArgError, Out, slice};
use acacia_scripting_core::ffi::access::{read_component_or_report, with_alive_entity_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

fn to_skin_influence(ffi: FfiSkinInfluence) -> SkinInfluence {
    SkinInfluence::new(
        ffi.joint0,
        ffi.joint1,
        ffi.joint2,
        ffi.joint3,
        ffi.weight0,
        ffi.weight1,
        ffi.weight2,
        ffi.weight3,
    )
}

fn write_skinned_renderer(entity: FfiEntity, update: impl FnOnce(&mut SkinnedMeshRenderer)) -> StatusCode {
    with_alive_entity_mut(acacia_core::Entity::from(entity), |world, e| {
        if let Some(renderer) = world.get_component_mut::<SkinnedMeshRenderer>(e) {
            update(renderer);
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `matrices` as `matrix_count` readable column-major 4x4 matrices.
        let values = match unsafe { slice(matrices.cast::<[f32; 16]>(), matrix_count) } {
            Ok(values) => values,
            Err(err) => return report("matrices", err),
        };
        let skin_matrices: Vec<glam::Mat4> = values.iter().map(glam::Mat4::from_cols_array).collect();

        write_skinned_renderer(entity, |renderer| renderer.set_skin_matrices(skin_matrices))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_get_skin_matrix_count(
    entity: FfiEntity,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `influences` as `influence_count` readable `FfiSkinInfluence` values.
        let values = match unsafe { slice(influences, influence_count) } {
            Ok(values) => values,
            Err(err) => return report("influences", err),
        };
        let skin_influences = values.iter().copied().map(to_skin_influence).collect();

        write_skinned_renderer(entity, |renderer| renderer.set_influences(skin_influences))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skinned_mesh_renderer_get_skin_influence_count(
    entity: FfiEntity,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }

        let e = acacia_core::Entity::from(entity);
        read_component_or_report::<SkinnedMeshRenderer, _>(e, "entity has no SkinnedMeshRenderer", |renderer| {
            out_count.write(renderer.influences().len() as u32);
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}
