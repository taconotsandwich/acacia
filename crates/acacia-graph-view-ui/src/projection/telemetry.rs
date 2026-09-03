//! Selection, hover, and live telemetry as classes, declarations, and the one
//! telemetry element every graph element carries when it is being executed.

use acacia_graph_view::{
    GraphViewDiagnosticSeverity, GraphViewElementId, GraphViewExecutionStatus, GraphViewState,
    GraphViewTelemetry,
};
use acacia_ui::DomTree;
use acacia_ui_style::{Color, CssProperty, Declaration};

use crate::projection::{author_attribute, number_attribute, style};

/// What transient view state adds to one projected element.
pub(crate) struct ElementPresentation {
    pub(crate) classes: Vec<String>,
    /// The border color telemetry paints on the element, as the four longhands
    /// the `border-color` shorthand expands to.
    pub(crate) accent: Vec<Declaration>,
    pub(crate) accent_color: Option<Color>,
}

pub(crate) fn presentation(state: &GraphViewState, id: GraphViewElementId) -> ElementPresentation {
    let mut classes = Vec::new();
    if state.selection().any(|selected| selected == id) {
        classes.push("is-selected".to_owned());
    }
    if state.hovered() == Some(id) {
        classes.push("is-hovered".to_owned());
    }
    let mut accent_color = None;
    if let Some(telemetry) = state.telemetry(id) {
        classes.push("has-telemetry".to_owned());
        classes.push(format!(
            "telemetry-{}",
            execution_status_class(telemetry.status())
        ));
        if let Some(diagnostic) = telemetry.diagnostic() {
            classes.push(format!(
                "diagnostic-{}",
                diagnostic_severity_class(diagnostic.severity())
            ));
        }
        accent_color = telemetry.accent_color().map(style::color);
    }
    let accent = accent_color.map(style::border_color).unwrap_or_default();
    ElementPresentation {
        classes,
        accent,
        accent_color,
    }
}

/// Append the element's live telemetry readout, if it has any.
pub(crate) fn push_telemetry(
    dom: &mut DomTree,
    parent: u32,
    telemetry: Option<&GraphViewTelemetry>,
) {
    let Some(telemetry) = telemetry else {
        return;
    };
    let readout = dom.add_node(parent, "output");
    {
        let node = dom.node_mut(readout);
        node.classes.push("graph-telemetry".to_owned());
        author_attribute(node, "aria-live", "polite");
    }

    let dot = dom.add_node(readout, "i");
    {
        let node = dom.node_mut(dot);
        node.classes.push("graph-status-dot".to_owned());
        if let Some(color) = telemetry.accent_color().map(style::color) {
            node.inline_style = vec![style::declaration(CssProperty::BackgroundColor(color))];
        }
    }

    let status = dom.add_node(readout, "span");
    dom.add_text(status, execution_status_label(telemetry.status()));

    if let Some(progress) = telemetry.progress() {
        let track = dom.add_node(readout, "i");
        dom.node_mut(track)
            .classes
            .push("graph-progress".to_owned());
        let fill = dom.add_node(track, "i");
        dom.node_mut(fill).inline_style = vec![style::declaration(CssProperty::Width(
            style::percent(progress * 100.0),
        ))];
    }

    if let Some(activity) = telemetry.activity() {
        let bar = dom.add_node(readout, "i");
        let node = dom.node_mut(bar);
        node.classes.push("graph-activity".to_owned());
        author_attribute(
            node,
            "aria-label",
            &format!("Activity {} percent", number_attribute(activity * 100.0)),
        );
        node.inline_style = vec![style::declaration(CssProperty::Width(style::px(
            3.0 + activity * 15.0,
        )))];
    }

    if let Some(value) = telemetry.value_preview() {
        let preview = dom.add_node(readout, "small");
        dom.node_mut(preview)
            .classes
            .push("graph-value-preview".to_owned());
        dom.add_text(preview, value);
    }

    if let Some(diagnostic) = telemetry.diagnostic() {
        let message = dom.add_node(readout, "small");
        dom.node_mut(message)
            .classes
            .push("graph-diagnostic".to_owned());
        dom.add_text(message, diagnostic.message());
    }
}

fn execution_status_class(status: GraphViewExecutionStatus) -> &'static str {
    match status {
        GraphViewExecutionStatus::Idle => "idle",
        GraphViewExecutionStatus::Queued => "queued",
        GraphViewExecutionStatus::Running => "running",
        GraphViewExecutionStatus::Paused => "paused",
        GraphViewExecutionStatus::Succeeded => "succeeded",
        GraphViewExecutionStatus::Failed => "failed",
    }
}

fn execution_status_label(status: GraphViewExecutionStatus) -> &'static str {
    match status {
        GraphViewExecutionStatus::Idle => "Idle",
        GraphViewExecutionStatus::Queued => "Queued",
        GraphViewExecutionStatus::Running => "Running",
        GraphViewExecutionStatus::Paused => "Paused",
        GraphViewExecutionStatus::Succeeded => "Succeeded",
        GraphViewExecutionStatus::Failed => "Failed",
    }
}

fn diagnostic_severity_class(severity: GraphViewDiagnosticSeverity) -> &'static str {
    match severity {
        GraphViewDiagnosticSeverity::Info => "info",
        GraphViewDiagnosticSeverity::Warning => "warning",
        GraphViewDiagnosticSeverity::Error => "error",
    }
}
