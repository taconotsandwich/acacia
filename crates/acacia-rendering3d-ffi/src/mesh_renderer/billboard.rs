use crate::overlays::PendingBillboardRenderer;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Vector2};
use acacia_ffi_abi::{In, Out, required};
use acacia_render3d::{BillboardRenderer, MaterialId};
use acacia_scripting_core::ffi::access::{read_overlaid_or_component, write_overlaid_or_enqueue};
use acacia_scripting_core::ffi::validation::require_non_negative;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

/// FFI-safe billboard renderer component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiBillboardRenderer {
    pub material: [u8; 16],
    pub size_x: f32,
    pub size_y: f32,
    pub sort_order: i16,
    pub sort_layer: u8,
}

impl From<BillboardRenderer> for FfiBillboardRenderer {
    fn from(renderer: BillboardRenderer) -> Self {
        FfiBillboardRenderer {
            material: *renderer.material().0.value().as_bytes(),
            size_x: renderer.size().x,
            size_y: renderer.size().y,
            sort_order: renderer.sort_order().value(),
            sort_layer: renderer.sort_layer().index(),
        }
    }
}

impl From<FfiBillboardRenderer> for BillboardRenderer {
    fn from(ffi: FfiBillboardRenderer) -> Self {
        BillboardRenderer::default()
            .with_material(MaterialId(AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.material))))
            .with_size(Vector2::new(ffi.size_x, ffi.size_y))
            .with_sort_layer(SortLayer::new(ffi.sort_layer))
            .with_sort_order(SortOrder::new(ffi.sort_order))
    }
}

fn validate_billboard_renderer(data: &FfiBillboardRenderer) -> Result<(), StatusCode> {
    require_non_negative(data.size_x, "size_x")?;
    require_non_negative(data.size_y, "size_y")?;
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
        sort_layer: ffi.sort_layer,
    }
}

fn ffi_from_pending_billboard_renderer(pending: &PendingBillboardRenderer) -> FfiBillboardRenderer {
    FfiBillboardRenderer {
        material: pending.material,
        size_x: pending.size_x,
        size_y: pending.size_y,
        sort_order: pending.sort_order,
        sort_layer: pending.sort_layer,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_billboard_renderer_get(entity: FfiEntity, out: Out<'_, FfiBillboardRenderer>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_overlaid_or_component::<BillboardRenderer, _, PendingBillboardRenderer>(
            entity,
            "acacia.billboard_renderer",
            "entity has no BillboardRenderer",
            out,
            |pending| ffi_from_pending_billboard_renderer(&pending),
            |renderer| FfiBillboardRenderer::from(renderer.clone()),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_billboard_renderer_set(entity: FfiEntity, data: In<'_, FfiBillboardRenderer>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let ffi_renderer = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        if let Err(status) = validate_billboard_renderer(&ffi_renderer) {
            return status;
        }

        write_overlaid_or_enqueue(
            entity,
            "acacia.billboard_renderer",
            pending_billboard_renderer_from_ffi(&ffi_renderer),
            move |e| {
                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::Render3dCommand::SetBillboardRenderer {
                        entity: e,
                        data: ffi_renderer,
                    },
                );
            },
            move |world, e| {
                write_billboard_renderer(world, e, &ffi_renderer);
                StatusCode::Ok
            },
        )
    })
}
