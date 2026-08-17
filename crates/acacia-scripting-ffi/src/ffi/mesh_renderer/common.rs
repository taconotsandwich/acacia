use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_render3d::{MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

/// FFI-safe mesh filter component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiMeshFilter {
    pub mesh: [u8; 16],
}

impl From<MeshFilter3D> for FfiMeshFilter {
    fn from(filter: MeshFilter3D) -> Self {
        FfiMeshFilter {
            mesh: *filter.mesh.id().uuid().as_bytes(),
        }
    }
}

impl From<FfiMeshFilter> for MeshFilter3D {
    fn from(ffi: FfiMeshFilter) -> Self {
        MeshFilter3D {
            mesh: Handle::<Mesh>::new(AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.mesh))),
            lod_meshes: Vec::new(),
        }
    }
}

pub(crate) fn write_mesh_filter(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiMeshFilter,
) {
    world.add_component(entity, MeshFilter3D::from(*data));
}

/// FFI-safe mesh renderer component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiMeshRenderer {
    pub material: [u8; 16],
    pub sort_order: u16,
    pub enabled: u8,
    pub sort_layer: u8,
    pub casts_shadows: u8,
}

impl From<MeshRenderer3D> for FfiMeshRenderer {
    fn from(mr: MeshRenderer3D) -> Self {
        FfiMeshRenderer {
            material: *mr.material.0.uuid().as_bytes(),
            sort_order: mr.sort_order,
            enabled: if mr.enabled { 1 } else { 0 },
            sort_layer: mr.sort_layer,
            casts_shadows: if mr.casts_shadows { 1 } else { 0 },
        }
    }
}

impl From<FfiMeshRenderer> for MeshRenderer3D {
    fn from(ffi: FfiMeshRenderer) -> Self {
        MeshRenderer3D {
            material: MaterialId(AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.material))),
            sort_order: ffi.sort_order,
            enabled: ffi.enabled != 0,
            sort_layer: ffi.sort_layer,
            casts_shadows: ffi.casts_shadows != 0,
        }
    }
}

pub(crate) fn write_mesh_renderer(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiMeshRenderer,
) {
    world.add_component(entity, MeshRenderer3D::from(*data));
}

pub(super) fn require_bool_byte(value: u8, name: &str) -> Result<(), StatusCode> {
    if value <= 1 {
        Ok(())
    } else {
        set_last_error(&format!("{name} must be 0 or 1"));
        Err(StatusCode::InvalidArgument)
    }
}

pub(super) fn validate_mesh_renderer(data: &FfiMeshRenderer) -> Result<(), StatusCode> {
    require_bool_byte(data.enabled, "enabled")?;
    require_bool_byte(data.casts_shadows, "casts_shadows")?;
    Ok(())
}

pub(super) fn ffi_from_pending_mesh_renderer(
    pending: acacia_scripting_core::script_commands::PendingMeshRenderer,
    base: Option<FfiMeshRenderer>,
) -> Option<FfiMeshRenderer> {
    let mut out = match base {
        Some(base) => base,
        None => FfiMeshRenderer {
            material: pending.material?,
            sort_order: pending.sort_order?,
            enabled: pending.enabled?,
            sort_layer: pending.sort_layer?,
            casts_shadows: pending.casts_shadows?,
        },
    };
    if let Some(material) = pending.material {
        out.material = material;
    }
    if let Some(sort_order) = pending.sort_order {
        out.sort_order = sort_order;
    }
    if let Some(enabled) = pending.enabled {
        out.enabled = enabled;
    }
    if let Some(sort_layer) = pending.sort_layer {
        out.sort_layer = sort_layer;
    }
    if let Some(casts_shadows) = pending.casts_shadows {
        out.casts_shadows = casts_shadows;
    }
    Some(out)
}
