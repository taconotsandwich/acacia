use std::{collections::BTreeMap, path::Path, sync::Arc};

use acacia_ecs::{Active, Entity, GlobalTransform3D, Resource, World};
use acacia_gpu::{api, BindGroupStore, BufferStore, FrameUploadBatch, GpuDevice, GpuDeviceId};
use acacia_light3d::{
    LightmapAtlasLayout, LightmapData, ProbeVolume, ProbeVolumeAtlas, ProbeVolumeAtlasEntry,
    ProbeVolumeAtlasGpu, ProbeVolumeData,
};
use acacia_loader::{AssetServer, Handle};
use acacia_node::NodeInstanceSource;
use acacia_render3d::{GlobalIllumination, MeshRenderer3D};
use glam::{Quat, Vec3};

struct LoadedVolume {
    entity: Entity,
    volume: ProbeVolume,
    position: Vec3,
    rotation: Quat,
    data: Arc<ProbeVolumeData>,
    _handle: Handle<ProbeVolumeData>,
}

impl LoadedVolume {
    fn same(&self, other: &Self) -> bool {
        self.entity == other.entity
            && self.volume == other.volume
            && self.position == other.position
            && self.rotation == other.rotation
            && Arc::ptr_eq(&self.data, &other.data)
    }
}

struct LoadedLightmap {
    entity: Entity,
    data: Arc<LightmapData>,
    _handle: Handle<LightmapData>,
}

impl LoadedLightmap {
    fn same(&self, other: &Self) -> bool {
        self.entity == other.entity && Arc::ptr_eq(&self.data, &other.data)
    }
}

/// The accepted key, per-instance indices and shared lookup revision publish together.
pub(crate) struct BakedIndirectLighting {
    atlas: ProbeVolumeAtlasGpu,
    lookup_revision: u64,
    lightmap_rows: Vec<acacia_light3d::GpuLightmap>,
    device: GpuDeviceId,
    volumes: Vec<LoadedVolume>,
    maps: Vec<LoadedLightmap>,
    indices: BTreeMap<Entity, u32>,
}

impl Resource for BakedIndirectLighting {}

impl BakedIndirectLighting {
    pub(crate) fn buffer(&self) -> &api::Buffer {
        self.atlas.buffer()
    }
}

/// Missing entries select ordinary volume/sky fallback, independently of material identity.
pub(crate) fn gi_indices(world: &World) -> std::collections::HashMap<u32, u32> {
    world
        .get_resource::<BakedIndirectLighting>()
        .map_or_else(Default::default, |lighting| {
            lighting
                .indices
                .iter()
                .map(|(entity, index)| (entity.index(), *index))
                .collect()
        })
}

pub(crate) fn upload_static_gi(
    world: &mut World,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    uploads: &mut FrameUploadBatch,
    indices: &std::collections::HashMap<u32, u32>,
) -> Result<usize, acacia_gpu::GpuError> {
    let Some(mut batches) = world.remove_resource::<acacia_render3d::StaticInstanceBatches>()
    else {
        return Ok(0);
    };
    let Some(mut groups) = world.remove_resource::<BindGroupStore>() else {
        world.insert_resource(batches);
        return Err(acacia_gpu::GpuError::Command(
            "static GI bind-group owner is missing".into(),
        ));
    };
    batches.set_gi_indices(indices);
    // Use the existing static uploader, including its ordinary pending writes and rebinding.
    let result = batches.upload(gpu, buffers, uploads, &mut groups);
    world.insert_resource(groups);
    world.insert_resource(batches);
    result
}

fn source_path(server: &AssetServer, source: &NodeInstanceSource) -> Option<String> {
    source
        .asset_id
        .and_then(|id| server.id_to_path(id))
        .or_else(|| (!source.source_path.is_empty()).then(|| source.source_path.clone()))
}

fn collect(world: &World, server: &AssetServer) -> (Vec<LoadedVolume>, Vec<LoadedLightmap>) {
    let mut volumes = Vec::new();
    world.query_each::<(
        Entity,
        &ProbeVolume,
        &GlobalTransform3D,
        &NodeInstanceSource,
    ), Active, ()>(|(entity, volume, transform, source)| {
        let Some(path) = source_path(server, source) else {
            return;
        };
        let key = ProbeVolumeData::baked_path(Path::new(&path), source.source_node);
        let Ok(handle) = server.load_key::<ProbeVolumeData>(&key.to_string_lossy()) else {
            return;
        };
        let Some(data) = handle.get() else {
            return;
        };
        volumes.push(LoadedVolume {
            entity,
            volume: volume.clone(),
            position: transform.position,
            rotation: transform.rotation,
            data,
            _handle: handle,
        });
    });
    let mut maps = Vec::new();
    world.query_each::<(Entity, &MeshRenderer3D, &NodeInstanceSource), Active, ()>(
        |(entity, renderer, source)| {
            if renderer.global_illumination != GlobalIllumination::Lightmap {
                return;
            }
            // Actual selected mesh/LOD and static-batch UV validity is enforced
            // by DrawLists::apply_gi_indices and StaticInstanceBatches::set_gi_indices.
            // A base mesh cannot reject an otherwise valid selected LOD.
            let Some(path) = source_path(server, source) else {
                return;
            };
            let key = LightmapData::baked_path(Path::new(&path), source.source_node);
            let Ok(handle) = server.load_key::<LightmapData>(&key.to_string_lossy()) else {
                return;
            };
            let Some(data) = handle.get() else {
                return;
            };
            maps.push(LoadedLightmap {
                entity,
                data,
                _handle: handle,
            });
        },
    );
    volumes.sort_by_key(|volume| volume.entity);
    maps.sort_by_key(|map| map.entity);
    (volumes, maps)
}

pub(crate) fn prepare(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        world.remove_resource::<BakedIndirectLighting>();
        return;
    };
    let Some(server) = world.get_resource::<AssetServer>() else {
        world.remove_resource::<BakedIndirectLighting>();
        return;
    };
    let (volumes, mut maps) = collect(world, &server);
    drop(server);
    let previous = world.get_resource::<BakedIndirectLighting>();
    let revision = world
        .get_resource::<crate::LightingGroup>()
        .map(|group| group.lookup().revision());
    if previous.as_deref().is_some_and(|old| {
        old.device == gpu.id()
            && revision == Some(old.lookup_revision)
            && old.volumes.len() == volumes.len()
            && old.maps.len() == maps.len()
            && old.volumes.iter().zip(&volumes).all(|(a, b)| a.same(b))
            && old.maps.iter().zip(&maps).all(|(a, b)| a.same(b))
    }) {
        return;
    }
    let retained_rows = previous
        .as_deref()
        .filter(|old| {
            old.device == gpu.id()
                && revision == Some(old.lookup_revision)
                && old.maps.len() == maps.len()
                && old.maps.iter().zip(&maps).all(|(a, b)| a.same(b))
        })
        .map(|old| old.lightmap_rows.clone());
    drop(previous);
    // Withdraw every public binding/index and accepted key before either allocation changes.
    let previous = world.remove_resource::<BakedIndirectLighting>();
    let Some(mut group) = world.remove_resource::<crate::LightingGroup>() else {
        return;
    };
    if volumes.is_empty() && maps.is_empty() {
        let reset = (|| {
            if group.lookup().extent().depth_or_array_layers != 3 {
                let layout = LightmapAtlasLayout::pack(
                    &[],
                    gpu.limits().max_texture_dimension_2d,
                    gpu.limits().max_texture_array_layers,
                )?;
                let lookup = layout.upload(&gpu, &[], group.lookup())?;
                group.replace_lookup(&gpu, lookup)?;
            }
            Ok::<_, acacia_gpu::GpuError>(())
        })();
        if let Err(error) = reset {
            tracing::warn!("lookup retirement failed: {error}");
        }
        world.insert_resource(group);
        // No second zero-count allocation: use LightingGroup's canonical neutral buffer.
        return;
    }
    let result = (|| {
        let entries: Vec<_> = volumes
            .iter()
            .map(|volume| ProbeVolumeAtlasEntry {
                position: volume.position,
                rotation: volume.rotation,
                volume: &volume.volume,
                data: &volume.data,
            })
            .collect();
        let atlas = ProbeVolumeAtlas::pack(&entries)
            .map_err(|error| acacia_gpu::GpuError::Command(error.to_string()))?;
        let prepared_maps = if let Some(rows) = retained_rows {
            // Volume motion does not invalidate unchanged coefficient residency.
            Ok((rows, None))
        } else {
            (|| {
                let data: Vec<_> = maps.iter().map(|map| map.data.as_ref()).collect();
                let layout = LightmapAtlasLayout::pack(
                    &data,
                    gpu.limits().max_texture_dimension_2d,
                    gpu.limits().max_texture_array_layers,
                )?;
                let payload = atlas.rgba16_float().len() as u64 * 2
                    + layout.rows().len() as u64
                        * std::mem::size_of::<acacia_light3d::GpuLightmap>() as u64;
                let bytes = (std::mem::size_of::<acacia_light3d::GpuProbeVolumeTable>() as u64
                    + payload.max(8))
                .div_ceil(16)
                    * 16;
                if bytes > gpu.limits().max_storage_buffer_binding_size
                    || bytes > gpu.limits().max_buffer_size
                {
                    return Err(acacia_gpu::GpuError::Command(
                        "lightmap metadata exceeds the actual buffer limit".into(),
                    ));
                }
                let lookup =
                    if data.is_empty() && group.lookup().extent().depth_or_array_layers == 3 {
                        None
                    } else {
                        Some(layout.upload(&gpu, &data, group.lookup())?)
                    };
                Ok::<_, acacia_gpu::GpuError>((layout.rows().to_vec(), lookup))
            })()
        };
        let (rows, lookup) = match prepared_maps {
            Ok(prepared) => prepared,
            Err(error) => {
                // Keep ordinary volume/sky lighting when a lightmap is invalid or unavailable.
                // No old lightmap index, image or accepted input key is republished.
                tracing::warn!("lightmaps unavailable; using probe-volume fallback: {error}");
                maps.clear();
                (Vec::new(), None)
            }
        };
        if volumes.is_empty() && maps.is_empty() {
            return Err(acacia_gpu::GpuError::Command(
                "no valid baked lighting inputs".into(),
            ));
        }
        let atlas = atlas.with_lightmaps(&rows)?;
        let old = previous
            .filter(|old| old.device == gpu.id())
            .map(|old| old.atlas);
        let atlas = match old {
            Some(owner) => owner.upload(&gpu, &atlas)?,
            None => ProbeVolumeAtlasGpu::new(&gpu, &atlas)?,
        };
        let mut indices = BTreeMap::new();
        for (index, map) in maps.iter().enumerate() {
            let index = u32::try_from(index)
                .ok()
                .and_then(|index| index.checked_add(1))
                .ok_or_else(|| {
                    acacia_gpu::GpuError::Command("too many resident lightmaps".into())
                })?;
            indices.insert(map.entity, index);
        }
        if let Some(lookup) = lookup {
            group.replace_lookup(&gpu, lookup)?;
        }
        Ok::<_, acacia_gpu::GpuError>((atlas, group.lookup().revision(), rows, indices))
    })();
    world.insert_resource(group);
    match result {
        Ok((atlas, lookup_revision, lightmap_rows, indices)) => {
            world.insert_resource(BakedIndirectLighting {
                atlas,
                lookup_revision,
                lightmap_rows,
                device: gpu.id(),
                volumes,
                maps,
                indices,
            })
        }
        Err(error) => {
            tracing::warn!("baked indirect preparation failed: {error}");
        }
    }
}
