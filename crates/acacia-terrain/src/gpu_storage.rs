//! Per-terrain GPU resource storage and lazy allocation.
//!
//! Spec the design notes §5 "Render Passes" and §6 "Streaming".
//! [`TerrainGpuStorage`] is the component the render feature and
//! the upload system both consume: it owns the texture-array
//! [`TerrainGpuTextures`] for one terrain and tracks which tile
//! grid coordinate occupies which array slot.
//!
//! ## Lifecycle
//!
//! - One [`TerrainGpuStorage`] is attached to each [`Terrain`]
//!   entity by [`allocate_terrain_gpu_storage_system`] the first
//!   time the system observes the entity with a loaded
//!   [`TerrainData`] handle. Allocation is lazy because the
//!   render-target depth format (and therefore the per-tile
//!   texture format) is unknown until the GPU pipeline is up.
//! - Slots are assigned on demand by the upload system (next slice)
//!   via [`TerrainGpuStorage::assign_slot`] and released by
//!   [`TerrainGpuStorage::release_slot`] when a tile evicts.
//! - When the underlying [`TerrainData`] grid resolution or layer
//!   count changes (e.g. hot-reload of a `.terrain` asset), the
//!   storage is recreated — the allocation system detects the
//!   stale capacity via [`TerrainGpuStorage::matches_allocation`]
//!   and reallocates.
//!
//! ## Capacity
//!
//! The texture-array layer capacity is set from
//! `Terrain::streaming_config.memory_budget_mb` divided by the
//! per-tile estimate from
//! [`crate::streaming::estimated_tile_memory_bytes`], clamped to
//! the GPU's `max_texture_array_layers` limit and a minimum of
//! `4` (one corner of any grid).

use std::collections::HashMap;

use acacia_core::ComponentTypeId;
use acacia_ecs::world::World;
use acacia_ecs::Component;
use acacia_gpu::GpuDevice;
use glam::UVec2;
use thiserror::Error;

use crate::components::Terrain;
use crate::hole_mask::HoleMask;
use crate::streaming::TerrainGpuReleaseQueue;
use crate::upload::{allocate_terrain_textures, TerrainGpuAllocation, TerrainGpuTextures};

/// Minimum tile capacity. Even a 1x1 grid asks for 4 so a future
/// upgrade to "current + 8 neighbours" residency does not need a
/// reallocation.
pub const MIN_TILE_CAPACITY: u32 = 4;

/// Default per-layer texture resolution when no inspector override
/// is present. Matches the spec's "Splatmap Format" mid-range
/// authoring target.
pub const DEFAULT_LAYER_RESOLUTION: u32 = 1024;

/// Per-terrain GPU resource component. One per [`Terrain`] entity.
///
/// Holds the texture-array allocation plus the (coord -> slot) map
/// the render feature and the upload system use to address tiles.
/// Constructed lazily by
/// [`allocate_terrain_gpu_storage_system`] so this struct is safe
/// to spawn without a GPU device on hand — `textures` is `None`
/// until the system fires with a real `GpuDevice` resource.
#[derive(Debug, Default, Component)]
pub struct TerrainGpuStorage {
    textures: Option<TerrainGpuTextures>,
    /// Map from tile grid coord -> texture-array layer index.
    /// Both `heightmap` and `splatmap` share the same slot index
    /// for a given tile.
    tile_slots: HashMap<UVec2, u32>,
    /// Per-layer-slot bookkeeping for the layer texture upload
    /// system. Records `(layer_slot_index, asset_uuid)` for each
    /// uploaded slot so a hot-reload that swaps the underlying
    /// texture handle invalidates the cache and re-uploads. The
    /// key is `(slot, channel)` where `channel == 0` for albedo
    /// and `channel == 1` for normal.
    uploaded_layer_textures: HashMap<(u32, u8), uuid::Uuid>,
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
    slot_map_buffer: Option<wgpu::Buffer>,
    /// Cached grid size the slot map buffer was sized for. When
    /// `Terrain::grid_size` changes (hot-reload) the buffer is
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
    /// vertices (spec §3 "Hole Mask" + §11 `TERRAIN_HOLES`).
    /// `None` until the storage's heightmap resolution is known
    /// (after `replace_with`).
    hole_mask_buffer: Option<wgpu::Buffer>,
    /// Number of u32 words reserved per tile slot in
    /// `hole_mask_buffer`. Sized for the current allocation's
    /// `heightmap_resolution`; recomputed on `replace_with`.
    hole_mask_words_per_slot: u32,
    /// Slots that have had a precomputed normal map uploaded into the
    /// `terrain_normal` texture array. Tracks the data on a per-slot
    /// basis so the render feature can decide whether to set
    /// `frame.use_precomputed_normals = 1` (any slot present) or fall
    /// back to the central-difference path. Cleared on
    /// `release_slot` so the next occupant starts fresh, and on
    /// `replace_with` because the texture array is reallocated.
    normal_map_slots: std::collections::HashSet<u32>,
    /// Last allocation parameters; used for staleness detection.
    last_alloc: Option<TerrainGpuAllocation>,
}

/// Sentinel value in the slot map indicating "no tile loaded at
/// this grid coordinate". The vertex shader checks for this to
/// avoid sampling a stale heightmap slot.
pub const SLOT_MAP_UNLOADED: u32 = u32::MAX;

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
            // The next occupant of this slot may not carry a normal
            // map; drop the marker so `has_any_normal_map` stays
            // accurate.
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
        self.uploaded_layer_textures.get(&(slot, channel)).copied()
    }

    /// Record that the layer-upload system has written `uuid` into
    /// `(layer_slot, channel)`. Used by the upload system to avoid
    /// re-uploading the same texture every frame.
    pub fn mark_layer_texture_uploaded(&mut self, slot: u32, channel: u8, uuid: uuid::Uuid) {
        self.uploaded_layer_textures.insert((slot, channel), uuid);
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
    /// uses this to set `frame.use_precomputed_normals = 1` only when
    /// the variant has data to consume — otherwise the central-
    /// difference path keeps producing consistent normals across all
    /// fragments.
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
    pub fn slot_map_buffer(&self) -> Option<&wgpu::Buffer> {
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
    pub fn rebuild_slot_map(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        grid_size: UVec2,
    ) -> bool {
        let needed_entries = (grid_size.x as usize) * (grid_size.y as usize);
        let needed_bytes = needed_entries * std::mem::size_of::<u32>();
        if needed_entries == 0 {
            return false;
        }

        // Build the new CPU-side map from the current slot
        // assignments. `SLOT_MAP_UNLOADED` for missing tiles.
        let mut new_cpu = vec![SLOT_MAP_UNLOADED; needed_entries];
        for (coord, slot) in &self.tile_slots {
            if coord.x < grid_size.x && coord.y < grid_size.y {
                let idx = (coord.y as usize) * (grid_size.x as usize) + (coord.x as usize);
                new_cpu[idx] = *slot;
            }
        }

        // Reallocate the buffer if grid size changed or no buffer
        // exists yet.
        let needs_realloc = self.slot_map_buffer.is_none() || self.slot_map_grid_size != grid_size;
        if needs_realloc {
            self.slot_map_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("acacia.terrain.slot_map"),
                size: needed_bytes as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.slot_map_grid_size = grid_size;
            self.slot_map_cpu = vec![SLOT_MAP_UNLOADED; needed_entries];
        }

        // Skip the GPU write when nothing changed.
        if !needs_realloc && self.slot_map_cpu == new_cpu {
            return false;
        }

        if let Some(buf) = self.slot_map_buffer.as_ref() {
            queue.write_buffer(buf, 0, bytemuck::cast_slice(&new_cpu));
        }
        self.slot_map_cpu = new_cpu;
        true
    }

    /// Returns the cached grid size the slot map buffer was sized
    /// for. Used by the bind group construction to validate the
    /// buffer's layout matches the terrain's current configuration.
    pub fn slot_map_grid_size(&self) -> UVec2 {
        self.slot_map_grid_size
    }

    /// Returns the GPU hole-mask storage buffer the fragment shader
    /// reads to `discard` over hole vertices. `None` until
    /// `ensure_hole_mask_buffer` has allocated it (which happens on
    /// the first call from the upload system once the storage is
    /// allocated).
    pub fn hole_mask_buffer(&self) -> Option<&wgpu::Buffer> {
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
    pub fn ensure_hole_mask_buffer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        let Some(textures) = self.textures.as_ref() else {
            return false;
        };
        let words_per_slot = self.hole_mask_words_per_slot;
        if words_per_slot == 0 {
            return false;
        }
        let total_words = (textures.tile_capacity as u64).saturating_mul(words_per_slot as u64);
        if total_words == 0 {
            return false;
        }
        // Storage buffers require a non-zero minimum size; the
        // allocator already handles non-zero sizes natively.
        let needed_bytes = total_words.saturating_mul(std::mem::size_of::<u32>() as u64);
        let needs_realloc = match self.hole_mask_buffer.as_ref() {
            Some(buf) => buf.size() != needed_bytes,
            None => true,
        };
        if !needs_realloc {
            return false;
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("acacia.terrain.hole_mask"),
            size: needed_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Zero-fill so every slot starts with "no holes". Subsequent
        // tile uploads overwrite the slot's word-range via
        // `write_hole_mask_slot`. Without this, an unloaded slot
        // could contain garbage and the fragment shader would
        // discard over solid terrain.
        let zeros = vec![0u32; total_words as usize];
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&zeros));
        self.hole_mask_buffer = Some(buffer);
        true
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
    pub fn write_hole_mask_slot(
        &self,
        queue: &wgpu::Queue,
        slot: u32,
        bits: &[u32],
    ) -> Result<(), HoleMaskUploadError> {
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
        queue.write_buffer(buf, byte_offset, bytemuck::cast_slice(bits));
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum HoleMaskUploadError {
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

/// ECS system that walks every [`Terrain`] entity and ensures it
/// has a [`TerrainGpuStorage`] with allocated textures matching
/// the current configuration.
///
/// No-op for terrains whose [`TerrainData`] handle is not loaded
/// (the streaming system hasn't pulled the asset into memory yet)
/// and for runs without a [`GpuDevice`] resource.
///
/// Logs a warning if the GPU allocation fails (e.g. requested
/// array layers exceed the device limit) but does not panic —
/// the terrain renders nothing on that frame and retries next
/// tick.
pub fn allocate_terrain_gpu_storage_system(world: &mut World) {
    let terrain_entities = collect_terrains(world);
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }

    // First pass (immutable borrow of GpuDevice): build every
    // (entity, textures, alloc) tuple for terrains that need a
    // fresh allocation. Second pass (mutable World borrow): write
    // the components. Splitting avoids the
    // "cannot borrow World as mutable while GpuDevice is borrowed"
    // conflict.
    let mut pending: Vec<(
        acacia_core::Entity,
        TerrainGpuTextures,
        TerrainGpuAllocation,
    )> = Vec::new();
    {
        let device = world.get_resource::<GpuDevice>().expect("checked above");
        let device_ptr = device.device();
        for entity in &terrain_entities {
            let Some(terrain) = world.get_component::<Terrain>(*entity).cloned() else {
                continue;
            };
            let Some(data) = terrain.terrain_data.get() else {
                continue;
            };
            let mip_levels = if terrain.streaming_config.mip_streaming {
                crate::upload::heightmap_mip_levels_for(data.heightmap_resolution)
            } else {
                1
            };
            let alloc = TerrainGpuAllocation {
                tile_capacity: tile_capacity_for(&terrain, &data, device_ptr),
                heightmap_resolution: data.heightmap_resolution,
                splatmap_resolution: data.splatmap_resolution,
                layer_resolution: DEFAULT_LAYER_RESOLUTION,
                layer_capacity: data.layers.len().max(1) as u32,
                heightmap_format: data.heightmap_format,
                heightmap_mip_levels: mip_levels,
            };
            let needs_alloc = match world.get_component::<TerrainGpuStorage>(*entity) {
                Some(existing) => !existing.matches_allocation(&alloc),
                None => true,
            };
            if !needs_alloc {
                continue;
            }
            match allocate_terrain_textures(device_ptr, alloc) {
                Ok(textures) => {
                    // Seed every `terrain_normal` array layer with the
                    // packed `+Y` default so slots that never receive
                    // a `TNRM` chunk decode to a flat-upward normal in
                    // the vertex shader. Without this seed, the
                    // zero-init bytes would decode to
                    // `(-0.577, -0.577, -0.577)` and ruin lighting on
                    // every legacy tile that shares a terrain with at
                    // least one TNRM-carrying tile (the auto-enable
                    // flag flips on for the whole terrain).
                    crate::upload::write_default_normal_map(device.queue(), &textures);
                    pending.push((*entity, textures, alloc));
                }
                Err(err) => {
                    tracing::warn!(
                        "allocate_terrain_gpu_storage: failed to allocate textures for terrain \
                         ({err}); will retry next frame"
                    );
                }
            }
        }
    }

    // Second pass: install the freshly allocated storage. The slot
    // map is intentionally reset because a reallocation
    // invalidates every cached slot index.
    for (entity, textures, alloc) in pending {
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        world.add_component(entity, storage);
    }
}

/// Drain [`TerrainGpuReleaseQueue`] and release each queued slot on
/// the recorded parent's [`TerrainGpuStorage`].
///
/// `streaming::despawn_orphaned_terrain_tiles_system` (`runtime`) has
/// no dependency on this module (`runtime-render`), so it cannot call
/// [`TerrainGpuStorage::release_slot`] directly when a tile evicts —
/// it queues the release instead. This system is the other half of
/// that split: scheduled every `Phase::PreRender` tick by
/// [`crate::TerrainRenderPlugin`], ahead of
/// [`allocate_terrain_gpu_storage_system`] so a slot freed this frame
/// is available for reallocation in the same tick. Draining
/// unconditionally every frame is what keeps the queue bounded while
/// `runtime-render` is enabled — see [`TerrainGpuReleaseQueue`]'s docs
/// for the `runtime`-only case where nothing drains it.
///
/// A parent entity that died before this system ran (fully despawned,
/// not just missing the `Terrain` component) has no `TerrainGpuStorage`
/// to look up; the queued entry is simply dropped, which is correct —
/// the storage component died with the entity.
pub fn drain_terrain_gpu_release_queue_system(world: &mut World) {
    let Some(queue) = world.get_resource_mut::<TerrainGpuReleaseQueue>() else {
        return;
    };
    let pending = queue.drain();
    for (parent, coord) in pending {
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(parent) {
            storage.release_slot(coord);
        }
    }
}

fn collect_terrains(world: &World) -> Vec<acacia_core::Entity> {
    let tid = ComponentTypeId::of::<Terrain>();
    let mut out = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(tid) {
            continue;
        }
        out.extend(table.entities().iter().copied());
    }
    out
}

fn tile_capacity_for(
    terrain: &Terrain,
    _data: &crate::data::TerrainData,
    device: &wgpu::Device,
) -> u32 {
    let max_layers = device.limits().max_texture_array_layers;
    let grid_tiles = terrain.grid_size.x.saturating_mul(terrain.grid_size.y);
    // Start with the whole grid (the simplest "every tile resident"
    // policy) and clamp by the GPU limit + the spec's minimum.
    grid_tiles
        .max(MIN_TILE_CAPACITY)
        .min(max_layers.max(MIN_TILE_CAPACITY))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{HeightmapFormat, TerrainData};

    fn dummy_alloc(format: HeightmapFormat) -> TerrainGpuAllocation {
        TerrainGpuAllocation {
            tile_capacity: 4,
            heightmap_resolution: 17,
            splatmap_resolution: 17,
            layer_resolution: 256,
            layer_capacity: 4,
            heightmap_format: format,
            heightmap_mip_levels: 1,
        }
    }

    #[test]
    fn new_storage_has_no_textures_or_slots() {
        let storage = TerrainGpuStorage::new();
        assert!(!storage.is_allocated());
        assert!(storage.textures().is_none());
        assert_eq!(storage.slot_count(), 0);
        assert!(storage.slot_for(UVec2::new(0, 0)).is_none());
    }

    #[test]
    fn assign_slot_before_allocation_errors() {
        let mut storage = TerrainGpuStorage::new();
        let err = storage.assign_slot(UVec2::ZERO).unwrap_err();
        assert_eq!(err, SlotError::NotAllocated);
    }

    #[test]
    fn matches_allocation_detects_stale_parameters() {
        let mut storage = TerrainGpuStorage::new();
        let original = dummy_alloc(HeightmapFormat::R16Unorm);
        storage.last_alloc = Some(original);
        assert!(storage.matches_allocation(&original));
        let differing = TerrainGpuAllocation {
            heightmap_format: HeightmapFormat::R32Float,
            ..original
        };
        assert!(!storage.matches_allocation(&differing));
        // No prior allocation -> never matches.
        let fresh = TerrainGpuStorage::new();
        assert!(!fresh.matches_allocation(&original));
    }

    #[test]
    fn assign_slot_assigns_and_reuses() {
        let mut storage = TerrainGpuStorage::new();
        // Inject a fake "allocated" state by giving it textures
        // via a unit-test path. The real allocation system does
        // this; tests bypass GpuDevice.
        let device = match try_device() {
            Some(d) => d,
            None => {
                eprintln!("skipping: no wgpu adapter");
                return;
            }
        };
        let alloc = dummy_alloc(HeightmapFormat::R32Float);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        storage.replace_with(textures, alloc);

        // First assignment hands out slot 0.
        let s0 = storage.assign_slot(UVec2::new(0, 0)).unwrap();
        let s1 = storage.assign_slot(UVec2::new(1, 0)).unwrap();
        let s2 = storage.assign_slot(UVec2::new(2, 0)).unwrap();
        let s3 = storage.assign_slot(UVec2::new(3, 0)).unwrap();
        // Four distinct slots within [0, capacity).
        let mut slots = [s0, s1, s2, s3];
        slots.sort();
        assert_eq!(slots, [0, 1, 2, 3]);
        // Re-assigning an existing tile returns the same slot.
        assert_eq!(storage.assign_slot(UVec2::new(0, 0)).unwrap(), s0);
    }

    #[test]
    fn assign_slot_returns_out_of_slots_when_full() {
        let device = match try_device() {
            Some(d) => d,
            None => {
                eprintln!("skipping: no wgpu adapter");
                return;
            }
        };
        let alloc = dummy_alloc(HeightmapFormat::R32Float);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        // Fill all 4 slots.
        for i in 0..4 {
            storage.assign_slot(UVec2::new(i, 0)).unwrap();
        }
        // 5th tile -> out of slots.
        let err = storage.assign_slot(UVec2::new(4, 0)).unwrap_err();
        assert!(matches!(err, SlotError::OutOfSlots { capacity: 4 }));
    }

    #[test]
    fn release_slot_makes_slot_available() {
        let device = match try_device() {
            Some(d) => d,
            None => {
                eprintln!("skipping: no wgpu adapter");
                return;
            }
        };
        let alloc = dummy_alloc(HeightmapFormat::R32Float);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        for i in 0..4 {
            storage.assign_slot(UVec2::new(i, 0)).unwrap();
        }
        let released = storage.release_slot(UVec2::new(2, 0));
        assert!(released.is_some());
        // Now there's room for a new tile.
        let new_slot = storage.assign_slot(UVec2::new(5, 0)).unwrap();
        // It should reuse the released slot (linear scan finds it first).
        assert_eq!(new_slot, released.unwrap());
    }

    #[test]
    fn allocation_system_no_op_without_gpu() {
        let mut world = World::new();
        world.register_component::<Terrain>("Terrain");
        world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
        let entity = world.spawn();
        world.add_component(entity, dummy_terrain());
        allocate_terrain_gpu_storage_system(&mut world);
        // No GpuDevice -> system bails before walking entities.
        assert!(world.get_component::<TerrainGpuStorage>(entity).is_none());
    }

    fn dummy_terrain() -> Terrain {
        use acacia_core::AssetId;
        use acacia_loader::Handle;
        let data = TerrainData {
            grid_size: UVec2::new(2, 2),
            tile_world_size: 256.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: 17,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: 17,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let handle = Handle::<TerrainData>::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(data);
        Terrain {
            terrain_data: handle,
            grid_size: UVec2::new(2, 2),
            tile_world_size: 256.0,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: crate::components::StreamingConfig::default(),
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        }
    }

    /// Companion to `try_device` that also returns the queue. Tests
    /// exercising `rebuild_slot_map` need the queue to upload to
    /// the storage buffer.
    fn try_device_with_queue() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok()?;
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("acacia.terrain.gpu_storage.test.device_q"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            ..Default::default()
        }))
        .ok()?;
        Some((device, queue))
    }

    #[test]
    fn rebuild_slot_map_allocates_buffer_and_marks_unloaded_for_missing_tiles() {
        let Some((device, queue)) = try_device_with_queue() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let mut storage = TerrainGpuStorage::new();
        // No textures yet; rebuild_slot_map should still allocate
        // the slot-map buffer because grid_size > 0.
        let changed = storage.rebuild_slot_map(&device, &queue, UVec2::new(2, 2));
        assert!(changed, "first rebuild should allocate");
        assert!(storage.slot_map_buffer().is_some());
        assert_eq!(storage.slot_map_grid_size(), UVec2::new(2, 2));
    }

    #[test]
    fn rebuild_slot_map_skips_gpu_write_when_unchanged() {
        let Some((device, queue)) = try_device_with_queue() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let mut storage = TerrainGpuStorage::new();
        let first = storage.rebuild_slot_map(&device, &queue, UVec2::new(2, 2));
        assert!(first);
        // Identical state -> no-op.
        let second = storage.rebuild_slot_map(&device, &queue, UVec2::new(2, 2));
        assert!(!second, "no-change rebuild should skip the GPU write");
    }

    #[test]
    fn rebuild_slot_map_reallocates_on_grid_size_change() {
        let Some((device, queue)) = try_device_with_queue() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let mut storage = TerrainGpuStorage::new();
        storage.rebuild_slot_map(&device, &queue, UVec2::new(2, 2));
        let changed = storage.rebuild_slot_map(&device, &queue, UVec2::new(4, 4));
        assert!(changed, "grid-size change should reallocate the buffer");
        assert_eq!(storage.slot_map_grid_size(), UVec2::new(4, 4));
    }

    // -------------------------------------------------------------
    // Hole-mask buffer tests
    // -------------------------------------------------------------

    #[test]
    fn hole_mask_buffer_allocates_on_rebuild() {
        let Some((device, queue)) = try_device_with_queue() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let alloc = dummy_alloc(HeightmapFormat::R32Float);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        // Words-per-slot must be cached from the allocation's
        // heightmap resolution; the buffer starts unallocated.
        assert!(storage.hole_mask_buffer().is_none());
        assert_eq!(
            storage.hole_mask_words_per_slot(),
            HoleMask::word_count(alloc.heightmap_resolution) as u32,
        );
        let allocated = storage.ensure_hole_mask_buffer(&device, &queue);
        assert!(allocated, "first ensure should allocate");
        assert!(storage.hole_mask_buffer().is_some());
        // Idempotent on a second call with the same shape.
        let again = storage.ensure_hole_mask_buffer(&device, &queue);
        assert!(!again, "no-op when shape is unchanged");
    }

    #[test]
    fn hole_mask_buffer_size_matches_grid() {
        let Some((device, queue)) = try_device_with_queue() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let alloc = dummy_alloc(HeightmapFormat::R32Float);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        storage.ensure_hole_mask_buffer(&device, &queue);
        let buf = storage.hole_mask_buffer().unwrap();
        let words_per_slot = HoleMask::word_count(alloc.heightmap_resolution) as u64;
        let expected_bytes =
            (alloc.tile_capacity as u64) * words_per_slot * (std::mem::size_of::<u32>() as u64);
        assert_eq!(buf.size(), expected_bytes);
    }

    #[test]
    fn hole_mask_buffer_writes_bits_at_correct_offset() {
        let Some((device, queue)) = try_device_with_queue() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let alloc = dummy_alloc(HeightmapFormat::R32Float);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        storage.ensure_hole_mask_buffer(&device, &queue);
        let words_per_slot = storage.hole_mask_words_per_slot() as usize;
        let bits = vec![0xAA55_AA55u32; words_per_slot];
        // Slot 0 — happy path.
        storage.write_hole_mask_slot(&queue, 0, &bits).unwrap();
        // Slot near capacity — exercises the byte_offset math.
        storage
            .write_hole_mask_slot(&queue, alloc.tile_capacity - 1, &bits)
            .unwrap();
        // Out-of-range slot rejected.
        let err = storage
            .write_hole_mask_slot(&queue, alloc.tile_capacity, &bits)
            .unwrap_err();
        assert!(matches!(err, HoleMaskUploadError::SlotOutOfRange { .. }));
        // Wrong word count rejected.
        let short = vec![0u32; words_per_slot - 1];
        let err = storage.write_hole_mask_slot(&queue, 0, &short).unwrap_err();
        assert!(matches!(err, HoleMaskUploadError::WordCountMismatch { .. }));
    }

    #[test]
    fn hole_mask_buffer_resets_on_replace_with() {
        let Some((device, queue)) = try_device_with_queue() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let alloc = dummy_alloc(HeightmapFormat::R32Float);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        storage.ensure_hole_mask_buffer(&device, &queue);
        assert!(storage.hole_mask_buffer().is_some());
        // Replace with a fresh allocation -> buffer must drop so the
        // next ensure picks up the new shape.
        let textures2 = allocate_terrain_textures(&device, alloc).unwrap();
        storage.replace_with(textures2, alloc);
        assert!(storage.hole_mask_buffer().is_none());
    }

    #[test]
    fn write_hole_mask_slot_errors_before_allocation() {
        let storage = TerrainGpuStorage::new();
        // Without textures + buffer, write fails.
        let Some((_, queue)) = try_device_with_queue() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let err = storage.write_hole_mask_slot(&queue, 0, &[]).unwrap_err();
        assert!(matches!(err, HoleMaskUploadError::NotAllocated));
    }

    // -------------------------------------------------------------
    // Normal-map bookkeeping (spec §5 / §11)
    // -------------------------------------------------------------

    #[test]
    fn fresh_storage_has_no_normal_maps_uploaded() {
        let storage = TerrainGpuStorage::new();
        assert!(!storage.has_any_normal_map());
        assert!(!storage.has_normal_map_for_slot(0));
    }

    #[test]
    fn mark_normal_map_uploaded_tracks_per_slot() {
        let mut storage = TerrainGpuStorage::new();
        storage.mark_normal_map_uploaded(3);
        assert!(storage.has_any_normal_map());
        assert!(storage.has_normal_map_for_slot(3));
        assert!(!storage.has_normal_map_for_slot(0));
        storage.mark_normal_map_uploaded(0);
        assert!(storage.has_normal_map_for_slot(0));
    }

    #[test]
    fn release_slot_clears_normal_map_marker() {
        // The render feature drives `frame.use_precomputed_normals`
        // off `has_any_normal_map()`, so the marker MUST drop when
        // the slot evicts — otherwise an unloaded slot would still
        // report normals while its `terrain_normal` layer holds
        // stale (or about-to-be-overwritten) data.
        let Some(device) = try_device() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let alloc = dummy_alloc(HeightmapFormat::R32Float);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        let slot = storage.assign_slot(UVec2::new(0, 0)).unwrap();
        storage.mark_normal_map_uploaded(slot);
        assert!(storage.has_any_normal_map());
        storage.release_slot(UVec2::new(0, 0));
        assert!(
            !storage.has_any_normal_map(),
            "release_slot must drop the per-slot normal-map marker",
        );
    }

    #[test]
    fn replace_with_clears_normal_map_markers() {
        let Some(device) = try_device() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let alloc = dummy_alloc(HeightmapFormat::R32Float);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        storage.mark_normal_map_uploaded(2);
        assert!(storage.has_any_normal_map());
        // Hot-reload of the underlying allocation must reset state —
        // the new texture array starts empty so legacy markers would
        // lie about what's GPU-resident.
        let textures2 = allocate_terrain_textures(&device, alloc).unwrap();
        storage.replace_with(textures2, alloc);
        assert!(!storage.has_any_normal_map());
    }

    fn try_device() -> Option<wgpu::Device> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok()?;
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let (device, _queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("acacia.terrain.test.gpu_storage"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            }))
            .ok()?;
        Some(device)
    }
}
