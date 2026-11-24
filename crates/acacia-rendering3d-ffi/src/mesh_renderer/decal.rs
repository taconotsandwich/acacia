use acacia_core::AssetId;
use acacia_render3d::{Decal, DecalChannels};
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::PendingDecal;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

/// FFI-safe decal component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiDecal {
    pub material: [u8; 16],
    pub priority: i32,
    pub layer_mask: u32,
    pub channels: u8,
}

impl From<Decal> for FfiDecal {
    fn from(decal: Decal) -> Self {
        FfiDecal {
            material: *decal.material.uuid().as_bytes(),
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
            priority: ffi.priority,
            layer_mask: ffi.layer_mask,
            channels: DecalChannels::from_bits(ffi.channels),
        }
    }
}

fn validate_decal(data: &FfiDecal) -> Result<(), StatusCode> {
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
        priority: ffi.priority,
        layer_mask: ffi.layer_mask,
        channels: ffi.channels,
    }
}

fn ffi_from_pending_decal(pending: &PendingDecal) -> FfiDecal {
    FfiDecal {
        material: pending.material,
        priority: pending.priority,
        layer_mask: pending.layer_mask,
        channels: pending.channels,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_decal_get(entity: FfiEntity, out: Out<'_, FfiDecal>) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if acacia_scripting_core::script_commands::is_deferred()
            && let Some(pending) = acacia_scripting_core::script_commands::overlay_get_decal(e)
        {
            out.write(ffi_from_pending_decal(&pending));
            return StatusCode::Ok;
        }
        match world.get_component::<Decal>(e) {
            Some(decal) => {
                out.write(FfiDecal::from(decal.clone()));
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

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_decal_set(entity: FfiEntity, data: In<'_, FfiDecal>) -> StatusCode {
    let ffi_decal = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };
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
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::Render3dCommand::SetDecal {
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
