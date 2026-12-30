//! Static instance batches: [`InstanceData`] records that stay resident in the
//! instance table across frames.
//!
//! Geometry that draws many copies of a few meshes and rarely changes (a
//! tilemap chunk, scattered props) inserts its instances once per owner. The
//! upload system writes each inserted entry into a contiguous range of the
//! [`InstanceTable`], stamped with the owner's render layers. The material
//! passes then draw each batch's slots with one draw call.

use std::collections::BTreeMap;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{Aabb3D, Entity};
use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use glam::{Mat4, Vec3};

use crate::components::MaterialId;
use crate::instance_buffer::InstanceData;
use crate::instance_table::{InstanceTable, layer_mask, upload_instance_table};
use crate::runtime_mesh::RuntimeMeshHandle;
use acacia_core::ShadowCastingMode;

/// Who owns a set of static instances: an entity and a key the owner picks,
/// such as a tilemap chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StaticInstanceOwner {
    pub entity: Entity,
    pub key: u64,
}

/// A contiguous run of instance records: an owner's own, or the table's.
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
    pub runtime_mesh: Option<RuntimeMeshHandle>,
    pub material: MaterialId,
    pub range: InstanceRange,
    /// World-space bounds of every instance in the range.
    pub bounds: Aabb3D,
    pub shadow_casting_mode: ShadowCastingMode,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
    /// True when at least one instance in this batch changed its world transform
    /// this frame so fallback motion passes draw it.
    pub moving: bool,
}

/// One drawable batch: its owner, the owner's first table slot, and the
/// batch itself.
#[derive(Clone, Copy, Debug)]
pub struct StaticInstanceDraw<'a> {
    pub owner: StaticInstanceOwner,
    /// The instance table slot of the owner's first instance.
    pub base: u32,
    pub batch: &'a StaticInstanceBatch,
}

impl StaticInstanceDraw<'_> {
    /// The batch's slots in the instance table.
    pub fn instances(&self) -> InstanceRange {
        InstanceRange {
            first: self.base + self.batch.range.first,
            count: self.batch.range.count,
        }
    }
}

struct PendingUpload {
    reserved_capacity: u32,
    instances: Vec<InstanceData>,
    batches: Vec<StaticInstanceBatch>,
}

#[derive(Default)]
struct Entry {
    /// The batches whose instances are in the table.
    batches: Vec<StaticInstanceBatch>,
    instances: Vec<InstanceData>,
    reserved_capacity: u32,
    pending: Option<PendingUpload>,
    /// The table slots holding `instances`, once uploaded.
    range: Option<InstanceRange>,
}

/// Resource holding every owner's static instances and their table ranges.
#[derive(Default)]
pub struct StaticInstanceBatches {
    entries: BTreeMap<StaticInstanceOwner, Entry>,
    retired: Vec<InstanceRange>,
    /// Owners already reported as exceeding the device's instance-table limit,
    /// keyed by `(requested_count, device_limit)` to avoid per-frame spam.
    overflow_reported: BTreeMap<StaticInstanceOwner, (u32, u32)>,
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
        let reserved_capacity = u32::try_from(instances.len()).expect("static instance count exceeds u32");
        self.insert_reserved(owner, reserved_capacity, instances, batches);
    }

    /// Replace `owner`'s instances and batches while reserving `reserved_capacity`
    /// contiguous [`InstanceTable`] slots. Shrinking or growing the active
    /// `instances` prefix without changing `reserved_capacity` keeps the same
    /// table range with no reallocation.
    ///
    /// # Panics
    ///
    /// Panics when `instances.len() > reserved_capacity` or when a batch range
    /// reaches past `instances`.
    pub fn insert_reserved(
        &mut self,
        owner: StaticInstanceOwner,
        reserved_capacity: u32,
        instances: Vec<InstanceData>,
        batches: Vec<StaticInstanceBatch>,
    ) {
        assert!(
            instances.len() <= reserved_capacity as usize,
            "static instance count {} exceeds reserved capacity {}",
            instances.len(),
            reserved_capacity
        );
        for batch in &batches {
            assert!(
                batch.range.end() as usize <= instances.len(),
                "static instance batch range {:?} reaches past {} instances",
                batch.range,
                instances.len()
            );
        }
        self.entries.entry(owner).or_default().pending = Some(PendingUpload {
            reserved_capacity,
            instances,
            batches,
        });
    }

    /// Drop `owner`'s entry. Its table slots are freed by the next upload.
    /// Returns whether the owner had an entry.
    pub fn remove(&mut self, owner: StaticInstanceOwner) -> bool {
        self.overflow_reported.remove(&owner);
        let Some(entry) = self.entries.remove(&owner) else {
            return false;
        };
        self.retired.extend(entry.range);
        true
    }

    /// Refresh baked-lighting metadata without changing static geometry or material.
    pub fn set_gi_indices(&mut self, indices: &std::collections::HashMap<u32, u32>) {
        for entry in self.entries.values_mut() {
            let (reserved_capacity, records, batches) = entry
                .pending
                .as_ref()
                .map_or((entry.reserved_capacity, &entry.instances, &entry.batches), |pending| {
                    (pending.reserved_capacity, &pending.instances, &pending.batches)
                });
            let mut updated = records.clone();
            for record in &mut updated {
                record.gi_index = 0;
            }
            for batch in batches {
                if batch.runtime_mesh.is_some() {
                    continue;
                }
                let eligible = batch.mesh.get().is_some_and(|mesh| {
                    acacia_mesh::engine::lightmap_uvs(&mesh).is_some_and(|uvs| {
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
                    reserved_capacity,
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

    /// Number of owners whose latest instances are not in the table yet.
    pub fn pending_upload_count(&self) -> usize {
        self.entries.values().filter(|entry| entry.pending.is_some()).count()
    }

    /// Every retained batch, including queued replacements, for asset tracking.
    pub fn batches(&self) -> impl Iterator<Item = &StaticInstanceBatch> {
        self.entries.values().flat_map(|entry| {
            entry
                .batches
                .iter()
                .chain(entry.pending.iter().flat_map(|pending| pending.batches.iter()))
        })
    }

    /// Every uploaded batch, in owner order.
    pub fn draws(&self) -> impl Iterator<Item = StaticInstanceDraw<'_>> {
        self.entries.iter().flat_map(|(owner, entry)| {
            let base = entry.range.map(|range| range.first);
            entry.batches.iter().filter_map(move |batch| {
                Some(StaticInstanceDraw {
                    owner: *owner,
                    base: base?,
                    batch,
                })
            })
        })
    }

    /// Take every queued upload, marking its batches as the owner's drawn
    /// batches. The upload writes the returned instances.
    pub(crate) fn take_pending(&mut self) -> Vec<(StaticInstanceOwner, Vec<InstanceData>)> {
        self.entries
            .iter_mut()
            .filter_map(|(owner, entry)| {
                let pending = entry.pending.take()?;
                entry.reserved_capacity = pending.reserved_capacity;
                entry.batches = pending.batches;
                entry.instances.clone_from(&pending.instances);
                Some((*owner, pending.instances))
            })
            .collect()
    }

    /// Free retired ranges, then write every queued entry into its table
    /// range, stamped with its owner's render layers. An entry whose reserved
    /// slot count does not fit within `table.max_slots()` is left out with one
    /// error log naming the node, count and limit while every other entry keeps
    /// drawing. Returns the number of entries written.
    pub fn upload(&mut self, table: &mut InstanceTable, layer_mask: impl Fn(Entity) -> u32) -> usize {
        for range in self.retired.drain(..) {
            table.free_range(range);
        }
        let max_slots = table.max_slots();
        let mut retries = Vec::new();
        for (&owner, entry) in &mut self.entries {
            if entry.pending.is_some() {
                continue;
            }
            if let Some(range) = entry.range
                && range.end() > max_slots
            {
                table.free_range(range);
                entry.range = None;
                retries.push((owner, Vec::new()));
            } else if entry.range.is_none() {
                retries.push((owner, Vec::new()));
            }
        }
        let mut to_upload = self.take_pending();
        to_upload.extend(retries);
        let mut uploaded = 0usize;
        for (owner, mut instances) in to_upload {
            let entry = self
                .entries
                .get_mut(&owner)
                .expect("an upload entry belongs to a live owner");
            let reserved = entry.reserved_capacity;
            let range = match entry.range {
                Some(range) if range.count == reserved && range.end() <= max_slots => Some(range),
                previous => {
                    if let Some(previous) = previous {
                        table.free_range(previous);
                    }
                    table.try_allocate_range(reserved)
                }
            };
            let Some(range) = range else {
                entry.range = None;
                let key = (reserved, max_slots);
                if self.overflow_reported.get(&owner) != Some(&key) {
                    self.overflow_reported.insert(owner, key);
                    tracing::error!(
                        entity = ?owner.entity,
                        count = reserved,
                        limit = max_slots,
                        "static instance batch exceeds device instance table limit; leaving batch out"
                    );
                }
                continue;
            };
            if instances.is_empty() && !entry.instances.is_empty() {
                instances.clone_from(&entry.instances);
            }
            self.overflow_reported.remove(&owner);
            entry.range = Some(range);
            let mask = layer_mask(owner.entity);
            for record in &mut instances {
                record.layer_mask = mask;
                if record.previous_model_matrix == [[0.0; 4]; 4] {
                    record.previous_model_matrix = record.model_matrix;
                }
            }
            populate_static_instance_bounds(&mut instances, &entry.batches);
            table.write_range(range.first, &instances);
            uploaded += 1;
        }
        uploaded
    }

    /// Stamp `entity`'s render layers on the table slots of every entry it owns.
    pub(crate) fn stamp_layers(&self, entity: Entity, layer_mask: u32, table: &mut InstanceTable) {
        let owners = StaticInstanceOwner { entity, key: 0 }..=StaticInstanceOwner { entity, key: u64::MAX };
        for entry in self.entries.range(owners).map(|(_, entry)| entry) {
            if let Some(range) = entry.range {
                table.set_layer_mask(range, layer_mask);
            }
        }
    }
}

/// Compute a world-space enclosing bounding sphere `(center, radius)` and AABB
/// `(min, max)` for `local_bounds` transformed by `model`, valid for any affine
/// or projective matrix including non-uniform scale combined with rotation.
pub(crate) fn world_bounds_for_matrix(model: Mat4, local_bounds: &Aabb3D) -> (Vec3, f32, Vec3, Vec3) {
    let local_center = local_bounds.center();
    let local_extents = local_bounds.half_extents();
    let x_col = model.x_axis.truncate();
    let y_col = model.y_axis.truncate();
    let z_col = model.z_axis.truncate();
    let is_affine =
        model.x_axis.w == 0.0 && model.y_axis.w == 0.0 && model.z_axis.w == 0.0 && (model.w_axis.w - 1.0).abs() <= 1e-6;

    if is_affine {
        let center = x_col * local_center.x + y_col * local_center.y + z_col * local_center.z + model.w_axis.truncate();
        let world_extents =
            x_col.abs() * local_extents.x + y_col.abs() * local_extents.y + z_col.abs() * local_extents.z;
        let frobenius = (x_col.length_squared() + y_col.length_squared() + z_col.length_squared()).sqrt();
        let radius = world_extents.length().min(local_extents.length() * frobenius);
        return (center, radius, center - world_extents, center + world_extents);
    }

    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for sx in [local_bounds.min.x, local_bounds.max.x] {
        for sy in [local_bounds.min.y, local_bounds.max.y] {
            for sz in [local_bounds.min.z, local_bounds.max.z] {
                let corner = model.transform_point3(Vec3::new(sx, sy, sz));
                if corner.is_finite() {
                    min = min.min(corner);
                    max = max.max(corner);
                }
            }
        }
    }
    if min.is_finite() && max.is_finite() {
        let center = (min + max) * 0.5;
        let radius = (max - center).length();
        (center, radius, min, max)
    } else {
        let origin = model.w_axis.truncate();
        (origin, 0.0, origin, origin)
    }
}

/// Fill world-space bounding spheres for static instances whose caller left
/// `bounds_radius` unset (`<= 0.0`), using each batch's mesh bounds and the
/// instance's model matrix when the mesh is loaded or the batch's bounds
/// otherwise.
pub(crate) fn populate_static_instance_bounds(instances: &mut [InstanceData], batches: &[StaticInstanceBatch]) {
    for batch in batches {
        let start = batch.range.first as usize;
        let end = batch.range.end() as usize;
        let Some(slice) = instances.get_mut(start..end) else {
            continue;
        };
        let mesh = if batch.runtime_mesh.is_some() {
            None
        } else {
            batch.mesh.get()
        };
        let fallback_center = batch.bounds.center().to_array();
        let fallback_radius = batch.bounds.half_extents().length();
        for record in slice {
            if record.bounds_radius > 0.0 && record.bounds_radius.is_finite() {
                continue;
            }
            if let Some(mesh) = mesh.as_deref() {
                let model = Mat4::from_cols_array_2d(&record.model_matrix);
                let (center, radius, _, _) = world_bounds_for_matrix(model, &mesh.bounds());
                record.bounds_center = center.to_array();
                record.bounds_radius = radius;
            } else {
                record.bounds_center = fallback_center;
                record.bounds_radius = fallback_radius;
            }
        }
    }
}

/// PreRender system that writes queued static instances into the instance
/// table and uploads the table's changed records. Material draw collection
/// runs after it, so a batch inserted before PreRender draws in the same
/// frame.
pub fn upload_static_instance_batches_system(world: &mut World) {
    let device_max_slots = world.get_resource::<GpuDevice>().map(|gpu| {
        let limits = gpu.limits();
        InstanceTable::max_slots_for_limits(limits.max_storage_buffer_binding_size, limits.max_buffer_size)
    });
    if let Some(mut batches) = world.remove_resource::<StaticInstanceBatches>() {
        if let Some(mut table) = world.remove_resource::<InstanceTable>() {
            if let Some(max_slots) = device_max_slots {
                table.set_max_slots(max_slots);
            }
            batches.upload(&mut table, |entity| layer_mask(world, entity));
            world.insert_resource(table);
        }
        world.insert_resource(batches);
    }
    upload_instance_table(world);
}

#[cfg(test)]
#[path = "tests/static_instances/mod.rs"]
mod tests;
