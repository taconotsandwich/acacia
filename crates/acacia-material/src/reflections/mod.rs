use acacia_core::engine::ToGlam;
use std::path::Path;
use std::sync::Arc;

use acacia_ecs::{Active, Entity, Resource, World, WorldTransform3D};
use acacia_gpu::{GpuDevice, api};
use acacia_light3d::{ReflectionProbe, ReflectionProbeData, ReflectionProbeInfluence, ReflectionProbeMode};
use acacia_loader::{AssetServer, Handle};
use acacia_node::NodeInstanceSource;
use acacia_shader::ShaderVariantCache;
use glam::Mat4;

mod atlas;
mod bake;
pub use bake::{
    ReflectionBakeError, ReflectionBakeEvent, ReflectionBakeRequestError, ReflectionBakeRequests, ReflectionBakeTicket,
};
mod copy;
mod prepare;
pub(crate) mod realtime;
use prepare::ProbeImage;
pub(crate) use prepare::prepare;
mod feature;
pub use feature::AcaciaReflectionProbesFeature;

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
    _handle: Option<Handle<ReflectionProbeData>>,
    image: ProbeImage,
}

#[derive(Default)]
pub(crate) struct ReflectionState {
    loaded: Vec<LoadedProbe>,
    table: GpuReflectionTable,
    device: Option<acacia_gpu::GpuDeviceId>,
    copy: Option<Arc<copy::ReflectionCopy>>,
    runtime: realtime::RuntimeState,
}
impl Resource for ReflectionState {}

pub(crate) struct ReflectionLighting {
    pub atlas: Arc<atlas::ReflectionAtlas>,
    pub table: api::Buffer,
    pub count: u32,
    pub local_groups: Vec<api::BindGroup>,
}
impl Resource for ReflectionLighting {}

fn valid(probe: &ReflectionProbe, transform: &WorldTransform3D) -> bool {
    transform.position().is_finite()
        && transform.rotation().is_finite()
        && transform.rotation().length_squared() > 0.001
        && probe.center().is_finite()
        && probe.size().is_finite()
        && probe.radius().is_finite()
        && probe.blend_distance().is_finite()
        && match probe.influence() {
            ReflectionProbeInfluence::Box => probe.size().to_glam().min_element() > 0.0,
            ReflectionProbeInfluence::Sphere => probe.radius() > 0.0,
        }
}

fn record(probe: &ReflectionProbe, transform: &WorldTransform3D, layer: i32) -> GpuReflectionProbe {
    let rotation = transform.rotation().normalize();
    let inverse = Mat4::from_rotation_translation(rotation.to_glam(), transform.position().to_glam()).inverse();
    let half = probe.size() * 0.5;
    let radius = match probe.influence() {
        ReflectionProbeInfluence::Box => half.length(),
        ReflectionProbeInfluence::Sphere => probe.radius(),
    };
    let center = transform.position().to_glam() + rotation.to_glam() * probe.center().to_glam();
    GpuReflectionProbe {
        world_to_probe: [
            inverse.row(0).to_array(),
            inverse.row(1).to_array(),
            inverse.row(2).to_array(),
        ],
        center_radius: probe.center().to_glam().extend(probe.radius()).to_array(),
        half_size_blend: half.to_glam().extend(probe.blend_distance().max(0.0)).to_array(),
        world_center_radius: center.extend(radius).to_array(),
        metadata: [
            layer,
            i32::from(probe.influence() == ReflectionProbeInfluence::Sphere),
            i32::from(probe.box_projection()),
            probe.importance(),
        ],
    }
}
