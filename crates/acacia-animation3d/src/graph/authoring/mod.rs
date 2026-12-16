mod choices;
mod compiler;
mod complex;
mod document;
mod ik;
mod keys;
mod lower;
mod schema;
mod values;

pub use choices::{AnimationGraphChoicesError, graph_choices};
pub use compiler::{AnimationGraphCompiler, AuthoredAnimationGraph, compile_authored_animation_graph};
pub use ik::{
    IKEdit, IKEditError, IKHandle, IKIssue, IKPropertyEdit, IKRow, IKRowKind, IKSolve, IKSolveError, ik_edit,
    ik_issues, ik_preview_limit, ik_rows, ik_skeleton, ik_solve, ik_title, is_ik_node,
};
pub use keys::{
    ANIMATION_GRAPH_COMPILER_VERSION, ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys,
    animation_graph_domain,
};
pub use schema::AnimationGraphSchema;

#[cfg(test)]
#[path = "../../tests/graph/authoring/mod.rs"]
mod tests;
