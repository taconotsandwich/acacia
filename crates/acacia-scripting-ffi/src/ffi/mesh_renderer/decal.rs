use acacia_core::AssetId;
use acacia_render3d::{Decal, DecalChannels};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::PendingDecal;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::common::require_bool_byte;

/// FFI-safe decal component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiDecal {
    pub material: [u8; 16],
    pub priority: i32,
    pub layer_mask: u32,
    pub channels: u8,
    pub enabled: u8,
}

impl From<Decal> for FfiDecal {
    fn from(decal: Decal) -> Self {
        FfiDecal {
            material: *decal.material.uuid().as_bytes(),
            enabled: if decal.enabled { 1 } else { 0 },
            priority: decal.priority,
            layer_mask: decal.layer_mask,
            channels: decal.channels.bits(),
        }
    }
}

impl From<FfiDecal> for Decal {
    fn from(ffi: FfiDecal) -> Self {
        Decal {
            material: AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.material)),
            enabled: ffi.enabled != 0,
            priority: ffi.priority,
            layer_mask: ffi.layer_mask,
            channels: DecalChannels::from_bits(ffi.channels),
        }
    }
}

fn validate_decal(data: &FfiDecal) -> Result<(), StatusCode> {
    require_bool_byte(data.enabled, "enabled")?;
    if data.channels & !DecalChannels::ALL.bits() != 0 {
        set_last_error("channels contains unsupported DecalChannels bits");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn write_decal(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiDecal,
) {
    world.add_component(entity, Decal::from(*data));
}

fn pending_decal_from_ffi(ffi: &FfiDecal) -> PendingDecal {
    PendingDecal {
        material: ffi.material,
        enabled: ffi.enabled,
        priority: ffi.priority,
        layer_mask: ffi.layer_mask,
        channels: ffi.channels,
    }
}

fn ffi_from_pending_decal(pending: &PendingDecal) -> FfiDecal {
    FfiDecal {
        material: pending.material,
        enabled: pending.enabled,
        priority: pending.priority,
        layer_mask: pending.layer_mask,
        channels: pending.channels,
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiDecal`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_decal_get(entity: FfiEntity, out: *mut FfiDecal) -> StatusCode {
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
            if let Some(pending) = acacia_scripting_core::script_commands::overlay_get_decal(e) {
                unsafe { *out = ffi_from_pending_decal(&pending) };
                return StatusCode::Ok;
            }
        }
        match world.get_component::<Decal>(e) {
            Some(decal) => {
                unsafe { *out = FfiDecal::from(decal.clone()) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Decal");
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
/// `data` must point to a valid, readable `FfiDecal`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_decal_set(entity: FfiEntity, data: *const FfiDecal) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_decal = unsafe { *data };
    if let Err(status) = validate_decal(&ffi_decal) {
        return status;
    }

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            acacia_scripting_core::script_commands::overlay_record_decal(
                e,
                pending_decal_from_ffi(&ffi_decal),
            );
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::SetDecal {
                    entity: e,
                    data: ffi_decal,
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
        write_decal(world, e, &ffi_decal);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
