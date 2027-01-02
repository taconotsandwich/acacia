use crate::overlays::PendingDecal;
use acacia_core::AssetRef;
use acacia_ffi_abi::{In, Out, required};
use acacia_render3d::{Decal, DecalChannels};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_overlaid_or_component, write_overlaid_or_enqueue};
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
            material: *decal.material().id().value().as_bytes(),
            priority: decal.priority(),
            layer_mask: decal.layer_mask().value(),
            channels: decal.channels().bits(),
        }
    }
}

impl From<FfiDecal> for Decal {
    fn from(ffi: FfiDecal) -> Self {
        Decal::default()
            .with_material(AssetRef::from_uuid(uuid::Uuid::from_bytes(ffi.material)))
            .with_priority(ffi.priority)
            .with_layer_mask(ffi.layer_mask.into())
            .with_channels(DecalChannels::from_bits(ffi.channels))
    }
}

fn validate_decal(data: &FfiDecal) -> Result<(), StatusCode> {
    if data.channels & !DecalChannels::ALL.bits() != 0 {
        set_last_error("channels contains unsupported DecalChannels bits");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn write_decal(world: &mut acacia_ecs::World, entity: acacia_core::Entity, data: &FfiDecal) {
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
    acacia_ffi_abi::guard(|| {
        read_overlaid_or_component::<Decal, _, PendingDecal>(
            entity,
            "acacia.decal",
            "entity has no Decal",
            out,
            |pending| ffi_from_pending_decal(&pending),
            |decal| FfiDecal::from(decal.clone()),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_decal_set(entity: FfiEntity, data: In<'_, FfiDecal>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let ffi_decal = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        if let Err(status) = validate_decal(&ffi_decal) {
            return status;
        }

        write_overlaid_or_enqueue(
            entity,
            "acacia.decal",
            pending_decal_from_ffi(&ffi_decal),
            move |e| {
                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::Render3dCommand::SetDecal {
                        entity: e,
                        data: ffi_decal,
                    },
                );
            },
            move |world, e| {
                write_decal(world, e, &ffi_decal);
                StatusCode::Ok
            },
        )
    })
}
