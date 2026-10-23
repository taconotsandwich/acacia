use acacia_ecs::Resource;

/// The scene fog selected by the environment for rendering. A missing
/// medium has zero density; renderer quality never supplies scene content.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VolumetricMedium {
    pub density: f32,
    pub scattering: f32,
    pub absorption: f32,
    pub anisotropy: f32,
}
impl Resource for VolumetricMedium {}
