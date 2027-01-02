//! Per-terrain GPU resource storage and lazy allocation.
//!
//! [`TerrainGpuStorage`] is the component the render feature and
//! the upload system both consume: it owns the texture-array
//! [`TerrainGpuTextures`] for one terrain and tracks which tile
//! grid coordinate occupies which array slot.
//!
//! ## Lifecycle
//!
//! - One [`TerrainGpuStorage`] is attached to each [`Terrain3D`]
//!   entity by [`allocate_terrain_gpu_storage_system`] the first
//!   time the system observes the entity with a loaded
//!   [`TerrainData`] handle. Allocation is lazy because the
//!   render-target depth format (and therefore the per-tile
//!   texture format) is unknown until the GPU pipeline is up.
//! - Slots are assigned on demand by the upload system (next slice)
//!   via [`TerrainGpuStorage::assign_slot`] and released by
//!   [`TerrainGpuStorage::release_slot`] when a tile evicts.
//! - When the underlying [`TerrainData`] grid resolution or layer
//!   count changes (e.g. hot-reload of a terrain directory asset), the
//!   storage is recreated — the allocation system detects the
//!   stale capacity via [`TerrainGpuStorage::matches_allocation`]
//!   and reallocates.
//!
//! ## Capacity
//!
//! The texture-array layer capacity is set from
//! `Terrain3D::streaming_config.memory_budget_mb` divided by the
//! per-tile estimate from
//! [`crate::streaming::estimated_tile_memory_bytes`], clamped to
//! the GPU's `max_texture_array_layers` limit and a minimum of
//! `4` (one corner of any grid).

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::ComponentTypeId;
use acacia_ecs::Component;
use acacia_ecs::world::World;
use acacia_gpu::GpuDevice;
use acacia_image::Texture;
use glam::UVec2;
use thiserror::Error;

use crate::components::Terrain3D;
use crate::data::TerrainTileData;
use crate::hole_mask::HoleMask;
use crate::streaming::TerrainGpuReleaseQueue;
use crate::upload::{TerrainGpuAllocation, TerrainGpuTextures, allocate_terrain_textures};

/// Minimum tile capacity. Even a 1x1 grid asks for 4 so a future
/// upgrade to "current + 8 neighbours" residency does not need a
/// reallocation.
pub const MIN_TILE_CAPACITY: u32 = 4;

/// Default per-layer texture resolution when no inspector override
/// is present: the mid-range authoring target.
pub const DEFAULT_LAYER_RESOLUTION: u32 = 1024;

#[derive(Debug)]
struct UploadedLayerTexture {
    uuid: uuid::Uuid,
    image: Option<Arc<Texture>>,
}

/// Per-terrain GPU resource component. One per [`Terrain3D`] entity.
///
/// Holds the texture-array allocation plus the (coord -> slot) map
/// the render feature and the upload system use to address tiles.
/// Constructed lazily by
/// [`allocate_terrain_gpu_storage_system`] so this struct is safe
/// to spawn without a GPU device on hand — `textures` is `None`
/// until the system fires with a real `GpuDevice` resource. A clone leaves it
/// off, so the copy allocates its own.
#[derive(Debug, Default, Component)]
#[component(clone = skip)]
pub struct TerrainGpuStorage {
    textures: Option<TerrainGpuTextures>,
    /// Map from tile grid coord -> texture-array layer index.
    /// Both `heightmap` and `splatmap` share the same slot index
    /// for a given tile.
    tile_slots: HashMap<UVec2, u32>,
    /// Per-layer-slot bookkeeping for the layer texture upload
    /// system. Records `(asset_uuid, uploaded_arc)` for each uploaded
    /// slot so a hot-reload that swaps the asset's `Arc<Texture>` or
    /// replaces the texture UUID invalidates the cache and re-uploads.
    /// The key is `(slot, channel)` where `channel == 0` for albedo
    /// and `channel == 1` for normal.
    uploaded_layer_textures: HashMap<(u32, u8), UploadedLayerTexture>,
    /// Last `Arc<TerrainTileData>` uploaded into each tile slot, retained
    /// so pointer comparison (`Arc::ptr_eq`) reliably detects in-place
    /// tile reloads without relying on a raw address that could be reused.
    uploaded_tile_data: HashMap<u32, Arc<TerrainTileData>>,
    /// Currently-uploaded heightmap mip level per tile slot.
    /// The streaming system targets a coarser mip for distant
    /// tiles and refines as the camera approaches; the upload
    /// system compares against this entry to decide whether to
    /// re-issue a write. `u32::MAX` (or absent entry) means
    /// "nothing has been uploaded yet" so the first activation
    /// always writes.
    uploaded_heightmap_mip: HashMap<u32, u32>,
    /// GPU storage buffer mapping `tile_y * grid_w + tile_x` ->
    /// array-layer slot for the heightmap/splatmap texture arrays.
    /// `u32::MAX` marks an unloaded tile. The vertex shader reads
    /// this to sample the correct heightmap slot for each grid
    /// vertex; without it, multi-tile terrains sample the wrong
    /// heightmap and render garbage past the first tile.
    slot_map_buffer: Option<acacia_gpu::api::Buffer>,
    /// Cached grid size the slot map buffer was sized for. When
    /// `Terrain3D::grid_size` changes (hot-reload) the buffer is
    /// reallocated to match.
    slot_map_grid_size: UVec2,
    /// CPU-side mirror of the slot map. The upload system rebuilds
    /// this from `tile_slots` and writes to `slot_map_buffer` only
    /// when it changes — avoiding a per-frame buffer write.
    slot_map_cpu: Vec<u32>,
    /// GPU storage buffer carrying the packed per-vertex hole bits
    /// for every resident tile slot. Bits are laid out as
    /// `[slot 0 words..., slot 1 words..., ...]` with
    /// `HoleMask::word_count(heightmap_resolution)` u32 words per
    /// slot. The fragment shader reads this to `discard` over hole
    /// vertices (`TERRAIN_HOLES`).
    /// `None` until the storage's heightmap resolution is known
    /// (after `replace_with`).
    hole_mask_buffer: Option<acacia_gpu::api::Buffer>,
    /// Number of u32 words reserved per tile slot in
    /// `hole_mask_buffer`. Sized for the current allocation's
    /// `heightmap_resolution`; recomputed on `replace_with`.
    hole_mask_words_per_slot: u32,
    /// Slots that have had a precomputed normal map uploaded into the
    /// `terrain_normal` texture array. Tracks the data on a per-slot
    /// basis so the render feature can enable baked normals after the
    /// first baked tile upload completes. Cleared on
    /// `release_slot` so the next occupant starts fresh, and on
    /// `replace_with` because the texture array is reallocated.
    normal_map_slots: std::collections::HashSet<u32>,
    /// Last allocation parameters; used for staleness detection.
    last_alloc: Option<TerrainGpuAllocation>,
}

/// Bit shift for the uploaded heightmap mip level packed into each loaded
/// entry of the GPU tile slot map.
///
/// Loaded entry layout: `(mip << SLOT_MAP_MIP_SHIFT) | slot`.
/// `SLOT_MAP_UNLOADED` (`u32::MAX`) keeps all upper bits set and never
/// collides with a valid heightmap mip level.
pub(crate) const SLOT_MAP_MIP_SHIFT: u32 = 24;

/// Bit mask selecting the texture-array layer slot from a packed slot-map entry.
pub(crate) const SLOT_MAP_SLOT_MASK: u32 = (1 << SLOT_MAP_MIP_SHIFT) - 1;

/// Sentinel value in the slot map indicating "no tile loaded at
/// this grid coordinate". The vertex shader checks for this to
/// avoid sampling a stale heightmap slot.
pub const SLOT_MAP_UNLOADED: u32 = u32::MAX;

/// Pack a tile's texture-array `slot` and its currently uploaded heightmap
/// `mip` level into one `tile_slot_map` storage entry.
pub(crate) const fn pack_slot_map_entry(slot: u32, mip: u32) -> u32 {
    ((mip & 0xFF) << SLOT_MAP_MIP_SHIFT) | (slot & SLOT_MAP_SLOT_MASK)
}

impl TerrainGpuStorage {
    /// Construct an empty storage. Textures are allocated by
    /// [`allocate_terrain_gpu_storage_system`] on the next tick
    /// that has a [`GpuDevice`] in the world.
    pub fn new() -> Self {
        Self::default()
    }

    /// Borrow the underlying texture arrays. `None` until the
    /// allocation system has run.
    pub fn textures(&self) -> Option<&TerrainGpuTextures> {
        self.textures.as_ref()
    }

    /// `true` when the textures have been allocated.
    pub fn is_allocated(&self) -> bool {
        self.textures.is_some()
    }

    /// Look up the texture-array slot a tile occupies, if any.
    pub fn slot_for(&self, coord: UVec2) -> Option<u32> {
        self.tile_slots.get(&coord).copied()
    }

    /// Number of slots currently in use.
    pub fn slot_count(&self) -> usize {
        self.tile_slots.len()
    }

    /// Allocate a slot for `coord`. If the tile already has a slot,
    /// returns the existing one; otherwise consumes the next free
    /// slot. Returns [`SlotError::OutOfSlots`] when the capacity is
    /// exhausted, [`SlotError::NotAllocated`] when textures are
    /// not yet built.
    pub fn assign_slot(&mut self, coord: UVec2) -> Result<u32, SlotError> {
        let textures = self.textures.as_ref().ok_or(SlotError::NotAllocated)?;
        if let Some(existing) = self.tile_slots.get(&coord) {
            return Ok(*existing);
        }
        let capacity = textures.tile_capacity;
        // Linear scan over [0, capacity) for the lowest free slot.
        // `capacity` is bounded by the GPU array-layer limit (low
        // hundreds at most) so the linear search is cheap.
        let used: std::collections::HashSet<u32> = self.tile_slots.values().copied().collect();
        for candidate in 0..capacity {
            if !used.contains(&candidate) {
                self.tile_slots.insert(coord, candidate);
                return Ok(candidate);
            }
        }
        Err(SlotError::OutOfSlots { capacity })
    }

    /// Release the slot currently held by `coord`. No-op when the
    /// tile is not in the map. Also clears the per-slot heightmap
    /// mip bookkeeping so the next occupant uploads fresh data.
    pub fn release_slot(&mut self, coord: UVec2) -> Option<u32> {
        let slot = self.tile_slots.remove(&coord);
        if let Some(s) = slot {
            self.uploaded_heightmap_mip.remove(&s);
            self.uploaded_tile_data.remove(&s);
            // The next occupant must upload its own normal map; drop
            // the marker so `has_any_normal_map` stays accurate.
            self.normal_map_slots.remove(&s);
        }
        slot
    }

    /// `true` when the cached allocation matches the parameters
    /// derived from the current terrain configuration. The
    /// allocation system uses this to detect a stale storage after
    /// a `TerrainData` hot-reload changes resolution / layer
    /// count.
    pub fn matches_allocation(&self, candidate: &TerrainGpuAllocation) -> bool {
        match &self.last_alloc {
            Some(existing) => {
                existing.tile_capacity == candidate.tile_capacity
                    && existing.heightmap_resolution == candidate.heightmap_resolution
                    && existing.splatmap_resolution == candidate.splatmap_resolution
                    && existing.layer_resolution == candidate.layer_resolution
                    && existing.layer_capacity == candidate.layer_capacity
                    && existing.heightmap_format == candidate.heightmap_format
                    && existing.heightmap_mip_levels == candidate.heightmap_mip_levels
            }
            None => false,
        }
    }

    /// Replace the cached textures + allocation parameters. Drops
    /// the existing slot map so a re-allocated storage starts
    /// fresh.
    pub fn replace_with(&mut self, textures: TerrainGpuTextures, alloc: TerrainGpuAllocation) {
        self.textures = Some(textures);
        self.last_alloc = Some(alloc);
        self.tile_slots.clear();
        self.uploaded_layer_textures.clear();
        self.uploaded_tile_data.clear();
        // Mip bookkeeping is per-slot and stale across reallocations.
        self.uploaded_heightmap_mip.clear();
        // Same reasoning for normal-map bookkeeping: the underlying
        // texture array was just rebuilt with fresh storage, so any
        // previously-tracked slot data is gone.
        self.normal_map_slots.clear();
        // Reallocate the slot map next time `rebuild_slot_map`
        // fires; the texture array's slot space changed so any
        // cached entries are stale.
        self.slot_map_buffer = None;
        self.slot_map_cpu.clear();
        self.slot_map_grid_size = UVec2::ZERO;
        // Drop the hole-mask buffer: the heightmap resolution (and
        // therefore the words-per-slot stride) may have changed, so
        // the existing buffer's layout is stale. `ensure_hole_mask_buffer`
        // re-creates it on next upload.
        self.hole_mask_buffer = None;
        self.hole_mask_words_per_slot = HoleMask::word_count(alloc.heightmap_resolution) as u32;
    }

    /// Returns the cached UUID for `(layer_slot, channel)` if the
    /// layer-upload system has already uploaded a texture into that
    /// slot, or `None` otherwise. `channel == 0` is albedo, `1` is
    /// normal.
    pub fn uploaded_layer_texture(&self, slot: u32, channel: u8) -> Option<uuid::Uuid> {
        self.uploaded_layer_textures
            .get(&(slot, channel))
            .map(|entry| entry.uuid)
    }

    /// Record that the layer-upload system has written `uuid` into
    /// `(layer_slot, channel)`. Used by the upload system to avoid
    /// re-uploading the same texture every frame.
    pub fn mark_layer_texture_uploaded(&mut self, slot: u32, channel: u8, uuid: uuid::Uuid) {
        self.uploaded_layer_textures
            .insert((slot, channel), UploadedLayerTexture { uuid, image: None });
    }

    /// Returns `true` when `(slot, channel)` already holds the exact
    /// uploaded `Arc<Texture>` for `uuid`.
    pub(crate) fn is_layer_texture_current(
        &self,
        slot: u32,
        channel: u8,
        uuid: uuid::Uuid,
        image: &Arc<Texture>,
    ) -> bool {
        self.uploaded_layer_textures
            .get(&(slot, channel))
            .is_some_and(|entry| entry.uuid == uuid && entry.image.as_ref().is_some_and(|arc| Arc::ptr_eq(arc, image)))
    }

    /// Record that `(slot, channel)` holds `image` for `uuid`.
    pub(crate) fn mark_layer_texture_arc_uploaded(
        &mut self,
        slot: u32,
        channel: u8,
        uuid: uuid::Uuid,
        image: Arc<Texture>,
    ) {
        self.uploaded_layer_textures.insert(
            (slot, channel),
            UploadedLayerTexture {
                uuid,
                image: Some(image),
            },
        );
    }

    /// Returns `true` when `slot` already holds the exact uploaded
    /// `Arc<TerrainTileData>` instance.
    pub(crate) fn uploaded_tile_data_matches(&self, slot: u32, tile_data: &Arc<TerrainTileData>) -> bool {
        self.uploaded_tile_data
            .get(&slot)
            .is_some_and(|uploaded| Arc::ptr_eq(uploaded, tile_data))
    }

    /// Record that `slot` now holds `tile_data`.
    pub(crate) fn mark_tile_data_uploaded(&mut self, slot: u32, tile_data: Arc<TerrainTileData>) {
        self.uploaded_tile_data.insert(slot, tile_data);
    }

    /// Currently-uploaded heightmap mip level for `slot`, or
    /// `None` when no upload has happened yet. The upload system
    /// reads this to skip re-issuing a write when the streaming
    /// system's target mip hasn't changed.
    pub fn uploaded_heightmap_mip(&self, slot: u32) -> Option<u32> {
        self.uploaded_heightmap_mip.get(&slot).copied()
    }

    /// Record that the upload system wrote `mip` into `slot`.
    pub fn mark_heightmap_mip_uploaded(&mut self, slot: u32, mip: u32) {
        self.uploaded_heightmap_mip.insert(slot, mip);
    }

    /// Clear the mip bookkeeping for `slot`. Called from
    /// `release_slot` so a future occupant starts fresh.
    pub fn clear_heightmap_mip(&mut self, slot: u32) {
        self.uploaded_heightmap_mip.remove(&slot);
    }

    /// `true` when at least one tile slot has a precomputed normal map
    /// uploaded into the `terrain_normal` texture. The render feature
    /// uses this to set `frame.use_precomputed_normals = 1` only after
    /// the required payload has reached GPU storage.
    pub fn has_any_normal_map(&self) -> bool {
        !self.normal_map_slots.is_empty()
    }

    /// Record that `slot` now contains an uploaded normal map. The
    /// upload system calls this after a successful
    /// [`crate::upload::upload_tile_normal_map`] so a future
    /// `has_any_normal_map()` check returns `true`.
    pub fn mark_normal_map_uploaded(&mut self, slot: u32) {
        self.normal_map_slots.insert(slot);
    }

    /// Returns whether the named slot currently has a normal map
    /// uploaded. Used by the upload system to skip re-issuing a
    /// `write_texture` for slots that already have data.
    pub fn has_normal_map_for_slot(&self, slot: u32) -> bool {
        self.normal_map_slots.contains(&slot)
    }

    /// Returns the GPU slot-map buffer the vertex shader reads to
    /// look up "which array-layer slot holds tile (x, y)". `None`
    /// when the buffer has not been built yet (no slots assigned).
    pub fn slot_map_buffer(&self) -> Option<&acacia_gpu::api::Buffer> {
        self.slot_map_buffer.as_ref()
    }

    /// Rebuild the CPU + GPU slot map to reflect the current
    /// `tile_slots` map. Idempotent — when the CPU-side mirror
    /// matches the previous build, no GPU buffer write is issued.
    /// Reallocates the GPU buffer when `grid_size` changes.
    ///
    /// Returns `true` when the buffer was (re)allocated or written
    /// this call, `false` for the no-op case. Callers can ignore
    /// the return value.
    pub fn rebuild_slot_map(&mut self, gpu: &GpuDevice, grid_size: UVec2) -> Result<bool, acacia_gpu::GpuError> {
        let needed_entries = (grid_size.x as usize) * (grid_size.y as usize);
        let needed_bytes = needed_entries * std::mem::size_of::<u32>();
        if needed_entries == 0 {
            return Ok(false);
        }

        // Build the new CPU-side map from the current slot assignments and
        // each slot's resident heightmap mip. `SLOT_MAP_UNLOADED` marks
        // missing tiles.
        let mut new_cpu = vec![SLOT_MAP_UNLOADED; needed_entries];
        for (coord, &slot) in &self.tile_slots {
            if coord.x < grid_size.x && coord.y < grid_size.y {
                let idx = (coord.y as usize) * (grid_size.x as usize) + (coord.x as usize);
                let mip = self.uploaded_heightmap_mip.get(&slot).copied().unwrap_or(0);
                new_cpu[idx] = pack_slot_map_entry(slot, mip);
            }
        }

        // Reallocate the buffer if grid size changed or no buffer
        // exists yet.
        let needs_realloc = self.slot_map_buffer.is_none() || self.slot_map_grid_size != grid_size;
        if needs_realloc {
            self.slot_map_buffer = Some(gpu.create_buffer(&acacia_rhi::BufferDescriptor::labeled(
                "acacia.terrain.slot_map",
                needed_bytes as u64,
                acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST,
            ))?);
            self.slot_map_grid_size = grid_size;
            self.slot_map_cpu = vec![SLOT_MAP_UNLOADED; needed_entries];
        }

        // Skip the GPU write when nothing changed.
        if !needs_realloc && self.slot_map_cpu == new_cpu {
            return Ok(false);
        }

        if let Some(buf) = self.slot_map_buffer.as_ref() {
            gpu.write_buffer(buf, 0, bytemuck::cast_slice(&new_cpu))?;
        }
        self.slot_map_cpu = new_cpu;
        Ok(true)
    }

    /// Returns the cached grid size the slot map buffer was sized
    /// for. Used by the bind group construction to validate the
    /// buffer's layout matches the terrain's current configuration.
    pub fn slot_map_grid_size(&self) -> UVec2 {
        self.slot_map_grid_size
    }

    #[cfg(all(test, feature = "shader-authoring"))]
    pub(crate) fn slot_map_entries(&self) -> &[u32] {
        &self.slot_map_cpu
    }

    /// Returns the GPU hole-mask storage buffer the fragment shader
    /// reads to `discard` over hole vertices. `None` until
    /// `ensure_hole_mask_buffer` has allocated it (which happens on
    /// the first call from the upload system once the storage is
    /// allocated).
    pub fn hole_mask_buffer(&self) -> Option<&acacia_gpu::api::Buffer> {
        self.hole_mask_buffer.as_ref()
    }

    /// Number of u32 words reserved per tile slot in the
    /// hole-mask buffer (`HoleMask::word_count(heightmap_resolution)`).
    /// Returns 0 when no allocation is cached.
    pub fn hole_mask_words_per_slot(&self) -> u32 {
        self.hole_mask_words_per_slot
    }

    /// Lazily allocate the hole-mask storage buffer to fit
    /// `tile_capacity * words_per_slot` u32 words, zero-initialised
    /// so unloaded slots default to "no holes". Idempotent — a
    /// second call with the same shape is a no-op. Reallocates when
    /// the underlying allocation has changed shape (e.g. resolution
    /// hot-reload via `replace_with`).
    ///
    /// Returns `true` when the buffer was (re)allocated this call,
    /// `false` for the no-op case.
    pub fn ensure_hole_mask_buffer(&mut self, gpu: &GpuDevice) -> Result<bool, acacia_gpu::GpuError> {
        let Some(textures) = self.textures.as_ref() else {
            return Ok(false);
        };
        let words_per_slot = self.hole_mask_words_per_slot;
        if words_per_slot == 0 {
            return Ok(false);
        }
        let total_words = (textures.tile_capacity as u64).saturating_mul(words_per_slot as u64);
        if total_words == 0 {
            return Ok(false);
        }
        // Storage buffers require a non-zero minimum size; the
        // allocator already handles non-zero sizes natively.
        let needed_bytes = total_words.saturating_mul(std::mem::size_of::<u32>() as u64);
        let needs_realloc = match self.hole_mask_buffer.as_ref() {
            Some(buf) => buf.size() != needed_bytes,
            None => true,
        };
        if !needs_realloc {
            return Ok(false);
        }
        let buffer = gpu.create_buffer(&acacia_rhi::BufferDescriptor::labeled(
            "acacia.terrain.hole_mask",
            needed_bytes,
            acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST,
        ))?;
        // Zero-fill so every slot starts with "no holes". Subsequent
        // tile uploads overwrite the slot's word-range via
        // `write_hole_mask_slot`. Without this, an unloaded slot
        // could contain garbage and the fragment shader would
        // discard over solid terrain.
        let zeros = vec![0u32; total_words as usize];
        gpu.write_buffer(&buffer, 0, bytemuck::cast_slice(&zeros))?;
        self.hole_mask_buffer = Some(buffer);
        Ok(true)
    }

    /// Write the packed hole-mask bits for a single tile slot into
    /// the hole-mask buffer. `bits.len()` must match
    /// `hole_mask_words_per_slot()`; returns a `HoleMaskUploadError`
    /// otherwise so a CPU/GPU resolution drift surfaces immediately
    /// rather than corrupting an adjacent slot's bits.
    ///
    /// The slot's byte offset is
    /// `slot * words_per_slot * size_of::<u32>()`. Callers must have
    /// already invoked `ensure_hole_mask_buffer` so the GPU buffer
    /// exists; otherwise this returns `HoleMaskUploadError::NotAllocated`.
    pub fn write_hole_mask_slot(&self, gpu: &GpuDevice, slot: u32, bits: &[u32]) -> Result<(), HoleMaskUploadError> {
        let Some(textures) = self.textures.as_ref() else {
            return Err(HoleMaskUploadError::NotAllocated);
        };
        if slot >= textures.tile_capacity {
            return Err(HoleMaskUploadError::SlotOutOfRange {
                slot,
                capacity: textures.tile_capacity,
            });
        }
        let expected = self.hole_mask_words_per_slot as usize;
        if bits.len() != expected {
            return Err(HoleMaskUploadError::WordCountMismatch {
                expected,
                actual: bits.len(),
            });
        }
        let Some(buf) = self.hole_mask_buffer.as_ref() else {
            return Err(HoleMaskUploadError::NotAllocated);
        };
        let byte_offset = (slot as u64) * (expected as u64) * (std::mem::size_of::<u32>() as u64);
        gpu.write_buffer(buf, byte_offset, bytemuck::cast_slice(bits))?;
        Ok(())
    }
}

/// Errors returned by [`TerrainGpuStorage::assign_slot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SlotError {
    /// Textures have not been built yet.
    #[error("TerrainGpuStorage textures not allocated; call the allocation system first")]
    NotAllocated,
    /// All `capacity` slots are in use.
    #[error("TerrainGpuStorage out of slots (capacity {capacity})")]
    OutOfSlots { capacity: u32 },
}

/// Errors returned by [`TerrainGpuStorage::write_hole_mask_slot`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HoleMaskUploadError {
    #[error("GPU operation failed: {0}")]
    Gpu(String),
    /// Textures have not been allocated, or
    /// `ensure_hole_mask_buffer` has not been called yet.
    #[error("hole-mask buffer not allocated; call ensure_hole_mask_buffer first")]
    NotAllocated,
    /// `slot` is past the texture array's tile capacity.
    #[error("hole-mask slot {slot} out of range (capacity {capacity})")]
    SlotOutOfRange { slot: u32, capacity: u32 },
    /// `bits.len()` does not match the per-slot word count derived
    /// from the cached heightmap resolution.
    #[error("hole-mask word count {actual} does not match expected {expected}")]
    WordCountMismatch { expected: usize, actual: usize },
}

impl From<acacia_gpu::GpuError> for HoleMaskUploadError {
    fn from(error: acacia_gpu::GpuError) -> Self {
        Self::Gpu(error.to_string())
    }
}

mod systems;

pub use systems::{allocate_terrain_gpu_storage_system, drain_terrain_gpu_release_queue_system};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/gpu_storage/mod.rs"]
mod tests;
