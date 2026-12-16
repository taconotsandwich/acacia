//! The Audio Graph domain of the shared graph pipeline: authored
//! `type = "Graph"` sources compile to `AudioSourceGraphDefinition`, the same asset
//! the programmatic API builds.

#[cfg(feature = "test-support")]
pub mod compiler;
#[cfg(not(feature = "test-support"))]
mod compiler;
#[cfg(feature = "test-support")]
pub mod keys;
#[cfg(not(feature = "test-support"))]
mod keys;
#[cfg(feature = "test-support")]
pub mod lower;
#[cfg(not(feature = "test-support"))]
mod lower;
#[cfg(feature = "test-support")]
pub mod schema;
#[cfg(not(feature = "test-support"))]
mod schema;

pub use compiler::AudioGraphCompiler;
pub use keys::{
    AUDIO_GRAPH_COMPILER_VERSION, AUDIO_GRAPH_DOMAIN_KEY, AUDIO_GRAPH_DOMAIN_VERSION, AudioGraphDescriptorKeys,
    audio_graph_domain,
};
pub use schema::AudioGraphSchema;
