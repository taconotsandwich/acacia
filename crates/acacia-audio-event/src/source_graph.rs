#[cfg(feature = "graph-authoring")]
pub mod authoring;

#[cfg(test)]
#[path = "tests/source_graph_playback.rs"]
pub(crate) mod playback_tests;

#[cfg(test)]
#[path = "tests/seams/source_graph/wind.rs"]
pub(crate) mod wind;

#[cfg(test)]
#[path = "tests/seams/source_graph/modal.rs"]
pub(crate) mod modal;

#[cfg(test)]
#[path = "tests/seams/source_graph/composition.rs"]
pub(crate) mod composition;
