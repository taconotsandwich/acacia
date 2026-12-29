use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetId;
use acacia_render3d::engine::{mesh_ref_from_wire, mesh_ref_to_wire};
use acacia_render3d::{MaterialId, MeshFilter, MeshRef, MeshRenderer};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

pub use crate::ffi_types::{FfiMeshFilter, FfiMeshRef};

impl From<MeshRef> for FfiMeshRef {
    fn from(mesh: MeshRef) -> Self {
        let (kind, handle, asset_id) = mesh_ref_to_wire(mesh);
        FfiMeshRef {
            kind,
            _pad: [0; 7],
            handle,
            asset_id: *asset_id.value().as_bytes(),
        }
    }
}

impl From<MeshFilter> for FfiMeshFilter {
    fn from(filter: MeshFilter) -> Self {
        FfiMeshFilter {
            mesh: FfiMeshRef::from(filter.mesh()),
        }
    }
}

pub(crate) fn decode_mesh_filter(ffi: FfiMeshFilter) -> Result<MeshFilter, StatusCode> {
    let asset_id = AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.mesh.asset_id));
    let mesh_ref = mesh_ref_from_wire(ffi.mesh.kind, ffi.mesh.handle, asset_id).map_err(|err| {
        set_last_error(&format!("mesh: {err}"));
        StatusCode::InvalidArgument
    })?;
    Ok(MeshFilter::default().with_mesh(mesh_ref))
}

pub(crate) fn write_mesh_filter(world: &mut acacia_ecs::World, entity: acacia_core::Entity, data: &FfiMeshFilter) {
    world.add_component(
        entity,
        decode_mesh_filter(*data).expect("mesh filter writes validate their fields"),
    );
}

/// FFI-safe mesh renderer component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiMeshRenderer {
    pub material: [u8; 16],
    pub sort_order: i16,
    pub sort_layer: u8,
    pub casts_shadows: u8,
    pub lightmap_scale: f32,
    pub global_illumination: u8,
}

impl From<MeshRenderer> for FfiMeshRenderer {
    fn from(mr: MeshRenderer) -> Self {
        FfiMeshRenderer {
            material: *mr.material().0.value().as_bytes(),
            sort_order: mr.sort_order().value(),
            sort_layer: mr.sort_layer().index(),
            casts_shadows: if mr.casts_shadows() { 1 } else { 0 },
            global_illumination: mr.global_illumination() as u8,
            lightmap_scale: mr.lightmap_scale(),
        }
    }
}

impl TryFrom<FfiMeshRenderer> for MeshRenderer {
    type Error = StatusCode;
    fn try_from(ffi: FfiMeshRenderer) -> Result<Self, Self::Error> {
        validate_mesh_renderer(&ffi)?;
        Ok(MeshRenderer::default()
            .with_material(MaterialId(AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.material))))
            .with_sort_order(SortOrder::new(ffi.sort_order))
            .with_sort_layer(SortLayer::new(ffi.sort_layer))
            .with_casts_shadows(ffi.casts_shadows != 0)
            .with_global_illumination(if ffi.global_illumination == 1 {
                acacia_render3d::GlobalIllumination::Lightmap
            } else {
                acacia_render3d::GlobalIllumination::ProbeVolumes
            })
            .with_lightmap_scale(ffi.lightmap_scale))
    }
}

pub(crate) fn write_mesh_renderer(world: &mut acacia_ecs::World, entity: acacia_core::Entity, data: &FfiMeshRenderer) {
    world.add_component(
        entity,
        MeshRenderer::try_from(*data).expect("mesh renderer writes validate their fields"),
    );
}

pub(super) use acacia_scripting_core::ffi::validation::bool_from_u8 as require_bool_byte;

pub(super) fn validate_mesh_renderer(data: &FfiMeshRenderer) -> Result<(), StatusCode> {
    require_bool_byte(data.casts_shadows, "casts_shadows")?;
    if data.global_illumination > 1 || !data.lightmap_scale.is_finite() || data.lightmap_scale <= 0.0 {
        set_last_error(
            "global_illumination must be ProbeVolumes or Lightmap and lightmap_scale must be finite and positive",
        );
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(super) fn ffi_from_pending_mesh_renderer(
    pending: crate::overlays::PendingMeshRenderer,
    base: Option<FfiMeshRenderer>,
) -> Option<FfiMeshRenderer> {
    let mut out = match base {
        Some(base) => base,
        None => FfiMeshRenderer {
            material: pending.material?,
            sort_order: pending.sort_order?,
            sort_layer: pending.sort_layer?,
            casts_shadows: pending.casts_shadows?,
            global_illumination: pending.global_illumination?,
            lightmap_scale: pending.lightmap_scale?,
        },
    };
    if let Some(material) = pending.material {
        out.material = material;
    }
    if let Some(sort_order) = pending.sort_order {
        out.sort_order = sort_order;
    }
    if let Some(sort_layer) = pending.sort_layer {
        out.sort_layer = sort_layer;
    }
    if let Some(casts_shadows) = pending.casts_shadows {
        out.casts_shadows = casts_shadows;
    }
    if let Some(value) = pending.global_illumination {
        out.global_illumination = value;
    }
    if let Some(value) = pending.lightmap_scale {
        out.lightmap_scale = value;
    }
    Some(out)
}
