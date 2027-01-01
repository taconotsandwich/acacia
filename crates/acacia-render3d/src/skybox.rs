use acacia_core::AssetId;
use acacia_ecs::Resource;
use acacia_gpu::GpuTextureId;

/// ECS resource holding the active skybox configuration.
///
/// The `cubemap` handle references a cube texture in the `TextureStore`.
/// When `enabled` is false (or `cubemap` is `PLACEHOLDER`), the skybox
/// pass is a no-op and the clear color shows through.
pub struct Skybox {
    /// Handle to a cubemap texture (6-layer, `TextureViewDimension::Cube`).
    pub cubemap: GpuTextureId,
    /// Multiplier applied to the sampled cubemap color (HDR intensity).
    pub intensity: f32,
    /// Yaw in radians around world +Y.
    pub rotation: f32,
    /// Whether the skybox pass should execute.
    pub enabled: bool,
}

impl Default for Skybox {
    fn default() -> Self {
        Self {
            cubemap: GpuTextureId::PLACEHOLDER,
            intensity: 1.0,
            rotation: 0.0,
            enabled: false,
        }
    }
}

impl Resource for Skybox {}

/// A cubemap sky the scene authors: six face images and the luminance they
/// stand for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyCubemapSource {
    /// Face images for +X, -X, +Y, -Y, +Z and -Z, in that order.
    pub faces: [AssetId; 6],
    /// Luminance of a face texel of one, in cd/m^2.
    pub luminance: f32,
    /// Yaw in radians around world +Y.
    pub rotation: f32,
}

/// The cubemap sky the scene authors, if any.
///
/// The environment writes it from the scene before the frame renders, and
/// the skybox loader builds the [`Skybox`] from it; with none, there is no
/// cubemap sky and any skybox built before is torn down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AuthoredSkyCubemap(pub Option<SkyCubemapSource>);

impl Resource for AuthoredSkyCubemap {}

#[cfg(test)]
#[path = "tests/skybox/mod.rs"]
mod tests;
