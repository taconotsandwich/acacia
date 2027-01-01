//! The baked lighting of the world a World View shows: the reflection
//! bakes the editor asks its renderer for, the inspector's lighting status
//! and the lighting guides it draws. It reads the World View only through
//! its world and the authoring node each entity came from.

use acacia_core::Entity;
use acacia_core::engine::ToGlam;
use acacia_ecs::World;
use acacia_light3d::{LightingBakeProfile, LightmapData, ProbeVolume, ProbeVolumeData, ReflectionProbe};
use acacia_loader::AssetServer;
use acacia_material::{ReflectionBakeRequests, ReflectionBakeTicket};
use acacia_node::NodeInstanceSource;
use acacia_render3d::{GlobalIllumination, MeshFilter, MeshRenderer};

use acacia_editor_host::world_view::WorldView;

/// Ask the renderer behind `view` for a bake of every reflection probe of
/// the world it shows, by the probe's authoring node.
pub(crate) fn request_reflection_bakes(
    view: &mut dyn WorldView,
) -> Result<Vec<(uuid::Uuid, ReflectionBakeTicket)>, acacia_editor_host::lighting_bakes::LightingBakeError> {
    use acacia_editor_host::lighting_bakes::LightingBakeError;
    if !view.gpu_ready() {
        return Err(LightingBakeError::ViewportNotReady);
    }
    let world = view.world().ok_or(LightingBakeError::ViewportNotReady)?;
    let mut probes = Vec::new();
    world.query_each::<(Entity, &ReflectionProbe), acacia_ecs::Active, ()>(|(entity, _)| {
        if let Some(id) = view.entity_node(entity).and_then(|id| uuid::Uuid::parse_str(id).ok()) {
            probes.push((id, entity));
        }
    });
    probes.sort_by_key(|(id, _)| *id);
    let world = view.world_mut().ok_or(LightingBakeError::ViewportNotReady)?;
    if world.get_resource::<ReflectionBakeRequests>().is_none() {
        world.insert_resource(ReflectionBakeRequests::default());
    }
    let mut requests = world.resource_mut::<ReflectionBakeRequests>();
    probes
        .into_iter()
        .map(|(id, entity)| {
            requests
                .request(entity)
                .map(|ticket| (id, ticket))
                .map_err(LightingBakeError::reflection_request)
        })
        .collect()
}

/// What the inspector says of the baked lighting of authoring node `node`
/// in the world `view` shows, under `profile`.
pub(crate) fn lighting_status(view: &dyn WorldView, profile: &LightingBakeProfile, node: &str) -> String {
    let (Some(world), Some(entity)) = (view.world(), view.node_entity(node)) else {
        return String::new();
    };
    if let Some(volume) = world.get_component::<ProbeVolume>(entity) {
        let counts = volume.probe_counts();
        let baked = baked_data::<ProbeVolumeData>(world, entity, ProbeVolumeData::baked_path)
            .map(|data| {
                let total = acacia_light3d::engine::probe_volume_data_probe_count(&data);
                let valid = (0..total)
                    .filter(|&index| {
                        acacia_light3d::engine::probe_volume_data_sample(&data, index)
                            .is_some_and(|sample| sample.validity > 0.0)
                    })
                    .count();
                format!("baked validity: {valid}/{total} (up to 512 nominal-grid markers)")
            })
            .unwrap_or_else(|| "no ready baked probe data".into());
        return format!("Probe grid: {} x {} x {}; {baked}", counts[0], counts[1], counts[2]);
    }
    if world.get_component::<ReflectionProbe>(entity).is_some() {
        return baked_data::<acacia_light3d::ReflectionProbeData>(
            world,
            entity,
            acacia_light3d::ReflectionProbeData::baked_path,
        )
        .map(|data| format!("Baked reflection: {} px, {} mips", data.face_size(), data.mip_count()))
        .unwrap_or_else(|| "No ready baked reflection data.".into());
    }
    let Some(renderer) = world.get_component::<MeshRenderer>(entity) else {
        return String::new();
    };
    let Some(filter) = world.get_component::<MeshFilter>(entity) else {
        return "Lightmap: no MeshFilter.".into();
    };
    let Some(mesh) = acacia_render3d::engine::mesh_filter_handle(&filter).get() else {
        return "Lightmap: imported mesh is not ready.".into();
    };
    let Some(transform) = world.get_component::<acacia_ecs::WorldTransform3D>(entity) else {
        return String::new();
    };
    let matrix = glam::Affine3A::from_scale_rotation_translation(
        transform.scale().to_glam(),
        transform.rotation().to_glam(),
        transform.position().to_glam(),
    );
    let mode = match renderer.global_illumination() {
        GlobalIllumination::Lightmap => "Lightmap",
        _ => "Probe volumes",
    };
    match acacia_lightbake::lightmap_density(
        &mesh,
        matrix,
        profile.lightmap_texels_per_unit as f32 * renderer.lightmap_scale(),
        profile.lightmap_max_size,
    ) {
        Ok(report) => {
            let baked = baked_data::<LightmapData>(world, entity, LightmapData::baked_path)
                .map(|data| format!("baked {} x {}", data.size()[0], data.size()[1]))
                .unwrap_or_else(|| "no ready baked lightmap".into());
            format!(
                "GI: {mode}; UV1 present (authored/generated provenance is not retained by the importer); density {:.2}/{:.2} texels/m; {} x {}{}; {baked}",
                report.actual_texels_per_unit,
                report.requested_texels_per_unit,
                report.resolution,
                report.resolution,
                if report.capped { " (size capped)" } else { "" }
            )
        }
        Err(error) => format!("GI: {mode}; lightmap: {error}"),
    }
}

/// The baked data of type `T` the scene `entity` of `world` was loaded from
/// keeps for it at `path`, once it is loaded.
pub(crate) fn baked_data<T: acacia_core::Asset>(
    world: &World,
    entity: Entity,
    path: impl FnOnce(&std::path::Path, uuid::Uuid) -> std::path::PathBuf,
) -> Option<std::sync::Arc<T>> {
    let source = world.get_component::<NodeInstanceSource>(entity)?;
    let server = world.get_resource::<AssetServer>()?;
    let scene = source
        .asset_id
        .and_then(|id| server.id_to_path(id))
        .or_else(|| (!source.source_path.is_empty()).then(|| source.source_path.clone()))?;
    let path = path(std::path::Path::new(&scene), source.source_node);
    server.load_key::<T>(&path.to_string_lossy()).ok()?.get()
}

#[derive(Clone, PartialEq)]
pub(crate) struct LightingGuideView {
    pub profile: LightingBakeProfile,
    pub density: bool,
}
impl acacia_ecs::Resource for LightingGuideView {}

/// Whether `view` draws other lighting guides than `guides`.
pub(crate) fn changes_lighting_guides(view: &dyn WorldView, guides: &LightingGuideView) -> bool {
    view.world()
        .is_some_and(|world| world.get_resource::<LightingGuideView>().as_deref() != Some(guides))
}

/// Let `view` draw the lighting guides `guides` says.
pub(crate) fn set_lighting_guides(view: &mut dyn WorldView, guides: LightingGuideView) {
    if let Some(world) = view.world_mut() {
        world.insert_resource(guides);
    }
}

#[cfg(test)]
#[path = "tests/lighting.rs"]
mod tests;
