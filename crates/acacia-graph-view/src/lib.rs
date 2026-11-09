//! Immutable, decode-only runtime presentation for authored Acacia graphs.
//!
//! This crate intentionally has no dependency on the `acacia-graph` authoring
//! model and exposes no graph source or topology mutation. A validated
//! [`GraphView`] cannot be encoded and can be constructed only through
//! [`decode_graph_view_asset`] or `TryFrom<RawGraphView>`. The public `Raw*`
//! payload types keep that validating construction path available to the
//! build-only `acacia-graph-view-build` crate.

#![forbid(unsafe_code)]

mod component;
mod decode;
mod ids;
mod loader;
mod model;
mod payload;
mod state;
mod validation;

pub use component::GraphViewer;
pub use decode::{GraphViewDecodeError, decode_graph_view_asset};
pub use ids::{
    GraphViewEdgeId, GraphViewElementId, GraphViewGraphId, GraphViewGroupId, GraphViewNodeId,
    GraphViewNoteId, GraphViewPortId, GraphViewVariableId,
};
pub use loader::{GraphViewLoader, GraphViewPlugin};
pub use model::{
    GraphView, GraphViewDescriptor, GraphViewEdge, GraphViewElementRef, GraphViewEndpoint,
    GraphViewGroup, GraphViewNode, GraphViewNote, GraphViewPort, GraphViewPortCapacity,
    GraphViewPortDirection, GraphViewVariable, GraphViewVariableScope,
};
pub use payload::{
    RawGraphView, RawGraphViewDescriptor, RawGraphViewEdge, RawGraphViewEndpoint,
    RawGraphViewGroup, RawGraphViewNode, RawGraphViewNote, RawGraphViewPort, RawGraphViewVariable,
};
pub use state::{
    GraphViewDiagnosticSeverity, GraphViewExecutionStatus, GraphViewRuntimeDiagnostic,
    GraphViewSelectionMode, GraphViewState, GraphViewStateError, GraphViewTelemetry,
};
