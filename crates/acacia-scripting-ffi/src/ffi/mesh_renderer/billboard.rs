use acacia_core::AssetId;
use acacia_render3d::{BillboardRenderer, MaterialId};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::PendingBillboardRenderer;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::common::require_bool_byte;

/// FFI-safe billboard renderer component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiBillboardRenderer {
    pub material: [u8; 16],
    pub size_x: f32,
    pub size_y: f32,
    pub sort_order: u16,
    pub enabled: u8,
    pub sort_layer: u8,
}

impl From<BillboardRenderer> for FfiBillboardRenderer {
    fn from(renderer: BillboardRenderer) -> Self {
        FfiBillboardRenderer {
            material: *renderer.material.0.uuid().as_bytes(),
            size_x: renderer.size.x,
            size_y: renderer.size.y,
            sort_order: renderer.sort_order,
            enabled: if renderer.enabled { 1 } else { 0 },
            sort_layer: renderer.sort_layer,
        }
    }
}

impl From<FfiBillboardRenderer> for BillboardRenderer {
    fn from(ffi: FfiBillboardRenderer) -> Self {
        BillboardRenderer {
            material: MaterialId(AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.material))),
            enabled: ffi.enabled != 0,
            size: glam::Vec2::new(ffi.size_x, ffi.size_y),
            sort_layer: ffi.sort_layer,
            sort_order: ffi.sort_order,
        }
    }
}

fn validate_billboard_renderer(data: &FfiBillboardRenderer) -> Result<(), StatusCode> {
    require_bool_byte(data.enabled, "enabled")?;
    if !data.size_x.is_finite() || data.size_x < 0.0 {
        set_last_error("size_x must be finite and non-negative");
        return Err(StatusCode::InvalidArgument);
    }
    if !data.size_y.is_finite() || data.size_y < 0.0 {
        set_last_error("size_y must be finite and non-negative");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn write_billboard_renderer(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiBillboardRenderer,
) {
    world.add_component(entity, BillboardRenderer::from(*data));
}

fn pending_billboard_renderer_from_ffi(ffi: &FfiBillboardRenderer) -> PendingBillboardRenderer {
    PendingBillboardRenderer {
        material: ffi.material,
        size_x: ffi.size_x,
        size_y: ffi.size_y,
        sort_order: ffi.sort_order,
        enabled: ffi.enabled,
        sort_layer: ffi.sort_layer,
    }
}

fn ffi_from_pending_billboard_renderer(pending: &PendingBillboardRenderer) -> FfiBillboardRenderer {
    FfiBillboardRenderer {
        material: pending.material,
        size_x: pending.size_x,
        size_y: pending.size_y,
        sort_order: pending.sort_order,
        enabled: pending.enabled,
        sort_layer: pending.sort_layer,
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiBillboardRenderer`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_billboard_renderer_get(
    entity: FfiEntity,
    out: *mut FfiBillboardRenderer,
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
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(pending) =
                acacia_scripting_core::script_commands::overlay_get_billboard_renderer(e)
            {
                unsafe { *out = ffi_from_pending_billboard_renderer(&pending) };
                return StatusCode::Ok;
            }
        }
        match world.get_component::<BillboardRenderer>(e) {
            Some(renderer) => {
                unsafe { *out = FfiBillboardRenderer::from(renderer.clone()) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no BillboardRenderer");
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
/// `data` must point to a valid, readable `FfiBillboardRenderer`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_billboard_renderer_set(
    entity: FfiEntity,
    data: *const FfiBillboardRenderer,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_renderer = unsafe { *data };
    if let Err(status) = validate_billboard_renderer(&ffi_renderer) {
        return status;
    }

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            acacia_scripting_core::script_commands::overlay_record_billboard_renderer(
                e,
                pending_billboard_renderer_from_ffi(&ffi_renderer),
            );
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::SetBillboardRenderer {
                    entity: e,
                    data: ffi_renderer,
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
        write_billboard_renderer(world, e, &ffi_renderer);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
