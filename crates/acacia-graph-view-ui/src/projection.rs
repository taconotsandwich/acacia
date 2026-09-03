//! One immutable GraphView frame as a runtime UI document.
//!
//! The projection builds the document's nodes and declarations directly. There
//! is no generated markup in between: the runtime has no HTML parser, and a
//! projection that had to serialize itself only to be parsed back would be a
//! second authoring path for content the engine already holds in typed form.

mod edge;
mod node;
pub(crate) mod style;
mod telemetry;

use acacia_graph_view::{GraphView, GraphViewElementId, GraphViewState};
use acacia_ui::{DomTree, UIDocument};

use crate::projection::telemetry::{presentation, push_telemetry};

/// Author one attribute on a node this projection just added.
///
/// Authored attributes are the document's own, written while it is being built
/// and never after: a mounted instance writes its own values beside them.
pub(crate) fn author_attribute(node: &mut acacia_ui::DomNode, name: &str, value: &str) {
    node.attributes.push((name.to_owned(), value.to_owned()));
}

pub(crate) const TOP_BAR_HEIGHT: f32 = 36.0;
pub(crate) const NODE_HEADER_HEIGHT: f32 = 38.0;
pub(crate) const PORT_ROW_HEIGHT: f32 = 24.0;

/// The document one immutable GraphView frame projects to.
#[derive(Clone)]
pub struct GraphViewUiProjection {
    document: UIDocument,
}

impl GraphViewUiProjection {
    /// The projected document, ready to mount.
    pub fn document(&self) -> &UIDocument {
        &self.document
    }

    /// Take the projected document.
    pub fn into_document(self) -> UIDocument {
        self.document
    }
}

/// Project an immutable graph asset and transient view state to a runtime UI
/// document.
///
/// Asset strings become text and attribute values, never structure: an asset
/// cannot introduce an element, a class, or a declaration. The stylesheet and
/// element vocabulary are fixed in this crate.
pub fn project_graph_view(asset: &GraphView, state: &GraphViewState) -> GraphViewUiProjection {
    let mut dom = DomTree::new();
    let root = dom.root;
    dom.node_mut(root).tag = "body".to_owned();

    let graph_id = asset.graph_id();
    let surface = dom.add_node(root, "main");
    {
        let node = dom.node_mut(surface);
        node.id = Some(format!("graph-view-{graph_id}"));
        node.classes.push("acacia-graph-view".to_owned());
        author_attribute(node, "data-graph-surface", "true");
        author_attribute(node, "data-graph-id", &graph_id.to_string());
        author_attribute(node, "data-pan-x", &number_attribute(state.pan()[0]));
        author_attribute(node, "data-pan-y", &number_attribute(state.pan()[1]));
        author_attribute(node, "data-zoom", &number_attribute(state.zoom()));
    }

    let board = dom.add_node(surface, "section");
    {
        let node = dom.node_mut(board);
        node.classes.push("graph-board".to_owned());
        author_attribute(node, "data-graph-surface", "true");
    }

    for group in asset.groups() {
        let id = GraphViewElementId::Group(group.id());
        let presentation = presentation(state, id);
        let index = dom.add_node(board, "section");
        {
            let node = dom.node_mut(index);
            node.id = Some(format!("graph-group-{}", group.id()));
            node.classes.push("graph-group".to_owned());
            node.classes.extend(presentation.classes);
            author_attribute(node, "data-graph-element-kind", "group");
            author_attribute(node, "data-graph-element-id", &group.id().to_string());
            author_attribute(node, "aria-label", &format!("Group: {}", group.title()));
            node.inline_style = style::box_rect(screen_rect(group.bounds(), state));
            node.inline_style.extend(presentation.accent);
        }
        let title = dom.add_node(index, "span");
        dom.add_text(title, group.title());
        push_telemetry(&mut dom, index, state.telemetry(id));
    }

    for graph_edge in asset.edges() {
        edge::push_edge(&mut dom, board, asset, state, graph_edge);
    }

    for note in asset.notes() {
        let id = GraphViewElementId::Note(note.id());
        let presentation = presentation(state, id);
        let title = note.title().unwrap_or("Note");
        let index = dom.add_node(board, "aside");
        {
            let node = dom.node_mut(index);
            node.id = Some(format!("graph-note-{}", note.id()));
            node.classes.push("graph-note".to_owned());
            node.classes.extend(presentation.classes);
            author_attribute(node, "data-graph-element-kind", "note");
            author_attribute(node, "data-graph-element-id", &note.id().to_string());
            author_attribute(node, "aria-label", &format!("Note: {title}"));
            node.inline_style =
                style::box_rect(screen_position_size(note.position(), note.size(), state));
            node.inline_style.extend(presentation.accent);
        }
        let heading = dom.add_node(index, "strong");
        dom.add_text(heading, title);
        let body = dom.add_node(index, "p");
        dom.add_text(body, note.text());
        push_telemetry(&mut dom, index, state.telemetry(id));
    }

    for graph_node in asset.nodes() {
        node::push_node(&mut dom, board, state, graph_node);
    }

    if !asset.variables().is_empty() {
        push_variables(&mut dom, board, asset, state);
    }

    push_topbar(&mut dom, surface, asset);
    GraphViewUiProjection {
        document: UIDocument::new(dom, vec![style::stylesheet()]),
    }
}

fn push_variables(dom: &mut DomTree, board: u32, asset: &GraphView, state: &GraphViewState) {
    let panel = dom.add_node(board, "aside");
    {
        let node = dom.node_mut(panel);
        node.classes.push("graph-variables".to_owned());
        author_attribute(node, "aria-label", "Graph variables");
    }
    let heading = dom.add_node(panel, "strong");
    dom.add_text(heading, "Variables");

    for variable in asset.variables() {
        let id = GraphViewElementId::Variable(variable.id());
        let presentation = presentation(state, id);
        let preview = state
            .telemetry(id)
            .and_then(acacia_graph_view::GraphViewTelemetry::value_preview)
            .or_else(|| variable.value_preview())
            .unwrap_or(variable.data_type().label());
        let index = dom.add_node(panel, "button");
        {
            let node = dom.node_mut(index);
            node.id = Some(format!("graph-variable-{}", variable.id()));
            node.classes.push("graph-variable".to_owned());
            node.classes.extend(presentation.classes);
            author_attribute(node, "type", "button");
            author_attribute(node, "data-graph-element-kind", "variable");
            author_attribute(node, "data-graph-element-id", &variable.id().to_string());
            node.inline_style = presentation.accent;
        }
        let name = dom.add_node(index, "span");
        dom.add_text(name, variable.name());
        let value = dom.add_node(index, "small");
        dom.add_text(value, preview);
        push_telemetry(dom, index, state.telemetry(id));
    }
}

fn push_topbar(dom: &mut DomTree, surface: u32, asset: &GraphView) {
    let bar = dom.add_node(surface, "header");
    dom.node_mut(bar).classes.push("graph-topbar".to_owned());

    let title = dom.add_node(bar, "strong");
    dom.node_mut(title).classes.push("graph-title".to_owned());
    dom.add_text(title, asset.title());

    let domain = dom.add_node(bar, "span");
    dom.node_mut(domain).classes.push("graph-domain".to_owned());
    dom.add_text(
        domain,
        format!("{} · v{}", asset.domain().label(), asset.domain_version()),
    );

    let readonly = dom.add_node(bar, "span");
    dom.node_mut(readonly)
        .classes
        .push("graph-view-readonly".to_owned());
    dom.add_text(readonly, "Runtime view");
}

pub(crate) fn screen_point(point: [f32; 2], state: &GraphViewState) -> [f32; 2] {
    [
        point[0] * state.zoom() + state.pan()[0],
        point[1] * state.zoom() + state.pan()[1] + TOP_BAR_HEIGHT,
    ]
}

pub(crate) fn screen_position_size(
    position: [f32; 2],
    size: [f32; 2],
    state: &GraphViewState,
) -> [f32; 4] {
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

/// A number an attribute carries, rounded so an unchanged frame projects to an
/// unchanged document.
pub(crate) fn number_attribute(value: f32) -> String {
    format!("{:.3}", style::finite(value))
}
