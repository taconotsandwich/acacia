//! Editor/build-time model and compiler contracts for authored Acacia graphs.
//!
//! This crate deliberately contains no runtime execution API, DOM mutation
//! surface, filesystem writer, or editor shell dependency. Domain compilers
//! consume [`GraphDocument`] values and emit immutable runtime-specific bytes.

mod change;
mod clipboard;
mod command;
mod compiler;
mod descriptor;
mod diagnostics;
mod document;
mod ids;
mod migration;
mod registry;
mod source;
mod transaction;
mod validation;
mod value;

pub use acacia_api_desc::{DescriptorId, DescriptorKey, DescriptorRef};
pub use change::{GraphChangeHints, GraphChangeSet, GraphElementChange};
pub use clipboard::{
    GraphClipboardError, GraphFragment, GRAPH_CLIPBOARD_MIME, GRAPH_CLIPBOARD_VERSION,
};
pub use command::{GraphCommand, GraphCommandError, GraphCommandOutcome};
pub use compiler::{
    GraphAssetResolveError, GraphAssetResolver, GraphAuxiliaryOutput, GraphCompileContext,
    GraphCompileFailure, GraphCompileOutput, GraphCompiler, GraphCompilerRegistry,
    GraphCompilerRegistryError, GraphTargetProfile,
};
pub use descriptor::{
    descriptor, ConnectionDecision, DynamicPortPolicy, EdgeKindDescriptor, GraphCapabilities,
    GraphSchemaProvider, GraphTypeDescriptor, NodeCapabilities, NodeKindDescriptor, PortDescriptor,
    PortFlags, PortOrientation, PropertyDescriptor,
};
pub use diagnostics::{DiagnosticSeverity, GraphDiagnostic, GraphDiagnostics, GraphQuickFix};
pub use document::{
    GraphDocument, GraphEdge, GraphEndpoint, GraphGroup, GraphNode, GraphNote, GraphPort,
    GraphVariable, PortCapacity, PortDirection, VariableScope, GRAPH_FORMAT_VERSION, GRAPH_SCHEMA,
    GRAPH_SOURCE_TYPE,
};
pub use ids::{
    EdgeId, GraphElementId, GraphId, GroupId, NodeId, NoteId, PortId, TransactionId, VariableId,
};
pub use migration::{
    GraphMigration, GraphMigrationError, GraphMigrationResult, GraphMigrationScope,
};
pub use registry::{
    EdgeKindRegistry, GraphRegistryError, GraphSchemaRegistry, GraphTypeRegistry, NodeKindRegistry,
    RegisterOutcome,
};
pub use source::{
    GraphDocumentApplyError, GraphSourceDocument, GraphSourceEdit, GraphSourceEditError,
    GraphSourceError, GraphSourceIndex, GraphSourceSplice, SourceSpan,
};
pub use transaction::{
    CoalesceKey, CoalesceKeyError, GraphCancelled, GraphCommit, GraphPreview, GraphTransaction,
    GraphTransactionBuilder, GraphTransactionError,
};
pub use validation::{validate_core, validate_core_result, GraphValidationError};
pub use value::{
    GraphAssetValue, GraphListValue, GraphMapValue, GraphValue, OpaqueTable, PropertyMap,
};

#[cfg(test)]
mod boundary_tests {
    #[test]
    fn authoring_core_has_no_runtime_editor_or_import_dependency() {
        let manifest = include_str!("../Cargo.toml");
        for dependency in [
            "acacia-runtime",
            "acacia-scripting",
            "acacia-bindgen",
            "acacia-editor",
            "acacia-import",
            "acacia-ui",
        ] {
            assert!(
                !manifest.contains(dependency),
                "acacia-graph core must remain renderer/editor/runtime neutral; found {dependency}"
            );
        }
    }
}
