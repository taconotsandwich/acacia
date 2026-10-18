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
