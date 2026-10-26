use super::*;
use acacia_light3d::{ProbeVolume, ProbeVolumeData, ReflectionProbe};
use acacia_loader::AssetServer;
use acacia_material::{ReflectionBakeRequests, ReflectionBakeTicket};
use acacia_node::NodeInstanceSource;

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
    pub(crate) fn lighting_status(&self, node: &str) -> String {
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
        String::new()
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
