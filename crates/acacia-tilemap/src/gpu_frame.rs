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
    pub(crate) info_tiles_bind_group: Arc<wgpu::BindGroup>,
    pub(crate) atlas_bind_group: Arc<wgpu::BindGroup>,
}

pub struct TilemapGpuPreparedFrame {
    draws: Vec<TilemapGpuDraw>,
    slots: Vec<TilemapGpuSlot>,
    atlas_bind_groups: HashMap<TextureHandle, Arc<wgpu::BindGroup>>,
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
    ) {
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
                slot.upload(gpu, resources, collected)
            };
            let atlas_bind_group =
                if let Some(bind_group) = self.atlas_bind_groups.get(&atlas_handle) {
                    bind_group.clone()
                } else {
                    let bind_group =
                        Arc::new(gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("acacia.render2d.atlas_bg"),
                            layout: &resources.atlas_bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: wgpu::BindingResource::TextureView(atlas_view),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::Sampler(&resources.sampler),
                                },
                            ],
                        }));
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
    }

    #[cfg(test)]
    fn debug_slot_stats(&self, index: usize) -> Option<TilemapGpuSlotStats> {
        self.slots.get(index).map(TilemapGpuSlot::debug_stats)
    }

    #[cfg(test)]
    fn debug_atlas_bind_group_count(&self) -> usize {
        self.atlas_bind_groups.len()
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
    bind_group: Option<Arc<wgpu::BindGroup>>,
    bind_group_revisions: [u64; 5],
}

impl TilemapGpuSlot {
    fn new() -> Self {
        Self {
            info: GpuUploadBuffer::new(wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST),
            tiles: GpuUploadBuffer::new(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST),
            tile_uvs: GpuUploadBuffer::new(
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            ),
            cell_coords: GpuUploadBuffer::new(
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            ),
            tile_geom: GpuUploadBuffer::new(
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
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
    ) -> Arc<wgpu::BindGroup> {
        self.info.write(
            gpu,
            "acacia.render2d.info_uniform",
            bytemuck::bytes_of(&collected.info),
            self.info_key != Some(collected.upload_keys.info),
        );
        self.info_key = Some(collected.upload_keys.info);
        self.tiles.write(
            gpu,
            "acacia.render2d.tile_storage",
            cast_slice(collected.tile_buffer.as_ref()),
            self.tiles_key != Some(collected.upload_keys.tiles),
        );
        self.tiles_key = Some(collected.upload_keys.tiles);
        self.tile_uvs.write(
            gpu,
            "acacia.render2d.tile_uvs_storage",
            cast_slice(collected.tile_uvs.as_ref()),
            self.tile_uvs_key != Some(collected.upload_keys.tile_uvs),
        );
        self.tile_uvs_key = Some(collected.upload_keys.tile_uvs);
        self.cell_coords.write(
            gpu,
            "acacia.render2d.cell_coords_storage",
            cast_slice(collected.cell_coords.as_ref()),
            self.cell_coords_key != Some(collected.upload_keys.cell_coords),
        );
        self.cell_coords_key = Some(collected.upload_keys.cell_coords);
        self.tile_geom.write(
            gpu,
            "acacia.render2d.tile_geom_storage",
            cast_slice(collected.tile_geom.as_ref()),
            self.tile_geom_key != Some(collected.upload_keys.tile_geom),
        );
        self.tile_geom_key = Some(collected.upload_keys.tile_geom);

        let revisions = [
            self.info.buffer_revision,
            self.tiles.buffer_revision,
            self.tile_uvs.buffer_revision,
            self.cell_coords.buffer_revision,
            self.tile_geom.buffer_revision,
        ];
        if self.bind_group.is_none() || self.bind_group_revisions != revisions {
            self.bind_group = Some(Arc::new(gpu.device().create_bind_group(
                &wgpu::BindGroupDescriptor {
                    label: Some("acacia.render2d.info_tiles_bg"),
                    layout: &resources.info_tiles_bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.info.buffer().as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: self.tiles.buffer().as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: self.tile_uvs.buffer().as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: self.cell_coords.buffer().as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: self.tile_geom.buffer().as_entire_binding(),
                        },
                    ],
                },
            )));
            self.bind_group_revisions = revisions;
        }

        self.bind_group.as_ref().unwrap().clone()
    }

    #[cfg(test)]
    fn debug_stats(&self) -> TilemapGpuSlotStats {
        TilemapGpuSlotStats {
            buffer_revisions: [
                self.info.buffer_revision,
                self.tiles.buffer_revision,
                self.tile_uvs.buffer_revision,
                self.cell_coords.buffer_revision,
                self.tile_geom.buffer_revision,
            ],
            write_revisions: [
                self.info.write_revision,
                self.tiles.write_revision,
                self.tile_uvs.write_revision,
                self.cell_coords.write_revision,
                self.tile_geom.write_revision,
            ],
        }
    }
}

struct GpuUploadBuffer {
    buffer: Option<wgpu::Buffer>,
    capacity: u64,
    usage: wgpu::BufferUsages,
    buffer_revision: u64,
    write_revision: u64,
}

impl GpuUploadBuffer {
    fn new(usage: wgpu::BufferUsages) -> Self {
        Self {
            buffer: None,
            capacity: 0,
            usage,
            buffer_revision: 0,
            write_revision: 0,
        }
    }

    fn write(&mut self, gpu: &GpuDevice, label: &str, data: &[u8], key_changed: bool) {
        let required = data.len().max(1) as u64;
        let mut created = false;
        if self.buffer.is_none() || self.capacity < required {
            self.capacity = next_buffer_capacity(required);
            self.buffer = Some(gpu.device().create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: self.capacity,
                usage: self.usage,
                mapped_at_creation: false,
            }));
            self.buffer_revision += 1;
            created = true;
        }

        if !created && !key_changed {
            return;
        }

        gpu.queue()
            .write_buffer(self.buffer.as_ref().unwrap(), 0, data);
        self.write_revision += 1;
    }

    fn buffer(&self) -> &wgpu::Buffer {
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
                gpu_frame.upload(gpu, resources, textures, prepared);
                true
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TilemapGpuSlotStats {
    buffer_revisions: [u64; 5],
    write_revisions: [u64; 5],
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_prep::{TilemapInfo, TilemapUploadKeys};
    use crate::tileset::Tileset;
    use acacia_core::AssetId;
    use acacia_gpu::{TextureDescriptor, TextureStore};
    use acacia_loader::Handle;
    use acacia_render::target_settings::RenderTargetSettings;

    fn try_init_gpu() -> Option<GpuDevice> {
        match GpuDevice::new(None) {
            Ok(device) => Some(device),
            Err(err) => {
                eprintln!("skipping GPU test: {err}");
                None
            }
        }
    }

    fn atlas_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> TextureHandle {
        textures.create(
            gpu,
            &TextureDescriptor {
                label: "tilemap_test_atlas",
                size: wgpu::Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
            },
        )
    }

    fn collected(atlas: TextureHandle, cell_count: usize) -> CollectedTilemap {
        let info = TilemapInfo {
            range_size: [cell_count as u32, 1],
            atlas_size_px: [4.0, 4.0],
            tile_uv_count: 1,
            ..Default::default()
        };
        let tileset_id = AssetId::new();
        let atlas_id = AssetId::new();
        CollectedTilemap {
            sort_key: 0,
            info,
            tile_buffer: vec![0; cell_count].into(),
            cell_coords: vec![[0, 0]].into(),
            tile_uvs: vec![[0.0, 0.0, 1.0, 1.0]].into(),
            tile_geom: vec![[0.0, 0.0, 1.0, 1.0]].into(),
            upload_keys: TilemapUploadKeys::from_info(&info, 1, tileset_id, atlas_id, 1),
            atlas_asset: atlas_id,
            atlas_texture: Some(atlas),
            atlas_index: 0,
            tileset: Handle::<Tileset>::new(tileset_id),
        }
    }

    #[test]
    fn upload_reuses_buffers_for_repeated_payloads() {
        let Some(gpu) = try_init_gpu() else { return };
        let settings = RenderTargetSettings::default();
        let resources = TilemapRenderResources::new(&gpu, &settings);
        let mut textures = TextureStore::new();
        let atlas = atlas_texture(&gpu, &mut textures);
        let prepared = TilemapPreparedFrame {
            tilemaps: vec![collected(atlas, 4)],
        };
        let mut frame = TilemapGpuPreparedFrame::new();

        frame.upload(&gpu, &resources, &textures, &prepared);
        let first = frame.debug_slot_stats(0).unwrap();
        frame.upload(&gpu, &resources, &textures, &prepared);
        let second = frame.debug_slot_stats(0).unwrap();

        assert_eq!(frame.draws().len(), 1);
        assert_eq!(frame.debug_atlas_bind_group_count(), 1);
        assert_eq!(first.buffer_revisions, second.buffer_revisions);
        assert_eq!(first.write_revisions, second.write_revisions);
    }

    #[test]
    fn upload_grows_only_the_buffer_whose_payload_outgrew_capacity() {
        let Some(gpu) = try_init_gpu() else { return };
        let settings = RenderTargetSettings::default();
        let resources = TilemapRenderResources::new(&gpu, &settings);
        let mut textures = TextureStore::new();
        let atlas = atlas_texture(&gpu, &mut textures);
        let small = TilemapPreparedFrame {
            tilemaps: vec![collected(atlas, 4)],
        };
        let large = TilemapPreparedFrame {
            tilemaps: vec![collected(atlas, 256)],
        };
        let mut frame = TilemapGpuPreparedFrame::new();

        frame.upload(&gpu, &resources, &textures, &small);
        let first = frame.debug_slot_stats(0).unwrap();
        frame.upload(&gpu, &resources, &textures, &large);
        let second = frame.debug_slot_stats(0).unwrap();

        assert_eq!(first.buffer_revisions[0], second.buffer_revisions[0]);
        assert!(second.buffer_revisions[1] > first.buffer_revisions[1]);
        assert_eq!(first.buffer_revisions[2], second.buffer_revisions[2]);
        assert_eq!(first.buffer_revisions[3], second.buffer_revisions[3]);
        assert_eq!(first.buffer_revisions[4], second.buffer_revisions[4]);
        assert!(second.write_revisions[1] > first.write_revisions[1]);
    }
}
