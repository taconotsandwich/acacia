//! The acacia-graph package's editor. It declares the schemas of the graph
//! domains the package compiles, so the editor builds their palettes, nodes,
//! edges and new assets from the package rather than knowing any domain.

mod shader;

pub use shader::ShaderGraphSchema;

#[cfg(test)]
#[path = "tests/shader.rs"]
mod shader_tests;
