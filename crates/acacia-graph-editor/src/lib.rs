//! The acacia-graph package's editor. It declares the schemas of the graph
//! domains the package compiles, so the editor builds their palettes, nodes,
//! edges and new assets from the package rather than knowing any domain.

#[cfg(feature = "animation3d")]
mod animation;
#[cfg(feature = "behavior")]
mod behavior;
#[cfg(feature = "behavior")]
mod behavior_inspector;
mod shader;

#[cfg(feature = "animation3d")]
pub use animation::AnimationGraph;
#[cfg(feature = "behavior")]
pub use behavior::BehaviorGraph;
#[cfg(feature = "behavior")]
pub use behavior_inspector::model::{
    BehaviorInspection, InspectorCondition, InspectorRoutes, InspectorRow, RowSelection,
};
pub use shader::ShaderGraphSchema;

#[cfg(test)]
#[path = "tests/shader.rs"]
mod shader_tests;

#[cfg(all(test, feature = "animation3d"))]
#[path = "tests/animation.rs"]
mod animation_tests;
