use acacia_ecs::Resource;
use acacia_gpu::{GpuDevice, TextureDescriptor, TextureHandle, TextureStore};

/// Stable graph resource name used by render features that write the final
/// color target. The physical target behind this name may be a window surface,
/// editor viewport surface, picking texture, thumbnail, test texture, or a
/// debug CPU readback fallback texture.
pub const FRAME_TARGET_GRAPH_OUTPUT: &str = "swapchain";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameTargetKind {
    Swapchain,
    EditorViewport,
    GameView,
    Picking,
    Thumbnail,
    Test,
}

#[derive(Debug, Clone)]
pub struct FrameTargetDescriptor {
    pub kind: FrameTargetKind,
    pub label: String,
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
    /// Presentable frame targets are single-sampled. Scene MSAA is resolved
    /// into this texture by graph-managed intermediate attachments.
    pub sample_count: u32,
    pub usage: wgpu::TextureUsages,
    pub debug_readback: bool,
    pub output_resource: &'static str,
}

#[derive(Debug, Clone)]
pub struct FrameTarget {
    pub kind: FrameTargetKind,
    pub texture: TextureHandle,
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
    pub sample_count: u32,
    pub debug_readback: bool,
    output_resource: &'static str,
}

impl Resource for FrameTarget {}

impl FrameTargetDescriptor {
    pub fn new(
        kind: FrameTargetKind,
        label: impl Into<String>,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Self {
        Self {
            kind,
            label: label.into(),
            width: width.max(1),
            height: height.max(1),
            format,
            sample_count: 1,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            debug_readback: false,
            output_resource: FRAME_TARGET_GRAPH_OUTPUT,
        }
    }

    pub fn editor_viewport(width: u32, height: u32) -> Self {
        Self::new(
            FrameTargetKind::EditorViewport,
            "editor_viewport_frame_target",
            width,
            height,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        )
    }

    pub fn game_view(width: u32, height: u32) -> Self {
        Self::new(
            FrameTargetKind::GameView,
            "game_view_frame_target",
            width,
            height,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        )
    }

    pub fn with_debug_readback(mut self) -> Self {
        self.debug_readback = true;
        self.usage |= wgpu::TextureUsages::COPY_SRC;
        self
    }

    pub fn with_usage(mut self, usage: wgpu::TextureUsages) -> Self {
        self.usage |= usage;
        self
    }

    pub fn create(&self, gpu: &GpuDevice, textures: &mut TextureStore) -> FrameTarget {
        let texture = textures.create(
            gpu,
            &TextureDescriptor {
                label: &self.label,
                size: wgpu::Extent3d {
                    width: self.width,
                    height: self.height,
                    depth_or_array_layers: 1,
                },
                format: self.format,
                usage: self.usage,
                mip_level_count: 1,
                sample_count: self.sample_count,
                dimension: wgpu::TextureDimension::D2,
            },
        );

        FrameTarget {
            kind: self.kind,
            texture,
            width: self.width,
            height: self.height,
            format: self.format,
            sample_count: self.sample_count,
            debug_readback: self.debug_readback,
            output_resource: self.output_resource,
        }
    }
}

impl FrameTarget {
    pub fn imported(
        kind: FrameTargetKind,
        texture: TextureHandle,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Self {
        Self {
            kind,
            texture,
            width: width.max(1),
            height: height.max(1),
            format,
            sample_count: 1,
            debug_readback: false,
            output_resource: FRAME_TARGET_GRAPH_OUTPUT,
        }
    }

    pub fn output_resource(&self) -> &'static str {
        self.output_resource
    }

    pub fn destroy(self, textures: &mut TextureStore) -> Result<(), acacia_gpu::GpuError> {
        textures.destroy(self.texture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_readback_targets_include_copy_src_usage() {
        let desc = FrameTargetDescriptor::editor_viewport(0, 0).with_debug_readback();
        assert_eq!(desc.width, 1);
        assert_eq!(desc.height, 1);
        assert_eq!(desc.sample_count, 1);
        assert!(desc.usage.contains(wgpu::TextureUsages::COPY_SRC));
        assert_eq!(desc.output_resource, FRAME_TARGET_GRAPH_OUTPUT);
    }

    #[test]
    fn non_debug_readback_targets_do_not_request_copy_src() {
        let desc = FrameTargetDescriptor::game_view(1920, 1080);
        assert!(!desc.usage.contains(wgpu::TextureUsages::COPY_SRC));
        assert!(desc.usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
    }

    #[test]
    fn imported_frame_target_uses_graph_output_name() {
        let target = FrameTarget::imported(
            FrameTargetKind::Swapchain,
            TextureHandle::PLACEHOLDER,
            0,
            0,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        assert_eq!(target.width, 1);
        assert_eq!(target.height, 1);
        assert_eq!(target.sample_count, 1);
        assert_eq!(target.output_resource(), FRAME_TARGET_GRAPH_OUTPUT);
    }

    #[test]
    fn frame_targets_are_single_sample_present_targets() {
        let desc = FrameTargetDescriptor::game_view(1280, 720);
        assert_eq!(desc.sample_count, 1);

        let target = FrameTarget::imported(
            FrameTargetKind::Swapchain,
            TextureHandle::PLACEHOLDER,
            1280,
            720,
            wgpu::TextureFormat::Bgra8UnormSrgb,
        );
        assert_eq!(target.sample_count, 1);
    }
}
