//! Editor/build-time model and compiler contracts for authored Acacia graphs.
//!
//! This crate deliberately contains no runtime execution API, DOM mutation
//! surface, filesystem writer, or editor shell dependency. Domain compilers
//! consume [`GraphDocument`] values and emit immutable runtime-specific bytes.

#![forbid(unsafe_code)]

mod action;
mod change;
mod clipboard;
mod command;
mod compiler;
mod descriptor;
mod diagnostics;
mod document;
mod ids;
mod live;
mod preview;
mod registry;
mod schema;
mod session_id;
mod source;
mod transaction;
mod validation;
mod value;

pub use acacia_api_desc::{DescriptorId, DescriptorKey, DescriptorRef};
pub use action::{GraphActionError, GraphActionOutcome, GraphContextAction, GraphContextTarget};
pub use change::{GraphChangeHints, GraphChangeSet, GraphElementChange};
pub use clipboard::{GRAPH_CLIPBOARD_MIME, GRAPH_CLIPBOARD_VERSION, GraphClipboardError, GraphFragment};
pub use command::{GraphCommand, GraphCommandError, GraphCommandOutcome};
pub use compiler::{
    GraphAssetResolveError, GraphAssetResolver, GraphAuxiliaryOutput, GraphCompileContext, GraphCompileError,
    GraphCompileOutput, GraphCompiler, GraphCompilerRegistry, GraphCompilerRegistryError, GraphTargetProfile,
};
pub use descriptor::{
    ConnectionDecision, ConnectionEnd, DynamicPortPolicy, EdgeKindDescriptor, GraphCapabilities, GraphChoice,
    GraphSchemaProvider, GraphTypeDescriptor, NodeCapabilities, NodeInstantiateError, NodeKindDescriptor,
    PortDescriptor, PortFlags, PortOrientation, PropertyChoice, PropertyChoiceSource, PropertyChoicesError,
    PropertyDescriptor, descriptor, exact_type_connection, refuse_self_connection,
};
pub use diagnostics::{GRAPH_REQUIRED_PROPERTY, GraphDiagnostic, GraphDiagnostics, GraphQuickFix};
pub use document::{
    BUILTIN_NODE_KIND_VERSION, GRAPH_FORMAT_VERSION, GRAPH_SCHEMA, GRAPH_SOURCE_TYPE, GraphDocument, GraphEdge,
    GraphEndpoint, GraphGroup, GraphNode, GraphNote, GraphPort, GraphVariable,
};
pub use ids::{EdgeId, GraphElementId, GraphId, GroupId, NodeId, NoteId, PortId, TransactionId, VariableId};
pub use live::{
    GraphEdgeLiveState, GraphLiveAdapter, GraphLiveContext, GraphLiveReading, GraphLiveRecord, GraphLiveRevision,
    GraphLiveSnapshot, GraphLiveState, GraphLiveStatus, GraphLiveTarget, GraphLiveTargetReading, GraphNodeLiveState,
    STALE_GRAPH_MESSAGE,
};
pub use preview::{GraphNodePreviewAnswer, GraphNodePreviewPayload, GraphNodePreviewProvider, GraphNodePreviewRequest};
pub use registry::{
    EdgeKindRegistry, GraphRegistryError, GraphSchemaRegistry, GraphTypeRegistry, NodeKindRegistry, RegisterOutcome,
};
pub use schema::{
    GraphNodePreviewMode, GraphNodePreviewSpec, GraphPointSurface, GraphSchema, GraphSubgraphDescriptor,
    GraphSubgraphPort, GraphSubgraphSpec, GraphTemplate, VariableTypeDescriptor,
};
pub use session_id::GraphSessionId;
pub use source::{
    GraphDocumentApplyError, GraphSourceDocument, GraphSourceEdit, GraphSourceEditError, GraphSourceError,
    GraphSourceIndex, GraphSourceSplice, SourceSpan,
};
pub use transaction::{
    CoalesceKey, CoalesceKeyError, GraphCancelled, GraphCommit, GraphPreview, GraphTransaction,
    GraphTransactionBuilder, GraphTransactionError,
};
pub use validation::{GraphValidationError, validate_core, validate_core_result};
pub use value::{GraphAssetValue, GraphListValue, GraphMapValue, GraphValue, OpaqueTable, PropertyMap};
