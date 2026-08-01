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
mod tests {
    use super::*;

    #[test]
    fn default_skybox_is_disabled() {
        let skybox = Skybox::default();
        assert!(!skybox.enabled);
        assert_eq!(skybox.intensity, 1.0);
        assert_eq!(skybox.cubemap, TextureHandle::PLACEHOLDER);
    }

    #[test]
    fn skybox_can_be_enabled() {
        let skybox = Skybox {
            enabled: true,
            intensity: 2.0,
            ..Default::default()
        };
        assert!(skybox.enabled);
        assert_eq!(skybox.intensity, 2.0);
    }
}
