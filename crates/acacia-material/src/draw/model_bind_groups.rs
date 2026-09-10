use super::*;

struct ModelBindGroupEntry {
    buffer: BufferHandle,
    bind_group: BindGroupHandle,
    layout: BindGroupLayoutHandle,
    upload_snapshot: crate::upload_snapshot::UploadSnapshot,
}

/// The GPU-side stores `ModelBindGroupStore::get_or_update` writes through.
pub struct ModelBindGroupUpdateResources<'a> {
    pub gpu: &'a GpuDevice,
    pub buffers: &'a mut BufferStore,
    pub uploads: &'a mut FrameUploadBatch,
    pub bind_groups: &'a mut BindGroupStore,
    pub instances: BufferHandle,
}

/// Reusable per-entity model matrix GPU bindings.
pub struct ModelBindGroupStore {
    entries: HashMap<Entity, ModelBindGroupEntry>,
    instances: Option<BufferHandle>,
}

impl Resource for ModelBindGroupStore {}

impl ModelBindGroupStore {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            instances: None,
        }
    }

    pub fn get_or_update(
        &mut self,
        entity: Entity,
        resources: ModelBindGroupUpdateResources<'_>,
        layout: BindGroupLayoutHandle,
        model_matrix: &Mat4,
    ) -> BindGroupHandle {
        let ModelBindGroupUpdateResources {
            gpu,
            buffers,
            uploads,
            bind_groups,
            instances,
        } = resources;
        if let Some(entry) = self.entries.get_mut(&entity) {
            let cols = model_matrix.to_cols_array_2d();
            let data = bytemuck::bytes_of(&cols);
            if entry
                .upload_snapshot
                .queue_if_changed(uploads, buffers, entry.buffer, 0, data)
                .is_ok()
            {
                return entry.bind_group;
            }
        }

        if let Some(entry) = self.entries.remove(&entity) {
            let _ = buffers.destroy(entry.buffer);
            let _ = bind_groups.destroy_group(entry.bind_group);
        }

        let (buffer, bind_group) =
            create_model_bind_group(gpu, buffers, bind_groups, layout, model_matrix, instances);
        let mut upload_snapshot = crate::upload_snapshot::UploadSnapshot::default();
        upload_snapshot.update(bytemuck::bytes_of(&model_matrix.to_cols_array_2d()));
        self.entries.insert(
            entity,
            ModelBindGroupEntry {
                buffer,
                bind_group,
                layout,
                upload_snapshot,
            },
        );
        bind_group
    }

    pub fn rebind_instances(
        &mut self,
        gpu: &GpuDevice,
        buffers: &BufferStore,
        bind_groups: &mut BindGroupStore,
        instances: BufferHandle,
    ) -> Result<(), acacia_gpu::GpuError> {
        if self.instances == Some(instances) {
            return Ok(());
        }
        let textures = TextureStore::new();
        let samplers = SamplerCache::new();
        for entry in self.entries.values() {
            bind_groups.replace_group(
                entry.bind_group,
                gpu,
                entry.layout,
                &model_entries(entry.buffer, instances),
                buffers,
                &textures,
                &samplers,
            )?;
        }
        self.instances = Some(instances);
        Ok(())
    }

    pub fn cleanup_stale(
        &mut self,
        live_entities: &HashSet<Entity>,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
    ) -> usize {
        let stale = self
            .entries
            .keys()
            .copied()
            .filter(|entity| !live_entities.contains(entity))
            .collect::<Vec<_>>();
        let count = stale.len();
        for entity in stale {
            if let Some(entry) = self.entries.remove(&entity) {
                let _ = buffers.destroy(entry.buffer);
                let _ = bind_groups.destroy_group(entry.bind_group);
            }
        }
        count
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for ModelBindGroupStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Create the group-2 layout for a model matrix and shared instance records.
pub fn create_model_bind_group_layout(
    gpu: &GpuDevice,
    bind_groups: &mut BindGroupStore,
) -> BindGroupLayoutHandle {
    bind_groups.create_layout(
        gpu,
        &acacia_gpu::api::BindGroupLayoutDescriptor {
            label: Some("model_matrix"),
            entries: &[
                acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::VERTEX,
                    ty: acacia_gpu::api::BindingType::Buffer {
                        ty: acacia_gpu::api::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                crate::binding_layouts::instance_entries(false)[0].clone(),
            ],
        },
    )
}

/// Create a model matrix buffer and bind group for a single draw command.
pub fn create_model_bind_group(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    layout: BindGroupLayoutHandle,
    model_matrix: &Mat4,
    instances: BufferHandle,
) -> (BufferHandle, BindGroupHandle) {
    let cols = model_matrix.to_cols_array_2d();
    let data = bytemuck::bytes_of(&cols);
    let buffer = buffers.create_init(
        gpu,
        "model_matrix",
        data,
        acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
    );
    let textures = TextureStore::new();
    let samplers = SamplerCache::new();
    let bind_group = bind_groups
        .create_group(
            gpu,
            layout,
            &model_entries(buffer, instances),
            buffers,
            &textures,
            &samplers,
        )
        .expect("failed to create model bind group");
    (buffer, bind_group)
}

fn model_entries(model: BufferHandle, instances: BufferHandle) -> [BindGroupEntry; 2] {
    [
        BindGroupEntry::Buffer {
            binding: 0,
            handle: model,
        },
        BindGroupEntry::Buffer {
            binding: 1,
            handle: instances,
        },
    ]
}
