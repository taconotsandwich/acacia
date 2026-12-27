//! 2D skeletal animation graph: compiled flat pose-slot graph
//! (`AnimationGraph2D`), binary descriptor codec & loader (`AG2D`), 1D/2D blend
//! spaces, state playback channels, masked montage slots, hot-reload state
//! transfer, and (`graph-authoring`) editor graph schema and compiler.

#[cfg(feature = "graph-authoring")]
pub mod authoring;
#[cfg(feature = "render")]
pub mod channel;
pub mod descriptor;
#[cfg(feature = "render")]
pub mod eval;
#[cfg(feature = "render")]
pub mod hot_reload;
pub mod node;
#[cfg(feature = "render")]
pub mod pose_ops;

/// Domain key named by authored 2D Animation Graph documents. Available
/// without `graph-authoring` so runtime/tools identify 2D graphs consistently.
pub const ANIMATION_GRAPH_2D_DOMAIN_KEY: &str = "acacia.animation2d";

pub use descriptor::{
    AnimationBlendSpace1DEntry2D, AnimationBlendSpace2DEntry2D, AnimationGraph2DDescriptor, AnimationGraph2DLoader,
    AnimationNode2DDescriptor, AnimationNodeSource2D, AnimationState2DDescriptor, DescriptorCompileError2D,
    compile_descriptor_2d, decode_animation_graph_2d_descriptor, encode_animation_graph_2d_descriptor,
};
pub use node::{
    AnimationGraph2D, BlendEntry1D2D, BlendEntry2D2D, GraphNode2D, PLAYBACK_CHANNEL_NO_TARGET_2D,
    PLAYBACK_CHANNEL_STATE_BYTES_2D, State2D, StateDebugInfo2D,
};

#[cfg(all(test, feature = "render"))]
#[path = "../tests/graph/mod.rs"]
mod tests;
