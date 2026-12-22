//! Package editors linked into a live editor host, as the editor app links
//! them: the shader graphs of the rendering package's editor and the windows
//! the behavior and animation packages give the graph package's, each driven
//! through the host's services.

#[cfg(feature = "acacia-animation3d")]
extern crate acacia_animation3d_editor;
extern crate acacia_graph_editor;
#[cfg(feature = "acacia-rendering")]
extern crate acacia_rendering_editor;

mod graph_schemas;

#[cfg(feature = "acacia-behavior")]
mod behavior_graphs;

#[cfg(all(
    feature = "acacia-behavior",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d"
))]
mod sprite_milestone;

#[cfg(feature = "acacia-behavior")]
mod behavior_inspection;

#[cfg(all(feature = "acacia-behavior", feature = "acacia-animation3d"))]
mod behavior_animation_bindings;

#[cfg(feature = "acacia-animation3d")]
mod animation_inspection;

#[cfg(all(feature = "acacia-behavior", feature = "acacia-animation3d"))]
mod skeletal_milestone;
