use acacia_core::{SettingBlock, SettingSchema};
use acacia_ecs::World;

use crate::config::FeatureSettingError;
use crate::graph::RenderGraph;

/// Error warming render pipelines before drawing a frame.
#[derive(Debug, thiserror::Error)]
pub enum PipelineWarmupError {
    #[error("{0}")]
    Graph(#[from] crate::RenderGraphError),
    #[error("{0}")]
    Gpu(#[from] acacia_gpu::GpuError),
    #[error("{0}")]
    Shader(#[from] acacia_shader::ShaderError),
    #[error("{0}")]
    Filter(#[from] crate::filters::FilterGpuError),
    #[error("{0}")]
    MissingResource(&'static str),
    #[error("{0}")]
    Feature(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Declarative resource metadata for pipeline validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineSlot {
    Color(String),
    Depth(String),
    Buffer(String),
}

impl std::fmt::Display for PipelineSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PipelineSlot::Color(name) => write!(f, "Color(\"{name}\")"),
            PipelineSlot::Depth(name) => write!(f, "Depth(\"{name}\")"),
            PipelineSlot::Buffer(name) => write!(f, "Buffer(\"{name}\")"),
        }
    }
}

/// How a 3D renderer shades its opaque geometry. The values are the ones an
/// authored renderer stores, those of the managed `RenderingPath`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum RenderingPath {
    Forward = 0,
    ForwardPlus = 1,
    /// The path a renderer that names none draws with: the one the plugins
    /// build.
    #[default]
    Deferred = 2,
}

impl RenderingPath {
    /// The path an authored `rendering_path` value names, if any.
    #[doc(hidden)]
    pub fn from_authored(value: i64) -> Option<Self> {
        match value {
            0 => Some(Self::Forward),
            1 => Some(Self::ForwardPlus),
            2 => Some(Self::Deferred),
            _ => None,
        }
    }

    /// The value an authored renderer stores for this path.
    #[doc(hidden)]
    pub fn authored(self) -> i64 {
        self as i64
    }
}

/// A set of [`RenderingPath`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderingPaths(u8);

impl RenderingPaths {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(0b111);

    /// The set holding only `path`.
    pub const fn only(path: RenderingPath) -> Self {
        Self(1 << path as u8)
    }

    /// This set with `path` added.
    pub const fn with(self, path: RenderingPath) -> Self {
        Self(self.0 | Self::only(path).0)
    }

    pub const fn contains(self, path: RenderingPath) -> bool {
        self.0 & Self::only(path).0 != 0
    }
}

/// A point in a renderer's frame that render features draw at. A renderer
/// draws its features event by event, in the order the events are declared
/// here, and within an event by each feature's order, lowest first, then by
/// feature id. The built-in features of an event take orders 0, 100, 200 and
/// on; a feature that draws before them takes a negative order. Saved by
/// name, so a new event can go between two others without changing a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum RenderPassEvent {
    /// Work every view reads before it draws: deformed meshes, culling.
    BeforeRendering,
    /// The shadow maps.
    Shadows,
    /// What the scene's geometry passes read: probes, light clusters and
    /// compacted batches.
    PrePasses,
    /// The G-buffer and the depth passes drawn with it.
    GBuffer,
    /// Screen-space passes that read the G-buffer before it is lit.
    AfterGBuffer,
    /// The lighting of the G-buffer.
    DeferredLights,
    /// The forward opaque passes.
    Opaques,
    /// Passes that read every opaque surface's depth.
    AfterOpaques,
    /// The sky.
    Skybox,
    /// The transparent passes and the water.
    Transparents,
    /// Passes that draw over or read the whole scene in `hdr`.
    AfterTransparents,
    /// The post effects, up to and including the tone map.
    PostProcessing,
    /// Layers drawn over the tone-mapped image.
    AfterPostProcessing,
    /// The UI drawn into `ldr`.
    UI,
    /// Passes that resolve `ldr` once the UI drew it.
    AfterUI,
    /// The composite of `ldr` into the frame target.
    Composite,
    /// Passes that draw into the composited frame.
    AfterComposite,
    /// The last passes of the frame, the screen-space overlay among them.
    AfterRendering,
}

impl RenderPassEvent {
    /// Every built-in injection point, in frame draw order.
    pub const ALL: [Self; 18] = [
        Self::BeforeRendering,
        Self::Shadows,
        Self::PrePasses,
        Self::GBuffer,
        Self::AfterGBuffer,
        Self::DeferredLights,
        Self::Opaques,
        Self::AfterOpaques,
        Self::Skybox,
        Self::Transparents,
        Self::AfterTransparents,
        Self::PostProcessing,
        Self::AfterPostProcessing,
        Self::UI,
        Self::AfterUI,
        Self::Composite,
        Self::AfterComposite,
        Self::AfterRendering,
    ];

    /// The canonical name this event is saved and exchanged under.
    pub const fn name(self) -> &'static str {
        match self {
            Self::BeforeRendering => "BeforeRendering",
            Self::Shadows => "Shadows",
            Self::PrePasses => "PrePasses",
            Self::GBuffer => "GBuffer",
            Self::AfterGBuffer => "AfterGBuffer",
            Self::DeferredLights => "DeferredLights",
            Self::Opaques => "Opaques",
            Self::AfterOpaques => "AfterOpaques",
            Self::Skybox => "Skybox",
            Self::Transparents => "Transparents",
            Self::AfterTransparents => "AfterTransparents",
            Self::PostProcessing => "PostProcessing",
            Self::AfterPostProcessing => "AfterPostProcessing",
            Self::UI => "UI",
            Self::AfterUI => "AfterUI",
            Self::Composite => "Composite",
            Self::AfterComposite => "AfterComposite",
            Self::AfterRendering => "AfterRendering",
        }
    }

    /// Resolve a `RenderPassEvent` by its saved name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.name() == name)
    }
}

impl std::fmt::Display for RenderPassEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// A self-contained unit of rendering work that adds passes to the render graph.
pub trait AcaciaRenderFeature: Send + Sync + 'static {
    /// Stable ID for serialization (e.g. "acacia::tonemap").
    fn id(&self) -> &'static str;

    /// Display name for the editor UI.
    fn name(&self) -> &str;

    /// Tooltip description for the editor.
    fn description(&self) -> &str {
        ""
    }

    /// What this feature needs from earlier features in the pipeline.
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![]
    }

    /// What this feature provides to later features in the pipeline.
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![]
    }

    /// Whether this feature participates in scene captures.
    fn in_capture(&self) -> bool {
        true
    }

    /// The event this feature draws at in a renderer. A feature with none
    /// draws where it was added, after the features already in the renderer,
    /// and an authored renderer can only place it by naming an event.
    fn event(&self) -> Option<RenderPassEvent> {
        None
    }

    /// Where this feature draws among the features of its event, lowest
    /// first.
    fn order(&self) -> i32 {
        0
    }

    /// Add passes to the render graph.
    fn build(&self, graph: &mut RenderGraph, world: &World);

    fn warm(&self, _world: &World, _path: RenderingPath) -> Result<(), PipelineWarmupError> {
        Ok(())
    }

    /// Add passes to the frame graph, which runs once each frame before
    /// any of its outputs, for work the outputs share: shadow maps, probe
    /// captures, lookup tables and uploads. The frame graph has no output
    /// and keeps every pass; its extent is the frame target's at render
    /// scale and it draws at one sample. What its passes make leaves the
    /// graph in textures and buffers the feature imports, for the outputs
    /// to read. A feature in several pipelines builds its frame passes
    /// once.
    fn build_frame(&self, _graph: &mut RenderGraph, _world: &World) {}

    /// Whether this feature is currently active. Inactive features are skipped.
    fn is_active(&self) -> bool {
        true
    }

    /// Whether this feature participates in the current output's view.
    /// Preparation and graph construction use the same decision.
    fn draws_in_output(&self, _world: &World) -> bool {
        true
    }

    /// Whether this feature resolves its result over frames from a jittered
    /// projection. A camera view drawn with a pipeline that has such a
    /// feature active offsets its projection by a sub-pixel amount that
    /// changes each frame, on every frame of its history but the first; see
    /// [`CurrentRenderView::jitter`](crate::CurrentRenderView::jitter).
    /// Such a feature resolves the pixels the output marks in
    /// [`REACTIVE`](crate::reactive::REACTIVE) from the current frame, and
    /// reads it whenever the graph has it.
    fn jitter(&self) -> bool {
        false
    }

    /// Whether this feature's passes sample [`MOTION`](crate::motion::MOTION)
    /// whenever it draws. An output drawn with such a feature writes the
    /// motion of the objects that moved; see
    /// [`CurrentRenderCameraOutput::motion_vectors`](crate::camera::CurrentRenderCameraOutput::motion_vectors).
    fn reads_motion(&self) -> bool {
        false
    }

    /// Whether this feature draws in only the outputs a planned frame picks
    /// for it, rather than in every output. See
    /// [`RenderFrame::plan`](crate::RenderFrame::plan).
    fn draws_once_per_frame(&self) -> bool {
        false
    }

    /// The rendering paths this feature draws on. A pipeline shaped for a
    /// path it is not in turns it off.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::ALL
    }

    /// The rendering paths that cannot draw without this feature. A pipeline
    /// shaped for one of them turns it on.
    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::NONE
    }

    /// Whether this feature draws only for the features after it: only
    /// while a later feature the pipeline draws requires a slot it
    /// produces that no feature drawn before that one produces. A prepass
    /// is one, drawn for the effects that read what it makes.
    fn drawn_on_demand(&self) -> bool {
        false
    }

    /// Whether this feature can draw on a device with `capabilities`.
    /// Assembling the renderers drops a feature that cannot, and reports it
    /// once.
    fn supported_on(&self, _capabilities: &acacia_rhi::GraphicsCapabilities) -> bool {
        true
    }

    /// Whether this feature builds the view's light clusters for lit passes.
    /// Shaping a pipeline for a rendering path without any feature that
    /// clusters lights reports
    /// [`RenderFeatureDiagnostic::NoLightClusters`](crate::config::RenderFeatureDiagnostic::NoLightClusters).
    fn clusters_lights(&self) -> bool {
        false
    }

    /// The settings this feature reads: the schema a renderer's settings
    /// for it are checked against, named by the feature id. Its fields that
    /// blend by `Lerp` are the ones a zone override may blend.
    fn settings_schema(&self) -> SettingSchema {
        SettingSchema {
            type_name: self.id().to_owned(),
            fields: Vec::new(),
        }
    }

    /// Take `settings`, already checked against
    /// [`settings_schema`](Self::settings_schema). A renderer applies them
    /// once it constructs the feature, at assembly and each time a renderer
    /// is applied again; a value the schema allows that the feature cannot
    /// use is an error, and the feature keeps the settings it had.
    fn apply_settings(&mut self, _settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        Ok(())
    }
}

/// Read-only metadata about a feature, for editor UI.
#[non_exhaustive]
pub struct AcaciaRenderFeatureInfo {
    pub id: &'static str,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub requires: Vec<PipelineSlot>,
    pub produces: Vec<PipelineSlot>,
    /// The event the renderer draws the feature at.
    pub event: Option<RenderPassEvent>,
    /// The feature's order within its event.
    pub order: i32,
}
