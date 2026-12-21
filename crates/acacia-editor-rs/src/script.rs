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
