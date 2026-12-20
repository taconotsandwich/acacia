#![forbid(unsafe_code)]

#[cfg(feature = "graph")]
mod behavior;
#[cfg(feature = "graph")]
mod behavior_inspector;
#[cfg(feature = "graph")]
mod graph_live;

#[cfg(feature = "graph")]
pub use behavior::BehaviorGraph;
#[cfg(feature = "graph")]
pub use behavior_inspector::model::{
    BehaviorInspection, BehaviorInspectorError, InspectorCondition, InspectorRow, RowSelection,
};

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {}
