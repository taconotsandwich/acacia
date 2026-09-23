mod compiler;
mod complex;
mod document;
mod keys;
mod lower;
mod schema;
mod values;

pub use compiler::AnimationGraphCompiler;
pub use keys::{
    ANIMATION_GRAPH_COMPILER_VERSION, ANIMATION_GRAPH_DOMAIN_KEY, ANIMATION_GRAPH_DOMAIN_VERSION,
    AnimationGraphDescriptorKeys, animation_graph_domain,
};
pub use schema::AnimationGraphSchema;

#[cfg(test)]
#[path = "../../tests/graph/authoring/mod.rs"]
mod tests;
