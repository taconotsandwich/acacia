use std::path::Path;
use std::sync::Arc;

use acacia_ecs::{Active, Entity, GlobalTransform3D, Resource, World};
use acacia_gpu::{api::Buffer, GpuDevice, GpuDeviceId};
use acacia_light3d::{
    ProbeVolume, ProbeVolumeAtlas, ProbeVolumeAtlasEntry, ProbeVolumeAtlasGpu, ProbeVolumeData,
};
use acacia_loader::{AssetServer, Handle};
use acacia_node::NodeInstanceSource;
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

/// Publication and its accepted input key have exactly the same lifetime.
pub(crate) struct ProbeVolumeLighting {
    atlas: ProbeVolumeAtlasGpu,
    device: GpuDeviceId,
    loaded: Vec<LoadedVolume>,
}

impl Resource for ProbeVolumeLighting {}

impl ProbeVolumeLighting {
    pub(crate) fn buffer(&self) -> &Buffer {
        self.atlas.buffer()
    }
}

pub(crate) fn prepare(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        world.remove_resource::<ProbeVolumeLighting>();
        return;
    };
    let server = world.get_resource::<AssetServer>();
    let mut loaded = Vec::new();
    world.query_each::<(
        Entity,
        &ProbeVolume,
        &GlobalTransform3D,
        Option<&NodeInstanceSource>,
    ), Active, ()>(|(entity, volume, transform, source)| {
        let (Some(server), Some(source)) = (server.as_deref(), source) else {
            return;
        };
        let path = source
            .asset_id
            .and_then(|id| server.id_to_path(id))
            .or_else(|| (!source.source_path.is_empty()).then(|| source.source_path.clone()));
        let Some(path) = path else {
            return;
        };
        let key = ProbeVolumeData::baked_path(Path::new(&path), source.source_node);
        let Ok(handle) = server.load_key::<ProbeVolumeData>(&key.to_string_lossy()) else {
            return;
        };
        let Some(data) = handle.get() else {
            return;
        };
        loaded.push(LoadedVolume {
            entity,
            volume: volume.clone(),
            position: transform.position,
            rotation: transform.rotation,
            data,
            _handle: handle,
        });
    });
    drop(server);
    loaded.sort_by_key(|volume| volume.entity);
    let previous = world.get_resource::<ProbeVolumeLighting>();
    if previous.as_deref().is_some_and(|previous| {
        previous.device == gpu.id()
            && previous.loaded.len() == loaded.len()
            && previous.loaded.iter().zip(&loaded).all(|(a, b)| a.same(b))
    }) {
        return;
    }
    drop(previous);
    // Withdraw publication and accepted key before any allocation or mutation.
    let previous = world.remove_resource::<ProbeVolumeLighting>();
    if loaded.is_empty() {
        return;
    }
    let atlas = {
        let entries: Vec<_> = loaded
            .iter()
            .map(|volume| ProbeVolumeAtlasEntry {
                position: volume.position,
                rotation: volume.rotation,
                volume: &volume.volume,
                data: &volume.data,
            })
            .collect();
        ProbeVolumeAtlas::pack(&entries)
    };
    let atlas = match atlas {
        Ok(atlas) => atlas,
        Err(error) => {
            tracing::warn!("probe volume preparation failed: {error}");
            return;
        }
    };
    let previous = previous
        .filter(|previous| previous.device == gpu.id())
        .map(|previous| previous.atlas);
    let uploaded = match previous {
        Some(owner) => owner.upload(&gpu, &atlas),
        None => ProbeVolumeAtlasGpu::new(&gpu, &atlas),
    };
    match uploaded {
        Ok(atlas) => {
            world.insert_resource(ProbeVolumeLighting {
                atlas,
                device: gpu.id(),
                loaded,
            });
        }
        Err(error) => {
            // No old owner/key survives an error, including a same-size write error.
            tracing::warn!("probe volume upload failed: {error}");
        }
    }
}
