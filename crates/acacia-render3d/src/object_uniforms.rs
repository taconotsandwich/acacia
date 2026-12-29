//! Shared GPU storage table for per-object material uniform overrides.
//!
//! Each entity with uniform-only built-in material overrides occupies a
//! contiguous span of 16-byte (`[u32; 4]`) blocks inside one resident GPU
//! storage buffer bound at `@group(2) @binding(0)`. Its starting block index
//! rides in the upper 24 bits of [`crate::InstanceData::flags`], while slot 0
//! stays reserved as a zeroed sentinel meaning "read the shared material
//! uniform buffer at `@group(3) @binding(0)`". Every entity sharing a material
//! with uniform-only overrides therefore keeps the same material bind group
//! and collapses into one draw batch.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::Resource;
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuBufferId, GpuDevice, GpuError};
use acacia_rhi::{BufferDescriptor, BufferUsages};

use crate::instance_buffer::INSTANCE_MAX_OVERRIDE_SLOT;

const BLOCK_BYTES: usize = 16;
const MIN_CAPACITY_BLOCKS: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UniformAllocation {
    slot: u32,
    blocks: u32,
}

struct TableGpu {
    buffer: GpuBufferId,
    capacity_blocks: u32,
}

/// Resident storage buffer of 16-byte uniform override blocks shared across
/// all 3D material passes.
pub struct ObjectUniformTable {
    /// CPU mirror of the storage buffer. Block 0 stays zeroed as the
    /// no-override sentinel so every allocated slot is non-zero.
    data: Vec<[u32; 4]>,
    entries: HashMap<Entity, UniformAllocation>,
    /// Exact-size freelists `(block_count, free_start_slots)`. Built-in
    /// materials only ever request three sizes (3, 8, or 13 blocks).
    free_lists: Vec<(u32, Vec<u32>)>,
    /// Dirty `(start_block, block_count)` spans pending GPU upload.
    dirty: Vec<(u32, u32)>,
    needs_full_upload: bool,
    gpu: Option<TableGpu>,
}

impl Resource for ObjectUniformTable {}

impl Default for ObjectUniformTable {
    fn default() -> Self {
        Self::new()
    }
}

impl ObjectUniformTable {
    pub fn new() -> Self {
        Self {
            data: vec![[0u32; 4]],
            entries: HashMap::new(),
            free_lists: Vec::new(),
            dirty: Vec::new(),
            needs_full_upload: false,
            gpu: None,
        }
    }

    /// Number of entities holding a live uniform override span.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Total 16-byte blocks in the CPU mirror, including the reserved block 0.
    pub fn block_len(&self) -> usize {
        self.data.len()
    }

    /// The starting 16-byte block index assigned to `entity`, if any.
    pub fn slot_of(&self, entity: Entity) -> Option<u32> {
        self.entries.get(&entity).map(|alloc| alloc.slot)
    }

    /// Raw uniform bytes stored for `entity`, if it holds a slot.
    pub fn bytes(&self, entity: Entity) -> Option<&[u8]> {
        let alloc = self.entries.get(&entity)?;
        let start = alloc.slot as usize;
        let end = start + alloc.blocks as usize;
        Some(bytemuck::cast_slice(&self.data[start..end]))
    }

    /// Entities currently holding a slot in the table.
    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.entries.keys().copied()
    }

    /// The resident GPU storage buffer, once at least one upload has created it.
    pub fn gpu_buffer(&self) -> Option<GpuBufferId> {
        self.gpu.as_ref().map(|gpu| gpu.buffer)
    }

    /// Whether an upload pass needs to create, grow, or write to the GPU buffer.
    pub fn has_pending_uploads(&self) -> bool {
        !self.dirty.is_empty() || self.needs_full_upload || (!self.entries.is_empty() && self.gpu.is_none())
    }

    /// Store `bytes` (a non-empty multiple of 16 bytes) for `entity`, returning
    /// its non-zero 16-byte block offset. Returns `None` if allocating would
    /// exceed `max_binding_size` or the 24-bit slot address range.
    pub fn set(&mut self, entity: Entity, bytes: &[u8], max_binding_size: u64) -> Option<u32> {
        if bytes.is_empty() || !bytes.len().is_multiple_of(BLOCK_BYTES) {
            return None;
        }
        let blocks = u32::try_from(bytes.len() / BLOCK_BYTES).ok()?;

        if let Some(&existing) = self.entries.get(&entity) {
            if existing.blocks == blocks {
                let start = existing.slot as usize;
                let end = start + blocks as usize;
                if write_blocks(&mut self.data[start..end], bytes) {
                    self.dirty.push((existing.slot, blocks));
                }
                return Some(existing.slot);
            }
            self.remove(entity);
        }

        let slot = self.allocate(blocks, max_binding_size)?;
        let start = slot as usize;
        let end = start + blocks as usize;
        write_blocks(&mut self.data[start..end], bytes);
        self.entries.insert(entity, UniformAllocation { slot, blocks });
        self.dirty.push((slot, blocks));
        Some(slot)
    }

    /// Release `entity`'s override span back to its exact-size freelist.
    pub fn remove(&mut self, entity: Entity) -> bool {
        let Some(alloc) = self.entries.remove(&entity) else {
            return false;
        };
        let start = alloc.slot as usize;
        let end = start + alloc.blocks as usize;
        self.data[start..end].fill([0u32; 4]);
        self.push_free(alloc.blocks, alloc.slot);
        true
    }

    /// Queue pending writes to the GPU storage buffer, creating or growing it
    /// when needed. Returns the resident GPU buffer handle once created.
    pub fn upload(
        &mut self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        uploads: &mut FrameUploadBatch,
    ) -> Result<Option<GpuBufferId>, GpuError> {
        if !self.has_pending_uploads() {
            return Ok(self.gpu_buffer());
        }
        let needed_blocks = u32::try_from(self.data.len()).unwrap_or(u32::MAX);
        let max_blocks = u32::try_from(gpu.limits().max_storage_buffer_binding_size / BLOCK_BYTES as u64)
            .unwrap_or(u32::MAX)
            .min(INSTANCE_MAX_OVERRIDE_SLOT.saturating_add(1));

        let needs_alloc = self
            .gpu
            .as_ref()
            .is_none_or(|state| state.capacity_blocks < needed_blocks);
        if needs_alloc {
            let current = self.gpu.as_ref().map_or(0, |state| state.capacity_blocks as usize);
            let grown = acacia_gpu::grow_capacity_pow2(current, needed_blocks as usize, MIN_CAPACITY_BLOCKS as usize)
                .min(max_blocks as usize)
                .max(needed_blocks as usize) as u32;
            let new_buffer = buffers.create(
                gpu,
                &BufferDescriptor::labeled(
                    "object_material_uniforms",
                    u64::from(grown) * BLOCK_BYTES as u64,
                    BufferUsages::STORAGE.union(BufferUsages::COPY_DST),
                ),
            );
            if let Some(previous) = self.gpu.replace(TableGpu {
                buffer: new_buffer,
                capacity_blocks: grown,
            }) {
                // Earlier frames' command buffers may still reference the old buffer.
                buffers.release_handle(previous.buffer)?;
            }
            self.needs_full_upload = true;
        }

        let buffer = self.gpu.as_ref().expect("gpu buffer initialized").buffer;
        if self.needs_full_upload {
            uploads.write(buffers, buffer, 0, bytemuck::cast_slice(&self.data))?;
            self.dirty.clear();
            self.needs_full_upload = false;
            return Ok(Some(buffer));
        }

        for (start, end) in coalesce_ranges(&mut self.dirty) {
            let byte_offset = u64::from(start) * BLOCK_BYTES as u64;
            uploads.write(
                buffers,
                buffer,
                byte_offset,
                bytemuck::cast_slice(&self.data[start as usize..end as usize]),
            )?;
        }
        Ok(Some(buffer))
    }

    fn allocate(&mut self, blocks: u32, max_binding_size: u64) -> Option<u32> {
        if let Some(slot) = self.pop_free(blocks) {
            let end_bytes = u64::from(slot)
                .checked_add(u64::from(blocks))?
                .checked_mul(BLOCK_BYTES as u64)?;
            if slot <= INSTANCE_MAX_OVERRIDE_SLOT && end_bytes <= max_binding_size {
                return Some(slot);
            }
            self.push_free(blocks, slot);
            return None;
        }
        let slot = u32::try_from(self.data.len()).ok()?;
        if slot == 0 || slot > INSTANCE_MAX_OVERRIDE_SLOT {
            return None;
        }
        let new_len = slot.checked_add(blocks)?;
        let new_bytes = u64::from(new_len).checked_mul(BLOCK_BYTES as u64)?;
        if new_bytes > max_binding_size {
            return None;
        }
        self.data.resize(new_len as usize, [0u32; 4]);
        Some(slot)
    }

    fn pop_free(&mut self, blocks: u32) -> Option<u32> {
        self.free_lists
            .iter_mut()
            .find(|(size, _)| *size == blocks)
            .and_then(|(_, slots)| slots.pop())
    }

    fn push_free(&mut self, blocks: u32, slot: u32) {
        if let Some((_, slots)) = self.free_lists.iter_mut().find(|(size, _)| *size == blocks) {
            slots.push(slot);
        } else {
            self.free_lists.push((blocks, vec![slot]));
        }
    }
}

/// Write `bytes` (a multiple of 16 bytes) into `target`; returns whether any
/// block changed.
fn write_blocks(target: &mut [[u32; 4]], bytes: &[u8]) -> bool {
    let mut changed = false;
    for (dst, chunk) in target.iter_mut().zip(bytes.as_chunks::<BLOCK_BYTES>().0) {
        let block = [
            u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]),
            u32::from_ne_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]),
            u32::from_ne_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]),
            u32::from_ne_bytes([chunk[12], chunk[13], chunk[14], chunk[15]]),
        ];
        if *dst != block {
            *dst = block;
            changed = true;
        }
    }
    changed
}

/// Merge overlapping or adjacent `(start, len)` spans into sorted half-open
/// `(start, end)` block ranges and clear `dirty`.
fn coalesce_ranges(dirty: &mut Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    if dirty.is_empty() {
        return Vec::new();
    }
    dirty.sort_unstable_by_key(|&(start, _)| start);
    let mut merged: Vec<(u32, u32)> = Vec::new();
    for (start, len) in dirty.drain(..) {
        if len == 0 {
            continue;
        }
        let end = start.saturating_add(len);
        if let Some(last) = merged.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
        } else {
            merged.push((start, end));
        }
    }
    merged
}

#[cfg(test)]
#[path = "tests/object_uniforms/mod.rs"]
mod tests;
