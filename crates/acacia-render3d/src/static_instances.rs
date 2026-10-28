//! Static instance batches: GPU storage buffers of [`InstanceData`] that stay
//! resident across frames.
//!
//! Geometry that draws many copies of a few meshes and rarely changes (a
//! tilemap chunk, scattered props) inserts its instances once per owner. The
//! upload system copies each inserted entry to its own storage buffer and
//! builds the entry's group-2 bind group: the shared identity model uniform at
//! binding 0 and the entry's buffer at binding 1, in the same layout every 3D
//! material pipeline binds. The material passes then draw each batch's
//! instance range with one draw call.

use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ecs::system::param::{Res, ResMut};
use acacia_ecs::Resource;
use acacia_gpu::api::{
    BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, ShaderStages,
};
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferDescriptor,
    BufferHandle, BufferStore, FrameUploadBatch, GpuDevice, GpuError, SamplerCache, TextureStore,
};
use acacia_loader::Handle;
use acacia_mesh::{BoundingBox, Mesh};
use bytemuck::Zeroable;

use crate::components::MaterialId;
use crate::instance_buffer::InstanceData;

/// The group-2 layout every 3D material pipeline binds: a model-matrix
/// uniform at binding 0 and the instance records at binding 1.
pub const MODEL_BIND_GROUP_LAYOUT_ENTRIES: [BindGroupLayoutEntry; 2] = [
    BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStages::VERTEX,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    },
    BindGroupLayoutEntry {
        binding: 1,
        visibility: ShaderStages::VERTEX,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    },
];

const INSTANCE_DATA_SIZE: u64 = std::mem::size_of::<InstanceData>() as u64;

/// Who owns a set of static instances: an entity and a key the owner picks,
/// such as a tilemap chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StaticInstanceOwner {
    pub entity: Entity,
    pub key: u64,
}

/// A contiguous run of instance records in one owner's buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InstanceRange {
    pub first: u32,
    pub count: u32,
}

impl InstanceRange {
    /// One past the last instance in the range.
    pub fn end(self) -> u32 {
        self.first
            .checked_add(self.count)
            .expect("static instance range overflows")
    }
}

/// One mesh and material drawn for a range of an owner's instances.
#[derive(Clone, Debug)]
pub struct StaticInstanceBatch {
    pub mesh: Handle<Mesh>,
    pub material: MaterialId,
    pub range: InstanceRange,
    /// World-space bounds of every instance in the range.
    pub bounds: BoundingBox,
    pub casts_shadows: bool,
}

/// One drawable batch: its owner, the owner's group-2 bind group, and the
/// batch itself.
#[derive(Clone, Copy, Debug)]
pub struct StaticInstanceDraw<'a> {
    pub owner: StaticInstanceOwner,
    pub model_bind_group: BindGroupHandle,
    pub batch: &'a StaticInstanceBatch,
}

struct PendingUpload {
    instances: Vec<InstanceData>,
    batches: Vec<StaticInstanceBatch>,
}

struct EntryGpu {
    buffer: BufferHandle,
    bind_group: BindGroupHandle,
    capacity: u32,
}

#[derive(Default)]
struct Entry {
    /// The batches whose instances are on the GPU.
    batches: Vec<StaticInstanceBatch>,
    instances: Vec<InstanceData>,
    pending: Option<PendingUpload>,
    gpu: Option<EntryGpu>,
}

struct SharedGpu {
    layout: BindGroupLayoutHandle,
    identity_model: BufferHandle,
}

/// Resource holding every owner's static instances and their GPU buffers.
#[derive(Default)]
pub struct StaticInstanceBatches {
    entries: BTreeMap<StaticInstanceOwner, Entry>,
    retired: Vec<EntryGpu>,
    shared: Option<SharedGpu>,
}

impl Resource for StaticInstanceBatches {}

impl StaticInstanceBatches {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace `owner`'s instances and batches and queue one upload. Until the
    /// upload runs, the owner keeps drawing what it drew before.
    ///
    /// # Panics
    ///
    /// Panics when a batch range reaches past `instances`.
    pub fn insert(
        &mut self,
        owner: StaticInstanceOwner,
        instances: Vec<InstanceData>,
        batches: Vec<StaticInstanceBatch>,
    ) {
        for batch in &batches {
            assert!(
                batch.range.end() as usize <= instances.len(),
                "static instance batch range {:?} reaches past {} instances",
                batch.range,
                instances.len()
            );
        }
        self.entries.entry(owner).or_default().pending = Some(PendingUpload { instances, batches });
    }

    /// Drop `owner`'s entry. Its GPU buffer and bind group are freed by the
    /// next upload. Returns whether the owner had an entry.
    pub fn remove(&mut self, owner: StaticInstanceOwner) -> bool {
        let Some(entry) = self.entries.remove(&owner) else {
            return false;
        };
        self.retired.extend(entry.gpu);
        true
    }

    /// Refresh baked-lighting metadata without changing static geometry or material.
    pub fn set_gi_indices(&mut self, indices: &std::collections::HashMap<u32, u32>) {
        for entry in self.entries.values_mut() {
            let (records, batches) = entry
                .pending
                .as_ref()
                .map_or((&entry.instances, &entry.batches), |pending| {
                    (&pending.instances, &pending.batches)
                });
            let mut updated = records.clone();
            for record in &mut updated {
                record.gi_index = 0;
            }
            for batch in batches {
                let eligible = batch.mesh.get().is_some_and(|mesh| {
                    mesh.lightmap_uvs().is_some_and(|uvs| {
                        uvs.iter()
                            .flatten()
                            .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
                    })
                });
                if !eligible {
                    continue;
                }
                for record in &mut updated[batch.range.first as usize..batch.range.end() as usize] {
                    record.gi_index = indices.get(&record.entity_index).copied().unwrap_or(0);
                }
            }
            if updated
                .iter()
                .zip(records)
                .any(|(updated, original)| updated.gi_index != original.gi_index)
            {
                entry.pending = Some(PendingUpload {
                    instances: updated,
                    batches: batches.clone(),
                });
            }
        }
    }

    pub fn contains(&self, owner: StaticInstanceOwner) -> bool {
        self.entries.contains_key(&owner)
    }

    /// Number of owners with an entry.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of owners whose latest instances are not on the GPU yet.
    pub fn pending_upload_count(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| entry.pending.is_some())
            .count()
    }

    /// Every retained batch, including queued replacements, for asset tracking.
    pub fn batches(&self) -> impl Iterator<Item = &StaticInstanceBatch> {
        self.entries.values().flat_map(|entry| {
            entry.batches.iter().chain(
                entry
                    .pending
                    .iter()
                    .flat_map(|pending| pending.batches.iter()),
            )
        })
    }

    /// Every uploaded batch, in owner order.
    pub fn draws(&self) -> impl Iterator<Item = StaticInstanceDraw<'_>> {
        self.entries.iter().flat_map(|(owner, entry)| {
            let model_bind_group = entry.gpu.as_ref().map(|gpu| gpu.bind_group);
            entry.batches.iter().filter_map(move |batch| {
                Some(StaticInstanceDraw {
                    owner: *owner,
                    model_bind_group: model_bind_group?,
                    batch,
                })
            })
        })
    }

    /// Take every queued upload, marking its batches as the owner's drawn
    /// batches. The GPU upload writes the returned instances.
    pub(crate) fn take_pending(&mut self) -> Vec<(StaticInstanceOwner, Vec<InstanceData>)> {
        self.entries
            .iter_mut()
            .filter_map(|(owner, entry)| {
                let pending = entry.pending.take()?;
                entry.batches = pending.batches;
                entry.instances.clone_from(&pending.instances);
                Some((*owner, pending.instances))
            })
            .collect()
    }

    /// Use the model layout shared by the material pipelines.
    pub fn initialize_gpu(
        &mut self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        layout: BindGroupLayoutHandle,
    ) {
        if let Some(shared) = &self.shared {
            assert_eq!(
                shared.layout, layout,
                "static instances keep their model layout"
            );
        } else {
            self.shared = Some(create_shared_gpu(gpu, buffers, layout));
        }
    }

    /// Free retired GPU objects, then copy every queued entry to its storage
    /// buffer and (re)build its bind group. Returns the number of entries
    /// uploaded.
    pub fn upload(
        &mut self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        uploads: &mut FrameUploadBatch,
        bind_groups: &mut BindGroupStore,
    ) -> Result<usize, GpuError> {
        for retired in self.retired.drain(..) {
            bind_groups.destroy_group(retired.bind_group)?;
            // Earlier frames' command buffers may still reference the buffer.
            buffers.release_handle(retired.buffer)?;
        }

        if self.shared.is_none() {
            return Ok(0);
        }
        let pending = self.take_pending();
        if pending.is_empty() {
            return Ok(0);
        }
        let shared = self
            .shared
            .as_ref()
            .expect("static model layout is initialized");
        for (owner, instances) in &pending {
            let entry = self
                .entries
                .get_mut(owner)
                .expect("a pending upload belongs to a live entry");
            upload_entry(entry, instances, shared, gpu, buffers, uploads, bind_groups)?;
        }
        Ok(pending.len())
    }
}

fn create_shared_gpu(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    layout: BindGroupLayoutHandle,
) -> SharedGpu {
    let identity = glam::Mat4::IDENTITY.to_cols_array_2d();
    let identity_model = buffers.create_init(
        gpu,
        "static_instances_identity_model",
        bytemuck::bytes_of(&identity),
        BufferUsages::UNIFORM,
    );
    SharedGpu {
        layout,
        identity_model,
    }
}

#[allow(clippy::too_many_arguments)]
fn upload_entry(
    entry: &mut Entry,
    instances: &[InstanceData],
    shared: &SharedGpu,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    uploads: &mut FrameUploadBatch,
    bind_groups: &mut BindGroupStore,
) -> Result<(), GpuError> {
    // A storage binding needs at least one record, even for an empty entry.
    let zeroed = [InstanceData::zeroed()];
    let records: &[InstanceData] = if instances.is_empty() {
        &zeroed
    } else {
        instances
    };
    let needed = records.len() as u32;

    if let Some(current) = entry.gpu.as_ref().filter(|gpu| gpu.capacity >= needed) {
        return uploads.write(buffers, current.buffer, 0, bytemuck::cast_slice(records));
    }

    let capacity = needed.next_power_of_two();
    let buffer = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "static_instances",
            size: u64::from(capacity) * INSTANCE_DATA_SIZE,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        },
    );
    uploads.write(buffers, buffer, 0, bytemuck::cast_slice(records))?;
    let group_entries = [
        BindGroupEntry::Buffer {
            binding: 0,
            handle: shared.identity_model,
        },
        BindGroupEntry::Buffer {
            binding: 1,
            handle: buffer,
        },
    ];
    let textures = TextureStore::new();
    let samplers = SamplerCache::new();
    match entry.gpu.as_mut() {
        Some(current) => {
            bind_groups.replace_group(
                current.bind_group,
                gpu,
                shared.layout,
                &group_entries,
                buffers,
                &textures,
                &samplers,
            )?;
            // Earlier frames' command buffers may still reference the buffer.
            buffers.release_handle(current.buffer)?;
            current.buffer = buffer;
            current.capacity = capacity;
        }
        None => {
            let bind_group = bind_groups.create_group(
                gpu,
                shared.layout,
                &group_entries,
                buffers,
                &textures,
                &samplers,
            )?;
            entry.gpu = Some(EntryGpu {
                buffer,
                bind_group,
                capacity,
            });
        }
    }
    Ok(())
}

/// PreRender system that uploads queued static instances. Material draw
/// collection runs after it, so a batch inserted before PreRender draws in
/// the same frame.
pub fn upload_static_instance_batches_system(
    gpu: Option<Res<'_, GpuDevice>>,
    buffers: Option<ResMut<'_, BufferStore>>,
    uploads: Option<ResMut<'_, FrameUploadBatch>>,
    bind_groups: Option<ResMut<'_, BindGroupStore>>,
    batches: Option<ResMut<'_, StaticInstanceBatches>>,
) {
    let (Some(gpu), Some(mut buffers), Some(mut uploads), Some(mut bind_groups), Some(mut batches)) =
        (gpu, buffers, uploads, bind_groups, batches)
    else {
        return;
    };
    batches
        .upload(&gpu, &mut buffers, &mut uploads, &mut bind_groups)
        .expect("failed to upload static instance batches");
}

#[cfg(test)]
#[path = "tests/static_instances/mod.rs"]
mod tests;
