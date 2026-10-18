use acacia_ecs::World;

use crate::graph::RenderGraph;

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
/// authored renderer stores, those of the managed `AcaciaRendererPath`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderingPath {
    Forward = 0,
    ForwardPlus = 1,
    /// The path a renderer that names none draws with: the one the plugins
    /// build, and so far the only one with shadows and image-based lighting.
    #[default]
    Deferred = 2,
}

impl RenderingPath {
    /// The path an authored `rendering_path` value names, if any.
    pub fn from_authored(value: i64) -> Option<Self> {
        match value {
            0 => Some(Self::Forward),
            1 => Some(Self::ForwardPlus),
            2 => Some(Self::Deferred),
            _ => None,
        }
    }

    /// The value an authored renderer stores for this path.
    pub fn authored(self) -> i64 {
        self as i64
    }
}

/// A self-contained unit of rendering work that adds passes to the render graph.
pub trait RenderFeature: Send + Sync + 'static {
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

    /// Add passes to the render graph.
    fn build(&self, graph: &mut RenderGraph, world: &World);

    /// Whether this feature is currently active. Inactive features are skipped.
    fn is_active(&self) -> bool {
        true
    }

    /// Whether this feature draws in only the outputs a planned frame picks
    /// for it, rather than in every output. See
    /// [`RenderPipelineFrame::plan`](crate::RenderPipelineFrame::plan).
    fn draws_once_per_frame(&self) -> bool {
        false
    }
}

/// Read-only metadata about a feature, for editor UI.
pub struct FeatureInfo {
    pub id: &'static str,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub requires: Vec<PipelineSlot>,
    pub produces: Vec<PipelineSlot>,
}
