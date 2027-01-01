mod build;
mod lighting;
pub use lighting::{EditorJobStart, EditorLighting, EditorLightingError};
mod persistence;
#[cfg(feature = "plugin")]
pub use persistence::{OptionsProjectSettings, SaveBrowser};
pub use persistence::{OptionsSection, SaveBrowserEntry};
mod context;
#[cfg(feature = "plugin")]
mod curve;
#[cfg(feature = "plugin")]
mod gui;
#[cfg(feature = "plugin")]
mod inspectors;
#[cfg(feature = "plugin")]
mod panels;
#[cfg(feature = "plugin")]
pub use acacia_core::Aabb3D;
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::{component_editor, custom_field_drawer, field_drawer};
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::{overlay, settings_page};
#[cfg(feature = "plugin")]
pub use inspectors::{
    ComponentEditor, FieldDrawer, FieldHandle, InspectorFieldError, InspectorGui, InspectorGuiError, InspectorTarget,
    InspectorTargetError, InspectorValue, InspectorWriteValue, PropertyValue, ValidationResult,
};
#[cfg(feature = "plugin")]
pub use panels::{
    EditorOverlay, EditorOverlayDeclaration, EditorOverlayError, EditorOverlayRegistry, SettingsPage, SettingsPageError,
};
#[cfg(feature = "plugin")]
mod window;
#[cfg(feature = "plugin")]
mod window_state;
pub use acacia_script_manifest::editor::EditorWindowOpens;
#[cfg(feature = "plugin")]
pub use acacia_script_rs::script::serializable;
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::editor_window;
#[cfg(feature = "plugin")]
pub use curve::{
    CurveAxis, CurveDomain, CurveEdit, CurveEditKind, CurveEditor, CurveEditorError, CurvePoint, CurvePresentError,
    CurveSurface, CurveView, bind_curve,
};
#[cfg(feature = "plugin")]
pub use gui::{CssStyleDeclaration, Document, DomTokenList, EditorDomError, EditorGui, Element};
#[cfg(feature = "plugin")]
pub use window::{
    DeclaredEditorWindow, EditorWindow, EditorWindowDeclaration, EditorWindowError, EditorWindowInstances,
    EditorWindowRegistry, EditorWindows, WindowHandle, WindowProperties,
};
#[cfg(feature = "plugin")]
pub use window_state::WindowStateError;
#[cfg(feature = "plugin")]
mod gizmos;
#[cfg(feature = "plugin")]
pub use acacia_script_host::editor::GizmoType;
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::draw_gizmo;
#[cfg(feature = "plugin")]
pub use build::BuildProcessorError;
pub use build::{
    BuildConfiguration, BuildOptions, BuildPipeline, BuildPipelineError, BuildProcessor, BuildProfile, BuildProfileId,
    BuildReport, BuildResultKind, BuildStageTiming, BuildTarget, BundleSizeGroup, BundleSizeSummary,
};
#[cfg(feature = "plugin")]
pub use gizmos::{EditorGizmos, GizmoDrawError, GizmoTarget};
#[cfg(feature = "plugin")]
mod assets;
#[cfg(feature = "plugin")]
pub use acacia_core::AssetId;
#[cfg(feature = "plugin")]
pub use acacia_editor_protocol::assets::{AssetChangeEvent, AssetChangeKind, AssetChanges};
#[cfg(feature = "plugin")]
pub use assets::{AssetPostprocessor, AssetPostprocessorError};
mod tool;
mod viewport;
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::{asset_postprocessor, asset_preview_provider, build_processor, editor_tool};
#[cfg(feature = "graph")]
mod graph_schemas;
#[cfg(feature = "graph")]
mod graphs;
pub use acacia_editor_protocol::events::EditorEventKind;
pub use acacia_input_core::Key;
#[cfg(feature = "graph")]
pub use acacia_script_rs_derive::{graph_live_adapter, graph_node_preview_provider, graph_schema};
#[cfg(feature = "plugin")]
pub use acacia_script_rs_derive::{
    menu_item, on_code_deinitializing, on_code_initializing, on_code_loaded, on_code_unloading, on_entering_edit_mode,
    on_exiting_edit_mode, on_exiting_play_mode, shortcut,
};
pub use context::{EditorContext, EditorContextError, EditorEvent, EditorEventError, EditorEvents};
#[cfg(feature = "graph")]
pub use graphs::{
    GraphContextActionExecution, GraphEditOutcome, GraphEditor, GraphEditorError, GraphEditorSnapshot,
    GraphImportState, GraphNodeCreateOption, GraphSessionHandle, GraphSessionSummary, GraphViewState,
};
pub use serde_json::{Value, json};
#[cfg(feature = "plugin")]
pub use tool::{DeclaredEditorTool, EditorTools};
pub use tool::{
    EditorTool, ToolDrawContext, ToolDrawError, ToolDrawOutput, ToolHandle, ToolHandleEvent, ToolHandleKind,
    ToolHandlePhase, ToolHandleValue, ToolKeyEvent, ToolModifiers, ToolPointerButton, ToolPointerEvent,
    ToolPointerPhase, ToolResponse,
};
pub use viewport::{GizmoDepthMode, GizmoMarkerShape, SnapSettings};

pub mod native;

mod session_error;
pub use session_error::{EditorGuiError, EditorSessionError, LinkedEditorError, PackageAssetError};

#[cfg(feature = "plugin")]
mod session;
#[cfg(feature = "plugin")]
pub use acacia_editor_protocol::assets::{
    AssetPreviewAnswer, AssetPreviewAsset, AssetPreviewRequest, AssetPreviewState,
};
#[cfg(feature = "plugin")]
pub use session::EditorPluginSession;
#[cfg(feature = "plugin")]
pub use session::previews::AssetPreviewProvider;
#[cfg(feature = "plugin")]
mod linked;
#[cfg(feature = "plugin")]
pub use linked::LinkedEditorSession;
mod linked_editors;
pub use acacia_script_manifest::editor::PACKAGE_SCHEME;
pub use linked_editors::{CodeLoadReason, CodeUnloadReason, LinkedEditors};
#[cfg(feature = "plugin")]
mod package_assets;
#[cfg(feature = "plugin")]
mod plugins;
#[cfg(feature = "plugin")]
pub mod routes;

#[doc(hidden)]
pub mod __private {
    pub use crate::linked_editors::{CodeLoadReason, CodeUnloadReason};

    pub fn parse_code_load_reason(value: &str) -> Result<CodeLoadReason, String> {
        CodeLoadReason::from_wire(value)
    }

    pub fn parse_code_unload_reason(value: &str) -> Result<CodeUnloadReason, String> {
        CodeUnloadReason::from_wire(value)
    }

    #[cfg(feature = "plugin")]
    pub use crate::assets::run_asset_postprocessor;
    #[cfg(feature = "plugin")]
    pub use crate::build::{run_postprocessor, run_preprocessor};
    #[cfg(feature = "graph")]
    pub use crate::graph_schemas::{
        EDITOR_GRAPH_LIVE_ADAPTERS, EDITOR_GRAPH_NODE_PREVIEW_PROVIDERS, EDITOR_GRAPH_SCHEMAS, GraphLiveAdapterFactory,
        GraphNodePreviewProviderFactory, GraphSchemaFactory,
    };
    #[cfg(feature = "plugin")]
    pub use crate::gui::Surface;
    #[cfg(feature = "plugin")]
    pub use crate::inspectors::{
        ComponentEditor, EDITOR_INSPECTOR_FACTORIES, FieldDrawer, FieldDrawerAttributeKey, InspectorFactory,
        InspectorFactoryKind, OneFieldDrawerPerAttributeAtThisLevel, create_component_editor, create_field_drawer,
    };
    #[cfg(feature = "plugin")]
    pub use crate::package_assets::{EDITOR_PACKAGE_ASSETS, PackageAsset};
    #[cfg(feature = "plugin")]
    pub use crate::panels::{EDITOR_PANEL_FACTORIES, PanelFactory, create_overlay, create_settings_page};
    #[cfg(feature = "plugin")]
    pub use crate::routes::{ROUTES, RouteRegistration};
    #[cfg(feature = "plugin")]
    pub use crate::session::previews::{AssetPreviewFactory, EDITOR_ASSET_PREVIEW_FACTORIES};
    #[cfg(feature = "plugin")]
    pub use crate::tool::{DeclaredEditorTool, EDITOR_TOOL_FACTORIES, ToolFactory};
    #[cfg(feature = "plugin")]
    pub use crate::window::{
        DeclaredEditorWindow, EDITOR_WINDOW_FACTORIES, EditorWindow, WindowFactory, create_window,
    };
    #[cfg(feature = "plugin")]
    pub use crate::window_state::{capture_window, restore_window};
    #[cfg(feature = "plugin")]
    pub use acacia_script_host::editor::{
        EDITOR_DECLARATIONS, EditorDeclaration, EditorDeclarationKind, EditorGraphLiveAdapter,
        EditorGraphNodePreviewProvider, EditorGraphSchema, EditorRoute,
    };
    #[cfg(feature = "plugin")]
    pub use acacia_script_host::export::linkme;
    #[cfg(feature = "plugin")]
    pub use acacia_scripting_tools::{RouteDescriptor, RouteError, RouteKind, RouteScope};
    #[cfg(feature = "plugin")]
    pub use {schemars, serde, serde_json};
}

pub mod engine;

#[cfg(all(test, feature = "plugin"))]
extern crate self as acacia_editor_rs;

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/mod.rs"]
mod tests;

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/window_diagnostics.rs"]
mod window_diagnostics;

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/window_state.rs"]
mod window_state_tests;

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/panels.rs"]
mod panel_tests;

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/handles.rs"]
mod handle_tests;

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/inspectors.rs"]
mod inspector_tests;

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/inspectors_edges.rs"]
mod inspector_edge_tests;

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/inspectors_multi.rs"]
mod inspector_multi_tests;

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/field_drawer_diagnostics.rs"]
mod field_drawer_diagnostics;

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/persistence.rs"]
mod persistence_tests;
