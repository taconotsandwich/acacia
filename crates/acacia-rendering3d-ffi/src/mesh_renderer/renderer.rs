use super::common::{FfiMeshRenderer, ffi_from_pending_mesh_renderer, validate_mesh_renderer, write_mesh_renderer};
use acacia_render3d::MeshRenderer;
use acacia_scripting_core::abi::{In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_overlaid_merged, with_alive_entity, with_alive_entity_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_renderer_get(entity: FfiEntity, out: Out<'_, FfiMeshRenderer>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read_overlaid_merged::<MeshRenderer, _, crate::overlays::PendingMeshRenderer>(
            entity,
            "acacia.mesh_renderer",
            "entity has no MeshRenderer",
            out,
            |pending, live| {
                let live = live.cloned().map(FfiMeshRenderer::from);
                match pending {
                    Some(pending) => ffi_from_pending_mesh_renderer(pending, live),
                    None => live,
                }
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_renderer_set(entity: FfiEntity, data: In<'_, FfiMeshRenderer>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let ffi_mr = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        if let Err(status) = validate_mesh_renderer(&ffi_mr) {
            return status;
        }

        if acacia_scripting_core::script_commands::is_deferred() {
            return with_alive_entity(acacia_core::Entity::from(entity), |_world, e| {
                crate::overlays::overlay_record_mesh_renderer(
                    e,
                    ffi_mr.material,
                    ffi_mr.sort_order,
                    ffi_mr.sort_layer,
                    ffi_mr.casts_shadows,
                    ffi_mr.global_illumination,
                    ffi_mr.lightmap_scale,
                );
                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::Render3dCommand::SetMeshRenderer {
                        entity: e,
                        data: ffi_mr,
                    },
                );
                Ok(StatusCode::Ok)
            })
            .unwrap_or_else(|status| status);
        }

        with_alive_entity_mut(acacia_core::Entity::from(entity), |world, e| {
            write_mesh_renderer(world, e, &ffi_mr);
            Ok(StatusCode::Ok)
        })
        .unwrap_or_else(|status| status)
    })
}

/// This mutates the shared material asset immediately rather than the renderer
/// component. Scripts that need per-entity color should assign a distinct
/// material before changing color.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_renderer_set_color(entity: FfiEntity, r: f32, g: f32, b: f32, a: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_alive_entity_mut(acacia_core::Entity::from(entity), |world, e| {
            let Some(material) = world.get_component::<MeshRenderer>(e).map(|mr| mr.material) else {
                set_last_error("entity has no MeshRenderer");
                return Err(StatusCode::ComponentNotFound);
            };
            let store = world.get_resource_mut::<acacia_material::MaterialStore>();
            let color = acacia_core::Color::new(r, g, b, a);
            if let Some(store) = store {
                if let Some(mat) = store.get_mut::<acacia_material::UnlitMaterial>(material) {
                    mat.base_color = color;
                    return Ok(StatusCode::Ok);
                }
                if let Some(mat) = store.get_mut::<acacia_material::LitMaterial>(material) {
                    mat.base_color = color;
                    return Ok(StatusCode::Ok);
                }
                if let Some(mat) = store.get_mut::<acacia_material::PbrMaterial>(material) {
                    mat.base_color = color;
                    return Ok(StatusCode::Ok);
                }
            }
            set_last_error("material not found in store");
            Err(StatusCode::InternalError)
        })
        .unwrap_or_else(|status| status)
    })
}
