use acacia_ecs::Resource;
use acacia_gpu::TextureHandle;

/// ECS resource holding the active fullscreen video "cutscene" frame.
///
/// A `VideoPlayer` using `VideoRenderMode::CameraNearPlane` writes the GPU
/// texture resolved from its current decoded frame here each tick; the
/// `video_cutscene` render pass samples it fullscreen over the tonemapped
/// rendered world (under the UI overlay).
/// When `enabled` is false (or `texture` is `PLACEHOLDER`) the pass is a no-op
/// and the rendered world shows through.
///
/// At most one fullscreen cutscene plays at a time: if several players use the
/// camera-near-plane surface, the last one the world system visits wins.
pub struct VideoCutscene {
    /// GPU texture resolved from the active player's current frame.
    pub texture: TextureHandle,
    /// Whether the cutscene pass should execute this frame.
    pub enabled: bool,
}

impl Default for VideoCutscene {
    fn default() -> Self {
        Self {
            texture: TextureHandle::PLACEHOLDER,
            enabled: false,
        }
    }
}

impl Resource for VideoCutscene {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_cutscene_is_disabled() {
        let cs = VideoCutscene::default();
        assert!(!cs.enabled);
        assert_eq!(cs.texture, TextureHandle::PLACEHOLDER);
    }

    #[test]
    fn cutscene_can_be_enabled() {
        let cs = VideoCutscene {
            texture: TextureHandle::PLACEHOLDER,
            enabled: true,
        };
        assert!(cs.enabled);
    }
}
