//! The persistent instance table: one [`InstanceData`] record per renderable
//! 3D entity and per static instance, resident in one GPU storage buffer
//! across frames.
//!
//! Every 3D draw reads its record by instance index: an entity's draw covers
//! its slot, a static batch its range. [`sync_instance_table`] rewrites only
//! the records whose entity changed since the last frame, plus the record of
//! an entity the frame after it stops moving, so the previous model matrix
//! the motion pass reads settles. A record also reads what no component write
//! reports: the payload of the mesh it selects and the entity's vertex
//! override. The sync builds it again while that mesh has not loaded, when an
//! asset event reloads, unloads or removes a mesh it reads, and when the
//! override appears or goes. Billboards store their world center, extents
//! and `INSTANCE_FLAG_BILLBOARD`, and the vertex shader orients them per view.
//!
//! A free slot is all zeros: its layer mask is empty, so no view draws it.

use acacia_core::engine::EntityBits;
use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::{ChangeReader, Resource};
use acacia_gpu::{
    BindGroupStore, BufferStore, CachedBindGroupEntry, FrameUploadBatch, GpuBindGroupId, GpuBindGroupLayoutId,
    GpuBufferId, GpuDevice, GpuError, SamplerCache, TextureStore,
};
use acacia_rhi::BufferDescriptor;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, ShaderStages,
};
use bytemuck::Zeroable;
use glam::{Mat4, Vec2, Vec3};

use crate::instance_buffer::{
    InstanceData, billboard_extents, billboard_instance_matrix, instance_low_flags, pack_instance_flags,
};
use crate::static_instances::InstanceRange;

mod sync;

pub(crate) use sync::layer_mask;
pub use sync::{InstanceTableRemovals, install_instance_table, sync_instance_table, upload_instance_table};

/// The group-2 layout every 3D material pipeline binds: the shared object
/// uniform override table at binding 0 (fragment) and the instance records at
/// binding 1 (vertex), indexed by instance index.
pub const INSTANCE_TABLE_LAYOUT_ENTRIES: [BindGroupLayoutEntry; 2] = [
    BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: true },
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
const MIN_CAPACITY: u32 = 256;

/// Create the instance table layout the material pipelines share.
pub fn create_instance_table_layout(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> GpuBindGroupLayoutId {
    bind_groups.create_layout(
        gpu,
        &BindGroupLayoutDescriptor::new(INSTANCE_TABLE_LAYOUT_ENTRIES.to_vec()).with_label("instance_table"),
    )
}

/// Bind `records` with the instance table layout, for draws made outside a
/// world's table. An empty slice binds one zeroed record.
pub fn create_instance_records_binding(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    layout: GpuBindGroupLayoutId,
    records: &[InstanceData],
) -> Result<(GpuBufferId, GpuBindGroupId), GpuError> {
    let zeroed = [InstanceData::zeroed()];
    let records = if records.is_empty() { &zeroed } else { records };
    let buffer = buffers.create_init(
        gpu,
        "instance_records",
        bytemuck::cast_slice(records),
        BufferUsages::STORAGE,
    );
    let group = create_group(gpu, buffers, bind_groups, layout, buffer, None)?;
    Ok((buffer, group))
}

fn create_group(
    gpu: &GpuDevice,
    buffers: &BufferStore,
    bind_groups: &mut BindGroupStore,
    layout: GpuBindGroupLayoutId,
    buffer: GpuBufferId,
    override_buffer: Option<GpuBufferId>,
) -> Result<GpuBindGroupId, GpuError> {
    bind_groups.create_group(
        gpu,
        layout,
        &[
            CachedBindGroupEntry::Buffer {
                binding: 0,
                handle: override_buffer.unwrap_or(buffer),
            },
            CachedBindGroupEntry::Buffer {
                binding: 1,
                handle: buffer,
            },
        ],
        buffers,
        &TextureStore::new(),
        &SamplerCache::new(),
    )
}

fn replace_group(
    gpu: &GpuDevice,
    buffers: &BufferStore,
    bind_groups: &mut BindGroupStore,
    table: &TableGpu,
) -> Result<(), GpuError> {
    bind_groups.replace_group(
        table.bind_group,
        gpu,
        table.layout,
        &[
            CachedBindGroupEntry::Buffer {
                binding: 0,
                handle: table.override_buffer.unwrap_or(table.buffer),
            },
            CachedBindGroupEntry::Buffer {
                binding: 1,
                handle: table.buffer,
            },
        ],
        buffers,
        &TextureStore::new(),
        &SamplerCache::new(),
    )
}

fn create_table_buffer(gpu: &GpuDevice, buffers: &mut BufferStore, capacity: u32) -> GpuBufferId {
    buffers.create(gpu, &table_buffer_descriptor(capacity))
}

pub(crate) fn table_buffer_descriptor(capacity: u32) -> BufferDescriptor {
    BufferDescriptor::labeled(
        "instance_table",
        u64::from(capacity) * INSTANCE_DATA_SIZE,
        BufferUsages::STORAGE
            .union(BufferUsages::COPY_DST)
            .union(BufferUsages::COPY_SRC),
    )
}

/// What a slot holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SlotKind {
    Free,
    /// An entity its transform places.
    Mesh(Entity),
    /// A camera-facing entity with its authored quad size, oriented in the vertex shader.
    Billboard {
        entity: Entity,
        size: Vec2,
    },
    /// One instance of a static batch's range.
    Static,
    /// The incoming LOD level of a crossfading entity.
    Crossfade(Entity),
}

#[derive(Clone, Copy)]
struct EntitySlots {
    entity: Entity,
    primary: u32,
    crossfade: Option<u32>,
}

struct TableGpu {
    layout: GpuBindGroupLayoutId,
    buffer: GpuBufferId,
    override_buffer: Option<GpuBufferId>,
    bind_group: GpuBindGroupId,
    capacity: u32,
}

/// Resource holding every instance record, its CPU mirror and its GPU buffer.
pub struct InstanceTable {
    records: Vec<InstanceData>,
    kinds: Vec<SlotKind>,
    /// The slot of each entity, by entity index.
    entity_slots: Vec<Option<EntitySlots>>,
    /// The `ObjectUniformTable` slot of each entity, by entity index, kept
    /// across syncs and inactive-to-active transitions.
    override_slots: Vec<Option<(Entity, u32)>>,
    /// Latest resident GPU buffer of [`crate::ObjectUniformTable`].
    override_buffer: Option<GpuBufferId>,
    free_slots: Vec<u32>,
    free_ranges: Vec<InstanceRange>,
    dirty: Vec<u32>,
    dirty_flags: Vec<bool>,
    /// Entity slots whose previous model matrix differs from the current one.
    movers: Vec<u32>,
    /// Entities whose record was built before the mesh it selects loaded.
    unloaded: Vec<Entity>,
    /// Entities that held a vertex override at the last sync.
    overridden: HashSet<Entity>,
    /// Last observed [`crate::RuntimeMeshRegistry::change_revision`].
    runtime_mesh_revision: u64,
    /// Maximum slots the active GPU device's storage buffer binding limit
    /// allows (`u32::MAX` when no GPU device is attached).
    max_slots: u32,
    reader: ChangeReader,
    gpu: Option<TableGpu>,
}

impl Resource for InstanceTable {}

impl Default for InstanceTable {
    fn default() -> Self {
        Self::new()
    }
}

impl InstanceTable {
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
            kinds: Vec::new(),
            entity_slots: Vec::new(),
            override_slots: Vec::new(),
            override_buffer: None,
            free_slots: Vec::new(),
            free_ranges: Vec::new(),
            dirty: Vec::new(),
            dirty_flags: Vec::new(),
            movers: Vec::new(),
            unloaded: Vec::new(),
            overridden: HashSet::new(),
            runtime_mesh_revision: 0,
            max_slots: u32::MAX,
            reader: ChangeReader::from_start(),
            gpu: None,
        }
    }

    /// Maximum instance records a storage buffer can bind under the given
    /// device limits.
    pub(crate) fn max_slots_for_limits(max_storage_buffer_binding_size: u64, max_buffer_size: u64) -> u32 {
        let max_bytes = max_storage_buffer_binding_size.min(max_buffer_size);
        u32::try_from(max_bytes / INSTANCE_DATA_SIZE).unwrap_or(u32::MAX)
    }

    /// Maximum slots the active GPU device allows (`u32::MAX` without a GPU).
    pub(crate) fn max_slots(&self) -> u32 {
        self.max_slots
    }

    /// Record the active GPU device's slot ceiling for range allocation and
    /// upload planning.
    pub(crate) fn set_max_slots(&mut self, max_slots: u32) {
        self.max_slots = max_slots;
    }

    /// Number of slots, free ones included.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Number of entities holding a slot.
    pub fn entity_count(&self) -> usize {
        self.entity_slots.iter().flatten().count()
    }

    /// The CPU mirror of every slot.
    pub fn records(&self) -> &[InstanceData] {
        &self.records
    }

    pub fn record(&self, slot: u32) -> &InstanceData {
        &self.records[slot as usize]
    }

    /// The slot holding `entity`'s record, if it has one.
    pub fn slot_of(&self, entity: Entity) -> Option<u32> {
        self.entity_slots
            .get(entity.index() as usize)
            .copied()
            .flatten()
            .and_then(|entry| (entry.entity == entity).then_some(entry.primary))
    }

    /// The secondary slot holding `entity`'s incoming LOD crossfade record,
    /// if it is currently crossfading.
    pub fn crossfade_slot_of(&self, entity: Entity) -> Option<u32> {
        self.entity_slots
            .get(entity.index() as usize)
            .copied()
            .flatten()
            .and_then(|entry| (entry.entity == entity).then_some(entry.crossfade).flatten())
    }

    /// Configure a crossfading mesh entity's outgoing primary slot with
    /// `factor` and allocate or update its incoming LOD slot with `-factor`,
    /// returning the incoming slot.
    pub fn set_crossfade(&mut self, entity: Entity, factor: f32) -> Option<u32> {
        let entry = self
            .entity_slots
            .get(entity.index() as usize)
            .copied()
            .flatten()
            .filter(|entry| entry.entity == entity)?;
        if !matches!(self.kinds[entry.primary as usize], SlotKind::Mesh(_)) {
            return None;
        }
        let mut outgoing = self.records[entry.primary as usize];
        outgoing.crossfade_factor = factor;
        self.store(entry.primary, outgoing);
        let crossfade_slot = match entry.crossfade {
            Some(slot) => slot,
            None => {
                let slot = match self.free_slots.pop() {
                    Some(slot) => slot,
                    None => self.grow(1),
                };
                self.kinds[slot as usize] = SlotKind::Crossfade(entity);
                self.entity_slots[entity.index() as usize]
                    .as_mut()
                    .expect("live entity entry")
                    .crossfade = Some(slot);
                slot
            }
        };
        let mut incoming = outgoing;
        incoming.lod_level = outgoing.lod_level.saturating_add(1);
        incoming.crossfade_factor = -factor;
        self.store(crossfade_slot, incoming);
        Some(crossfade_slot)
    }

    /// Reset `entity`'s primary `crossfade_factor` to zero and free any
    /// secondary incoming LOD slot.
    pub fn clear_crossfade(&mut self, entity: Entity) {
        let Some(entry) = self
            .entity_slots
            .get(entity.index() as usize)
            .copied()
            .flatten()
            .filter(|entry| entry.entity == entity)
        else {
            return;
        };
        if self.records[entry.primary as usize].crossfade_factor != 0.0 {
            let mut record = self.records[entry.primary as usize];
            record.crossfade_factor = 0.0;
            self.store(entry.primary, record);
        }
        if let Some(slot) = entry.crossfade {
            self.entity_slots[entity.index() as usize]
                .as_mut()
                .expect("live entity entry")
                .crossfade = None;
            self.kinds[slot as usize] = SlotKind::Free;
            self.store(slot, InstanceData::zeroed());
            self.free_slots.push(slot);
        }
    }

    /// True when the slot's model matrix differs from the previous frame's.
    pub fn is_moving(&self, slot: u32) -> bool {
        let record = &self.records[slot as usize];
        record.model_matrix != record.previous_model_matrix
    }

    /// Number of slots written since the last upload.
    pub fn pending_upload_count(&self) -> usize {
        self.dirty.len()
    }

    /// The table's group-2 bind group, once its GPU buffer exists.
    pub fn bind_group(&self) -> Option<GpuBindGroupId> {
        self.gpu.as_ref().map(|gpu| gpu.bind_group)
    }

    /// The table's GPU buffer, once it exists.
    pub fn buffer(&self) -> Option<GpuBufferId> {
        self.gpu.as_ref().map(|gpu| gpu.buffer)
    }

    /// Set a slot's baked-indirect row.
    pub fn set_gi(&mut self, slot: u32, gi_index: u32) {
        let mut record = self.records[slot as usize];
        record.gi_index = gi_index;
        self.store(slot, record);
    }

    /// The `ObjectUniformTable` slot recorded for `entity`, or `0` when none
    /// is assigned.
    pub fn override_slot_of(&self, entity: Entity) -> u32 {
        self.override_slots
            .get(entity.index() as usize)
            .copied()
            .flatten()
            .and_then(|(owner, slot)| (owner == entity).then_some(slot))
            .unwrap_or(0)
    }

    /// Record `entity`'s `ObjectUniformTable` slot (`0` to clear) and stamp it
    /// into its live primary and crossfade instance records, if any.
    pub fn set_override_slot(&mut self, entity: Entity, override_slot: u32) {
        let index = entity.index() as usize;
        if override_slot == 0 {
            if self
                .override_slots
                .get(index)
                .copied()
                .flatten()
                .is_some_and(|(owner, _)| owner == entity)
            {
                self.override_slots[index] = None;
            }
        } else {
            if self.override_slots.len() <= index {
                self.override_slots.resize(index + 1, None);
            }
            self.override_slots[index] = Some((entity, override_slot));
        }

        let Some(entry) = self
            .entity_slots
            .get(index)
            .copied()
            .flatten()
            .filter(|entry| entry.entity == entity)
        else {
            return;
        };
        let mut primary = self.records[entry.primary as usize];
        primary.flags = pack_instance_flags(instance_low_flags(primary.flags), override_slot);
        self.store(entry.primary, primary);
        if let Some(crossfade) = entry.crossfade {
            let mut secondary = self.records[crossfade as usize];
            secondary.flags = pack_instance_flags(instance_low_flags(secondary.flags), override_slot);
            self.store(crossfade, secondary);
        }
    }

    /// Update the override uniform buffer bound at `@group(2) @binding(0)`
    /// when the table's group-2 bind group is created or refreshed.
    pub fn set_override_buffer(&mut self, buffer: Option<GpuBufferId>) {
        self.override_buffer = buffer;
    }

    /// Reserve `count` contiguous slots for static instances, returning `None`
    /// without mutating the table when the allocation would exceed
    /// [`Self::max_slots`].
    pub(crate) fn try_allocate_range(&mut self, count: u32) -> Option<InstanceRange> {
        if count == 0 {
            return Some(InstanceRange::default());
        }
        let first = match self.free_ranges.iter().position(|range| {
            range.count >= count && range.first.checked_add(count).is_some_and(|end| end <= self.max_slots)
        }) {
            Some(index) => {
                let range = &mut self.free_ranges[index];
                let first = range.first;
                range.first += count;
                range.count -= count;
                if range.count == 0 {
                    self.free_ranges.remove(index);
                }
                first
            }
            None => {
                if let Some(tail) = self
                    .free_ranges
                    .last()
                    .copied()
                    .filter(|range| range.end() as usize == self.records.len())
                {
                    let extra = count - tail.count;
                    let needed = self.records.len().checked_add(extra as usize)?;
                    if needed > self.max_slots as usize {
                        return None;
                    }
                    self.free_ranges.pop();
                    self.grow(extra);
                    tail.first
                } else {
                    let needed = self.records.len().checked_add(count as usize)?;
                    if needed > self.max_slots as usize {
                        return None;
                    }
                    self.grow(count)
                }
            }
        };
        let range = InstanceRange { first, count };
        self.kinds[first as usize..range.end() as usize].fill(SlotKind::Static);
        Some(range)
    }

    /// Reserve `count` contiguous slots for static instances.
    pub fn allocate_range(&mut self, count: u32) -> InstanceRange {
        self.try_allocate_range(count)
            .expect("instance table exceeds max_slots")
    }

    /// Return a static range's slots, cleared, coalescing adjacent free ranges
    /// so repeated resizes reuse space without leaking fragments.
    pub fn free_range(&mut self, range: InstanceRange) {
        if range.count == 0 {
            return;
        }
        for slot in range.first..range.end() {
            self.kinds[slot as usize] = SlotKind::Free;
            self.store(slot, InstanceData::zeroed());
        }
        let pos = self
            .free_ranges
            .partition_point(|existing| existing.first < range.first);
        let merge_left = pos > 0 && self.free_ranges[pos - 1].end() == range.first;
        let merge_right = pos < self.free_ranges.len() && range.end() == self.free_ranges[pos].first;
        match (merge_left, merge_right) {
            (true, true) => {
                let right = self.free_ranges.remove(pos);
                self.free_ranges[pos - 1].count += range.count + right.count;
            }
            (true, false) => {
                self.free_ranges[pos - 1].count += range.count;
            }
            (false, true) => {
                let next = &mut self.free_ranges[pos];
                next.first = range.first;
                next.count += range.count;
            }
            (false, false) => {
                self.free_ranges.insert(pos, range);
            }
        }
    }

    /// Write consecutive records from `first`.
    pub fn write_range(&mut self, first: u32, records: &[InstanceData]) {
        for (slot, record) in (first..).zip(records) {
            self.store(slot, *record);
        }
    }

    /// Stamp the render layers of every slot in `range`.
    pub fn set_layer_mask(&mut self, range: InstanceRange, layer_mask: u32) {
        for slot in range.first..range.end() {
            let mut record = self.records[slot as usize];
            record.layer_mask = layer_mask;
            self.store(slot, record);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GpuInitPlan {
    Keep,
    Rebind,
    Create { capacity: u32 },
}

pub(crate) fn plan_gpu_init(
    current_layout: Option<GpuBindGroupLayoutId>,
    next_layout: GpuBindGroupLayoutId,
    record_count: usize,
    max_slots: u32,
) -> GpuInitPlan {
    match current_layout {
        Some(existing) if existing == next_layout => GpuInitPlan::Keep,
        Some(_) => GpuInitPlan::Rebind,
        None => {
            let cap_limit = max_slots.max(1);
            let target = record_count.min(cap_limit as usize);
            let capacity = (acacia_gpu::grow_capacity_pow2(0, target, MIN_CAPACITY as usize) as u32).min(cap_limit);
            GpuInitPlan::Create { capacity }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UploadWrite {
    pub byte_offset: u64,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TableUploadPlan {
    Grow {
        new_capacity: u32,
        record_count: usize,
    },
    Writes {
        writes: Vec<UploadWrite>,
        total_records: usize,
    },
}

pub(crate) fn plan_table_upload(
    capacity: u32,
    record_count: usize,
    max_slots: u32,
    take_runs: impl FnOnce() -> Vec<std::ops::Range<u32>>,
) -> TableUploadPlan {
    let cap_limit = max_slots.max(1);
    let capped_records = record_count.min(cap_limit as usize);
    let needed = capped_records as u32;
    if needed > capacity {
        let new_capacity = (acacia_gpu::grow_capacity_pow2(capacity as usize, capped_records, MIN_CAPACITY as usize)
            as u32)
            .min(cap_limit);
        return TableUploadPlan::Grow {
            new_capacity,
            record_count: capped_records,
        };
    }
    let mut total_records = 0usize;
    let writes = take_runs()
        .into_iter()
        .filter_map(|run| {
            let start = run.start.min(capacity);
            let end = run.end.min(capacity);
            if start >= end {
                return None;
            }
            total_records += (end - start) as usize;
            Some(UploadWrite {
                byte_offset: u64::from(start) * INSTANCE_DATA_SIZE,
                start: start as usize,
                end: end as usize,
            })
        })
        .collect();
    TableUploadPlan::Writes { writes, total_records }
}

impl InstanceTable {
    /// Create the GPU buffer and bind group with `layout`, or rebind the
    /// existing buffer when the pipelines' layout changed. Every record is
    /// written by the next upload.
    pub fn initialize_gpu(
        &mut self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        layout: GpuBindGroupLayoutId,
    ) -> Result<(), GpuError> {
        let limits = gpu.limits();
        self.max_slots = Self::max_slots_for_limits(limits.max_storage_buffer_binding_size, limits.max_buffer_size);
        match plan_gpu_init(
            self.gpu.as_ref().map(|table| table.layout),
            layout,
            self.records.len(),
            self.max_slots,
        ) {
            GpuInitPlan::Keep => Ok(()),
            GpuInitPlan::Rebind => {
                let override_buffer = self.override_buffer;
                let table = self.gpu.as_mut().expect("existing gpu table");
                table.layout = layout;
                table.override_buffer = override_buffer;
                replace_group(gpu, buffers, bind_groups, table)
            }
            GpuInitPlan::Create { capacity } => {
                let buffer = create_table_buffer(gpu, buffers, capacity);
                let bind_group = create_group(gpu, buffers, bind_groups, layout, buffer, self.override_buffer)?;
                self.gpu = Some(TableGpu {
                    layout,
                    buffer,
                    override_buffer: self.override_buffer,
                    bind_group,
                    capacity,
                });
                self.mark_all_dirty();
                Ok(())
            }
        }
    }

    pub(crate) fn mark_all_dirty(&mut self) {
        for slot in 0..self.records.len() as u32 {
            self.mark_dirty(slot);
        }
    }

    /// Queue the records written since the last upload, in contiguous runs.
    /// A table that outgrew its buffer moves to a larger one (capped at the
    /// device's storage binding limit), under the same bind group handle.
    /// Returns the number of records queued.
    pub fn upload(
        &mut self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        uploads: &mut FrameUploadBatch,
        bind_groups: &mut BindGroupStore,
    ) -> Result<usize, GpuError> {
        let limits = gpu.limits();
        self.max_slots = Self::max_slots_for_limits(limits.max_storage_buffer_binding_size, limits.max_buffer_size);
        let Some(table) = self.gpu.as_ref() else {
            return Ok(0);
        };
        let capacity = table.capacity;
        let records_len = self.records.len();
        let max_slots = self.max_slots;
        let override_buffer = self.override_buffer;
        match plan_table_upload(capacity, records_len, max_slots, || self.take_dirty_runs()) {
            TableUploadPlan::Grow {
                new_capacity,
                record_count,
            } => {
                let new_buffer = create_table_buffer(gpu, buffers, new_capacity);
                let table = self.gpu.as_mut().expect("existing gpu table");
                let previous = table.buffer;
                table.buffer = new_buffer;
                table.override_buffer = override_buffer;
                table.capacity = new_capacity;
                replace_group(gpu, buffers, bind_groups, table)?;
                // Earlier frames' command buffers may still reference the buffer.
                buffers.release_handle(previous)?;
                uploads.write(
                    buffers,
                    new_buffer,
                    0,
                    bytemuck::cast_slice(&self.records[..record_count]),
                )?;
                self.mark_uploaded();
                Ok(record_count)
            }
            TableUploadPlan::Writes { writes, total_records } => {
                let table = self.gpu.as_mut().expect("existing gpu table");
                if table.override_buffer != override_buffer {
                    table.override_buffer = override_buffer;
                    replace_group(gpu, buffers, bind_groups, table)?;
                }
                let buffer = table.buffer;
                for write in writes {
                    uploads.write(
                        buffers,
                        buffer,
                        write.byte_offset,
                        bytemuck::cast_slice(&self.records[write.start..write.end]),
                    )?;
                }
                Ok(total_records)
            }
        }
    }

    pub(crate) fn take_dirty_runs(&mut self) -> Vec<std::ops::Range<u32>> {
        self.dirty.sort_unstable();
        let mut runs = Vec::new();
        let mut index = 0;
        while index < self.dirty.len() {
            let first = self.dirty[index];
            let mut end = first + 1;
            index += 1;
            while self.dirty.get(index) == Some(&end) {
                end += 1;
                index += 1;
            }
            runs.push(first..end);
        }
        self.mark_uploaded();
        runs
    }

    /// Forget the written slots, as an upload does.
    pub(crate) fn mark_uploaded(&mut self) {
        for slot in self.dirty.drain(..) {
            self.dirty_flags[slot as usize] = false;
        }
    }

    /// Start a frame: the entities that moved last frame settle, so their
    /// previous matrix is the current one until they move again.
    fn begin_frame(&mut self) {
        for slot in std::mem::take(&mut self.movers) {
            if !matches!(
                self.kinds[slot as usize],
                SlotKind::Mesh(_) | SlotKind::Billboard { .. }
            ) {
                continue;
            }
            let mut record = self.records[slot as usize];
            record.previous_model_matrix = record.model_matrix;
            self.store(slot, record);
        }
    }

    /// The slot for `entity`, allocated when it has none. Returns whether the
    /// slot's history starts fresh: a new slot or a changed kind.
    fn assign(&mut self, entity: Entity, billboard_size: Option<Vec2>) -> (u32, bool) {
        let billboard = billboard_size.is_some();
        let kind = match billboard_size {
            Some(size) => SlotKind::Billboard { entity, size },
            None => SlotKind::Mesh(entity),
        };
        if let Some(entry) = self
            .entity_slots
            .get(entity.index() as usize)
            .copied()
            .flatten()
            .filter(|entry| entry.entity == entity)
        {
            let slot = entry.primary;
            let current = &mut self.kinds[slot as usize];
            let fresh = matches!(current, SlotKind::Billboard { .. }) != billboard;
            *current = kind;
            if fresh && billboard {
                self.clear_crossfade(entity);
            }
            return (slot, fresh);
        }
        let index = entity.index() as usize;
        if let Some(stale) = self.entity_slots.get(index).copied().flatten() {
            self.release(stale.entity);
        }
        let slot = match self.free_slots.pop() {
            Some(slot) => slot,
            None => self.grow(1),
        };
        self.kinds[slot as usize] = kind;
        if self.entity_slots.len() <= index {
            self.entity_slots.resize(index + 1, None);
        }
        self.entity_slots[index] = Some(EntitySlots {
            entity,
            primary: slot,
            crossfade: None,
        });
        (slot, true)
    }

    /// Free `entity`'s slot (and any crossfade slot), if it has one.
    fn release(&mut self, entity: Entity) {
        let Some(entry) = self
            .entity_slots
            .get(entity.index() as usize)
            .copied()
            .flatten()
            .filter(|entry| entry.entity == entity)
        else {
            return;
        };
        self.entity_slots[entity.index() as usize] = None;
        self.kinds[entry.primary as usize] = SlotKind::Free;
        self.store(entry.primary, InstanceData::zeroed());
        self.free_slots.push(entry.primary);
        if let Some(crossfade) = entry.crossfade {
            self.kinds[crossfade as usize] = SlotKind::Free;
            self.store(crossfade, InstanceData::zeroed());
            self.free_slots.push(crossfade);
        }
    }

    /// Reset the motion of a teleported entity so its previous matrix is the
    /// destination.
    fn teleport(&mut self, entity: Entity, destination: Mat4) {
        let Some(slot) = self.slot_of(entity) else {
            return;
        };
        match self.kinds[slot as usize] {
            SlotKind::Mesh(_) => {
                let mut record = self.records[slot as usize];
                record.previous_model_matrix = destination.to_cols_array_2d();
                self.store(slot, record);
                self.track_motion(slot);
            }
            SlotKind::Billboard { size, .. } => {
                let dest_scale = Vec3::new(
                    destination.x_axis.length(),
                    destination.y_axis.length(),
                    destination.z_axis.length(),
                );
                let dest_matrix =
                    billboard_instance_matrix(destination.w_axis.truncate(), billboard_extents(size, dest_scale));
                let mut record = self.records[slot as usize];
                record.previous_model_matrix = dest_matrix.to_cols_array_2d();
                self.store(slot, record);
                self.track_motion(slot);
            }
            SlotKind::Free | SlotKind::Static | SlotKind::Crossfade(_) => {}
        }
    }

    fn track_motion(&mut self, slot: u32) {
        if self.is_moving(slot) {
            self.movers.push(slot);
        }
    }

    /// Append `count` free slots, returning the first.
    fn grow(&mut self, count: u32) -> u32 {
        let first = self.records.len() as u32;
        let len = first.checked_add(count).expect("instance table outgrows u32 slots") as usize;
        self.records.resize(len, InstanceData::zeroed());
        self.kinds.resize(len, SlotKind::Free);
        self.dirty_flags.resize(len, false);
        first
    }

    /// Write a slot's record, marking it for upload when its bytes change.
    fn store(&mut self, slot: u32, record: InstanceData) {
        let current = &mut self.records[slot as usize];
        if bytemuck::bytes_of(current) == bytemuck::bytes_of(&record) {
            return;
        }
        *current = record;
        self.mark_dirty(slot);
    }

    fn mark_dirty(&mut self, slot: u32) {
        let flag = &mut self.dirty_flags[slot as usize];
        if !*flag {
            *flag = true;
            self.dirty.push(slot);
        }
    }
}

#[cfg(test)]
#[path = "tests/instance_table/mod.rs"]
mod tests;
