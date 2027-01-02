use crate::camera::FfiCamera3D;
use crate::material_overrides::MaterialOverrideEdit;
use crate::mesh_renderer::{FfiDecal, FfiMeshFilter, FfiMeshRenderer};
use acacia_core::Entity;
use acacia_render3d::BillboardRenderer;

#[path = "commands/apply.rs"]
mod apply;

pub(super) fn register() {
    acacia_scripting_ffi::domain_commands::register_domain_command::<Render3dCommand>(apply::apply);
}

#[derive(Debug)]
pub enum Render3dCommand {
    SetCamera3D {
        entity: Entity,
        data: FfiCamera3D,
    },
    CutCamera3D {
        entity: Entity,
    },
    SetCameraOverlayStack {
        entity: Entity,
        overlays: Vec<Entity>,
    },
    AddCameraOverlay {
        entity: Entity,
        overlay: Entity,
    },
    RemoveCameraOverlay {
        entity: Entity,
        overlay: Entity,
    },
    ClearCameraOverlayStack {
        entity: Entity,
    },
    SetMeshRenderer {
        entity: Entity,
        data: FfiMeshRenderer,
    },
    SetMeshFilter {
        entity: Entity,
        data: FfiMeshFilter,
    },
    SetBillboardRenderer {
        entity: Entity,
        renderer: BillboardRenderer,
    },
    SetDecal {
        entity: Entity,
        data: FfiDecal,
    },
    EditMaterialOverrides {
        entity: Entity,
        edit: MaterialOverrideEdit,
    },
}
