use acacia_ecs::{Entity, Resource};
use acacia_gpu::api::{Buffer, TextureView};
use glam::Vec3;

pub const CLOUD_SHADOW_COOKIE_SLOT: u32 = 0;

/// The canonical selected primary sun, published before the light upload.
#[derive(Clone, Copy, Debug)]
pub struct CloudShadowSun {
    pub entity: Entity,
    pub direction: Vec3,
}
impl Resource for CloudShadowSun {}

/// One output's immutable transform into its field in the frame-shared volume.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuCloudShadow {
    pub world_min: [f32; 4],
    pub world_scale: [f32; 4],
    pub tile: [u32; 4],
    /// Enabled, cookie slot, physical side, reserved.
    pub state: [u32; 4],
}
const _: () = assert!(std::mem::size_of::<GpuCloudShadow>() == 64);

/// Current-output bindings; encoded groups retain these resources independently.
pub struct CloudShadowView {
    pub view: TextureView,
    pub parameters: Buffer,
}
impl Resource for CloudShadowView {}
