use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::Resource;
use acacia_ecs::World;
use acacia_gpu::{GpuDevice, TextureHandle, TextureStore};
use bytemuck::cast_slice;

use crate::frame_prep::{
    CollectedTilemap, TilemapCellCoordsKey, TilemapGeometryTableKey, TilemapInfoKey,
    TilemapLookupTableKey, TilemapPreparedFrame, TilemapTilesKey,
};
use crate::render_resources::TilemapRenderResources;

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

pub struct TilemapGpuPreparedFrame {
    draws: Vec<TilemapGpuDraw>,
    slots: Vec<TilemapGpuSlot>,
    atlas_bind_groups: HashMap<TextureHandle, Arc<acacia_gpu::api::BindGroup>>,
    resource_key: Option<TilemapRenderResourceKey>,
}

impl Resource for TilemapGpuPreparedFrame {}

unsafe impl Send for TilemapGpuPreparedFrame {}
unsafe impl Sync for TilemapGpuPreparedFrame {}

impl TilemapGpuPreparedFrame {
    pub fn new() -> Self {
        Self {
            draws: Vec::new(),
            slots: Vec::new(),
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

    pub fn upload(
        &mut self,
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
        let mut live_atlases = HashSet::new();
        for (prepared_index, collected) in prepared.tilemaps.iter().enumerate() {
            let cell_count = collected.tile_buffer.len();
            if cell_count == 0 {
                continue;
            }
            let Some(atlas_handle) = collected.atlas_texture else {
                continue;
            };
            let Ok(atlas_view) = textures.view(atlas_handle) else {
                continue;
            };

            live_atlases.insert(atlas_handle);
            let slot_index = self.draws.len();
            while self.slots.len() <= slot_index {
                self.slots.push(TilemapGpuSlot::new());
            }

            let info_tiles_bind_group = {
                let slot = &mut self.slots[slot_index];
                slot.upload(gpu, resources, collected)?
            };
            let atlas_bind_group = if let Some(bind_group) =
                self.atlas_bind_groups.get(&atlas_handle)
            {
                bind_group.clone()
            } else {
                let bind_group = Arc::new(gpu.create_bind_group(
                    &acacia_gpu::api::BindGroupDescriptor {
                        label: Some("acacia.render2d.atlas_bg"),
                        layout: &resources.atlas_bgl,
                        entries: &[
                            acacia_gpu::api::BindGroupEntry {
                                binding: 0,
                                resource: acacia_gpu::api::BindingResource::TextureView(atlas_view),
                            },
                            acacia_gpu::api::BindGroupEntry {
                                binding: 1,
                                resource: acacia_gpu::api::BindingResource::Sampler(
                                    &resources.sampler,
                                ),
                            },
                        ],
                    },
                )?);
                self.atlas_bind_groups
                    .insert(atlas_handle, bind_group.clone());
                bind_group
            };

            self.draws.push(TilemapGpuDraw {
                prepared_index,
                cell_count: cell_count as u32,
                info_tiles_bind_group,
                atlas_bind_group,
            });
        }

        self.atlas_bind_groups
            .retain(|atlas, _| live_atlases.contains(atlas));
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
    tiles: GpuUploadBuffer,
    tile_uvs: GpuUploadBuffer,
    cell_coords: GpuUploadBuffer,
    tile_geom: GpuUploadBuffer,
    info_key: Option<TilemapInfoKey>,
    tiles_key: Option<TilemapTilesKey>,
    tile_uvs_key: Option<TilemapLookupTableKey>,
    cell_coords_key: Option<TilemapCellCoordsKey>,
    tile_geom_key: Option<TilemapGeometryTableKey>,
    bind_group: Option<Arc<acacia_gpu::api::BindGroup>>,
    bind_group_revisions: [u64; 5],
}

impl TilemapGpuSlot {
    fn new() -> Self {
        Self {
            info: GpuUploadBuffer::new(
                acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
            ),
            tiles: GpuUploadBuffer::new(
                acacia_gpu::api::BufferUsages::STORAGE | acacia_gpu::api::BufferUsages::COPY_DST,
            ),
            tile_uvs: GpuUploadBuffer::new(
                acacia_gpu::api::BufferUsages::STORAGE | acacia_gpu::api::BufferUsages::COPY_DST,
            ),
            cell_coords: GpuUploadBuffer::new(
                acacia_gpu::api::BufferUsages::STORAGE | acacia_gpu::api::BufferUsages::COPY_DST,
            ),
            tile_geom: GpuUploadBuffer::new(
                acacia_gpu::api::BufferUsages::STORAGE | acacia_gpu::api::BufferUsages::COPY_DST,
            ),
            info_key: None,
            tiles_key: None,
            tile_uvs_key: None,
            cell_coords_key: None,
            tile_geom_key: None,
            bind_group: None,
            bind_group_revisions: [0; 5],
        }
    }

    fn upload(
        &mut self,
        gpu: &GpuDevice,
        resources: &TilemapRenderResources,
        collected: &CollectedTilemap,
    ) -> Result<Arc<acacia_gpu::api::BindGroup>, acacia_gpu::GpuError> {
        self.info.write(
            gpu,
            "acacia.render2d.info_uniform",
            bytemuck::bytes_of(&collected.info),
            self.info_key != Some(collected.upload_keys.info),
        )?;
        self.info_key = Some(collected.upload_keys.info);
        self.tiles.write(
            gpu,
            "acacia.render2d.tile_storage",
            cast_slice(collected.tile_buffer.as_ref()),
            self.tiles_key != Some(collected.upload_keys.tiles),
        )?;
        self.tiles_key = Some(collected.upload_keys.tiles);
        self.tile_uvs.write(
            gpu,
            "acacia.render2d.tile_uvs_storage",
            cast_slice(collected.tile_uvs.as_ref()),
            self.tile_uvs_key != Some(collected.upload_keys.tile_uvs),
        )?;
        self.tile_uvs_key = Some(collected.upload_keys.tile_uvs);
        self.cell_coords.write(
            gpu,
            "acacia.render2d.cell_coords_storage",
            cast_slice(collected.cell_coords.as_ref()),
            self.cell_coords_key != Some(collected.upload_keys.cell_coords),
        )?;
        self.cell_coords_key = Some(collected.upload_keys.cell_coords);
        self.tile_geom.write(
            gpu,
            "acacia.render2d.tile_geom_storage",
            cast_slice(collected.tile_geom.as_ref()),
            self.tile_geom_key != Some(collected.upload_keys.tile_geom),
        )?;
        self.tile_geom_key = Some(collected.upload_keys.tile_geom);

        let revisions = [
            self.info.buffer_revision,
            self.tiles.buffer_revision,
            self.tile_uvs.buffer_revision,
            self.cell_coords.buffer_revision,
            self.tile_geom.buffer_revision,
        ];
        if self.bind_group.is_none() || self.bind_group_revisions != revisions {
            self.bind_group = Some(Arc::new(gpu.create_bind_group(
                &acacia_gpu::api::BindGroupDescriptor {
                    label: Some("acacia.render2d.info_tiles_bg"),
                    layout: &resources.info_tiles_bgl,
                    entries: &[
                        acacia_gpu::api::BindGroupEntry {
                            binding: 0,
                            resource: self.info.buffer().as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 1,
                            resource: self.tiles.buffer().as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 2,
                            resource: self.tile_uvs.buffer().as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 3,
                            resource: self.cell_coords.buffer().as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 4,
                            resource: self.tile_geom.buffer().as_entire_binding(),
                        },
                    ],
                },
            )?));
            self.bind_group_revisions = revisions;
        }

        Ok(self.bind_group.as_ref().unwrap().clone())
    }
}

struct GpuUploadBuffer {
    buffer: Option<acacia_gpu::api::Buffer>,
    aligned_upload: Vec<u8>,
    capacity: u64,
    usage: acacia_gpu::api::BufferUsages,
    buffer_revision: u64,
    write_revision: u64,
}

impl GpuUploadBuffer {
    fn new(usage: acacia_gpu::api::BufferUsages) -> Self {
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
            self.buffer = Some(gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                label: Some(label),
                size: capacity,
                usage: self.usage,
                mapped_at_creation: false,
            })?);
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
    let mut gpu_frame = world
        .remove_resource::<TilemapGpuPreparedFrame>()
        .unwrap_or_default();

    let ready = {
        let gpu = world.get_resource::<GpuDevice>();
        let resources = world.get_resource::<TilemapRenderResources>();
        let textures = world.get_resource::<TextureStore>();
        let prepared = world.get_resource::<TilemapPreparedFrame>();
        match (gpu, resources, textures, prepared) {
            (Some(gpu), Some(resources), Some(textures), Some(prepared)) => {
                match gpu_frame.upload(gpu, resources, textures, prepared) {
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
mod tests {
    use super::*;

    fn try_init_gpu() -> Option<GpuDevice> {
        match GpuDevice::new(None) {
            Ok(device) => Some(device),
            Err(err) => {
                eprintln!("skipping GPU test: {err}");
                None
            }
        }
    }

    #[test]
    fn buffer_capacity_is_power_of_two_with_a_small_allocation_floor() {
        assert_eq!(next_buffer_capacity(0), 64);
        assert_eq!(next_buffer_capacity(1), 64);
        assert_eq!(next_buffer_capacity(64), 64);
        assert_eq!(next_buffer_capacity(65), 128);
        assert_eq!(next_buffer_capacity(257), 512);
    }

    #[test]
    fn upload_buffer_reuses_capacity_and_skips_unchanged_payloads() {
        let Some(gpu) = try_init_gpu() else { return };
        let usage =
            acacia_gpu::api::BufferUsages::STORAGE | acacia_gpu::api::BufferUsages::COPY_DST;
        let mut buffer = GpuUploadBuffer::new(usage);

        buffer.write(&gpu, "tilemap-test", &[1; 16], true).unwrap();
        assert_eq!(buffer.capacity, 64);
        assert_eq!(buffer.buffer_revision, 1);
        assert_eq!(buffer.write_revision, 1);

        buffer.write(&gpu, "tilemap-test", &[1; 16], false).unwrap();
        assert_eq!(buffer.buffer_revision, 1);
        assert_eq!(buffer.write_revision, 1);

        buffer.write(&gpu, "tilemap-test", &[2; 16], true).unwrap();
        assert_eq!(buffer.buffer_revision, 1);
        assert_eq!(buffer.write_revision, 2);

        buffer.write(&gpu, "tilemap-test", &[3; 68], true).unwrap();
        assert_eq!(buffer.capacity, 128);
        assert_eq!(buffer.buffer_revision, 2);
        assert_eq!(buffer.write_revision, 3);
    }
}
