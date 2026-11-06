use super::{ProjectedRecord, style};
use acacia_graph_view::{
    GraphViewDiagnosticSeverity, GraphViewElementId, GraphViewExecutionStatus, GraphViewState,
};

pub(crate) const CLASSES: &[&str] = &[
    "is-selected",
    "is-hovered",
    "has-telemetry",
    "telemetry-idle",
    "telemetry-queued",
    "telemetry-running",
    "telemetry-paused",
    "telemetry-succeeded",
    "telemetry-failed",
    "diagnostic-info",
    "diagnostic-warning",
    "diagnostic-error",
];

pub(crate) fn apply(record: &mut ProjectedRecord, state: &GraphViewState, id: GraphViewElementId) {
    let mut classes = Vec::new();
    if state.selection().any(|selected| selected == id) {
        classes.push("is-selected".to_owned());
    }
    if state.hovered() == Some(id) {
        classes.push("is-hovered".to_owned());
    }
    let telemetry = state.telemetry(id);
    let color = telemetry.and_then(|value| value.accent_color());
    if let Some(value) = telemetry {
        classes.push("has-telemetry".to_owned());
        classes.push(format!(
            "telemetry-{}",
            status(value.status()).to_lowercase()
        ));
        if let Some(diagnostic) = value.diagnostic() {
            classes.push(format!(
                "diagnostic-{}",
                match diagnostic.severity() {
                    GraphViewDiagnosticSeverity::Info => "info",
                    GraphViewDiagnosticSeverity::Warning => "warning",
                    GraphViewDiagnosticSeverity::Error => "error",
                }
            ));
        }
    }
    record.classes = classes;
    record.boolean(
        "telemetry_visible",
        telemetry.is_some() && !matches!(id, GraphViewElementId::Port(_)),
    );
    record.text(
        "status",
        telemetry
            .map(|value| status(value.status()))
            .unwrap_or_default(),
    );
    record.boolean(
        "progress_visible",
        telemetry.and_then(|value| value.progress()).is_some(),
    );
    record.boolean(
        "activity_visible",
        telemetry.and_then(|value| value.activity()).is_some(),
    );
    record.boolean(
        "value_visible",
        telemetry.and_then(|value| value.value_preview()).is_some(),
    );
    record.boolean(
        "diagnostic_visible",
        telemetry.and_then(|value| value.diagnostic()).is_some(),
    );
    record.text(
        "telemetry_value",
        telemetry
            .and_then(|value| value.value_preview())
            .unwrap_or_default(),
    );
    record.text(
        "diagnostic",
        telemetry
            .and_then(|value| value.diagnostic())
            .map(|value| value.message())
            .unwrap_or_default(),
    );
    record.styles.extend(style::border("item", color));
    record
        .styles
        .push(style::color("status-dot", "background-color", color));
    record.styles.push(style::percent(
        "progress-fill",
        "width",
        telemetry
            .and_then(|value| value.progress())
            .unwrap_or_default()
            * 100.0,
    ));
    record.styles.push(style::length(
        "activity",
        "width",
        3.0 + telemetry
            .and_then(|value| value.activity())
            .unwrap_or_default()
            * 15.0,
    ));
}

fn status(value: GraphViewExecutionStatus) -> &'static str {
    match value {
        GraphViewExecutionStatus::Idle => "Idle",
        GraphViewExecutionStatus::Queued => "Queued",
        GraphViewExecutionStatus::Running => "Running",
        GraphViewExecutionStatus::Paused => "Paused",
        GraphViewExecutionStatus::Succeeded => "Succeeded",
        GraphViewExecutionStatus::Failed => "Failed",
    }
}
