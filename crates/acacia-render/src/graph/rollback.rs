use super::*;

struct ResourceRollbackState {
    writer: Option<PassId>,
    writers_len: usize,
    readers_len: usize,
    packed_color: Option<crate::resource::PackedColorInputs>,
}

pub(crate) struct RenderGraphRollback {
    pass_count: usize,
    resource_count: usize,
    resource_states: Vec<ResourceRollbackState>,
    scene_color: Option<VirtualResourceId>,
    kept_len: usize,
    kept_aliases_len: usize,
}

impl RhiRenderGraph {
    pub(crate) fn capture_rollback(&self) -> RenderGraphRollback {
        RenderGraphRollback {
            pass_count: self.passes.len(),
            resource_count: self.resources.len(),
            resource_states: self
                .resources
                .iter()
                .map(|resource| ResourceRollbackState {
                    writer: resource.writer,
                    writers_len: resource.writers.len(),
                    readers_len: resource.readers.len(),
                    packed_color: resource.packed_color,
                })
                .collect(),
            scene_color: self.scene_color,
            kept_len: self.kept.len(),
            kept_aliases_len: self.kept_aliases.len(),
        }
    }

    pub(crate) fn rollback_to(&mut self, rollback: RenderGraphRollback) {
        self.passes.truncate(rollback.pass_count);

        for (resource, state) in self.resources.iter_mut().zip(rollback.resource_states) {
            resource.writer = state.writer;
            resource.packed_color = state.packed_color;
            resource.writers.truncate(state.writers_len);
            resource.readers.truncate(state.readers_len);
        }

        self.resources.truncate(rollback.resource_count);
        self.resource_names
            .retain(|_, id| (id.0 as usize) < rollback.resource_count);
        if self
            .output
            .map(|id| id.0 as usize >= rollback.resource_count)
            .unwrap_or(false)
        {
            self.output = None;
        }
        self.scene_color = rollback.scene_color;
        self.kept.truncate(rollback.kept_len);
        self.kept_aliases.truncate(rollback.kept_aliases_len);

        self.render_callbacks
            .retain(|pass_id, _| (pass_id.0 as usize) < rollback.pass_count);
        self.compute_callbacks
            .retain(|pass_id, _| (pass_id.0 as usize) < rollback.pass_count);
        self.render_world_callbacks
            .retain(|pass_id, _| (pass_id.0 as usize) < rollback.pass_count);
        self.compute_world_callbacks
            .retain(|pass_id, _| (pass_id.0 as usize) < rollback.pass_count);
    }
}
