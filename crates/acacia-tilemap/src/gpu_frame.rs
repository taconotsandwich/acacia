use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{Entity, Resource};
use acacia_ecs::World;
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use bytemuck::cast_slice;

use crate::frame_prep::{
    CollectedTilemap, TilemapGeometryTableKey, TilemapInfoKey, TilemapLookupTableKey, TilemapPreparedFrame,
};
use crate::render_resources::TilemapRenderResources;
use crate::tilemap::Tilemap2D;

mod cell_grid;
mod tint_table;

use cell_grid::TilemapCellGrid;
use tint_table::TilemapTintTable;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TilemapRenderResourceKey {
    info_tiles_bgl: usize,
    atlas_bgl: usize,
    sampler: usize,
}

impl TilemapRenderResourceKey {
    fn new(resources: &TilemapRenderResources) -> Self {
        Self {
            info_tiles_bgl: &resources.info_tiles_bgl as *const _ as usize,
            atlas_bgl: &resources.atlas_bgl as *const _ as usize,
            sampler: &resources.sampler as *const _ as usize,
        }
    }
}

pub struct TilemapGpuDraw {
    pub(crate) prepared_index: usize,
    pub(crate) cell_count: u32,
    pub(crate) info_tiles_bind_group: Arc<acacia_gpu::api::BindGroup>,
    pub(crate) atlas_bind_group: Arc<acacia_gpu::api::BindGroup>,
}

/// GPU state of every drawn tilemap. A tilemap's slot, and the cell grid
/// resident in it, lives as long as its entity holds a `Tilemap2D`.
pub struct TilemapGpuPreparedFrame {
    draws: Vec<TilemapGpuDraw>,
    slots: HashMap<Entity, TilemapGpuSlot>,
    grid_scratch: Vec<[u32; 2]>,
    atlas_bind_groups: HashMap<GpuTextureId, Arc<acacia_gpu::api::BindGroup>>,
    resource_key: Option<TilemapRenderResourceKey>,
}

impl Resource for TilemapGpuPreparedFrame {}

impl TilemapGpuPreparedFrame {
    pub fn new() -> Self {
        Self {
            draws: Vec::new(),
            slots: HashMap::new(),
            grid_scratch: Vec::new(),
            atlas_bind_groups: HashMap::new(),
            resource_key: None,
        }
    }

    pub fn clear(&mut self) {
        self.draws.clear();
    }

    pub fn draws(&self) -> &[TilemapGpuDraw] {
        &self.draws
    }

    /// Upload `prepared`'s tilemaps, whose cells `world` holds, and collect
    /// their draws.
    pub fn upload(
        &mut self,
        world: &World,
        gpu: &GpuDevice,
        resources: &TilemapRenderResources,
        textures: &TextureStore,
        prepared: &TilemapPreparedFrame,
    ) -> Result<(), acacia_gpu::GpuError> {
        let key = TilemapRenderResourceKey::new(resources);
        if self.resource_key != Some(key) {
            self.slots.clear();
            self.atlas_bind_groups.clear();
            self.resource_key = Some(key);
        }

        self.draws.clear();
        let grid_limit = cell_grid::storage_binding_limit(gpu);
        let mut live_atlases = HashSet::new();
        for (prepared_index, collected) in prepared.tilemaps.iter().enumerate() {
            let Ok(cell_count) = u32::try_from(collected.visible_cell_count()) else {
                continue;
            };
            if cell_count == 0 {
                continue;
            }
            let Some(atlas_handle) = collected.atlas_texture else {
                continue;
            };
            let Ok(atlas_view) = textures.view(atlas_handle) else {
                continue;
            };
            let Some(tilemap) = world.get_component::<Tilemap2D>(collected.entity) else {
                continue;
            };

            let slot = self.slots.entry(collected.entity).or_insert_with(TilemapGpuSlot::new);
            let Some(info_tiles_bind_group) = slot.upload(
                gpu,
                &resources.info_tiles_bgl,
                collected,
                &tilemap,
                grid_limit,
                &mut self.grid_scratch,
            )?
            else {
                continue;
            };
            live_atlases.insert(atlas_handle);
            let atlas_bind_group = if let Some(bind_group) = self.atlas_bind_groups.get(&atlas_handle) {
                bind_group.clone()
            } else {
                let bind_group = Arc::new(gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                    label: Some("acacia.render2d.atlas_bg"),
                    layout: &resources.atlas_bgl,
                    entries: &[
                        acacia_gpu::api::BindGroupEntry {
                            binding: 0,
                            resource: acacia_gpu::api::BindingResource::TextureView(atlas_view),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 1,
                            resource: acacia_gpu::api::BindingResource::Sampler(&resources.sampler),
                        },
                    ],
                })?);
                self.atlas_bind_groups.insert(atlas_handle, bind_group.clone());
                bind_group
            };

            self.draws.push(TilemapGpuDraw {
                prepared_index,
                cell_count,
                info_tiles_bind_group,
                atlas_bind_group,
            });
        }

        self.atlas_bind_groups.retain(|atlas, _| live_atlases.contains(atlas));
        self.slots
            .retain(|entity, _| world.get_component::<Tilemap2D>(*entity).is_some());
        Ok(())
    }
}

impl Default for TilemapGpuPreparedFrame {
    fn default() -> Self {
        Self::new()
    }
}

struct TilemapGpuSlot {
    info: GpuUploadBuffer,
    cells: TilemapCellGrid,
    tile_uvs: GpuUploadBuffer,
    tile_geom: GpuUploadBuffer,
    tint: GpuUploadBuffer,
    tint_table: TilemapTintTable,
    info_key: Option<TilemapInfoKey>,
    tile_uvs_key: Option<TilemapLookupTableKey>,
    tile_geom_key: Option<TilemapGeometryTableKey>,
    bind_group: Option<Arc<acacia_gpu::api::BindGroup>>,
    bind_group_revisions: [u64; 5],
}

impl TilemapGpuSlot {
    fn new() -> Self {
        Self {
            info: GpuUploadBuffer::new(acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST),
            cells: TilemapCellGrid::new(),
            tile_uvs: GpuUploadBuffer::new(acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST),
            tile_geom: GpuUploadBuffer::new(acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST),
            tint: GpuUploadBuffer::new(acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST),
            tint_table: TilemapTintTable::new(),
            info_key: None,
            tile_uvs_key: None,
            tile_geom_key: None,
            bind_group: None,
            bind_group_revisions: [0; 5],
        }
    }

    /// The draw's group-1 bind group, or `None` when the tilemap's cell grid
    /// is larger than `grid_limit`, the device's largest storage binding.
    fn upload(
        &mut self,
        gpu: &GpuDevice,
        info_tiles_bgl: &acacia_gpu::api::BindGroupLayout,
        collected: &CollectedTilemap,
        tilemap: &Tilemap2D,
        grid_limit: u64,
        grid_scratch: &mut Vec<[u32; 2]>,
    ) -> Result<Option<Arc<acacia_gpu::api::BindGroup>>, acacia_gpu::GpuError> {
        if !self.cells.sync(gpu, tilemap, grid_limit, grid_scratch)? {
            return Ok(None);
        }
        self.info.write(
            gpu,
            "acacia.render2d.info_uniform",
            bytemuck::bytes_of(&collected.info),
            self.info_key != Some(collected.upload_keys.info),
        )?;
        self.info_key = Some(collected.upload_keys.info);
        self.tile_uvs.write(
            gpu,
            "acacia.render2d.tile_uvs_storage",
            cast_slice(collected.tile_uvs.as_ref()),
            self.tile_uvs_key != Some(collected.upload_keys.tile_uvs),
        )?;
        self.tile_uvs_key = Some(collected.upload_keys.tile_uvs);
        self.tile_geom.write(
            gpu,
            "acacia.render2d.tile_geom_storage",
            cast_slice(collected.tile_geom.as_ref()),
            self.tile_geom_key != Some(collected.upload_keys.tile_geom),
        )?;
        self.tile_geom_key = Some(collected.upload_keys.tile_geom);
        let tint_changed = self.tint_table.sync(tilemap);
        self.tint.write(
            gpu,
            "acacia.render2d.tint_table_storage",
            cast_slice(self.tint_table.entries()),
            tint_changed,
        )?;

        let revisions = [
            self.info.buffer_revision,
            self.cells.buffer_revision,
            self.tile_uvs.buffer_revision,
            self.tile_geom.buffer_revision,
            self.tint.buffer_revision,
        ];
        if self.bind_group.is_none() || self.bind_group_revisions != revisions {
            self.bind_group = Some(Arc::new(gpu.create_bind_group(
                &acacia_gpu::api::BindGroupDescriptor {
                    label: Some("acacia.render2d.info_tiles_bg"),
                    layout: info_tiles_bgl,
                    entries: &[
                        acacia_gpu::api::BindGroupEntry {
                            binding: 0,
                            resource: self.info.buffer().as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 1,
                            resource: self.cells.buffer().as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 2,
                            resource: self.tile_uvs.buffer().as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 3,
                            resource: self.tile_geom.buffer().as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 4,
                            resource: self.tint.buffer().as_entire_binding(),
                        },
                    ],
                },
            )?));
            self.bind_group_revisions = revisions;
        }

        Ok(self.bind_group.clone())
    }
}

struct GpuUploadBuffer {
    buffer: Option<acacia_gpu::api::Buffer>,
    aligned_upload: Vec<u8>,
    capacity: u64,
    usage: acacia_rhi::BufferUsages,
    buffer_revision: u64,
    write_revision: u64,
}

impl GpuUploadBuffer {
    fn new(usage: acacia_rhi::BufferUsages) -> Self {
        Self {
            buffer: None,
            aligned_upload: Vec::new(),
            capacity: 0,
            usage,
            buffer_revision: 0,
            write_revision: 0,
        }
    }

    fn write(
        &mut self,
        gpu: &GpuDevice,
        label: &str,
        data: &[u8],
        key_changed: bool,
    ) -> Result<(), acacia_gpu::GpuError> {
        let aligned_len = (data.len().max(1) + 3) & !3;
        let required = aligned_len as u64;
        let mut created = false;
        if self.buffer.is_none() || self.capacity < required {
            let capacity = next_buffer_capacity(required);
            self.buffer = Some(gpu.create_buffer(&acacia_rhi::BufferDescriptor::labeled(label, capacity, self.usage))?);
            self.capacity = capacity;
            self.buffer_revision += 1;
            created = true;
        }

        if !created && !key_changed {
            return Ok(());
        }

        let upload = if data.len() == aligned_len {
            data
        } else {
            self.aligned_upload.clear();
            self.aligned_upload.extend_from_slice(data);
            self.aligned_upload.resize(aligned_len, 0);
            &self.aligned_upload
        };
        gpu.write_buffer(self.buffer.as_ref().unwrap(), 0, upload)?;
        self.write_revision += 1;
        Ok(())
    }

    fn buffer(&self) -> &acacia_gpu::api::Buffer {
        self.buffer.as_ref().unwrap()
    }
}

fn next_buffer_capacity(required: u64) -> u64 {
    required.max(64).next_power_of_two()
}

pub fn upload_tilemap_gpu_frame_system(world: &mut World) {
    let mut gpu_frame = world.remove_resource::<TilemapGpuPreparedFrame>().unwrap_or_default();

    let ready = {
        let gpu = world.get_resource::<GpuDevice>();
        let resources = world.get_resource::<TilemapRenderResources>();
        let textures = world.get_resource::<TextureStore>();
        let prepared = world.get_resource::<TilemapPreparedFrame>();
        match (gpu, resources, textures, prepared) {
            (Some(gpu), Some(resources), Some(textures), Some(prepared)) => {
                match gpu_frame.upload(world, &gpu, &resources, &textures, &prepared) {
                    Ok(()) => true,
                    Err(error) => {
                        tracing::warn!(%error, "failed to upload tilemap GPU frame");
                        false
                    }
                }
            }
            _ => false,
        }
    };

    if !ready {
        gpu_frame.clear();
    }
    world.insert_resource(gpu_frame);
}

#[cfg(test)]
#[path = "tests/gpu_frame/mod.rs"]
mod tests;
