use crate::ffi::camera::FfiCamera3D;
use crate::ffi::mesh_renderer::{FfiBillboardRenderer, FfiDecal, FfiMeshFilter, FfiMeshRenderer};
use acacia_core::Entity;
use acacia_scripting_core::FfiLight;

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
    SetLight {
        entity: Entity,
        data: FfiLight,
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
        data: FfiBillboardRenderer,
    },
    SetDecal {
        entity: Entity,
        data: FfiDecal,
    },
}
