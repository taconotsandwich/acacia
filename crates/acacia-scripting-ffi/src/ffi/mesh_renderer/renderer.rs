use super::common::{
    FfiMeshRenderer, ffi_from_pending_mesh_renderer, validate_mesh_renderer, write_mesh_renderer,
};
use acacia_render3d::MeshRenderer3D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode};

/// # Safety
///
/// `out` must point to a valid, writable `FfiMeshRenderer`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_mesh_renderer_get(
    entity: FfiEntity,
    out: *mut FfiMeshRenderer,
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
        let live = world
            .get_component::<MeshRenderer3D>(e)
            .map(|renderer| renderer.clone())
            .map(FfiMeshRenderer::from);
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(pending) =
                acacia_scripting_core::script_commands::overlay_get_mesh_renderer(e)
            {
                if let Some(renderer) = ffi_from_pending_mesh_renderer(pending, live) {
                    unsafe { *out = renderer };
                    return StatusCode::Ok;
                }
                set_last_error("entity has no MeshRenderer");
                return StatusCode::ComponentNotFound;
            }
        }
        match live {
            Some(mr) => {
                unsafe { *out = mr };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no MeshRenderer");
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
/// `data` must point to a valid, readable `FfiMeshRenderer`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_mesh_renderer_set(
    entity: FfiEntity,
    data: *const FfiMeshRenderer,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_mr = unsafe { *data };
    if let Err(status) = validate_mesh_renderer(&ffi_mr) {
        return status;
    }

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            acacia_scripting_core::script_commands::overlay_record_mesh_renderer(
                e,
                ffi_mr.material,
                ffi_mr.sort_order,
                ffi_mr.sort_layer,
                ffi_mr.casts_shadows,
                ffi_mr.global_illumination,
                ffi_mr.lightmap_scale,
            );
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::SetMeshRenderer {
                    entity: e,
                    data: ffi_mr,
                },
            );
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        write_mesh_renderer(world, e, &ffi_mr);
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
/// World pointer must be set. Entity must be alive with a MeshRenderer3D component.
/// This mutates the shared material asset immediately rather than the renderer
/// component. Scripts that need per-entity color should assign a distinct
/// material before changing color.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_mesh_renderer_set_color(
    entity: FfiEntity,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let material = match world.get_component::<MeshRenderer3D>(e) {
            Some(mr) => mr.material,
            None => {
                set_last_error("entity has no MeshRenderer");
                return StatusCode::ComponentNotFound;
            }
        };
        let store = world.get_resource_mut::<acacia_material::MaterialStore>();
        if let Some(store) = store {
            if let Some(mat) = store.get_mut::<acacia_material::UnlitMaterial>(material) {
                mat.base_color = [r, g, b, a];
                return StatusCode::Ok;
            }
            if let Some(mat) = store.get_mut::<acacia_material::LitMaterial>(material) {
                mat.base_color = [r, g, b, a];
                return StatusCode::Ok;
            }
            if let Some(mat) = store.get_mut::<acacia_material::PbrMaterial>(material) {
                mat.base_color = [r, g, b, a];
                return StatusCode::Ok;
            }
        }
        set_last_error("material not found in store");
        StatusCode::InternalError
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
