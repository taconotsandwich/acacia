use acacia_ecs::Resource;
use acacia_gpu::TextureHandle;

/// ECS resource holding the active skybox configuration.
///
/// The `cubemap` handle references a cube texture in the `TextureStore`.
/// When `enabled` is false (or `cubemap` is `PLACEHOLDER`), the skybox
/// pass is a no-op and the clear color shows through.
pub struct Skybox {
    /// Handle to a cubemap texture (6-layer, `TextureViewDimension::Cube`).
    pub cubemap: TextureHandle,
    /// Multiplier applied to the sampled cubemap color (HDR intensity).
    pub intensity: f32,
    /// Whether the skybox pass should execute.
    pub enabled: bool,
}

impl Default for Skybox {
    fn default() -> Self {
        Self {
            cubemap: TextureHandle::PLACEHOLDER,
            intensity: 1.0,
            enabled: false,
        }
    }
}

impl Resource for Skybox {}

#[cfg(test)]
#[path = "tests/skybox/mod.rs"]
mod tests;
