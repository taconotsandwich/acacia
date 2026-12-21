//! Static instance batches: [`InstanceData`] records that stay resident in the
//! instance table across frames.
//!
//! Geometry that draws many copies of a few meshes and rarely changes (a
//! tilemap chunk, scattered props) inserts its instances once per owner. The
//! upload system writes each inserted entry into a contiguous range of the
//! [`InstanceTable`], stamped with the owner's render layers. The material
//! passes then draw each batch's slots with one draw call.

use std::collections::BTreeMap;

use acacia_core::{Aabb3D, Entity};
use acacia_ecs::{Resource, World};
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use glam::Mat4;

use crate::components::MaterialId;
use crate::instance_buffer::InstanceData;
use crate::instance_table::{InstanceTable, layer_mask, upload_instance_table};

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
    pub material: MaterialId,
    pub range: InstanceRange,
    /// World-space bounds of every instance in the range.
    pub bounds: Aabb3D,
    pub casts_shadows: bool,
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
    instances: Vec<InstanceData>,
    batches: Vec<StaticInstanceBatch>,
}

#[derive(Default)]
struct Entry {
    /// The batches whose instances are in the table.
    batches: Vec<StaticInstanceBatch>,
    instances: Vec<InstanceData>,
    pending: Option<PendingUpload>,
    /// The table slots holding `instances`, once uploaded.
    range: Option<InstanceRange>,
}

/// Resource holding every owner's static instances and their table ranges.
#[derive(Default)]
pub struct StaticInstanceBatches {
    entries: BTreeMap<StaticInstanceOwner, Entry>,
    retired: Vec<InstanceRange>,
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

    /// Drop `owner`'s entry. Its table slots are freed by the next upload.
    /// Returns whether the owner had an entry.
    pub fn remove(&mut self, owner: StaticInstanceOwner) -> bool {
        let Some(entry) = self.entries.remove(&owner) else {
            return false;
        };
        self.retired.extend(entry.range);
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
                entry.batches = pending.batches;
                entry.instances.clone_from(&pending.instances);
                Some((*owner, pending.instances))
            })
            .collect()
    }

    /// Free retired ranges, then write every queued entry into its table
    /// range, stamped with its owner's render layers. Returns the number of
    /// entries written.
    pub fn upload(&mut self, table: &mut InstanceTable, layer_mask: impl Fn(Entity) -> u32) -> usize {
        for range in self.retired.drain(..) {
            table.free_range(range);
        }
        let pending = self.take_pending();
        for (owner, mut instances) in pending.iter().cloned() {
            let entry = self
                .entries
                .get_mut(&owner)
                .expect("a pending upload belongs to a live entry");
            let count = instances.len() as u32;
            let range = match entry.range {
                Some(range) if range.count == count => range,
                previous => {
                    if let Some(previous) = previous {
                        table.free_range(previous);
                    }
                    table.allocate_range(count)
                }
            };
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
        }
        pending.len()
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
        let mesh = batch.mesh.get();
        let fallback_center = batch.bounds.center().to_array();
        let fallback_radius = batch.bounds.half_extents().length();
        for record in slice {
            if record.bounds_radius > 0.0 && record.bounds_radius.is_finite() {
                continue;
            }
            if let Some(mesh) = mesh.as_deref() {
                let model = Mat4::from_cols_array_2d(&record.model_matrix);
                let center = model.transform_point3(mesh.bounds().center());
                let max_scale = model
                    .x_axis
                    .truncate()
                    .length()
                    .max(model.y_axis.truncate().length())
                    .max(model.z_axis.truncate().length());
                record.bounds_center = center.to_array();
                record.bounds_radius = mesh.bounds().half_extents().length() * max_scale;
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
    if let Some(mut batches) = world.remove_resource::<StaticInstanceBatches>() {
        if let Some(mut table) = world.remove_resource::<InstanceTable>() {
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
