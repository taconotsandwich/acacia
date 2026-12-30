use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetId;
use acacia_core::ShadowCastingMode;
use acacia_render3d::engine::{mesh_ref_from_wire, mesh_ref_to_wire};
use acacia_render3d::{GlobalIllumination, MaterialId, MeshFilter, MeshRef, MeshRenderer};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

pub use crate::ffi_types::{FfiGlobalIllumination, FfiMeshFilter, FfiMeshRef, FfiMeshRenderer, FfiShadowCastingMode};

pub(crate) fn encode_shadow_casting_mode(mode: ShadowCastingMode) -> FfiShadowCastingMode {
    match mode {
        ShadowCastingMode::Off => FfiShadowCastingMode::OFF,
        ShadowCastingMode::On => FfiShadowCastingMode::ON,
        ShadowCastingMode::TwoSided => FfiShadowCastingMode::TWO_SIDED,
        ShadowCastingMode::ShadowsOnly => FfiShadowCastingMode::SHADOWS_ONLY,
    }
}

pub(crate) fn decode_shadow_casting_mode(mode: FfiShadowCastingMode) -> Result<ShadowCastingMode, StatusCode> {
    match mode {
        FfiShadowCastingMode::OFF => Ok(ShadowCastingMode::Off),
        FfiShadowCastingMode::ON => Ok(ShadowCastingMode::On),
        FfiShadowCastingMode::TWO_SIDED => Ok(ShadowCastingMode::TwoSided),
        FfiShadowCastingMode::SHADOWS_ONLY => Ok(ShadowCastingMode::ShadowsOnly),
        other => {
            set_last_error(&format!("invalid ShadowCastingMode value: {}", other.0));
            Err(StatusCode::InvalidArgument)
        }
    }
}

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

impl From<MeshRenderer> for FfiMeshRenderer {
    fn from(mr: MeshRenderer) -> Self {
        FfiMeshRenderer {
            material: *mr.material().0.value().as_bytes(),
            sort_order: mr.sort_order().value(),
            sort_layer: mr.sort_layer().index(),
            shadow_casting_mode: encode_shadow_casting_mode(mr.shadow_casting_mode()),
            receive_shadows: u8::from(mr.receive_shadows()),
            global_illumination: match mr.global_illumination() {
                GlobalIllumination::ProbeVolumes => FfiGlobalIllumination::PROBE_VOLUMES,
                GlobalIllumination::Lightmap => FfiGlobalIllumination::LIGHTMAP,
                _ => FfiGlobalIllumination::PROBE_VOLUMES,
            },
            lightmap_scale: mr.lightmap_scale(),
        }
    }
}

pub(crate) fn write_mesh_renderer(world: &mut acacia_ecs::World, entity: acacia_core::Entity, data: &FfiMeshRenderer) {
    let material = MaterialId(AssetId::from_uuid(uuid::Uuid::from_bytes(data.material)));
    let sort_order = SortOrder::new(data.sort_order);
    let sort_layer = SortLayer::new(data.sort_layer);
    let shadow_casting_mode = decode_shadow_casting_mode(data.shadow_casting_mode)
        .expect("mesh renderer writes validate shadow_casting_mode");
    let receive_shadows = data.receive_shadows != 0;
    let existing_changed = world.get_component::<MeshRenderer>(entity).map(|existing| {
        existing.material() != material
            || existing.sort_order() != sort_order
            || existing.sort_layer() != sort_layer
            || existing.shadow_casting_mode() != shadow_casting_mode
            || existing.receive_shadows() != receive_shadows
    });
    match existing_changed {
        Some(false) => return,
        Some(true) => {
            if let Some(mut existing) = world.get_component_mut::<MeshRenderer>(entity) {
                existing.set_material(material);
                existing.set_sort_order(sort_order);
                existing.set_sort_layer(sort_layer);
                existing.set_shadow_casting_mode(shadow_casting_mode);
                existing.set_receive_shadows(receive_shadows);
            }
            return;
        }
        None => {}
    }
    world.add_component(
        entity,
        MeshRenderer::default()
            .with_material(material)
            .with_sort_order(sort_order)
            .with_sort_layer(sort_layer)
            .with_shadow_casting_mode(shadow_casting_mode)
            .with_receive_shadows(receive_shadows),
    );
}

pub(super) use acacia_scripting_core::ffi::validation::bool_from_u8 as require_bool_byte;

pub(super) fn validate_mesh_renderer(data: &FfiMeshRenderer) -> Result<(), StatusCode> {
    decode_shadow_casting_mode(data.shadow_casting_mode)?;
    require_bool_byte(data.receive_shadows, "receive_shadows")?;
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
            shadow_casting_mode: FfiShadowCastingMode(pending.shadow_casting_mode?),
            receive_shadows: pending.receive_shadows?,
            global_illumination: FfiGlobalIllumination::PROBE_VOLUMES,
            lightmap_scale: 1.0,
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
    if let Some(shadow_casting_mode) = pending.shadow_casting_mode {
        out.shadow_casting_mode = FfiShadowCastingMode(shadow_casting_mode);
    }
    if let Some(receive_shadows) = pending.receive_shadows {
        out.receive_shadows = receive_shadows;
    }
    Some(out)
}
