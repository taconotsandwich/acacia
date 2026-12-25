use std::sync::{Arc, Mutex};

use acacia_ecs::{Resource, World};
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages};

use crate::graph::RhiRenderGraph;

/// Stable graph resource name used by render features that write the final
/// color target. The physical target behind this name may be a window surface,
/// editor viewport surface, picking texture, thumbnail, test texture, or a
/// debug CPU readback fallback texture.
pub const FRAME_TARGET_GRAPH_OUTPUT: &str = "swapchain";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameTargetKind {
    Swapchain,
    EditorViewport,
    GameView,
    Picking,
    Thumbnail,
    Test,
}

impl FrameTargetKind {
    /// Whether a target of this kind shows the game's screen by default.
    fn shows_screen(self) -> bool {
        matches!(self, Self::Swapchain | Self::GameView | Self::Test)
    }
}

#[derive(Debug, Clone)]
pub struct FrameTargetDescriptor {
    pub kind: FrameTargetKind,
    pub label: String,
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    /// Presentable frame targets are single-sampled. Scene MSAA is resolved
    /// into this texture by graph-managed intermediate attachments.
    pub sample_count: u32,
    pub usage: TextureUsages,
    pub debug_readback: bool,
    pub output_resource: &'static str,
}

/// Result error reported by [`FrameTarget::render_result`].
#[derive(Debug, Clone)]
pub enum FrameTargetError {
    Render(Arc<dyn std::error::Error + Send + Sync>),
    NoRenderedOutput,
}

impl std::fmt::Display for FrameTargetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Render(error) => error.fmt(f),
            Self::NoRenderedOutput => f.write_str("the frame target received no rendered output"),
        }
    }
}

impl std::error::Error for FrameTargetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Render(error) => Some(error.as_ref()),
            Self::NoRenderedOutput => None,
        }
    }
}

#[derive(Debug, Default)]
struct FrameRenderState {
    rendered: bool,
    failure: Option<Arc<dyn std::error::Error + Send + Sync>>,
}

#[derive(Debug, Clone)]
pub struct FrameTarget {
    pub kind: FrameTargetKind,
    pub texture: GpuTextureId,
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    pub sample_count: u32,
    pub debug_readback: bool,
    output_resource: &'static str,
    shows_screen: bool,
    render_state: Arc<Mutex<FrameRenderState>>,
}

impl Resource for FrameTarget {}

/// Format of the texture this graph writes as [`FRAME_TARGET_GRAPH_OUTPUT`].
/// A camera rendering into its target texture imports that texture under the
/// name, so its format can differ from the frame target's.
pub fn graph_output_format(graph: &RhiRenderGraph, world: &World) -> Option<TextureFormat> {
    graph
        .imported_texture(FRAME_TARGET_GRAPH_OUTPUT)
        .and_then(|texture| world.get_resource::<TextureStore>()?.format(texture).ok())
        .or_else(|| world.get_resource::<FrameTarget>().map(|target| target.format))
}

impl FrameTargetDescriptor {
    pub fn new(
        kind: FrameTargetKind,
        label: impl Into<String>,
        width: u32,
        height: u32,
        format: TextureFormat,
    ) -> Self {
        Self {
            kind,
            label: label.into(),
            width: width.max(1),
            height: height.max(1),
            format,
            sample_count: 1,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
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
            TextureFormat::Rgba8UnormSrgb,
        )
    }

    pub fn game_view(width: u32, height: u32) -> Self {
        Self::new(
            FrameTargetKind::GameView,
            "game_view_frame_target",
            width,
            height,
            TextureFormat::Rgba8UnormSrgb,
        )
    }

    pub fn with_debug_readback(mut self) -> Self {
        self.debug_readback = true;
        self.usage |= TextureUsages::COPY_SRC;
        self
    }

    pub fn with_usage(mut self, usage: TextureUsages) -> Self {
        self.usage |= usage;
        self
    }

    pub fn create(&self, gpu: &GpuDevice, textures: &mut TextureStore) -> FrameTarget {
        let texture = textures.create(
            gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: self.width,
                    height: self.height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                self.format,
                self.usage,
            )
            .with_label(&self.label)
            .with_sample_count(self.sample_count),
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
            shows_screen: self.kind.shows_screen(),
            render_state: Arc::default(),
        }
    }
}

impl FrameTarget {
    pub fn imported(
        kind: FrameTargetKind,
        texture: GpuTextureId,
        width: u32,
        height: u32,
        format: TextureFormat,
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
            shows_screen: kind.shows_screen(),
            render_state: Arc::default(),
        }
    }

    /// This target with its frame drawn into `texture`, of the same size and
    /// format, in place of its own: what is drawn there is still this
    /// target's frame, so the two share the record of how it rendered.
    pub(crate) fn redirected(&self, texture: GpuTextureId) -> Self {
        Self {
            texture,
            ..self.clone()
        }
    }

    /// Mark a target of a kind that shows the screen as one that does not,
    /// such as the swapchain of a window other than the game's primary one.
    #[must_use]
    pub fn off_screen(mut self) -> Self {
        self.shows_screen = false;
        self
    }

    /// Whether this target shows the game's screen, the frame a
    /// [`crate::ScreenCaptureRequests`] capture copies. A swapchain, game
    /// view or test target does unless marked [`Self::off_screen`]; editor
    /// viewports, picking targets and thumbnails never do.
    pub fn shows_screen(&self) -> bool {
        self.shows_screen
    }

    /// The latest frame's result. Failures remain visible even if another
    /// output succeeds later in that frame; the next frame starts fresh.
    pub fn render_result(&self) -> Result<(), FrameTargetError> {
        let state = self.render_state.lock().expect("frame render state poisoned");
        if let Some(error) = &state.failure {
            Err(FrameTargetError::Render(error.clone()))
        } else if state.rendered {
            Ok(())
        } else {
            Err(FrameTargetError::NoRenderedOutput)
        }
    }

    /// The current failure, before outputs have necessarily rendered. External
    /// features can keep failed shared producers from binding stale data.
    pub fn render_failure(&self) -> Option<String> {
        self.render_state
            .lock()
            .expect("frame render state poisoned")
            .failure
            .as_ref()
            .map(ToString::to_string)
    }

    pub(crate) fn begin_frame(&self) {
        *self.render_state.lock().expect("frame render state poisoned") = FrameRenderState::default();
    }

    pub(crate) fn record_rendered(&self) {
        self.render_state.lock().expect("frame render state poisoned").rendered = true;
    }

    pub fn record_render_failure(&self, error: Box<dyn std::error::Error + Send + Sync>) {
        self.render_state
            .lock()
            .expect("frame render state poisoned")
            .failure
            .get_or_insert_with(|| Arc::from(error));
    }

    pub fn output_resource(&self) -> &'static str {
        self.output_resource
    }

    pub fn destroy(self, textures: &mut TextureStore) -> Result<(), acacia_gpu::GpuError> {
        textures.destroy(self.texture)
    }
}

pub(crate) fn begin_frame_target(world: &mut World) {
    if let Some(target) = world.get_resource::<FrameTarget>() {
        target.begin_frame();
    }
}

#[cfg(test)]
#[path = "tests/frame_target/mod.rs"]
mod tests;
