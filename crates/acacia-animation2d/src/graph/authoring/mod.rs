//! Editor graph schema (`AnimationGraph2DSchema`), lowering, and
//! [`acacia_graph::GraphCompiler`] (`AnimationGraph2DCompiler`) for
//! `"acacia.animation2d"`.

mod choices;
mod compiler;
mod keys;
mod lower;
mod schema;

pub use choices::{AnimationGraph2DChoicesError, graph_choices_2d};
pub use compiler::{AnimationGraph2DCompiler, AuthoredAnimationGraph2D, compile_authored_animation_graph_2d};
pub use keys::{
    ANIMATION_GRAPH_2D_COMPILER_VERSION, ANIMATION_GRAPH_2D_DOMAIN_VERSION, AnimationGraph2DDescriptorKeys,
    animation_graph_2d_domain,
};
pub use schema::AnimationGraph2DSchema;
