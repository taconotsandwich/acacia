//! Editor-only projection of an authored Graph model into the flat row models the
//! native Slint graph surface renders: node/port/wire/group/note geometry, the
//! hit rects behind them, and the per-node property rows.
//!
//! The projection is pure with respect to the Graph source: stable ids and
//! surface-space coordinates are derived from the `GraphDocument` on every call
//! and never written back. There is deliberately no runtime `<graph-node>` widget
//! or source-mutation surface.

use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_graph::{
    DescriptorKey, EdgeId, GraphDocument, GraphElementId, GraphNode, GraphValue, GroupId, NodeId,
    NoteId, PortDirection, PortId,
};

mod bounds;
mod interaction;

pub(crate) use bounds::graph_bounds;
#[cfg(test)]
use bounds::{minimap_fit_region, minimap_transform};
use interaction::graph_wire_segment;
#[cfg(test)]
use interaction::{cubic_point, graph_wire_at};
pub(crate) use interaction::{
    graph_drag_snap, graph_elements_in_rect, graph_hit_at, rank_graph_create_options,
    GraphCreateCandidate, GraphGuide, GraphHit, GraphSnap, GRAPH_ALIGN_THRESHOLD, GRAPH_SNAP_GRID,
};

const NODE_WIDTH: f32 = 216.0;
const NODE_HEADER_HEIGHT: f32 = 28.0;
const PORT_ROW_HEIGHT: f32 = 22.0;
const PROPERTY_ROW_HEIGHT: f32 = 30.0;
const GRAPH_MARGIN: f32 = 240.0;
const MIN_SURFACE_WIDTH: f32 = 1024.0;
const MIN_SURFACE_HEIGHT: f32 = 720.0;
const MAX_SURFACE_EXTENT: f32 = 4096.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GraphRect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// Geometry and labels the native Slint graph surface paints one node from, and
/// the hit target behind it. These rows never become an alternate authoring
/// model: their stable ids and coordinates are derived from the `GraphDocument`
/// on every projection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GraphNodeProjection {
    pub(crate) id: NodeId,
    pub(crate) title: String,
    pub(crate) kind: String,
    pub(crate) rect: GraphRect,
    pub(crate) selected: bool,
    /// Half-open range `[port_start, port_start + port_count)` of this node's rows
    /// in the flat `ports` vector. The projection fills `ports` grouped per node in
    /// ascending-id order, so each node owns a contiguous slice; the Slint side
    /// renders exactly this node's ports inside its own subtree by indexing that
    /// slice, so a topmost node cleanly occludes an earlier one.
    pub(crate) port_start: usize,
    pub(crate) port_count: usize,
    /// Half-open range of this node's rows in the flat `properties` vector, filled
    /// contiguously per node exactly like `port_start`/`port_count`.
    pub(crate) prop_start: usize,
    pub(crate) prop_count: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GraphPortProjection {
    pub(crate) id: PortId,
    pub(crate) node: NodeId,
    pub(crate) label: String,
    pub(crate) direction: PortDirection,
    pub(crate) rect: GraphRect,
    pub(crate) anchor: [f32; 2],
    pub(crate) selected: bool,
    /// Muted per-data-type color (the only chroma on the surface). Derived from
    /// `data_type.key`; see `port_tint`.
    pub(crate) tint: [u8; 3],
    /// True when this port is an endpoint of at least one edge. Sourced from an
    /// order-independent set so the projected rows stay stable.
    pub(crate) connected: bool,
    pub(crate) type_key: String,
    pub(crate) type_label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GraphWireProjection {
    pub(crate) id: EdgeId,
    pub(crate) path: String,
    pub(crate) start: [f32; 2],
    pub(crate) end: [f32; 2],
    pub(crate) selected: bool,
    /// Inherited from the source (output) port so a wire reads as the data type
    /// it carries.
    pub(crate) tint: [u8; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GraphGroupProjection {
    pub(crate) id: GroupId,
    pub(crate) title: String,
    pub(crate) rect: GraphRect,
    pub(crate) selected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GraphNoteProjection {
    pub(crate) id: NoteId,
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) rect: GraphRect,
    pub(crate) selected: bool,
}

/// Flat data model for one node property row, mirroring `GraphPropertyRow` in
/// `theme.slint`. Slint models cannot nest, so -- exactly like
/// `GraphPortProjection`/`GraphPortRow` -- every row carries its own absolute
/// surface-space geometry instead of hanging off its node. `classify_property_row`
/// derives the control kind and value text so the native field controls render and
/// the by-text setters parse the value strings back.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GraphPropertyProjection {
    pub(crate) node: NodeId,
    /// Descriptor key of the property; the commit callback's target (later commit).
    pub(crate) property: String,
    pub(crate) label: String,
    /// Absolute surface-space geometry of the row. The row height is the constant
    /// `PROPERTY_ROW_HEIGHT`, so it is not carried per row.
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    /// "text" | "slider" | "bool" | "enum" | "vector" | "color".
    pub(crate) control_kind: &'static str,
    /// Whole-value text for text/slider; the current enum label for enum; empty
    /// for bool/vector/color (whose state rides `checked`/the channel texts).
    pub(crate) value: String,
    pub(crate) checked: bool,
    /// 0 for scalars; 2/3/4 for a vector; 4 for a color's channels.
    pub(crate) component_count: i32,
    pub(crate) value_x: String,
    pub(crate) value_y: String,
    pub(crate) value_z: String,
    pub(crate) value_w: String,
    /// Swatch fill as straight `[r, g, b, a]` bytes, transparent (`[0,0,0,0]`)
    /// unless the row is a color. Clamped and rounded by `swatch_rgba`.
    pub(crate) swatch: [u8; 4],
    pub(crate) is_color: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct GraphProjection {
    pub(crate) surface_size: [u32; 2],
    pub(crate) origin: [f32; 2],
    pub(crate) element_rects: BTreeMap<GraphElementId, GraphRect>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) port_anchors: BTreeMap<PortId, [f32; 2]>,
    pub(crate) nodes: Vec<GraphNodeProjection>,
    pub(crate) ports: Vec<GraphPortProjection>,
    pub(crate) wires: Vec<GraphWireProjection>,
    pub(crate) groups: Vec<GraphGroupProjection>,
    pub(crate) notes: Vec<GraphNoteProjection>,
    /// Flat property rows across every node, ordered ascending by node id then by
    /// property index (nodes are id-sorted and each node's map iterates in key
    /// order), matching the ordering the other row vectors use.
    pub(crate) properties: Vec<GraphPropertyProjection>,
}

#[derive(Default)]
pub(crate) struct GraphProjector {}

impl GraphProjector {
    pub(crate) fn project(
        &self,
        graph: &GraphDocument,
        selected: &HashSet<GraphElementId>,
    ) -> Result<GraphProjection, String> {
        let bounds = graph_bounds(graph);
        let origin = [GRAPH_MARGIN - bounds.x, GRAPH_MARGIN - bounds.y];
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
            let layout = node_layout(node, origin);
            let node_selected = selected.contains(&GraphElementId::Node(node.id));
            element_rects.insert(GraphElementId::Node(node.id), layout);
            // Record where this node's rows begin, then collect them, so the node
            // view carries the contiguous slice range the Slint subtree indexes.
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
            property_views.extend(node_property_rows(node, layout));
            let prop_count = property_views.len() - prop_start;
            node_views.push(GraphNodeProjection {
                id: node.id,
                title: descriptor_label(&node.kind.key).to_string(),
                kind: node.kind.key.to_string(),
                rect: layout,
                selected: node_selected,
                port_start,
                port_count,
                prop_start,
                prop_count,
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
            let rect = GraphRect {
                x,
                y,
                width,
                height,
            };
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
            let rect = GraphRect {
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
        let mut wire_views = Vec::with_capacity(graph.edges.len());
        let mut edges = graph.edges.iter().collect::<Vec<_>>();
        edges.sort_by_key(|edge| edge.id);
        for edge in edges {
            if let (Some(from), Some(to)) = (edge.from.port, edge.to.port) {
                if let (Some(start), Some(end)) = (port_anchors.get(&from), port_anchors.get(&to)) {
                    let path = graph_wire_segment(*start, *end);
                    wire_views.push(GraphWireProjection {
                        id: edge.id,
                        path,
                        start: *start,
                        end: *end,
                        selected: selected.contains(&GraphElementId::Edge(edge.id)),
                        tint: port_tints.get(&from).copied().unwrap_or(TINT_PALETTE[0]),
                    });
                    element_rects.insert(
                        GraphElementId::Edge(edge.id),
                        GraphRect {
                            x: start[0].min(end[0]),
                            y: start[1].min(end[1]),
                            width: (start[0] - end[0]).abs(),
                            height: (start[1] - end[1]).abs(),
                        },
                    );
                }
            }
        }

        Ok(GraphProjection {
            surface_size: [surface_width, surface_height],
            origin,
            element_rects,
            port_anchors,
            nodes: node_views,
            ports: port_views,
            wires: wire_views,
            groups: group_views,
            notes: note_views,
            properties: property_views,
        })
    }
}

fn component_layout(value: &GraphValue) -> Option<(&'static [&'static str], bool)> {
    match value {
        GraphValue::Vec2(_) => Some((&["x", "y"], false)),
        GraphValue::Vec3(_) => Some((&["x", "y", "z"], false)),
        GraphValue::Vec4(_) => Some((&["x", "y", "z", "w"], false)),
        GraphValue::Rect(_) => Some((&["x", "y", "w", "h"], false)),
        GraphValue::Color(_) => Some((&["r", "g", "b", "a"], true)),
        _ => None,
    }
}

/// The current components of a multi-component value as a slice, or `None` for
/// value kinds without editable components.
fn component_values(value: &GraphValue) -> Option<&[f64]> {
    match value {
        GraphValue::Vec2(value) => Some(&value[..]),
        GraphValue::Vec3(value) => Some(&value[..]),
        GraphValue::Vec4(value) | GraphValue::Color(value) | GraphValue::Rect(value) => {
            Some(&value[..])
        }
        _ => None,
    }
}

/// Quantize a `[f64; 4]` color (0..1 per channel) into straight `[r, g, b, a]`
/// bytes for the property row's display-only swatch. Out-of-range channels clamp.
fn swatch_rgba(color: &[f64; 4]) -> [u8; 4] {
    let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        channel(color[3]),
    ]
}

/// Vertical offset (from the node's top) at which the property panel begins. It
/// clears the taller of the input/output port stacks so property rows never
/// overlap ports.
fn property_panel_top(node: &GraphNode) -> f32 {
    let inputs = node
        .ports
        .iter()
        .filter(|port| port.direction == PortDirection::Input)
        .count();
    let outputs = node
        .ports
        .iter()
        .filter(|port| port.direction == PortDirection::Output)
        .count();
    let port_rows = inputs.max(outputs).max(1) as f32;
    NODE_HEADER_HEIGHT + 18.0 + port_rows * PORT_ROW_HEIGHT
}

/// Flat property rows for one node, in stable property-map order (its `BTreeMap`
/// iterates ascending by descriptor key). Geometry is absolute surface space: the
/// row insets the node rect by 8px on each side and steps down by
/// `PROPERTY_ROW_HEIGHT` below `property_panel_top`. Pure and unit-testable; the
/// push side merely copies fields onto `GraphPropertyRow`.
fn node_property_rows(node: &GraphNode, layout: GraphRect) -> Vec<GraphPropertyProjection> {
    let top = property_panel_top(node);
    let x = layout.x + 8.0;
    let width = layout.width - 16.0;
    node.properties
        .iter()
        .enumerate()
        .map(|(index, (key, value))| {
            let y = layout.y + top + index as f32 * PROPERTY_ROW_HEIGHT;
            classify_property_row(node.id, key, value, x, y, width)
        })
        .collect()
}

/// Classify one property into its native control row:
/// `Bool` -> "bool" (state on `checked`); a `0..=1` `F64` -> "slider" and any other
/// `F64` -> "text" (the `(0.0..=1.0).contains` slider predicate); `Enum` ->
/// "enum" carrying the current option's short label; the `component_layout` kinds
/// (Vec2/3/4, Rect, Color) -> "vector" or, for Color, "color" with a swatch and
/// four channel texts; every other value -> "text". Value/channel texts come from
/// `graph_value_text`/`f64::to_string` so the by-text setters parse them back.
fn classify_property_row(
    node: NodeId,
    key: &DescriptorKey,
    value: &GraphValue,
    x: f32,
    y: f32,
    width: f32,
) -> GraphPropertyProjection {
    let mut row = GraphPropertyProjection {
        node,
        property: key.as_str().to_string(),
        label: descriptor_label(key).to_string(),
        x,
        y,
        width,
        control_kind: "text",
        value: String::new(),
        checked: false,
        component_count: 0,
        value_x: String::new(),
        value_y: String::new(),
        value_z: String::new(),
        value_w: String::new(),
        swatch: [0, 0, 0, 0],
        is_color: false,
    };
    match value {
        GraphValue::Bool(checked) => {
            row.control_kind = "bool";
            row.checked = *checked;
        }
        GraphValue::F64(scalar) if (0.0..=1.0).contains(scalar) => {
            row.control_kind = "slider";
            row.value = graph_value_text(value);
        }
        GraphValue::Enum(current) => {
            row.control_kind = "enum";
            row.value = descriptor_label(current).to_string();
        }
        _ if component_layout(value).is_some() => {
            let (labels, is_color) = component_layout(value).unwrap();
            row.control_kind = if is_color { "color" } else { "vector" };
            row.component_count = labels.len() as i32;
            row.is_color = is_color;
            // Full-precision f64 text per channel so an untouched channel
            // round-trips byte-for-byte through the by-text component setter.
            for (component, item) in component_values(value).unwrap_or(&[]).iter().enumerate() {
                let text = item.to_string();
                match component {
                    0 => row.value_x = text,
                    1 => row.value_y = text,
                    2 => row.value_z = text,
                    3 => row.value_w = text,
                    _ => {}
                }
            }
            if let GraphValue::Color(color) = value {
                row.swatch = swatch_rgba(color);
            }
        }
        _ => {
            row.control_kind = "text";
            row.value = graph_value_text(value);
        }
    }
    row
}

fn node_layout(node: &GraphNode, origin: [f32; 2]) -> GraphRect {
    let height = node.authored_size.map(|size| size[1]).unwrap_or_else(|| {
        property_panel_top(node) + node.properties.len() as f32 * PROPERTY_ROW_HEIGHT + 8.0
    });
    GraphRect {
        x: node.position[0] + origin[0],
        y: node.position[1] + origin[1],
        width: node.authored_size.map(|size| size[0]).unwrap_or(NODE_WIDTH),
        height: height.max(74.0),
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_port_geometry(
    node: &GraphNode,
    layout: GraphRect,
    selected: &HashSet<GraphElementId>,
    connected_ports: &HashSet<PortId>,
    element_rects: &mut BTreeMap<GraphElementId, GraphRect>,
    anchors: &mut BTreeMap<PortId, [f32; 2]>,
    port_views: &mut Vec<GraphPortProjection>,
) {
    let mut ports = node.ports.iter().collect::<Vec<_>>();
    ports.sort_by_key(|port| (port.order, port.id));
    let mut input_index = 0usize;
    let mut output_index = 0usize;
    for port in ports {
        let (x, row) = match port.direction {
            PortDirection::Input => {
                let row = input_index;
                input_index += 1;
                (layout.x, row)
            }
            PortDirection::Output => {
                let row = output_index;
                output_index += 1;
                (layout.x + layout.width, row)
            }
        };
        let y = layout.y + NODE_HEADER_HEIGHT + 20.0 + row as f32 * PORT_ROW_HEIGHT;
        let anchor = [x, y];
        let rect = GraphRect {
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
    key.as_str()
        .rsplit(['.', '/', ':'])
        .next()
        .unwrap_or(key.as_str())
}

fn graph_value_text(value: &GraphValue) -> String {
    match value {
        GraphValue::Bool(value) => value.to_string(),
        GraphValue::I64(value) => value.to_string(),
        GraphValue::U64(value) => value.to_string(),
        GraphValue::F64(value) => value.to_string(),
        GraphValue::String(value) => value.clone(),
        GraphValue::Enum(value) => value.to_string(),
        GraphValue::Flags(values) => values
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        GraphValue::Vec2(value) => format!("{}, {}", value[0], value[1]),
        GraphValue::Vec3(value) => format!("{}, {}, {}", value[0], value[1], value[2]),
        GraphValue::Vec4(value) | GraphValue::Color(value) | GraphValue::Rect(value) => {
            format!("{}, {}, {}, {}", value[0], value[1], value[2], value[3])
        }
        GraphValue::Asset(value) => value.asset.to_string(),
        GraphValue::Graph(value) => value.to_string(),
        GraphValue::Node(value) => value.to_string(),
        GraphValue::Variable(value) => value.to_string(),
        GraphValue::List(value) => format!("{} values", value.values.len()),
        GraphValue::Map(value) => format!("{} entries", value.values.len()),
        GraphValue::Opaque(value) => value.to_string(),
    }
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
