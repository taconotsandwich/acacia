use crate::overlays::PendingBillboardRenderer;
use crate::rendering_error::refuse_billboard;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetRef, Vector2};
use acacia_ffi_abi::{In, Out, required};
use acacia_render3d::{BillboardRenderer, BillboardRendererError};
use acacia_rendering_ffi::rendering_error::rendering_call;
use acacia_scripting_core::ffi::access::{read_overlaid_or_component, write_overlaid_or_enqueue};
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
            material: *renderer.material().id().value().as_bytes(),
            size_x: renderer.size().x,
            size_y: renderer.size().y,
            sort_order: renderer.sort_order().value(),
            sort_layer: renderer.sort_layer().index(),
        }
    }
}

impl TryFrom<FfiBillboardRenderer> for BillboardRenderer {
    type Error = BillboardRendererError;

    fn try_from(ffi: FfiBillboardRenderer) -> Result<Self, Self::Error> {
        Ok(BillboardRenderer::default()
            .with_material(AssetRef::from_uuid(uuid::Uuid::from_bytes(ffi.material)))
            .with_size(Vector2::new(ffi.size_x, ffi.size_y))?
            .with_sort_layer(SortLayer::new(ffi.sort_layer))
            .with_sort_order(SortOrder::new(ffi.sort_order)))
    }
}

pub(crate) fn write_billboard_renderer(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    renderer: BillboardRenderer,
) {
    world.add_component(entity, renderer);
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
    rendering_call(|| {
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
    rendering_call(|| {
        let ffi_renderer = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        let renderer = match BillboardRenderer::try_from(ffi_renderer) {
            Ok(renderer) => renderer,
            Err(error) => return refuse_billboard(error),
        };

        write_overlaid_or_enqueue(
            entity,
            "acacia.billboard_renderer",
            pending_billboard_renderer_from_ffi(&ffi_renderer),
            {
                let renderer = renderer.clone();
                move |entity| {
                    acacia_scripting_ffi::domain_commands::push_domain_command(
                        crate::commands::Render3dCommand::SetBillboardRenderer { entity, renderer },
                    );
                }
            },
            move |world, entity| {
                write_billboard_renderer(world, entity, renderer);
                StatusCode::Ok
            },
        )
    })
}
