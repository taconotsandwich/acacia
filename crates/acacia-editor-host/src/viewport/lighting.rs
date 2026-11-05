use super::*;
use acacia_light3d::{
    LightingBakeProfile, LightmapData, ProbeVolume, ProbeVolumeData, ReflectionProbe,
};
use acacia_loader::AssetServer;
use acacia_material::{ReflectionBakeRequests, ReflectionBakeTicket};
use acacia_node::NodeInstanceSource;
use acacia_render3d::{GlobalIllumination, MeshFilter3D, MeshRenderer3D};

impl ViewportRenderer {
    pub(crate) fn request_reflection_bakes(
        &mut self,
    ) -> Result<Vec<(uuid::Uuid, ReflectionBakeTicket)>, String> {
        if self.gpu_state != ViewportGpuState::Ready {
            return Err("The viewport renderer is not ready to bake reflection probes.".into());
        }
        let mut probes = Vec::new();
        self.app
            .world
            .query_each::<(Entity, &ReflectionProbe), acacia_ecs::Active, ()>(|(entity, _)| {
                if let Some(id) = self
                    .entity_to_node
                    .get(&entity)
                    .and_then(|id| uuid::Uuid::parse_str(id).ok())
                {
                    probes.push((id, entity));
                }
            });
        probes.sort_by_key(|(id, _)| *id);
        if self
            .app
            .world
            .get_resource::<ReflectionBakeRequests>()
            .is_none()
        {
            self.app
                .world
                .insert_resource(ReflectionBakeRequests::default());
        }
        let requests = self.app.world.resource_mut::<ReflectionBakeRequests>();
        probes
            .into_iter()
            .map(|(id, entity)| {
                requests
                    .request(entity)
                    .map(|ticket| (id, ticket))
                    .map_err(str::to_string)
            })
            .collect()
    }
}

impl ViewportRenderer {
    pub(crate) fn lighting_status(&self, profile: &LightingBakeProfile, node: &str) -> String {
        let Some(entity) = self
            .entity_to_node
            .iter()
            .find_map(|(&entity, id)| (id == node).then_some(entity))
        else {
            return String::new();
        };
        if let Some(volume) = self.app.world.get_component::<ProbeVolume>(entity) {
            let counts = volume.probe_counts();
            let baked = self
                .baked_data::<ProbeVolumeData>(entity, ProbeVolumeData::baked_path)
                .map(|data| {
                    let valid = (0..data.probe_count())
                        .filter(|&index| {
                            data.sample(index)
                                .is_some_and(|sample| sample.validity > 0.0)
                        })
                        .count();
                    format!(
                        "baked validity: {valid}/{} (up to 512 nominal-grid markers)",
                        data.probe_count()
                    )
                })
                .unwrap_or_else(|| "no ready baked probe data".into());
            return format!(
                "Probe grid: {} x {} x {}; {baked}",
                counts[0], counts[1], counts[2]
            );
        }
        if self
            .app
            .world
            .get_component::<ReflectionProbe>(entity)
            .is_some()
        {
            return self
                .baked_data::<acacia_light3d::ReflectionProbeData>(
                    entity,
                    acacia_light3d::ReflectionProbeData::baked_path,
                )
                .map(|data| {
                    format!(
                        "Baked reflection: {} px, {} mips",
                        data.face_size(),
                        data.mip_count()
                    )
                })
                .unwrap_or_else(|| "No ready baked reflection data.".into());
        }
        let Some(renderer) = self.app.world.get_component::<MeshRenderer3D>(entity) else {
            return String::new();
        };
        let Some(filter) = self.app.world.get_component::<MeshFilter3D>(entity) else {
            return "Lightmap: no MeshFilter3D.".into();
        };
        let Some(mesh) = filter.mesh.get() else {
            return "Lightmap: imported mesh is not ready.".into();
        };
        let Some(transform) = self
            .app
            .world
            .get_component::<acacia_ecs::GlobalTransform3D>(entity)
        else {
            return String::new();
        };
        let matrix = glam::Affine3A::from_scale_rotation_translation(
            transform.scale,
            transform.rotation,
            transform.position,
        );
        let mode = match renderer.global_illumination {
            GlobalIllumination::Lightmap => "Lightmap",
            GlobalIllumination::ProbeVolumes => "Probe volumes",
        };
        match acacia_lightbake::lightmap_density(
            &mesh,
            matrix,
            profile.lightmap_texels_per_unit as f32 * renderer.lightmap_scale,
            profile.lightmap_max_size,
        ) {
            Ok(report) => {
                let baked = self
                    .baked_data::<LightmapData>(entity, LightmapData::baked_path)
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

    pub(super) fn baked_data<T: acacia_core::Asset>(
        &self,
        entity: Entity,
        path: impl FnOnce(&std::path::Path, uuid::Uuid) -> std::path::PathBuf,
    ) -> Option<std::sync::Arc<T>> {
        let source = self.app.world.get_component::<NodeInstanceSource>(entity)?;
        let server = self.app.world.get_resource::<AssetServer>()?;
        let scene = source
            .asset_id
            .and_then(|id| server.id_to_path(id))
            .or_else(|| (!source.source_path.is_empty()).then(|| source.source_path.clone()))?;
        let path = path(std::path::Path::new(&scene), source.source_node);
        server.load_key::<T>(&path.to_string_lossy()).ok()?.get()
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct LightingGuideView {
    pub profile: LightingBakeProfile,
    pub density: bool,
}
impl acacia_ecs::Resource for LightingGuideView {}

impl ViewportRenderer {
    pub(crate) fn set_lighting_guide_view(
        &mut self,
        profile: LightingBakeProfile,
        density: bool,
    ) -> bool {
        let next = LightingGuideView { profile, density };
        if self
            .app
            .world
            .get_resource::<LightingGuideView>()
            .is_some_and(|current| *current == next)
        {
            return false;
        }
        self.app.world.insert_resource(next);
        true
    }
}
