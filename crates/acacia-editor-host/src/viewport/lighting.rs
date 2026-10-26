use super::*;
use acacia_light3d::ReflectionProbe;
use acacia_material::{ReflectionBakeRequests, ReflectionBakeTicket};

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
