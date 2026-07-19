use std::fmt::Write;

use acacia_graph_view::{
    GraphViewAsset, GraphViewDiagnosticSeverity, GraphViewEdge, GraphViewElementId,
    GraphViewEndpoint, GraphViewExecutionStatus, GraphViewNode, GraphViewPortDirection,
    GraphViewState, GraphViewTelemetry,
};
use acacia_ui::{parse_ui_document, UIDocument};

const TOP_BAR_HEIGHT: f32 = 36.0;
const NODE_HEADER_HEIGHT: f32 = 38.0;
const PORT_ROW_HEIGHT: f32 = 24.0;

/// Fixed, generated runtime markup for one immutable GraphView frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphViewUiProjection {
    markup: String,
}

impl GraphViewUiProjection {
    pub fn markup(&self) -> &str {
        &self.markup
    }

    pub fn document(&self) -> UIDocument {
        parse_ui_document(&self.markup)
    }
}

/// Project an immutable graph asset and transient view state to ordinary HTML.
///
/// All asset strings are escaped. The stylesheet and element vocabulary are
/// fixed in this crate; runtime code cannot provide templates or executable
/// content.
pub fn project_graph_view(asset: &GraphViewAsset, state: &GraphViewState) -> GraphViewUiProjection {
    let mut markup =
        String::with_capacity(12_000 + asset.nodes().len() * 1_500 + asset.edges().len() * 700);
    markup.push_str("<!doctype html><html><head><style>");
    markup.push_str(GRAPH_VIEW_CSS);
    markup.push_str("</style></head><body>");

    let graph_id = asset.graph_id();
    let _ = write!(
        markup,
        r#"<main class="acacia-graph-view" id="graph-view-{graph_id}" data-graph-surface="true" data-graph-id="{graph_id}" data-pan-x="{}" data-pan-y="{}" data-zoom="{}">"#,
        finite_number(state.pan()[0]),
        finite_number(state.pan()[1]),
        finite_number(state.zoom()),
    );
    markup.push_str(r#"<section class="graph-board" data-graph-surface="true">"#);

    for group in asset.groups() {
        let bounds = screen_rect(group.bounds(), state);
        let id = GraphViewElementId::Group(group.id());
        let presentation = presentation(state, id);
        let _ = write!(
            markup,
            r#"<section id="graph-group-{}" class="graph-group{}" data-graph-element-kind="group" data-graph-element-id="{}" aria-label="Group: {}" style="left:{}px;top:{}px;width:{}px;height:{}px;{}"><span>{}</span>{}</section>"#,
            group.id(),
            presentation.classes,
            group.id(),
            escape_attr(group.title()),
            finite_number(bounds[0]),
            finite_number(bounds[1]),
            finite_number(bounds[2]),
            finite_number(bounds[3]),
            presentation.accent_style,
            escape_text(group.title()),
            telemetry_markup(state.telemetry(id)),
        );
    }

    for edge in asset.edges() {
        push_edge(&mut markup, asset, state, edge);
    }

    for note in asset.notes() {
        let rect = screen_position_size(note.position(), note.size(), state);
        let id = GraphViewElementId::Note(note.id());
        let presentation = presentation(state, id);
        let title = note.title().unwrap_or("Note");
        let _ = write!(
            markup,
            r#"<aside id="graph-note-{}" class="graph-note{}" data-graph-element-kind="note" data-graph-element-id="{}" aria-label="Note: {}" style="left:{}px;top:{}px;width:{}px;height:{}px;{}"><strong>{}</strong><p>{}</p>{}</aside>"#,
            note.id(),
            presentation.classes,
            note.id(),
            escape_attr(title),
            finite_number(rect[0]),
            finite_number(rect[1]),
            finite_number(rect[2]),
            finite_number(rect[3]),
            presentation.accent_style,
            escape_text(title),
            escape_text(note.text()),
            telemetry_markup(state.telemetry(id)),
        );
    }

    for node in asset.nodes() {
        push_node(&mut markup, state, node);
    }

    if !asset.variables().is_empty() {
        markup.push_str(
            r#"<aside class="graph-variables" aria-label="Graph variables"><strong>Variables</strong>"#,
        );
        for variable in asset.variables() {
            let id = GraphViewElementId::Variable(variable.id());
            let presentation = presentation(state, id);
            let preview = state
                .telemetry(id)
                .and_then(GraphViewTelemetry::value_preview)
                .or_else(|| variable.value_preview());
            let _ = write!(
                markup,
                r#"<button type="button" id="graph-variable-{}" class="graph-variable{}" data-graph-element-kind="variable" data-graph-element-id="{}" style="{}"><span>{}</span><small>{}</small>{}</button>"#,
                variable.id(),
                presentation.classes,
                variable.id(),
                presentation.accent_style,
                escape_text(variable.name()),
                escape_text(preview.unwrap_or(variable.data_type().label())),
                telemetry_markup(state.telemetry(id)),
            );
        }
        markup.push_str("</aside>");
    }

    markup.push_str("</section>");
    let _ = write!(
        markup,
        r#"<header class="graph-topbar"><strong class="graph-title">{}</strong><span class="graph-domain">{} · v{}</span><span class="graph-view-readonly">Runtime view</span></header>"#,
        escape_text(asset.title()),
        escape_text(asset.domain().label()),
        asset.domain_version(),
    );
    markup.push_str("</main></body></html>");
    GraphViewUiProjection { markup }
}

fn push_node(markup: &mut String, state: &GraphViewState, node: &GraphViewNode) {
    let rect = screen_position_size(node.position(), node.size(), state);
    let id = GraphViewElementId::Node(node.id());
    let node_presentation = presentation(state, id);
    let _ = write!(
        markup,
        r#"<article id="graph-node-{}" class="graph-node{}" data-graph-element-kind="node" data-graph-element-id="{}" data-node-kind="{}" aria-label="Node: {}" style="left:{}px;top:{}px;width:{}px;height:{}px;{}">"#,
        node.id(),
        node_presentation.classes,
        node.id(),
        escape_attr(node.descriptor().key()),
        escape_attr(node.descriptor().label()),
        finite_number(rect[0]),
        finite_number(rect[1]),
        finite_number(rect[2]),
        finite_number(rect[3]),
        node_presentation.accent_style,
    );
    let _ = write!(
        markup,
        r#"<header class="graph-node-header" style="height:{}px"><strong>{}</strong><small>{}</small></header>"#,
        finite_number(NODE_HEADER_HEIGHT * state.zoom()),
        escape_text(node.descriptor().label()),
        escape_text(node.category()),
    );
    if let Some(summary) = node.summary() {
        let _ = write!(
            markup,
            r#"<p class="graph-node-summary">{}</p>"#,
            escape_text(summary)
        );
    }

    let zoom = state.zoom();
    for (index, port) in node.ports().iter().enumerate() {
        let port_id = GraphViewElementId::Port(port.id());
        let port_presentation = presentation(state, port_id);
        let direction = match port.direction() {
            GraphViewPortDirection::Input => "input",
            GraphViewPortDirection::Output => "output",
        };
        let top = (NODE_HEADER_HEIGHT + index as f32 * PORT_ROW_HEIGHT) * zoom;
        let height = PORT_ROW_HEIGHT * zoom;
        let preview = state
            .telemetry(port_id)
            .and_then(GraphViewTelemetry::value_preview)
            .or_else(|| port.value_preview());
        let _ = write!(
            markup,
            r#"<button type="button" id="graph-port-{}" class="graph-port graph-port-{}{}" data-graph-element-kind="port" data-graph-element-id="{}" data-port-direction="{}" aria-label="{} port: {}" style="top:{}px;height:{}px;{}"><i class="graph-port-dot"></i><span>{}</span>{}</button>"#,
            port.id(),
            direction,
            port_presentation.classes,
            port.id(),
            direction,
            direction,
            escape_attr(port.descriptor().label()),
            finite_number(top),
            finite_number(height),
            port_presentation.accent_style,
            escape_text(port.descriptor().label()),
            preview
                .map(|value| format!(r#"<small>{}</small>"#, escape_text(value)))
                .unwrap_or_default(),
        );
    }
    markup.push_str(&telemetry_markup(state.telemetry(id)));
    markup.push_str("</article>");
}

fn push_edge(
    markup: &mut String,
    asset: &GraphViewAsset,
    state: &GraphViewState,
    edge: &GraphViewEdge,
) {
    let Some(from) = endpoint_anchor(asset, edge.from(), true, state) else {
        return;
    };
    let Some(to) = endpoint_anchor(asset, edge.to(), false, state) else {
        return;
    };
    let id = GraphViewElementId::Edge(edge.id());
    let presentation = presentation(state, id);
    let middle_x = (from[0] + to[0]) * 0.5;
    let _ = write!(
        markup,
        r#"<div id="graph-edge-{}" class="graph-edge{}" data-graph-element-kind="edge" data-graph-element-id="{}" aria-label="Edge: {}" style="{}">"#,
        edge.id(),
        presentation.classes,
        edge.id(),
        escape_attr(edge.descriptor().label()),
        presentation.accent_style,
    );
    push_horizontal_segment(
        markup,
        from[0],
        middle_x,
        from[1],
        presentation.accent_color.as_deref(),
    );
    push_vertical_segment(
        markup,
        middle_x,
        from[1],
        to[1],
        presentation.accent_color.as_deref(),
    );
    push_horizontal_segment(
        markup,
        middle_x,
        to[0],
        to[1],
        presentation.accent_color.as_deref(),
    );
    markup.push_str(&telemetry_markup(state.telemetry(id)));
    markup.push_str("</div>");
}

fn push_horizontal_segment(
    markup: &mut String,
    from_x: f32,
    to_x: f32,
    y: f32,
    accent_color: Option<&str>,
) {
    let left = from_x.min(to_x);
    let width = (to_x - from_x).abs().max(2.0);
    let _ = write!(
        markup,
        r#"<i class="graph-wire-segment horizontal" style="left:{}px;top:{}px;width:{}px;{}"></i>"#,
        finite_number(left),
        finite_number(y),
        finite_number(width),
        accent_color
            .map(|color| format!("background-color:{color};"))
            .unwrap_or_default(),
    );
}

fn push_vertical_segment(
    markup: &mut String,
    x: f32,
    from_y: f32,
    to_y: f32,
    accent_color: Option<&str>,
) {
    let top = from_y.min(to_y);
    let height = (to_y - from_y).abs().max(2.0);
    let _ = write!(
        markup,
        r#"<i class="graph-wire-segment vertical" style="left:{}px;top:{}px;height:{}px;{}"></i>"#,
        finite_number(x),
        finite_number(top),
        finite_number(height),
        accent_color
            .map(|color| format!("background-color:{color};"))
            .unwrap_or_default(),
    );
}

fn endpoint_anchor(
    asset: &GraphViewAsset,
    endpoint: GraphViewEndpoint,
    is_from: bool,
    state: &GraphViewState,
) -> Option<[f32; 2]> {
    let node = asset.node(endpoint.node())?;
    let direction = endpoint
        .port()
        .and_then(|port_id| node.port(port_id))
        .map(|port| port.direction());
    let on_right = direction
        .map(|direction| direction == GraphViewPortDirection::Output)
        .unwrap_or(is_from);
    let row = endpoint
        .port()
        .and_then(|port_id| node.ports().iter().position(|port| port.id() == port_id));
    let x = node.position()[0] + if on_right { node.size()[0] } else { 0.0 };
    let y = node.position()[1]
        + row
            .map(|row| NODE_HEADER_HEIGHT + (row as f32 + 0.5) * PORT_ROW_HEIGHT)
            .unwrap_or(node.size()[1] * 0.5);
    Some(screen_point([x, y], state))
}

fn screen_point(point: [f32; 2], state: &GraphViewState) -> [f32; 2] {
    [
        point[0] * state.zoom() + state.pan()[0],
        point[1] * state.zoom() + state.pan()[1] + TOP_BAR_HEIGHT,
    ]
}

fn screen_position_size(position: [f32; 2], size: [f32; 2], state: &GraphViewState) -> [f32; 4] {
    let point = screen_point(position, state);
    [
        point[0],
        point[1],
        size[0] * state.zoom(),
        size[1] * state.zoom(),
    ]
}

fn screen_rect(rect: [f32; 4], state: &GraphViewState) -> [f32; 4] {
    screen_position_size([rect[0], rect[1]], [rect[2], rect[3]], state)
}

struct ElementPresentation {
    classes: String,
    accent_style: String,
    accent_color: Option<String>,
}

fn presentation(state: &GraphViewState, id: GraphViewElementId) -> ElementPresentation {
    let mut classes = String::new();
    if state.selection().any(|selected| selected == id) {
        classes.push_str(" is-selected");
    }
    if state.hovered() == Some(id) {
        classes.push_str(" is-hovered");
    }
    let mut accent_color = None;
    if let Some(telemetry) = state.telemetry(id) {
        classes.push_str(" has-telemetry telemetry-");
        classes.push_str(execution_status_class(telemetry.status()));
        if let Some(diagnostic) = telemetry.diagnostic() {
            classes.push_str(" diagnostic-");
            classes.push_str(diagnostic_severity_class(diagnostic.severity()));
        }
        if let Some(color) = telemetry.accent_color() {
            accent_color = Some(css_color(color));
        }
    }
    let accent_style = accent_color
        .as_ref()
        .map(|color| format!("border-color:{color};"))
        .unwrap_or_default();
    ElementPresentation {
        classes,
        accent_style,
        accent_color,
    }
}

fn telemetry_markup(telemetry: Option<&GraphViewTelemetry>) -> String {
    let Some(telemetry) = telemetry else {
        return String::new();
    };
    let mut markup = String::from(r#"<output class="graph-telemetry" aria-live="polite">"#);
    let telemetry_accent = telemetry.accent_color().map(css_color);
    let _ = write!(
        markup,
        r#"<i class="graph-status-dot" style="{}"></i><span>{}</span>"#,
        telemetry_accent
            .as_ref()
            .map(|color| format!("background-color:{color};"))
            .unwrap_or_default(),
        execution_status_label(telemetry.status())
    );
    if let Some(progress) = telemetry.progress() {
        let _ = write!(
            markup,
            r#"<i class="graph-progress"><i style="width:{}%"></i></i>"#,
            finite_number(progress * 100.0)
        );
    }
    if let Some(activity) = telemetry.activity() {
        let _ = write!(
            markup,
            r#"<i class="graph-activity" aria-label="Activity {} percent" style="width:{}px"></i>"#,
            finite_number(activity * 100.0),
            finite_number(3.0 + activity * 15.0),
        );
    }
    if let Some(value) = telemetry.value_preview() {
        let _ = write!(
            markup,
            r#"<small class="graph-value-preview">{}</small>"#,
            escape_text(value)
        );
    }
    if let Some(diagnostic) = telemetry.diagnostic() {
        let _ = write!(
            markup,
            r#"<small class="graph-diagnostic">{}</small>"#,
            escape_text(diagnostic.message())
        );
    }
    markup.push_str("</output>");
    markup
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

fn css_color(color: [f32; 4]) -> String {
    format!(
        "rgba({},{},{},{})",
        finite_number(color[0].clamp(0.0, 1.0) * 255.0),
        finite_number(color[1].clamp(0.0, 1.0) * 255.0),
        finite_number(color[2].clamp(0.0, 1.0) * 255.0),
        finite_number(color[3].clamp(0.0, 1.0)),
    )
}

fn finite_number(value: f32) -> String {
    let value = if value == -0.0 { 0.0 } else { value };
    format!("{value:.3}")
}

fn escape_text(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn escape_attr(value: &str) -> String {
    escape_text(value)
}

const GRAPH_VIEW_CSS: &str = r#"
html, body { width: 100%; height: 100%; margin: 0; overflow: hidden; }
body { background-color: #050505; color: #eeeeee; font-family: "JetBrains Mono"; }
.acacia-graph-view { position: relative; width: 100%; height: 100%; overflow: hidden; background-color: #050505; color: #eeeeee; }
.graph-topbar { position: absolute; left: 0; top: 0; width: 100%; height: 36px; padding-left: 12px; padding-right: 12px; display: flex; align-items: center; gap: 10px; background-color: #080808; border-bottom-width: 1px; border-bottom-color: #343434; }
.graph-title { font-size: 11px; font-weight: 600; color: #eeeeee; }
.graph-domain { font-size: 10px; color: #9a9a9a; }
.graph-view-readonly { margin-left: auto; margin-right: 22px; padding: 3px 7px; border-width: 1px; border-color: #343434; border-radius: 2px; color: #9a9a9a; font-size: 9px; }
.graph-board { position: absolute; left: 0; top: 0; width: 100%; height: 100%; overflow: hidden; background-color: #050505; }
.graph-group { position: absolute; padding: 8px; border-width: 1px; border-color: #343434; border-radius: 2px; background-color: #080808; color: #9a9a9a; font-size: 10px; }
.graph-edge { position: absolute; left: 0; top: 0; width: 100%; height: 100%; pointer-events: none; }
.graph-wire-segment { position: absolute; display: block; pointer-events: auto; border-radius: 2px; background-color: #777777; }
.graph-wire-segment.horizontal { height: 2px; }
.graph-wire-segment.vertical { width: 2px; }
.graph-note { position: absolute; padding: 8px; overflow: hidden; border-width: 1px; border-color: #505050; border-radius: 2px; background-color: #111111; color: #eeeeee; }
.graph-note strong { display: block; margin-bottom: 5px; font-size: 11px; }
.graph-note p { margin: 0; font-size: 10px; color: #9a9a9a; }
.graph-node { position: absolute; overflow: hidden; border-width: 1px; border-color: #343434; border-radius: 2px; background-color: #0a0a0a; }
.graph-node-header { height: 38px; padding-left: 9px; padding-right: 9px; display: flex; flex-direction: column; background-color: #111111; border-bottom-width: 1px; border-bottom-color: #343434; }
.graph-node-header strong { color: #eeeeee; font-size: 11px; line-height: 1.2; }
.graph-node-header small { color: #9a9a9a; font-size: 9px; line-height: 1.2; }
.graph-node-summary { position: absolute; left: 10px; right: 10px; bottom: 7px; margin: 0; overflow: hidden; color: #9a9a9a; font-size: 9px; }
.graph-port { position: absolute; left: 0; width: 100%; padding-left: 8px; padding-right: 8px; display: flex; align-items: center; gap: 6px; border-width: 0; background-color: transparent; color: #b8b8b8; font-size: 10px; }
.graph-port-output { flex-direction: row-reverse; text-align: right; }
.graph-port small { margin-left: auto; color: #777777; font-size: 8px; }
.graph-port-output small { margin-left: 0; margin-right: auto; }
.graph-port-dot { width: 8px; height: 8px; border-width: 1px; border-color: #9a9a9a; border-radius: 2px; background-color: #0c0c0c; }
.graph-variables { position: absolute; right: 10px; top: 46px; width: 178px; padding: 8px; border-width: 1px; border-color: #343434; border-radius: 2px; background-color: #0a0a0a; }
.graph-variables > strong { display: block; margin-bottom: 6px; color: #9a9a9a; font-size: 10px; }
.graph-variable { width: 100%; padding: 5px 6px; display: flex; justify-content: space-between; border-width: 0; border-radius: 2px; background-color: transparent; color: #eeeeee; font-size: 10px; text-align: left; }
.graph-variable small { color: #9a9a9a; }
.is-hovered { border-color: #505050; }
.is-selected { border-color: #eeeeee; }
.graph-edge.is-hovered .graph-wire-segment { background-color: #b8b8b8; }
.graph-edge.is-selected .graph-wire-segment { background-color: #eeeeee; height: 3px; }
.graph-edge.is-selected .graph-wire-segment.vertical { width: 3px; }
.graph-port.is-hovered .graph-port-dot { border-color: #b8b8b8; }
.graph-port.is-selected .graph-port-dot { border-color: #eeeeee; background-color: #181818; }
.telemetry-running { border-color: #b8b8b8; }
.telemetry-succeeded { border-color: #7f9a83; }
.telemetry-failed, .diagnostic-error { border-color: #b86d72; }
.diagnostic-warning { border-color: #aa956a; }
.graph-telemetry { position: absolute; left: 7px; right: 7px; bottom: 5px; min-height: 14px; display: flex; align-items: center; gap: 5px; color: #9a9a9a; font-size: 8px; pointer-events: none; }
.graph-status-dot { width: 6px; height: 6px; border-radius: 2px; background-color: #9a9a9a; }
.telemetry-succeeded .graph-status-dot { background-color: #7f9a83; }
.telemetry-failed .graph-status-dot, .diagnostic-error .graph-status-dot { background-color: #b86d72; }
.diagnostic-warning .graph-status-dot { background-color: #aa956a; }
.graph-progress { width: 34px; height: 3px; overflow: hidden; border-radius: 2px; background-color: #181818; }
.graph-progress > i { display: block; height: 100%; background-color: #b8b8b8; }
.graph-activity { height: 3px; border-radius: 2px; background-color: #777777; }
.graph-value-preview { overflow: hidden; color: #b8b8b8; }
.graph-diagnostic { overflow: hidden; color: #b8b8b8; }
"#;
