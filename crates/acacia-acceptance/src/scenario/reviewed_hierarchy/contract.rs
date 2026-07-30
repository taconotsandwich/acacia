use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum CallbackDropZone {
    Before,
    Inside,
    After,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum CallbackStatus {
    Succeeded,
    Failed,
    NoOp,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum CallbackErrorKind {
    Validation,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum CallbackRefreshHint {
    World,
    Inspector,
    Console,
    History,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CallbackCommandProjection {
    pub status: CallbackStatus,
    pub message: String,
    pub source: String,
    pub error_kind: Option<CallbackErrorKind>,
    pub refresh_hints: Vec<CallbackRefreshHint>,
    pub has_history_replay: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum NodeDimensionProjection {
    General,
    TwoD,
    ThreeD,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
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

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct WorldProjection {
    pub id: String,
    pub name: String,
    pub format_version: u32,
    pub ambient_color_bits: [u32; 3],
    pub setting_keys: Vec<String>,
    pub nodes: Vec<WorldNodeProjection>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SelectionProjection {
    pub node_id: String,
    pub node_ids: Vec<String>,
    pub node_name: String,
    pub asset_id: String,
    pub inspector_target_id: String,
    pub inspector_target_type: String,
    pub inspector_selection_count: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct HistoryProjection {
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_label: String,
    pub redo_label: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DirtyProjection {
    pub world: bool,
    pub asset_registry: bool,
    pub project_settings: bool,
    pub scripts: bool,
    pub project: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CallbackStateProjection {
    pub world: WorldProjection,
    pub selection: SelectionProjection,
    pub history: HistoryProjection,
    pub dirty: DirtyProjection,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct UiDiagnosticProjection {
    pub level: String,
    pub summary: String,
    pub detail: String,
    pub source: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct HierarchyUiOracleError {
    violations: Vec<String>,
}

impl HierarchyUiOracleError {
    #[cfg(test)]
    #[must_use]
    pub(super) fn violations(&self) -> &[String] {
        &self.violations
    }
}

impl fmt::Display for HierarchyUiOracleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.violations.join("; "))
    }
}

impl std::error::Error for HierarchyUiOracleError {}

pub(super) fn require_equal<T>(violations: &mut Vec<String>, label: &str, actual: &T, expected: &T)
where
    T: fmt::Debug + PartialEq,
{
    if actual != expected {
        violations.push(format!(
            "{label} differs: expected {expected:?}, observed {actual:?}"
        ));
    }
}

pub(super) fn qualify_callback_identity(
    violations: &mut Vec<String>,
    observation: &HierarchyCallbackObservation,
    source_id: &str,
    target_id: &str,
    drop_zone: CallbackDropZone,
) {
    require_equal(
        violations,
        "callback invocation count",
        &observation.callback_invocation_count,
        &1,
    );
    require_equal(
        violations,
        "callback source id",
        &observation.source_id,
        &source_id.to_owned(),
    );
    require_equal(
        violations,
        "callback target id",
        &observation.target_id,
        &target_id.to_owned(),
    );
    require_equal(
        violations,
        "callback drop zone",
        &observation.drop_zone,
        &drop_zone,
    );
    require_equal(
        violations,
        "visible drag state after callback",
        &observation.drag_active_after,
        &false,
    );
}

pub(super) fn finish(violations: Vec<String>) -> Result<(), HierarchyUiOracleError> {
    if violations.is_empty() {
        Ok(())
    } else {
        Err(HierarchyUiOracleError { violations })
    }
}
