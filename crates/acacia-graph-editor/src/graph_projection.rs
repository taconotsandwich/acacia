//! Editor-only projection of an authored Graph model into the flat row models the
//! editor's graph surface renders: node/port/wire/group/note geometry, the
//! hit rects behind them, and the per-node property rows.
//!
//! The projection is pure with respect to the Graph source: stable ids and
//! surface-space coordinates are derived from the `GraphDocument` on every call
//! and never written back. There is deliberately no runtime `<graph-node>` widget
//! or source-mutation surface.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use acacia_core::{PortDirection, Rect};
#[cfg(test)]
use acacia_graph::GraphValue;
use acacia_graph::{
    DescriptorKey, EdgeId, GraphDocument, GraphEdgeLiveState, GraphElementId, GraphLiveState, GraphNode,
    GraphNodeLiveState, GraphNodePreviewAnswer, GraphNodePreviewPayload, GraphSchema, GroupId, NodeId, NoteId, PortId,
};
use uuid::Uuid;

mod bounds;
mod document;
mod interaction;
mod properties;
mod wires;

pub use bounds::{MinimapTransform, graph_bounds, minimap_fit_region, minimap_transform};
pub use document::{
    GraphPlanePoint, GraphPointPlane, GraphVariableTypeProjection, VARIABLE_NAME, graph_point_plane,
    graph_variable_types,
};
pub use interaction::{
    GRAPH_ALIGN_THRESHOLD, GRAPH_SNAP_GRID, GraphCreateCandidate, GraphGuide, GraphHit, GraphSnap, graph_drag_snap,
    graph_elements_in_rect, graph_hit_at, rank_graph_create_options,
};
#[cfg(test)]
use interaction::{cubic_point, graph_wire_at};
pub(crate) use interaction::{graph_edge_panel_at, graph_node_at};
pub use properties::list_element;
#[cfg(test)]
use properties::{classify_property_row, component_values, property_panel_top};
use properties::{node_property_rows, property_row_count};
use wires::WireViews;
pub use wires::graph_wire_segment;

const NODE_WIDTH: f32 = 216.0;
const NODE_HEADER_HEIGHT: f32 = 28.0;
const PORT_ROW_HEIGHT: f32 = 22.0;
const PROPERTY_ROW_HEIGHT: f32 = 30.0;
const GRAPH_MARGIN: f32 = 240.0;
const MIN_SURFACE_WIDTH: f32 = 1024.0;
const MIN_SURFACE_HEIGHT: f32 = 720.0;
const MAX_SURFACE_EXTENT: f32 = 4096.0;

/// Geometry and labels the editor's graph surface paints one node from, and
/// the hit target behind it. These rows never become an alternate authoring
/// model: their stable ids and coordinates are derived from the `GraphDocument`
/// on every projection.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphNodeProjection {
    pub id: NodeId,
    pub title: String,
    pub kind: String,
    pub rect: Rect,
    pub selected: bool,
    /// Half-open range `[port_start, port_start + port_count)` of this node's rows
    /// in the flat `ports` vector. The projection fills `ports` grouped per node in
    /// ascending-id order, so each node owns a contiguous slice; the graph surface
    /// lists exactly this node's ports right after the node by indexing that
    /// slice, so a topmost node cleanly occludes an earlier one.
    pub port_start: usize,
    pub port_count: usize,
    /// Half-open range of this node's rows in the flat `properties` vector, filled
    /// contiguously per node exactly like `port_start`/`port_count`.
    pub prop_start: usize,
    pub prop_count: usize,
    pub live: Option<GraphNodeLiveState>,
    pub preview_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphPortProjection {
    pub id: PortId,
    pub node: NodeId,
    pub label: String,
    pub direction: PortDirection,
    pub rect: Rect,
    pub anchor: [f32; 2],
    pub selected: bool,
    /// Muted per-data-type color (the only chroma on the surface). Derived from
    /// `data_type.key`; see `port_tint`.
    pub tint: [u8; 3],
    /// True when this port is an endpoint of at least one edge. Sourced from an
    /// order-independent set so the projected rows stay stable.
    pub connected: bool,
    pub type_key: String,
    pub type_label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphWireProjection {
    pub id: EdgeId,
    pub path: String,
    pub(crate) start: [f32; 2],
    pub(crate) control_a: [f32; 2],
    pub(crate) control_b: [f32; 2],
    pub(crate) end: [f32; 2],
    pub selected: bool,
    /// Inherited from the source (output) port so a wire reads as the data type
    /// it carries.
    pub tint: [u8; 3],
    pub live: Option<GraphEdgeLiveState>,
}

/// The card a selected edge's property fields stand on, beside its wire.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphEdgePanelProjection {
    pub id: EdgeId,
    pub title: String,
    pub kind: String,
    pub rect: Rect,
    /// Half-open range of this card's rows in the flat `properties` vector.
    pub prop_start: usize,
    pub prop_count: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphGroupProjection {
    pub id: GroupId,
    pub title: String,
    pub rect: Rect,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphNoteProjection {
    pub id: NoteId,
    pub title: String,
    pub text: String,
    pub rect: Rect,
    pub selected: bool,
}

/// Flat data model for one property row of a node or edge. Rows do not nest, so --
/// exactly like `GraphPortProjection` -- every row carries its own absolute
/// surface-space geometry instead of hanging off its owner. `classify_property_row`
/// derives the control kind and value text so the native field controls render and
/// the by-text setters parse the value strings back.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphPropertyProjection {
    /// The node, edge, variable or graph the row's value belongs to.
    pub owner: Uuid,
    /// Descriptor key of the property and the commit callback's target.
    pub property: String,
    pub label: String,
    /// Absolute surface-space geometry of the row. The row height is the constant
    /// `PROPERTY_ROW_HEIGHT`, so it is not carried per row.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    /// "text" | "slider" | "bool" | "enum" | "vector" | "color" | "asset" | "list",
    /// or "header" for the row above a map element's fields.
    pub control_kind: &'static str,
    /// Whole-value text for text/slider; the current enum label for enum; the
    /// asset id for asset, empty when unset; the element count for list; empty
    /// for bool/vector/color (whose state rides `checked`/the channel texts).
    pub value: String,
    /// The asset kind an "asset" row offers, empty for any.
    pub asset_kind: String,
    /// The element's index on a list element's row, -1 on any other row.
    pub list_index: i32,
    /// The row offers to delete what it names.
    pub removable: bool,
    pub checked: bool,
    /// 0 for scalars; 2/3/4 for a vector; 4 for a color's channels.
    pub component_count: i32,
    pub value_x: String,
    pub value_y: String,
    pub value_z: String,
    pub value_w: String,
    /// Swatch fill as straight `[r, g, b, a]` bytes, transparent (`[0,0,0,0]`)
    /// unless the row is a color. Clamped and rounded by `swatch_rgba`.
    pub swatch: [u8; 4],
    pub is_color: bool,
}

impl GraphPropertyProjection {
    /// The id the by-text setters and an item's key name the row's owner by.
    pub fn owner_id(&self) -> String {
        self.owner.to_string()
    }
}

#[derive(Debug, Clone)]
pub struct GraphProjection {
    pub surface_size: [u32; 2],
    pub origin: [f32; 2],
    pub element_rects: BTreeMap<GraphElementId, Rect>,
    #[cfg(test)]
    pub(crate) port_anchors: BTreeMap<PortId, [f32; 2]>,
    pub nodes: Vec<GraphNodeProjection>,
    pub ports: Vec<GraphPortProjection>,
    pub wires: Vec<GraphWireProjection>,
    pub groups: Vec<GraphGroupProjection>,
    pub notes: Vec<GraphNoteProjection>,
    /// Flat property rows across every node, ordered ascending by node id then by
    /// property index (nodes are id-sorted and each node's map iterates in key
    /// order), matching the ordering the other row vectors use. The rows of
    /// `edge_panels` follow them, then the rows `settings` and `variables` name.
    pub properties: Vec<GraphPropertyProjection>,
    pub edge_panels: Vec<GraphEdgePanelProjection>,
    /// The rows of what the graph declares for itself, set for an open document.
    pub settings: Range<usize>,
    /// The rows of the graph's variables, in their authored order.
    pub variables: Range<usize>,
}

impl GraphProjection {
    /// Overlay live runtime state onto projected nodes and wires without
    /// modifying document geometry or ids.
    pub fn apply_live_state(&mut self, live: &GraphLiveState) {
        if !live.active {
            for node in &mut self.nodes {
                node.live = None;
            }
            for wire in &mut self.wires {
                wire.live = None;
            }
            return;
        }
        for node in &mut self.nodes {
            node.live = live.nodes.get(&node.id).cloned();
        }
        for wire in &mut self.wires {
            wire.live = live.edges.get(&wire.id).cloned();
        }
    }

    /// Overlay inline node-preview failures onto projected nodes without
    /// modifying document geometry or ids.
    pub fn apply_node_previews(&mut self, answers: &[GraphNodePreviewAnswer]) {
        for node in &mut self.nodes {
            node.preview_error = None;
        }
        for answer in answers {
            if let GraphNodePreviewPayload::Failed { message } = &answer.payload
                && let Some(node) = self.nodes.iter_mut().find(|node| node.id == answer.node)
            {
                node.preview_error = Some(message.clone());
            }
        }
    }
}

/// Projects a Graph, showing the property fields its domain's schema declares
/// when it has one.
#[derive(Default)]
pub struct GraphProjector<'a> {
    schema: Option<&'a GraphSchema>,
}

impl<'a> GraphProjector<'a> {
    pub fn new(schema: Option<&'a GraphSchema>) -> Self {
        Self { schema }
    }

    pub fn project(&self, graph: &GraphDocument, selected: &HashSet<GraphElementId>) -> GraphProjection {
        let bounds = graph_bounds(graph, self.schema);
        let origin = [GRAPH_MARGIN - bounds.x, GRAPH_MARGIN - bounds.y];
        self.project_at_origin(graph, selected, origin)
    }

    pub fn project_at_origin(
        &self,
        graph: &GraphDocument,
        selected: &HashSet<GraphElementId>,
        origin: [f32; 2],
    ) -> GraphProjection {
        let bounds = graph_bounds(graph, self.schema);
        let surface_width = (bounds.width + GRAPH_MARGIN * 2.0)
            .clamp(MIN_SURFACE_WIDTH, MAX_SURFACE_EXTENT)
            .ceil() as u32;
        let surface_height = (bounds.height + GRAPH_MARGIN * 2.0)
            .clamp(MIN_SURFACE_HEIGHT, MAX_SURFACE_EXTENT)
            .ceil() as u32;

        // Edge-order independent: a port is connected if it terminates any edge.
        // Built once before the node loop so every port row observes the same
        // stable connectivity.
        let mut connected_ports = HashSet::new();
        for edge in &graph.edges {
            if let Some(port) = edge.from.port {
                connected_ports.insert(port);
            }
            if let Some(port) = edge.to.port {
                connected_ports.insert(port);
            }
        }

        let mut nodes = graph.nodes.iter().collect::<Vec<_>>();
        nodes.sort_by_key(|node| node.id);
        let mut element_rects = BTreeMap::new();
        let mut port_anchors = BTreeMap::new();
        let mut node_views = Vec::with_capacity(nodes.len());
        let mut port_views = Vec::new();
        let mut property_views = Vec::new();

        for node in nodes {
            let layout = node_layout(node, origin, self.schema);
            let node_selected = selected.contains(&GraphElementId::Node(node.id));
            element_rects.insert(GraphElementId::Node(node.id), layout);
            // Record where this node's rows begin, then collect them, so the node
            // view carries the contiguous slice range the graph surface indexes.
            let port_start = port_views.len();
            collect_port_geometry(
                node,
                layout,
                selected,
                &connected_ports,
                &mut element_rects,
                &mut port_anchors,
                &mut port_views,
            );
            let port_count = port_views.len() - port_start;
            let prop_start = property_views.len();
            property_views.extend(node_property_rows(node, layout, self.schema, &graph.variables));
            let prop_count = property_views.len() - prop_start;
            node_views.push(GraphNodeProjection {
                id: node.id,
                title: node_title(graph, node),
                kind: node.kind.key.to_string(),
                rect: layout,
                selected: node_selected,
                port_start,
                port_count,
                prop_start,
                prop_count,
                live: None,
                preview_error: None,
            });
        }

        let mut group_views = Vec::with_capacity(graph.groups.len());
        let mut groups = graph.groups.iter().collect::<Vec<_>>();
        groups.sort_by_key(|group| group.id);
        for group in groups {
            let x = group.bounds[0] + origin[0];
            let y = group.bounds[1] + origin[1];
            let width = group.bounds[2];
            let height = group.bounds[3];
            let rect = Rect { x, y, width, height };
            let group_selected = selected.contains(&GraphElementId::Group(group.id));
            element_rects.insert(GraphElementId::Group(group.id), rect);
            group_views.push(GraphGroupProjection {
                id: group.id,
                title: group.title.clone(),
                rect,
                selected: group_selected,
            });
        }
        let mut note_views = Vec::with_capacity(graph.notes.len());
        let mut notes = graph.notes.iter().collect::<Vec<_>>();
        notes.sort_by_key(|note| note.id);
        for note in notes {
            let x = note.position[0] + origin[0];
            let y = note.position[1] + origin[1];
            let rect = Rect {
                x,
                y,
                width: note.size[0],
                height: note.size[1],
            };
            let note_selected = selected.contains(&GraphElementId::Note(note.id));
            element_rects.insert(GraphElementId::Note(note.id), rect);
            note_views.push(GraphNoteProjection {
                id: note.id,
                title: note.title.clone().unwrap_or_else(|| "Note".to_string()),
                text: note.text.clone(),
                rect,
                selected: note_selected,
            });
        }

        // A wire wears its source (output) port's tint, keyed by stable port id.
        let port_tints = port_views
            .iter()
            .map(|port| (port.id, port.tint))
            .collect::<HashMap<PortId, [u8; 3]>>();
        let mut edges = graph.edges.iter().collect::<Vec<_>>();
        edges.sort_by_key(|edge| edge.id);
        let (wire_views, edge_panels) = WireViews {
            edges,
            selected,
            port_anchors: &port_anchors,
            port_tints: &port_tints,
            schema: self.schema,
            variables: &graph.variables,
        }
        .project(&mut element_rects, &mut property_views);

        GraphProjection {
            surface_size: [surface_width, surface_height],
            origin,
            element_rects,
            #[cfg(test)]
            port_anchors,
            nodes: node_views,
            ports: port_views,
            wires: wire_views,
            groups: group_views,
            notes: note_views,
            properties: property_views,
            edge_panels,
            settings: 0..0,
            variables: 0..0,
        }
    }
}

/// A node reads by its kind and, when it stands among ordered children, its rank.
fn node_title(graph: &GraphDocument, node: &GraphNode) -> String {
    let label = descriptor_label(&node.kind.key);
    let rank = node
        .order
        .and_then(|_| graph.children(node.parent).iter().position(|child| child.id == node.id));
    match rank {
        Some(rank) => format!("{}. {label}", rank + 1),
        None => label.to_string(),
    }
}

fn node_layout(node: &GraphNode, origin: [f32; 2], schema: Option<&GraphSchema>) -> Rect {
    let height = node.authored_size.map(|size| size[1]).unwrap_or_else(|| {
        properties::property_panel_top(node) + property_row_count(node, schema) as f32 * PROPERTY_ROW_HEIGHT + 8.0
    });
    Rect {
        x: node.position[0] + origin[0],
        y: node.position[1] + origin[1],
        width: node.authored_size.map(|size| size[0]).unwrap_or(NODE_WIDTH),
        height: height.max(74.0),
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_port_geometry(
    node: &GraphNode,
    layout: Rect,
    selected: &HashSet<GraphElementId>,
    connected_ports: &HashSet<PortId>,
    element_rects: &mut BTreeMap<GraphElementId, Rect>,
    anchors: &mut BTreeMap<PortId, [f32; 2]>,
    port_views: &mut Vec<GraphPortProjection>,
) {
    let mut ports = node.ports.iter().collect::<Vec<_>>();
    ports.sort_by_key(|port| (port.order, port.id));
    let mut input_index = 0usize;
    let mut output_index = 0usize;
    for port in ports {
        let (on_right, row) = match port.direction {
            PortDirection::Input => {
                let row = input_index;
                input_index += 1;
                (false, row)
            }
            PortDirection::Output => {
                let row = output_index;
                output_index += 1;
                (true, row)
            }
        };
        let metrics = crate::geometry::GraphNodeBoxMetrics::new(NODE_HEADER_HEIGHT + 20.0, PORT_ROW_HEIGHT);
        let anchor = metrics.port_anchor([layout.x, layout.y], [layout.width, layout.height], on_right, Some(row));
        let [x, y] = anchor;
        let rect = Rect {
            x: x - 6.0,
            y: y - 6.0,
            width: 12.0,
            height: 12.0,
        };
        anchors.insert(port.id, anchor);
        element_rects.insert(GraphElementId::Port(port.id), rect);
        port_views.push(GraphPortProjection {
            id: port.id,
            node: node.id,
            label: descriptor_label(&port.definition.key).to_string(),
            direction: port.direction,
            rect,
            anchor,
            selected: selected.contains(&GraphElementId::Port(port.id)),
            tint: port_tint(&port.data_type.key),
            connected: connected_ports.contains(&port.id),
            type_key: port.data_type.key.to_string(),
            type_label: descriptor_label(&port.data_type.key).to_string(),
        });
    }
}

/// Curated muted hues (S 30-40%, L 55-60%, tuned against `#050505`). These are
/// the only chromatic values on the otherwise-monochrome surface: identical data
/// types always resolve to the same entry.
const TINT_PALETTE: [[u8; 3]; 8] = [
    [110, 134, 176],
    [94, 153, 146],
    [127, 160, 107],
    [167, 148, 87],
    [176, 126, 90],
    [176, 105, 122],
    [142, 116, 168],
    [92, 147, 168],
];

/// Deterministic FNV-1a over the data-type key selects a palette entry. Hand-
/// rolled (not `DefaultHasher`) so the mapping is stable across runs, platforms,
/// and toolchains and the projected port/wire tints never churn. This is also the
/// seam for a future authored-color override (`GraphTypeDescriptor.color`).
fn port_tint(key: &DescriptorKey) -> [u8; 3] {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.as_str().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    TINT_PALETTE[(hash % 8) as usize]
}

fn descriptor_label(key: &DescriptorKey) -> &str {
    key.as_str().rsplit(['.', '/', ':']).next().unwrap_or(key.as_str())
}

fn css_number(value: f32) -> String {
    let value = if value.abs() < 0.000_01 { 0.0 } else { value };
    let mut text = format!("{value:.3}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

#[cfg(test)]
#[path = "tests/graph_projection/mod.rs"]
mod tests;
