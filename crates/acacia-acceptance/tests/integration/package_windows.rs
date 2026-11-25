//! Package editors linked into a live editor host, as the editor app links
//! them: the graph package's editor and the windows the behavior and
//! animation packages give it, each driven through the host's services.

extern crate acacia_graph_editor;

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
