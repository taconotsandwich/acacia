//! Script-facing API re-exports.

pub use crate::BuildPipeline;
pub use crate::BuildPipelineError;
pub use crate::BuildProcessor;
pub use crate::EditorContextError;
pub use crate::EditorEvent;
pub use crate::EditorEventError;
pub use crate::EditorEvents;
pub use crate::EditorGuiError;
pub use crate::EditorLighting;
pub use crate::EditorLightingError;
pub use crate::EditorTool;
pub use crate::OptionsSection;
pub use crate::SaveBrowserEntry;
pub use crate::ToolDrawContext;
pub use crate::ToolDrawError;
pub use crate::ToolKeyEvent;
#[cfg(feature = "plugin")]
pub use crate::routes::{RouteError, RouteKind, RouteSchema, RouteScope, route};
#[cfg(feature = "plugin")]
pub use crate::{
    AssetPostprocessor, AssetPreviewProvider, ComponentEditor, CssStyleDeclaration, DeclaredEditorTool, Document,
    DomTokenList, EditorDomError, EditorGizmos, EditorGui, EditorHandles, EditorOverlay, EditorTools, EditorWindow,
    EditorWindowError, EditorWindows, Element, FieldDrawer, FieldHandle, GizmoDrawError, HandleChange,
    HandleInteraction, InspectorFieldError, InspectorGui, InspectorGuiError, InspectorTarget, InspectorTargetError,
    InspectorValue, InspectorWriteValue, PropertyValue, SaveBrowser, SettingsPage, SettingsPageError, ValidationResult,
    WindowHandle, WindowProperties,
};

pub use acacia_core::{PersistenceFieldSchema, PersistenceTypeSchema};
#[cfg(feature = "plugin")]
pub use acacia_editor_protocol::assets::{
    AssetChangeEvent, AssetChangeKind, AssetChanges, AssetPreviewAnswer, AssetPreviewAsset, AssetPreviewRequest,
    AssetPreviewState,
};
pub use acacia_editor_protocol::build::{
    BuildConfiguration, BuildOptions, BuildProfile, BuildProfileId, BuildReport, BuildResultKind, BuildStageTiming,
    BuildTarget, BundleSizeGroup, BundleSizeSummary,
};
pub use acacia_editor_protocol::events::EditorEventKind;
pub use acacia_editor_protocol::viewport::{
    ToolModifiers, ToolPointerButton, ToolPointerEvent, ToolPointerPhase, ToolResponse,
};
#[cfg(feature = "plugin")]
pub use acacia_script_host::ctx::PersistenceRegistry;
#[cfg(feature = "plugin")]
pub use acacia_script_host::editor::EditorToolDescriptor;
#[cfg(feature = "plugin")]
pub use acacia_tree::TreeObject;

#[cfg(feature = "graph")]
pub use crate::{
    GraphContextActionExecution, GraphEditOutcome, GraphEditor, GraphEditorError, GraphEditorSnapshot,
    GraphImportState, GraphNodeCreateOption, GraphSessionHandle, GraphSessionSummary, GraphViewState,
    graph_live_adapter, graph_node_preview_provider, graph_schema,
};
#[cfg(feature = "graph")]
pub use acacia_core::{DiagnosticSeverity, PortCapacity, PortDirection, VariableScope};
#[cfg(feature = "graph")]
pub use acacia_graph::{
    ConnectionDecision, ConnectionEnd, DescriptorId, DescriptorKey, DescriptorRef, DynamicPortPolicy, EdgeId,
    EdgeKindDescriptor, GraphActionError, GraphActionOutcome, GraphAssetValue, GraphCapabilities, GraphChoice,
    GraphCommand, GraphContextAction, GraphContextTarget, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphEdge,
    GraphEdgeLiveState, GraphElementId, GraphEndpoint, GraphFragment, GraphGroup, GraphId, GraphListValue,
    GraphLiveAdapter, GraphLiveContext, GraphLiveReading, GraphLiveRecord, GraphLiveRevision, GraphLiveSnapshot,
    GraphLiveState, GraphLiveStatus, GraphLiveTarget, GraphLiveTargetReading, GraphMapValue, GraphNode,
    GraphNodeLiveState, GraphNodePreviewAnswer, GraphNodePreviewMode, GraphNodePreviewPayload,
    GraphNodePreviewProvider, GraphNodePreviewRequest, GraphNodePreviewSpec, GraphNote, GraphPointSurface, GraphPort,
    GraphQuickFix, GraphSchema, GraphSchemaProvider, GraphSessionId, GraphSubgraphDescriptor, GraphSubgraphPort,
    GraphSubgraphSpec, GraphTemplate, GraphTypeDescriptor, GraphValue, GraphVariable, GroupId, NodeCapabilities,
    NodeId, NodeKindDescriptor, NoteId, PortDescriptor, PortFlags, PortId, PortOrientation, PropertyChoice,
    PropertyChoiceSource, PropertyDescriptor, TransactionId, VariableId, VariableTypeDescriptor,
};
