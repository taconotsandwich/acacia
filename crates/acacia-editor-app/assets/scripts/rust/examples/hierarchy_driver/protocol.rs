use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub(super) const PROTOCOL_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum RequestKind {
    InvokeHierarchyDrop,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum CallbackDropZone {
    Before,
    Inside,
    After,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct HierarchyCallbackRequest {
    pub protocol_version: u32,
    pub kind: RequestKind,
    pub project_root: PathBuf,
    pub world_relative_path: PathBuf,
    pub source_id: String,
    pub target_id: String,
    pub drop_zone: CallbackDropZone,
    pub selected_node_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ResponseKind {
    HierarchyCallbackResult,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HierarchyCallbackResponse {
    pub protocol_version: u32,
    pub kind: ResponseKind,
    pub outcome: HierarchyCallbackOutcome,
}

impl HierarchyCallbackResponse {
    pub(super) fn observed(observation: HierarchyCallbackObservation) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            kind: ResponseKind::HierarchyCallbackResult,
            outcome: HierarchyCallbackOutcome::Observed {
                observation: Box::new(observation),
            },
        }
    }

    pub(super) fn rejected(error: DriverErrorProjection) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            kind: ResponseKind::HierarchyCallbackResult,
            outcome: HierarchyCallbackOutcome::Rejected { error },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "status")]
pub(super) enum HierarchyCallbackOutcome {
    Observed {
        observation: Box<HierarchyCallbackObservation>,
    },
    Rejected {
        error: DriverErrorProjection,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum DriverErrorCode {
    InvalidInvocation,
    RequestTooLarge,
    InvalidNdjson,
    NonCanonicalRequest,
    UnsupportedProtocol,
    InvalidProjectRoot,
    InvalidWorldPath,
    ProjectOpenFailed,
    SelectionSetupFailed,
    HeadlessPlatformFailed,
    CallbackTargetMissing,
    CallbackNotDispatched,
    ProjectionFailed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DriverErrorProjection {
    pub code: DriverErrorCode,
    pub message: String,
}

impl DriverErrorProjection {
    pub(super) fn new(code: DriverErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum CallbackStatus {
    Succeeded,
    Failed,
    NoOp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum CallbackErrorKind {
    Project,
    State,
    Asset,
    Validation,
    ExternalTool,
    Io,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum CallbackRefreshHint {
    World,
    Assets,
    Inspector,
    Console,
    History,
    Project,
    Jobs,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CallbackCommandProjection {
    pub status: CallbackStatus,
    pub message: String,
    pub source: String,
    pub error_kind: Option<CallbackErrorKind>,
    pub refresh_hints: Vec<CallbackRefreshHint>,
    pub has_history_replay: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum NodeDimensionProjection {
    General,
    TwoD,
    ThreeD,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub(super) enum NodeTransformProjection {
    None,
    TwoD {
        position_bits: [u32; 2],
        rotation_bits: u32,
        scale_bits: [u32; 2],
    },
    ThreeD {
        position_bits: [u32; 3],
        rotation_bits: [u32; 4],
        scale_bits: [u32; 3],
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WorldNodeProjection {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub parent_id: Option<String>,
    pub order: i32,
    pub dimension: NodeDimensionProjection,
    pub transform: NodeTransformProjection,
    pub component_keys: Vec<String>,
    pub script_keys: Vec<String>,
    pub reference_count: usize,
    pub instance: Option<String>,
    pub has_overrides: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WorldProjection {
    pub id: String,
    pub name: String,
    pub format_version: u32,
    pub ambient_color_bits: [u32; 3],
    pub setting_keys: Vec<String>,
    pub nodes: Vec<WorldNodeProjection>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SelectionProjection {
    pub node_id: String,
    pub node_ids: Vec<String>,
    pub node_name: String,
    pub asset_id: String,
    pub inspector_target_id: String,
    pub inspector_target_type: String,
    pub inspector_selection_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HistoryProjection {
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_label: String,
    pub redo_label: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DirtyProjection {
    pub world: bool,
    pub asset_registry: bool,
    pub project_settings: bool,
    pub scripts: bool,
    pub project: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CallbackStateProjection {
    pub world: WorldProjection,
    pub selection: SelectionProjection,
    pub history: HistoryProjection,
    pub dirty: DirtyProjection,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UiHierarchyRowProjection {
    pub id: String,
    pub name: String,
    pub depth: i32,
    pub selected: bool,
    pub index: i32,
    pub has_children: bool,
    pub expanded: bool,
    pub active: bool,
    pub script_count: i32,
    pub issue_count: i32,
    pub issue_tooltip: String,
    pub icon_token: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UiDiagnosticProjection {
    pub level: String,
    pub summary: String,
    pub detail: String,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HierarchyCallbackObservation {
    pub callback_invocation_count: u32,
    pub source_id: String,
    pub target_id: String,
    pub drop_zone: CallbackDropZone,
    pub before: CallbackStateProjection,
    pub after: CallbackStateProjection,
    pub rows_before: Vec<UiHierarchyRowProjection>,
    pub rows_after: Vec<UiHierarchyRowProjection>,
    pub appended_diagnostics: Vec<UiDiagnosticProjection>,
    pub command: CallbackCommandProjection,
    pub drag_active_after: bool,
}
