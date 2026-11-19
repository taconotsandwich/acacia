pub mod descriptor;
pub mod eval;
pub mod hot_reload;
pub mod lod;
pub mod node;
pub mod parameter;

#[cfg(feature = "graph-authoring")]
pub mod authoring;

/// The domain an Animation Graph source document names. A build without graph
/// authoring still tells an animation graph from another domain's by it.
pub const ANIMATION_GRAPH_DOMAIN_KEY: &str = "acacia.animation3d";
