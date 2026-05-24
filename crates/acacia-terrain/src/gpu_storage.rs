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
    /// Last allocation parameters; used for staleness detection.
    last_alloc: Option<TerrainGpuAllocation>,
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
    /// tile is not in the map.
    pub fn release_slot(&mut self, coord: UVec2) -> Option<u32> {
        self.tile_slots.remove(&coord)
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
            let alloc = TerrainGpuAllocation {
                tile_capacity: tile_capacity_for(&terrain, &data, device_ptr),
                heightmap_resolution: data.heightmap_resolution,
                splatmap_resolution: data.splatmap_resolution,
                layer_resolution: DEFAULT_LAYER_RESOLUTION,
                layer_capacity: data.layers.len().max(1) as u32,
                heightmap_format: data.heightmap_format,
            };
            let needs_alloc = match world.get_component::<TerrainGpuStorage>(*entity) {
                Some(existing) => !existing.matches_allocation(&alloc),
                None => true,
            };
            if !needs_alloc {
                continue;
            }
            match allocate_terrain_textures(device_ptr, alloc) {
                Ok(textures) => pending.push((*entity, textures, alloc)),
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
        }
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
        }))?;
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let (device, _queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("acacia.terrain.test.gpu_storage"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            },
            None,
        ))
        .ok()?;
        Some(device)
    }
}
