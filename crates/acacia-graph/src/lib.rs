//! Editor/build-time model and compiler contracts for authored Acacia graphs.
//!
//! This crate deliberately contains no runtime execution API, DOM mutation
//! surface, filesystem writer, or editor shell dependency. Domain compilers
//! consume [`GraphDocument`] values and emit immutable runtime-specific bytes.

#![forbid(unsafe_code)]

mod change;
mod clipboard;
mod command;
mod compiler;
mod descriptor;
mod diagnostics;
mod document;
mod ids;
mod registry;
mod schema;
mod source;
mod transaction;
mod validation;
mod value;

pub use acacia_api_desc::{DescriptorId, DescriptorKey, DescriptorRef};
pub use change::{GraphChangeHints, GraphChangeSet, GraphElementChange};
pub use clipboard::{
    GRAPH_CLIPBOARD_MIME, GRAPH_CLIPBOARD_VERSION, GraphClipboardError, GraphFragment,
};
pub use command::{GraphCommand, GraphCommandError, GraphCommandOutcome};
pub use compiler::{
    GraphAssetResolveError, GraphAssetResolver, GraphAuxiliaryOutput, GraphCompileContext,
    GraphCompileFailure, GraphCompileOutput, GraphCompiler, GraphCompilerRegistry,
    GraphCompilerRegistryError, GraphTargetProfile,
};
pub use descriptor::{
    ConnectionDecision, ConnectionEnd, DynamicPortPolicy, EdgeKindDescriptor, GraphCapabilities,
    GraphChoice, GraphSchemaProvider, GraphTypeDescriptor, NodeCapabilities, NodeInstantiateError,
    NodeKindDescriptor, PortDescriptor, PortFlags, PortOrientation, PropertyChoice,
    PropertyChoiceSource, PropertyDescriptor, descriptor, exact_type_connection,
    refuse_self_connection,
};
pub use diagnostics::{
    DiagnosticSeverity, GRAPH_REQUIRED_PROPERTY, GraphDiagnostic, GraphDiagnostics, GraphQuickFix,
};
pub use document::{
    GRAPH_FORMAT_VERSION, GRAPH_SCHEMA, GRAPH_SOURCE_TYPE, GraphDocument, GraphEdge, GraphEndpoint,
    GraphGroup, GraphNode, GraphNote, GraphPort, GraphVariable, PortCapacity, PortDirection,
    VariableScope,
};
pub use ids::{
    EdgeId, GraphElementId, GraphId, GroupId, NodeId, NoteId, PortId, TransactionId, VariableId,
};
pub use registry::{
    EdgeKindRegistry, GraphRegistryError, GraphSchemaRegistry, GraphTypeRegistry, NodeKindRegistry,
    RegisterOutcome,
};
pub use schema::{GraphPointSurface, GraphSchema, GraphTemplate, VariableTypeDescriptor};
pub use source::{
    GraphDocumentApplyError, GraphSourceDocument, GraphSourceEdit, GraphSourceEditError,
    GraphSourceError, GraphSourceIndex, GraphSourceSplice, SourceSpan,
};
pub use transaction::{
    CoalesceKey, CoalesceKeyError, GraphCancelled, GraphCommit, GraphPreview, GraphTransaction,
    GraphTransactionBuilder, GraphTransactionError,
};
pub use validation::{GraphValidationError, validate_core, validate_core_result};
pub use value::{
    GraphAssetValue, GraphListValue, GraphMapValue, GraphValue, OpaqueTable, PropertyMap,
};

#[cfg(test)]
#[path = "tests/boundary_tests/mod.rs"]
mod boundary_tests;
