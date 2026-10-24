use std::path::Path;
use std::sync::Arc;

use acacia_ecs::{Active, Entity, GlobalTransform3D, Resource, World};
use acacia_gpu::{api, GpuDevice};
use acacia_light3d::{
    IblBrdfLut, ReflectionProbe, ReflectionProbeData, ReflectionProbeInfluence, ReflectionProbeMode,
};
use acacia_loader::{AssetServer, Handle};
use acacia_node::NodeInstanceSource;
use acacia_shader::ShaderVariantCache;
use glam::Mat4;

mod atlas;
mod feature;
pub use feature::ReflectionProbesFeature;

pub(crate) const MAX_REFLECTION_PROBES: usize = 32;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuReflectionProbe {
    world_to_probe: [[f32; 4]; 3],
    center_radius: [f32; 4],
    half_size_blend: [f32; 4],
    world_center_radius: [f32; 4],
    metadata: [i32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuReflectionTable {
    pub count: u32,
    _pad: [u32; 3],
    probes: [GpuReflectionProbe; MAX_REFLECTION_PROBES],
}

impl Default for GpuReflectionTable {
    fn default() -> Self {
        bytemuck::Zeroable::zeroed()
    }
}

struct LoadedProbe {
    entity: Entity,
    _handle: Handle<ReflectionProbeData>,
    data: Arc<ReflectionProbeData>,
}

#[derive(Default)]
pub(crate) struct ReflectionState {
    loaded: Vec<LoadedProbe>,
    table: GpuReflectionTable,
}
impl Resource for ReflectionState {}

pub(crate) struct ReflectionLighting {
    pub atlas: Arc<atlas::ReflectionAtlas>,
    pub table: api::Buffer,
    pub count: u32,
}
impl Resource for ReflectionLighting {}

/// Resolve baked outputs by the source node's catalog identity. Runtime
/// loading uses the same providers and typed loader as every other asset.
pub(crate) fn prepare(world: &mut World) {
    let Some(server) = world.get_resource::<AssetServer>() else {
        return;
    };
    let mut candidates = Vec::new();
    world.query_each::<(
        Entity,
        &ReflectionProbe,
        &GlobalTransform3D,
        &NodeInstanceSource,
    ), Active, ()>(|(entity, probe, transform, source)| {
        if probe.mode != ReflectionProbeMode::Baked || !valid(probe, transform) {
            return;
        }
        let path = source
            .asset_id
            .and_then(|id| server.id_to_path(id))
            .or_else(|| (!source.source_path.is_empty()).then(|| source.source_path.clone()));
        let Some(path) = path else {
            return;
        };
        let key = ReflectionProbeData::baked_path(Path::new(&path), source.source_node);
        let Ok(handle) = server.load_key::<ReflectionProbeData>(&key.to_string_lossy()) else {
            return;
        };
        let Some(data) = handle.get() else {
            return;
        };
        candidates.push((
            probe.clone(),
            *transform,
            LoadedProbe {
                entity,
                _handle: handle,
                data,
            },
        ));
    });
    drop(server);
    candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.0.importance));
    candidates.truncate(MAX_REFLECTION_PROBES);
    if candidates.is_empty() {
        world.remove_resource::<ReflectionLighting>();
        world.insert_resource(ReflectionState::default());
        return;
    }
    let mut table = GpuReflectionTable {
        count: candidates.len() as u32,
        ..Default::default()
    };
    for (index, (probe, transform, _)) in candidates.iter().enumerate() {
        table.probes[index] = record(probe, transform, index as i32 + 1);
    }
    let unchanged_images = world
        .get_resource::<ReflectionState>()
        .is_some_and(|state| {
            state.loaded.len() == candidates.len()
                && state
                    .loaded
                    .iter()
                    .zip(&candidates)
                    .all(|(old, (_, _, new))| {
                        old.entity == new.entity && Arc::ptr_eq(&old.data, &new.data)
                    })
        });
    let unchanged_table = world
        .get_resource::<ReflectionState>()
        .is_some_and(|state| bytemuck::bytes_of(&state.table) == bytemuck::bytes_of(&table));
    if unchanged_images && unchanged_table && world.get_resource::<ReflectionLighting>().is_some() {
        return;
    }
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| cache.library().clone())
    else {
        return;
    };
    if world.get_resource::<IblBrdfLut>().is_none() {
        match IblBrdfLut::new(&gpu, &shaders) {
            Ok(lut) => {
                world.insert_resource(lut);
            }
            Err(error) => {
                tracing::warn!("reflection BRDF LUT failed: {error}");
                return;
            }
        }
    }
    let previous = world.get_resource::<ReflectionLighting>();
    let atlas = if unchanged_images {
        previous
            .as_deref()
            .map(|lighting| Arc::clone(&lighting.atlas))
    } else {
        None
    };
    drop(previous);
    let atlas = match atlas {
        Some(atlas) => atlas,
        None => match atlas::ReflectionAtlas::new(
            &gpu,
            &shaders,
            candidates.iter().map(|(_, _, p)| p.data.as_ref()),
        ) {
            Ok(atlas) => Arc::new(atlas),
            Err(error) => {
                world.remove_resource::<ReflectionLighting>();
                tracing::warn!("reflection atlas failed: {error}");
                return;
            }
        },
    };
    let buffer = match gpu.create_buffer_init(&api::BufferInitDescriptor {
        label: Some("reflection_probe_table"),
        contents: bytemuck::bytes_of(&table),
        usage: api::BufferUsages::UNIFORM,
    }) {
        Ok(buffer) => buffer,
        Err(error) => {
            tracing::warn!("reflection table failed: {error}");
            return;
        }
    };
    world.insert_resource(ReflectionLighting {
        atlas,
        table: buffer,
        count: table.count,
    });
    world.insert_resource(ReflectionState {
        loaded: candidates.into_iter().map(|(_, _, data)| data).collect(),
        table,
    });
}

fn valid(probe: &ReflectionProbe, transform: &GlobalTransform3D) -> bool {
    transform.position.is_finite()
        && transform.rotation.is_finite()
        && transform.rotation.length_squared() > 0.001
        && probe.center.is_finite()
        && probe.size.is_finite()
        && probe.radius.is_finite()
        && probe.blend_distance.is_finite()
        && match probe.influence {
            ReflectionProbeInfluence::Box => probe.size.min_element() > 0.0,
            ReflectionProbeInfluence::Sphere => probe.radius > 0.0,
        }
}

fn record(
    probe: &ReflectionProbe,
    transform: &GlobalTransform3D,
    layer: i32,
) -> GpuReflectionProbe {
    let rotation = transform.rotation.normalize();
    let inverse = Mat4::from_rotation_translation(rotation, transform.position).inverse();
    let half = probe.size * 0.5;
    let radius = match probe.influence {
        ReflectionProbeInfluence::Box => half.length(),
        ReflectionProbeInfluence::Sphere => probe.radius,
    };
    let center = transform.position + rotation * probe.center;
    GpuReflectionProbe {
        world_to_probe: [
            inverse.row(0).to_array(),
            inverse.row(1).to_array(),
            inverse.row(2).to_array(),
        ],
        center_radius: probe.center.extend(probe.radius).to_array(),
        half_size_blend: half.extend(probe.blend_distance.max(0.0)).to_array(),
        world_center_radius: center.extend(radius).to_array(),
        metadata: [
            layer,
            i32::from(probe.influence == ReflectionProbeInfluence::Sphere),
            i32::from(probe.box_projection),
            probe.importance,
        ],
    }
}
