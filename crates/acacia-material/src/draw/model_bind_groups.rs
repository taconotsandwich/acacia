use super::*;

struct ModelBindGroupEntry {
    buffer: BufferHandle,
    bind_group: BindGroupHandle,
    layout: BindGroupLayoutHandle,
    upload_snapshot: crate::upload_snapshot::UploadSnapshot,
    motion: ModelMotion,
}

/// An entity's model matrix in the last store frame it was drawn in, and in
/// the frame before.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ModelMotion {
    /// The model matrix of the store frame `frame`.
    current: Mat4,
    /// The model matrix of the frame before `frame`, or `current` when the
    /// entity was not drawn then.
    previous: Mat4,
    /// The last store frame the entity was drawn in.
    frame: u64,
}

impl ModelMotion {
    /// An entity first drawn in `frame`, which has no motion.
    fn new(model_matrix: Mat4, frame: u64) -> Self {
        Self {
            current: model_matrix,
            previous: model_matrix,
            frame,
        }
    }

    /// The motion once the entity is drawn with `model_matrix` in `frame`. A
    /// later camera of the same frame keeps the frame's previous matrix; an
    /// entity not drawn the frame before has no motion.
    fn drawn(self, model_matrix: Mat4, frame: u64) -> Self {
        let previous = if self.frame == frame {
            self.previous
        } else if self.frame + 1 == frame {
            self.current
        } else {
            model_matrix
        };
        Self {
            current: model_matrix,
            previous,
            frame,
        }
    }

    fn teleported(self, destination: Mat4, frame: u64) -> Self {
        if self.frame + 1 == frame {
            Self::new(destination, self.frame)
        } else {
            self
        }
    }

    fn is_moving(&self) -> bool {
        self.current != self.previous
    }

    /// Whether no camera drew the entity in `frame` or the frame before.
    fn is_stale(&self, frame: u64) -> bool {
        self.frame + 1 < frame
    }

    /// The model binding's buffer: the matrix, then the previous frame's.
    fn matrices(&self) -> [[f32; 16]; 2] {
        [self.current.to_cols_array(), self.previous.to_cols_array()]
    }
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
///
/// Each binding's buffer holds the entity's model matrix and, after it, the
/// matrix of the frame before, so a pass can tell how far the entity moved.
/// Shaders that bind only a `mat4x4<f32>` read the first.
pub struct ModelBindGroupStore {
    entries: HashMap<Entity, ModelBindGroupEntry>,
    instances: Option<BufferHandle>,
    frame: u64,
}

impl Resource for ModelBindGroupStore {}

impl ModelBindGroupStore {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            instances: None,
            frame: 0,
        }
    }

    /// Start a frame: the matrices given from now on are this frame's, and
    /// the ones given before become the previous frame's.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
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
        let frame = self.frame;
        let motion = self.entries.get(&entity).map_or_else(
            || ModelMotion::new(*model_matrix, frame),
            |entry| entry.motion.drawn(*model_matrix, frame),
        );
        let data = motion.matrices();
        if let Some(entry) = self.entries.get_mut(&entity) {
            entry.motion = motion;
            if entry
                .upload_snapshot
                .queue_if_changed(uploads, buffers, entry.buffer, 0, bytemuck::bytes_of(&data))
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
            create_model_binding(gpu, buffers, bind_groups, layout, &data, instances);
        let mut upload_snapshot = crate::upload_snapshot::UploadSnapshot::default();
        upload_snapshot.update(bytemuck::bytes_of(&data));
        self.entries.insert(
            entity,
            ModelBindGroupEntry {
                buffer,
                bind_group,
                layout,
                upload_snapshot,
                motion,
            },
        );
        bind_group
    }

    pub(crate) fn reset_previous_model_matrix(&mut self, entity: Entity, destination: Mat4) {
        if let Some(entry) = self.entries.get_mut(&entity) {
            entry.motion = entry.motion.teleported(destination, self.frame);
        }
    }

    /// Whether the entity's model matrix this frame differs from the one it
    /// was drawn with the frame before.
    pub fn is_moving(&self, entity: Entity) -> bool {
        self.entries
            .get(&entity)
            .is_some_and(|entry| entry.motion.is_moving())
    }

    /// Previous transform for another writer of this renderable, in this frame.
    pub fn previous_model_matrix(&self, entity: Entity, current: Mat4) -> Mat4 {
        self.entries.get(&entity).map_or(current, |entry| {
            entry.motion.drawn(current, self.frame).previous
        })
    }

    /// Apply the same history to camera-collected GPU instance records.
    pub fn update_instance_history(&self, instances: &mut InstanceBuffer) {
        let previous = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.motion.frame == self.frame)
            .map(|(entity, entry)| (entity.index(), entry.motion.previous.to_cols_array_2d()))
            .collect();
        instances.set_previous_models(&previous);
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

    /// Release the bindings of the entities not in `live_entities` that no
    /// camera drew this frame or the frame before. Each camera passes its own
    /// live set, so a binding another camera drew stays, and keeps the
    /// matrix its motion is measured from.
    pub fn cleanup_stale(
        &mut self,
        live_entities: &HashSet<Entity>,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
    ) -> usize {
        let frame = self.frame;
        let stale = self
            .entries
            .iter()
            .filter(|(entity, entry)| {
                !live_entities.contains(entity) && entry.motion.is_stale(frame)
            })
            .map(|(entity, _)| *entity)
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
            entries: &acacia_render3d::MODEL_BIND_GROUP_LAYOUT_ENTRIES,
        },
    )
}

/// Create a model matrix buffer and bind group for a single draw command,
/// whose previous frame's matrix is the same.
pub fn create_model_bind_group(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    layout: BindGroupLayoutHandle,
    model_matrix: &Mat4,
    instances: BufferHandle,
) -> (BufferHandle, BindGroupHandle) {
    let data = ModelMotion::new(*model_matrix, 0).matrices();
    create_model_binding(gpu, buffers, bind_groups, layout, &data, instances)
}

fn create_model_binding(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    layout: BindGroupLayoutHandle,
    data: &[[f32; 16]; 2],
    instances: BufferHandle,
) -> (BufferHandle, BindGroupHandle) {
    let buffer = buffers.create_init(
        gpu,
        "model_matrix",
        bytemuck::bytes_of(data),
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

#[cfg(test)]
#[path = "../tests/draw/model_bind_groups/mod.rs"]
mod tests;
