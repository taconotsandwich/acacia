//! Immutable, decode-only runtime presentation for authored Acacia graphs.
//!
//! This crate intentionally has no dependency on the `acacia-graph` authoring
//! model and exposes no graph source or topology mutation. A validated
//! [`GraphViewAsset`] cannot be encoded and can be constructed only through
//! [`decode_graph_view_asset`] or `TryFrom<RawGraphViewAsset>`. The public `Raw*`
//! payload types keep that validating construction path available to the
//! build-only `acacia-graph-view-build` crate.

mod component;
mod decode;
mod ids;
mod loader;
mod model;
mod payload;
mod state;
mod validation;

pub use component::GraphView;
pub use decode::{decode_graph_view_asset, GraphViewDecodeError};
pub use ids::{
    GraphViewEdgeId, GraphViewElementId, GraphViewGraphId, GraphViewGroupId, GraphViewNodeId,
    GraphViewNoteId, GraphViewPortId, GraphViewVariableId,
};
pub use loader::{GraphViewAssetLoader, GraphViewPlugin};
pub use model::{
    GraphViewAsset, GraphViewDescriptor, GraphViewEdge, GraphViewElementRef, GraphViewEndpoint,
    GraphViewGroup, GraphViewNode, GraphViewNote, GraphViewPort, GraphViewPortCapacity,
    GraphViewPortDirection, GraphViewVariable, GraphViewVariableScope,
};
pub use payload::{
    RawGraphViewAsset, RawGraphViewDescriptor, RawGraphViewEdge, RawGraphViewEndpoint,
    RawGraphViewGroup, RawGraphViewNode, RawGraphViewNote, RawGraphViewPort, RawGraphViewVariable,
    GRAPH_VIEW_PAYLOAD_TYPE,
};
pub use state::{
    GraphViewDiagnosticSeverity, GraphViewExecutionStatus, GraphViewRuntimeDiagnostic,
    GraphViewSelectionMode, GraphViewState, GraphViewStateError, GraphViewTelemetry,
};
