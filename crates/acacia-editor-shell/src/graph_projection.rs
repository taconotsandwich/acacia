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
            .max(MIN_SURFACE_WIDTH)
            .min(MAX_SURFACE_EXTENT)
            .ceil() as u32;
        let surface_height = (bounds.height + GRAPH_MARGIN * 2.0)
            .max(MIN_SURFACE_HEIGHT)
            .min(MAX_SURFACE_EXTENT)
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

fn graph_wire_segment(start: [f32; 2], end: [f32; 2]) -> String {
    let tangent = ((end[0] - start[0]).abs() * 0.5).clamp(48.0, 180.0);
    format!(
        "M {} {} C {} {}, {} {}, {} {}",
        css_number(start[0]),
        css_number(start[1]),
        css_number(start[0] + tangent),
        css_number(start[1]),
        css_number(end[0] - tangent),
        css_number(end[1]),
        css_number(end[0]),
        css_number(end[1]),
    )
}

/// Pick the nearest projected cubic wire within `tolerance` canvas pixels.
/// Sampling is deterministic and sufficiently dense for the compact editor
/// curves; stable edge id breaks an exact-distance tie.
pub(crate) fn graph_wire_at(
    wires: &[GraphWireProjection],
    point: [f32; 2],
    tolerance: f32,
) -> Option<EdgeId> {
    let tolerance_sq = tolerance.max(0.0).powi(2);
    wires
        .iter()
        .filter_map(|wire| {
            let tangent = ((wire.end[0] - wire.start[0]).abs() * 0.5).clamp(48.0, 180.0);
            let control_a = [wire.start[0] + tangent, wire.start[1]];
            let control_b = [wire.end[0] - tangent, wire.end[1]];
            let mut previous = wire.start;
            let mut best = f32::INFINITY;
            for step in 1..=24 {
                let current = cubic_point(
                    wire.start,
                    control_a,
                    control_b,
                    wire.end,
                    step as f32 / 24.0,
                );
                best = best.min(point_segment_distance_sq(point, previous, current));
                previous = current;
            }
            (best <= tolerance_sq).then_some((best, wire.id))
        })
        .min_by(|(distance_a, id_a), (distance_b, id_b)| {
            distance_a
                .total_cmp(distance_b)
                .then_with(|| id_a.cmp(id_b))
        })
        .map(|(_, id)| id)
}

/// Classification of the element under a surface-space point, in the same
/// coordinate space `graph_wire_at` samples. `kind` is one of
/// `port`/`node`/`edge`/`group`/`note`, or `""` for empty space.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct GraphHit {
    pub(crate) kind: &'static str,
    pub(crate) id: String,
}

/// Pure hit-test over the projected geometry. Priority, highest first: a port
/// rect, a node rect, a wire within 7px, then a group or note rect; empty space
/// otherwise. Ports and nodes deliberately outrank the wire so grabbing a port
/// that straddles a node edge is never stolen by a wire routed behind it. Same
/// surface coordinate space as `graph_wire_at`; unit-testable without any UI.
///
/// Within a kind, overlapping rects resolve to the one painted on top. The
/// Slint model pushes each kind's rows in ascending-id order (see the
/// `sort_by_key(|.| .id)` passes in `project`) and a Slint `for` paints in
/// model order, so the greatest-id row paints last and lands topmost. Node,
/// group and note passes therefore pick the *greatest*-id covering rect, so a
/// click lands on what the user sees, not on whatever is buried underneath.
/// Ports keep first-match: they are the highest-priority kind and never
/// overlap within a node, so their order is immaterial and cheaper left as-is.
pub(crate) fn graph_hit_at(
    element_rects: &BTreeMap<GraphElementId, GraphRect>,
    wires: &[GraphWireProjection],
    point: [f32; 2],
) -> GraphHit {
    if let Some(id) = first_rect_hit(element_rects, point, |element| match element {
        GraphElementId::Port(id) => Some(id.to_string()),
        _ => None,
    }) {
        return GraphHit { kind: "port", id };
    }
    if let Some(id) = topmost_rect_hit(element_rects, point, |element| match element {
        GraphElementId::Node(id) => Some(id.to_string()),
        _ => None,
    }) {
        return GraphHit { kind: "node", id };
    }
    if let Some(edge) = graph_wire_at(wires, point, 7.0) {
        return GraphHit {
            kind: "edge",
            id: edge.to_string(),
        };
    }
    if let Some(id) = topmost_rect_hit(element_rects, point, |element| match element {
        GraphElementId::Group(id) => Some(id.to_string()),
        _ => None,
    }) {
        return GraphHit { kind: "group", id };
    }
    if let Some(id) = topmost_rect_hit(element_rects, point, |element| match element {
        GraphElementId::Note(id) => Some(id.to_string()),
        _ => None,
    }) {
        return GraphHit { kind: "note", id };
    }
    GraphHit::default()
}

/// The first element (in ascending id order) of the selected kind whose rect
/// covers the point. Used only for the port pass, where ports never overlap
/// within a node, so first-match is deterministic and paint order is moot.
fn first_rect_hit<F>(
    element_rects: &BTreeMap<GraphElementId, GraphRect>,
    point: [f32; 2],
    mut select: F,
) -> Option<String>
where
    F: FnMut(&GraphElementId) -> Option<String>,
{
    element_rects.iter().find_map(|(element, rect)| {
        let id = select(element)?;
        rect_contains(rect, point).then_some(id)
    })
}

/// The topmost element of the selected kind whose rect covers the point: the
/// greatest-id covering rect, found by scanning the `BTreeMap` in descending
/// order. Greatest id = last pushed to the Slint model = last painted = drawn
/// on top (see `graph_hit_at`), so this returns the element the user sees when
/// same-kind rects overlap. Deterministic, matching the projection's stability.
fn topmost_rect_hit<F>(
    element_rects: &BTreeMap<GraphElementId, GraphRect>,
    point: [f32; 2],
    mut select: F,
) -> Option<String>
where
    F: FnMut(&GraphElementId) -> Option<String>,
{
    element_rects.iter().rev().find_map(|(element, rect)| {
        let id = select(element)?;
        rect_contains(rect, point).then_some(id)
    })
}

fn rect_contains(rect: &GraphRect, point: [f32; 2]) -> bool {
    point[0] >= rect.x
        && point[0] <= rect.x + rect.width
        && point[1] >= rect.y
        && point[1] <= rect.y + rect.height
}

/// Every top-level canvas element whose rect intersects the marquee `band`, in
/// stable id order. Same surface coordinate space as `graph_hit_at`.
///
/// Only nodes, groups and notes participate. Ports are sub-parts of a node -- a
/// rubber-band over a node must not also scoop up its ports -- and an edge's rect
/// is the loose bounding box of a curved wire, whose overlap does not imply the
/// curve actually crosses the band, so both are excluded. Intersection is
/// inclusive of touching edges, matching `rect_contains`'s treatment of a rect
/// boundary as inside.
pub(crate) fn graph_elements_in_rect(
    element_rects: &BTreeMap<GraphElementId, GraphRect>,
    band: GraphRect,
) -> Vec<GraphElementId> {
    element_rects
        .iter()
        .filter(|(element, _)| {
            matches!(
                element,
                GraphElementId::Node(_) | GraphElementId::Group(_) | GraphElementId::Note(_)
            )
        })
        .filter(|(_, rect)| rects_intersect(rect, &band))
        .map(|(element, _)| *element)
        .collect()
}

/// Inclusive rectangle overlap: two rects intersect when they overlap or merely
/// touch at an edge, matching `rect_contains`'s inclusive point test.
fn rects_intersect(a: &GraphRect, b: &GraphRect) -> bool {
    a.x <= b.x + b.width && b.x <= a.x + a.width && a.y <= b.y + b.height && b.y <= a.y + a.height
}

/// One creatable-node candidate the search popover ranks against its filter. Only
/// the two fields the ranker compares are carried; the ranker returns source
/// indices, so the caller keeps the full option (which also holds the `kind` the
/// create command commits).
#[derive(Clone, Copy, Debug)]
pub(crate) struct GraphCreateCandidate<'a> {
    pub(crate) label: &'a str,
    pub(crate) category: &'a str,
}

/// Rank the create-popover `candidates` against a search `filter`, returning the
/// surviving source indices in ranked order. The match tiers, best first, are:
///
/// 1. the filter is a case-insensitive prefix of the candidate's label,
/// 2. the filter appears anywhere in the label (a non-prefix substring),
/// 3. the filter appears in the candidate's category (a candidate that already
///    matched on its label is never re-listed under its category).
///
/// A candidate matching none of the three is dropped. Within a tier the source
/// order is preserved (a stable partition), so the palette keeps its authored
/// grouping among equally-ranked entries. An empty or whitespace-only filter is
/// the passthrough case: every index in source order, so the popover shows the
/// full categorized list unchanged. Pure and UI-free, so it is unit-testable
/// without any Slint or service state.
pub(crate) fn rank_graph_create_options(
    candidates: &[GraphCreateCandidate<'_>],
    filter: &str,
) -> Vec<usize> {
    let needle = filter.trim().to_lowercase();
    if needle.is_empty() {
        return (0..candidates.len()).collect();
    }
    let mut prefix = Vec::new();
    let mut substring = Vec::new();
    let mut category = Vec::new();
    for (index, candidate) in candidates.iter().enumerate() {
        let label = candidate.label.to_lowercase();
        if label.starts_with(&needle) {
            prefix.push(index);
        } else if label.contains(&needle) {
            substring.push(index);
        } else if candidate.category.to_lowercase().contains(&needle) {
            category.push(index);
        }
    }
    prefix.extend(substring);
    prefix.extend(category);
    prefix
}

/// Grid that the drag snap rounds an unaligned axis to, in surface pixels. Small
/// enough to feel free while dragging, large enough to line rows and columns up.
pub(crate) const GRAPH_SNAP_GRID: f32 = 8.0;

/// Alignment capture radius in surface pixels. A dragged edge or center within
/// this distance of another element's matching feature snaps to exact alignment.
/// Kept a hair tighter than one grid cell so alignment reads as intentional
/// rather than sticky.
pub(crate) const GRAPH_ALIGN_THRESHOLD: f32 = 6.0;

/// One alignment guide emitted by `graph_drag_snap`, in surface coordinates. A
/// `vertical` guide is a column at `position` on the x axis spanning `span_from`
/// to `span_to` in y; a `horizontal` guide is the transpose. The span always
/// covers both the dragged element (at its snapped position) and the element it
/// aligned to, so the drawn line visibly ties the two together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GraphGuide {
    pub(crate) orientation: &'static str,
    pub(crate) position: f32,
    pub(crate) span_from: f32,
    pub(crate) span_to: f32,
}

/// Result of snapping a dragged element's desired top-left: the resolved surface
/// position plus any alignment guides to draw. Computed purely from geometry, so
/// it is unit-testable without any UI.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GraphSnap {
    pub(crate) position: [f32; 2],
    pub(crate) guides: Vec<GraphGuide>,
}

/// Snap a dragged element's desired top-left against the rest of the canvas.
///
/// Each axis resolves independently. If any edge or center of the dragged rect
/// (at the desired position) lands within `threshold` of the matching feature of
/// another top-level element, that axis snaps to the exact alignment and a guide
/// is emitted; otherwise the axis rounds to the nearest `grid` multiple and emits
/// no guide. Alignment always beats grid on an axis, and because the axes resolve
/// separately x can align while y grids. Only nodes, groups and notes take part --
/// ports and edges are sub-parts, and the dragged element never aligns to itself.
///
/// Ties resolve deterministically: the nearest candidate wins, and on an exact
/// distance tie the first in iteration order (BTreeMap id order, then the dragged
/// rect's low/center/high feature order) is kept.
pub(crate) fn graph_drag_snap(
    element_rects: &BTreeMap<GraphElementId, GraphRect>,
    dragged: GraphElementId,
    desired: [f32; 2],
    grid: f32,
    threshold: f32,
) -> GraphSnap {
    let Some(dragged_rect) = element_rects.get(&dragged) else {
        // Nothing to align against the missing rect -- fall back to a pure grid
        // snap so the caller still gets a lattice-aligned position.
        return GraphSnap {
            position: [grid_snap(desired[0], grid), grid_snap(desired[1], grid)],
            guides: Vec::new(),
        };
    };

    let others: Vec<GraphRect> = element_rects
        .iter()
        .filter(|(id, _)| **id != dragged)
        .filter(|(id, _)| {
            matches!(
                **id,
                GraphElementId::Node(_) | GraphElementId::Group(_) | GraphElementId::Note(_)
            )
        })
        .map(|(_, rect)| *rect)
        .collect();

    let x_align = axis_alignment(desired[0], dragged_rect.width, &others, threshold, |rect| {
        (rect.x, rect.x + rect.width)
    });
    let y_align = axis_alignment(
        desired[1],
        dragged_rect.height,
        &others,
        threshold,
        |rect| (rect.y, rect.y + rect.height),
    );

    let snapped_x = x_align
        .as_ref()
        .map(|alignment| alignment.coord)
        .unwrap_or_else(|| grid_snap(desired[0], grid));
    let snapped_y = y_align
        .as_ref()
        .map(|alignment| alignment.coord)
        .unwrap_or_else(|| grid_snap(desired[1], grid));

    let mut guides = Vec::new();
    if let Some(alignment) = &x_align {
        // Vertical guide: the aligned column, spanning y across both the snapped
        // dragged rect and the rect it matched.
        let from = snapped_y.min(alignment.other.y);
        let to = (snapped_y + dragged_rect.height).max(alignment.other.y + alignment.other.height);
        guides.push(GraphGuide {
            orientation: "vertical",
            position: alignment.line,
            span_from: from,
            span_to: to,
        });
    }
    if let Some(alignment) = &y_align {
        // Horizontal guide: the aligned row, spanning x across both rects.
        let from = snapped_x.min(alignment.other.x);
        let to = (snapped_x + dragged_rect.width).max(alignment.other.x + alignment.other.width);
        guides.push(GraphGuide {
            orientation: "horizontal",
            position: alignment.line,
            span_from: from,
            span_to: to,
        });
    }

    GraphSnap {
        position: [snapped_x, snapped_y],
        guides,
    }
}

/// Round `value` to the nearest multiple of `grid`. A non-positive grid disables
/// rounding (returns the value unchanged) as a defensive no-op guard.
fn grid_snap(value: f32, grid: f32) -> f32 {
    if grid <= 0.0 {
        value
    } else {
        (value / grid).round() * grid
    }
}

/// The winning alignment on one axis: the snapped top-left `coord`, the aligned
/// line `position`, and the `other` rect that was matched (for the guide span).
struct AxisAlignment {
    coord: f32,
    line: f32,
    other: GraphRect,
}

/// Best alignment of the dragged rect's three features (low edge, center, high
/// edge) against the same three features of every other rect on one axis, within
/// `threshold`. `extent` yields each rect's (low, high) on the axis; `desired` and
/// `size` are the dragged rect's desired low edge and size on that axis. Returns
/// the nearest match, first-in-iteration-order on an exact tie, or `None`.
fn axis_alignment(
    desired: f32,
    size: f32,
    others: &[GraphRect],
    threshold: f32,
    extent: impl Fn(&GraphRect) -> (f32, f32),
) -> Option<AxisAlignment> {
    // Dragged features and the offset from each back to the rect's low edge, so a
    // matched line maps straight to a snapped top-left (`coord = line - offset`).
    let features = [desired, desired + size / 2.0, desired + size];
    let offsets = [0.0, size / 2.0, size];
    let mut best: Option<(f32, AxisAlignment)> = None;
    for other in others {
        let (low, high) = extent(other);
        let targets = [low, (low + high) / 2.0, high];
        for (feature, offset) in features.iter().zip(offsets.iter()) {
            for target in targets {
                let distance = (target - feature).abs();
                if distance > threshold {
                    continue;
                }
                // Strictly-nearest wins; on an exact tie the earlier candidate
                // (outer-to-inner iteration order) is kept, so results are stable.
                let closer = match &best {
                    Some((best_distance, _)) => distance < *best_distance,
                    None => true,
                };
                if closer {
                    best = Some((
                        distance,
                        AxisAlignment {
                            coord: target - offset,
                            line: target,
                            other: *other,
                        },
                    ));
                }
            }
        }
    }
    best.map(|(_, alignment)| alignment)
}

fn cubic_point(
    start: [f32; 2],
    control_a: [f32; 2],
    control_b: [f32; 2],
    end: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let inverse = 1.0 - t;
    let a = inverse.powi(3);
    let b = 3.0 * inverse.powi(2) * t;
    let c = 3.0 * inverse * t.powi(2);
    let d = t.powi(3);
    [
        start[0] * a + control_a[0] * b + control_b[0] * c + end[0] * d,
        start[1] * a + control_a[1] * b + control_b[1] * c + end[1] * d,
    ]
}

fn point_segment_distance_sq(point: [f32; 2], start: [f32; 2], end: [f32; 2]) -> f32 {
    let segment = [end[0] - start[0], end[1] - start[1]];
    let length_sq = segment[0] * segment[0] + segment[1] * segment[1];
    if length_sq <= f32::EPSILON {
        return (point[0] - start[0]).powi(2) + (point[1] - start[1]).powi(2);
    }
    let t = (((point[0] - start[0]) * segment[0] + (point[1] - start[1]) * segment[1]) / length_sq)
        .clamp(0.0, 1.0);
    let closest = [start[0] + segment[0] * t, start[1] + segment[1] * t];
    (point[0] - closest[0]).powi(2) + (point[1] - closest[1]).powi(2)
}

pub(crate) fn graph_bounds(graph: &GraphDocument) -> GraphRect {
    let mut min_x = 0.0f32;
    let mut min_y = 0.0f32;
    let mut max_x = 0.0f32;
    let mut max_y = 0.0f32;
    let mut initialized = false;
    for node in &graph.nodes {
        let layout = node_layout(node, [0.0, 0.0]);
        include_rect(
            &mut min_x,
            &mut min_y,
            &mut max_x,
            &mut max_y,
            &mut initialized,
            layout,
        );
    }
    for group in &graph.groups {
        include_rect(
            &mut min_x,
            &mut min_y,
            &mut max_x,
            &mut max_y,
            &mut initialized,
            GraphRect {
                x: group.bounds[0],
                y: group.bounds[1],
                width: group.bounds[2],
                height: group.bounds[3],
            },
        );
    }
    for note in &graph.notes {
        include_rect(
            &mut min_x,
            &mut min_y,
            &mut max_x,
            &mut max_y,
            &mut initialized,
            GraphRect {
                x: note.position[0],
                y: note.position[1],
                width: note.size[0],
                height: note.size[1],
            },
        );
    }
    GraphRect {
        x: min_x,
        y: min_y,
        width: (max_x - min_x).max(1.0),
        height: (max_y - min_y).max(1.0),
    }
}

#[allow(clippy::too_many_arguments)]
fn include_rect(
    min_x: &mut f32,
    min_y: &mut f32,
    max_x: &mut f32,
    max_y: &mut f32,
    initialized: &mut bool,
    rect: GraphRect,
) {
    if !*initialized {
        *min_x = rect.x;
        *min_y = rect.y;
        *max_x = rect.x + rect.width;
        *max_y = rect.y + rect.height;
        *initialized = true;
        return;
    }
    *min_x = min_x.min(rect.x);
    *min_y = min_y.min(rect.y);
    *max_x = max_x.max(rect.x + rect.width);
    *max_y = max_y.max(rect.y + rect.height);
}

/// The uniform, aspect-preserving projection of a surface-space region into the
/// minimap box, centered within it. `scale` is minimap-pixels per surface unit,
/// and `offset` is the top-left of the fitted region inside the box, so a surface
/// point `p` lands at minimap-local
/// `[offset[0] + (p.x - region.x) * scale, offset[1] + (p.y - region.y) * scale]`.
///
/// The Slint minimap mirrors this exact arithmetic *reactively*: during a pan or
/// a minimap drag the viewport rect (and thus the fit) shifts every frame with no
/// round-trip through Rust (the capture invariant keeps the gesture local), so the
/// transform cannot be pushed pre-computed. This helper is the unit-tested oracle
/// for that declarative mirror, the same way [`graph_wire_segment`] mirrors the
/// wire overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct MinimapTransform {
    pub(crate) region: GraphRect,
    pub(crate) scale: f32,
    pub(crate) offset: [f32; 2],
}

/// The surface-space region a minimap frames: the union of the graph's content
/// bounds and the current viewport rect, so both the whole graph and where the
/// user is currently looking stay visible. A zero-size `content` rect is the
/// empty-graph sentinel and drops out, leaving the viewport rect to fill the box.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn minimap_fit_region(content: GraphRect, viewport: GraphRect) -> GraphRect {
    if content.width <= 0.0 || content.height <= 0.0 {
        return viewport;
    }
    let min_x = content.x.min(viewport.x);
    let min_y = content.y.min(viewport.y);
    let max_x = (content.x + content.width).max(viewport.x + viewport.width);
    let max_y = (content.y + content.height).max(viewport.y + viewport.height);
    GraphRect {
        x: min_x,
        y: min_y,
        width: max_x - min_x,
        height: max_y - min_y,
    }
}

/// Fit `region` into a `box_size` (`[width, height]`) minimap. See
/// [`MinimapTransform`]. A degenerate region yields a zero scale (the caller draws
/// nothing meaningful) rather than a division by zero.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn minimap_transform(region: GraphRect, box_size: [f32; 2]) -> MinimapTransform {
    let scale = if region.width <= 0.0 || region.height <= 0.0 {
        0.0
    } else {
        (box_size[0] / region.width).min(box_size[1] / region.height)
    };
    let offset = [
        (box_size[0] - region.width * scale) / 2.0,
        (box_size[1] - region.height * scale) / 2.0,
    ];
    MinimapTransform {
        region,
        scale,
        offset,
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
mod tests {
    use super::*;
    use acacia_graph::{GraphSourceDocument, GRAPH_SCHEMA};

    const RICH: &[u8] = include_bytes!("../../acacia-graph/tests/fixtures/rich.acaciadata");

    fn rich_graph() -> GraphDocument {
        GraphSourceDocument::parse(RICH).unwrap().into_graph()
    }

    fn create_candidates<'a>(pairs: &'a [(&'a str, &'a str)]) -> Vec<GraphCreateCandidate<'a>> {
        pairs
            .iter()
            .map(|(label, category)| GraphCreateCandidate { label, category })
            .collect()
    }

    #[test]
    fn empty_create_filter_passes_the_full_list_through_in_source_order() {
        let pairs = [
            ("Add", "Math"),
            ("Multiply", "Math"),
            ("Sample Texture 2D", "Texture"),
        ];
        let candidates = create_candidates(&pairs);
        // A truly empty filter and a whitespace-only filter both mean "no filter".
        for filter in ["", "   "] {
            assert_eq!(
                rank_graph_create_options(&candidates, filter),
                vec![0, 1, 2],
                "filter {filter:?} must pass the source list through unchanged"
            );
        }
    }

    #[test]
    fn create_rank_prefix_beats_substring_beats_category() {
        // "Map" is a prefix of "Map Range"'s label, a non-prefix substring of
        // "Remap"'s label, and only a category hit for "Add" (its "Mapping"
        // category); each candidate lands in a strictly better tier than the next,
        // so tier order overrides source order.
        let pairs = [
            ("Remap", "Math"),      // label substring
            ("Add", "Mapping"),     // category-only
            ("Map Range", "Range"), // label prefix
        ];
        let candidates = create_candidates(&pairs);
        // Prefix (index 2) first, then the label substring (index 0), then the
        // category-only hit (index 1).
        assert_eq!(rank_graph_create_options(&candidates, "Map"), vec![2, 0, 1]);
    }

    #[test]
    fn create_rank_is_case_insensitive() {
        let pairs = [("Sample Texture 2D", "Texture"), ("Add", "Math")];
        let candidates = create_candidates(&pairs);
        // Mixed-case query matches the mixed-case label + category regardless of case.
        assert_eq!(rank_graph_create_options(&candidates, "sAmPlE"), vec![0]);
        assert_eq!(rank_graph_create_options(&candidates, "TEXTURE"), vec![0]);
    }

    #[test]
    fn create_rank_preserves_source_order_within_a_tier() {
        // Three labels all starting with "co" stay in their authored order (the
        // partition is stable), and the two category-only hits keep source order too.
        let pairs = [
            ("Constant Float", "Constants"),
            ("Cosine", "Math"),
            ("Color", "Constants"),
            ("Add", "Combine"),  // category-only ("co" in "Combine")
            ("Split", "Cology"), // category-only, later in source order
        ];
        let candidates = create_candidates(&pairs);
        // Prefix tier keeps 0,1,2 in source order; category tier keeps 3 then 4.
        assert_eq!(
            rank_graph_create_options(&candidates, "co"),
            vec![0, 1, 2, 3, 4]
        );
    }

    #[test]
    fn create_rank_drops_non_matches() {
        let pairs = [("Add", "Math"), ("Multiply", "Math")];
        let candidates = create_candidates(&pairs);
        assert!(rank_graph_create_options(&candidates, "texture").is_empty());
    }

    #[test]
    fn node_property_rows_step_below_the_port_stack_in_stable_order() {
        let mut graph = rich_graph();
        {
            let node = &mut graph.nodes[0];
            node.properties.clear();
            node.properties
                .insert(DescriptorKey::new("a.one").unwrap(), GraphValue::F64(4.5));
            node.properties
                .insert(DescriptorKey::new("a.two").unwrap(), GraphValue::Bool(true));
            node.properties.insert(
                DescriptorKey::new("a.three").unwrap(),
                GraphValue::String("hi".to_string()),
            );
        }
        let node = &graph.nodes[0];
        let layout = node_layout(node, [0.0, 0.0]);
        let rows = node_property_rows(node, layout);

        // One row per property, in ascending descriptor-key order (BTreeMap order):
        // "a.one" < "a.three" < "a.two".
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows.iter()
                .map(|row| row.property.as_str())
                .collect::<Vec<_>>(),
            ["a.one", "a.three", "a.two"],
        );
        for row in &rows {
            assert_eq!(row.node, node.id);
        }

        // The first row clears the port stack: it sits at exactly the panel top
        // node_layout reserves. Consecutive rows step by one PROPERTY_ROW_HEIGHT.
        let top = property_panel_top(node);
        assert_eq!(rows[0].y, layout.y + top);
        for pair in rows.windows(2) {
            assert_eq!(pair[1].y - pair[0].y, PROPERTY_ROW_HEIGHT);
        }
        // x/width inset the node rect by 8px on each edge.
        assert_eq!(rows[0].x, layout.x + 8.0);
        assert_eq!(rows[0].width, layout.width - 16.0);
    }

    #[test]
    fn property_row_control_kind_matches_each_graph_value_kind() {
        let node = NodeId::new();
        let key = DescriptorKey::new("k.prop").unwrap();
        // The slider predicate is `(0.0..=1.0).contains`: a unit-range F64
        // (including the 0.0/1.0 bounds) is a slider; any other F64 is plain text.
        // Every non-F64 scalar is also text.
        let cases: &[(GraphValue, &str)] = &[
            (GraphValue::Bool(true), "bool"),
            (GraphValue::F64(0.5), "slider"),
            (GraphValue::F64(0.0), "slider"),
            (GraphValue::F64(1.0), "slider"),
            (GraphValue::F64(4.5), "text"),
            (GraphValue::F64(-0.25), "text"),
            (GraphValue::I64(7), "text"),
            (GraphValue::U64(9), "text"),
            (GraphValue::String("hi".to_string()), "text"),
            (
                GraphValue::Enum(DescriptorKey::new("k.mode.linear").unwrap()),
                "enum",
            ),
            (GraphValue::Vec2([1.0, 2.0]), "vector"),
            (GraphValue::Vec3([1.0, 2.0, 3.0]), "vector"),
            (GraphValue::Vec4([1.0, 2.0, 3.0, 4.0]), "vector"),
            (GraphValue::Rect([1.0, 2.0, 3.0, 4.0]), "vector"),
            (GraphValue::Color([0.1, 0.2, 0.3, 0.4]), "color"),
        ];
        for (value, expected) in cases {
            let row = classify_property_row(node, &key, value, 0.0, 0.0, 100.0);
            assert_eq!(&row.control_kind, expected, "kind for {value:?}");
        }
    }

    #[test]
    fn scalar_property_rows_carry_the_expected_value_text() {
        let node = NodeId::new();
        let key = DescriptorKey::new("k.prop").unwrap();
        // Slider and text rows carry the whole-value text `graph_value_text` renders;
        // an enum row carries the current option's short label; a bool row leaves the
        // text empty and rides `checked`.
        let slider = classify_property_row(node, &key, &GraphValue::F64(0.5), 0.0, 0.0, 100.0);
        assert_eq!(slider.value, "0.5");
        let text = classify_property_row(node, &key, &GraphValue::I64(7), 0.0, 0.0, 100.0);
        assert_eq!(text.value, "7");
        let enum_value = GraphValue::Enum(DescriptorKey::new("k.mode.linear").unwrap());
        let enum_row = classify_property_row(node, &key, &enum_value, 0.0, 0.0, 100.0);
        assert_eq!(enum_row.value, "linear");
        let toggle = classify_property_row(node, &key, &GraphValue::Bool(true), 0.0, 0.0, 100.0);
        assert!(toggle.checked);
        assert_eq!(toggle.value, "");
        // A non-color, non-multi row leaves the swatch fully transparent.
        assert_eq!(text.swatch, [0, 0, 0, 0]);
        assert!(!text.is_color);
    }

    #[test]
    fn color_property_row_carries_swatch_and_four_channels() {
        let node = NodeId::new();
        let key = DescriptorKey::new("k.tint").unwrap();
        let value = GraphValue::Color([1.0, 0.0, 0.5, 1.0]);
        let row = classify_property_row(node, &key, &value, 0.0, 0.0, 100.0);
        assert_eq!(row.control_kind, "color");
        assert!(row.is_color);
        assert_eq!(row.component_count, 4);
        // Non-transparent swatch, quantized by `swatch_rgba`: r=255, g=0,
        // b=128 (0.5 rounds up), a=255.
        assert_eq!(row.swatch, [255, 0, 128, 255]);
        assert_ne!(row.swatch[3], 0);
        // The four channel texts match component_values exactly.
        let channels = component_values(&value).unwrap();
        assert_eq!(row.value_x, channels[0].to_string());
        assert_eq!(row.value_y, channels[1].to_string());
        assert_eq!(row.value_z, channels[2].to_string());
        assert_eq!(row.value_w, channels[3].to_string());
    }

    #[test]
    fn vector_property_row_channels_round_trip_through_the_component_setter() {
        let node = NodeId::new();
        let key = DescriptorKey::new("k.offset").unwrap();
        let components = [1.5f64, -2.0, 3.25];
        let value = GraphValue::Vec3(components);
        let row = classify_property_row(node, &key, &value, 0.0, 0.0, 100.0);
        assert_eq!(row.control_kind, "vector");
        assert_eq!(row.component_count, 3);
        assert!(!row.is_color);
        // A Vec3 fills three channel texts and leaves the fourth empty.
        assert_eq!(row.value_w, "");
        // Each channel text parses back to its exact component via the same
        // `text.trim().parse::<f64>()` the by-text component setter
        // (`parse_graph_value_component_text`) uses, so an untouched field commits
        // an unchanged value.
        for (text, expected) in [&row.value_x, &row.value_y, &row.value_z]
            .into_iter()
            .zip(components)
        {
            assert_eq!(text.trim().parse::<f64>().unwrap(), expected);
        }
    }

    #[test]
    fn projection_property_rows_span_every_node_in_ascending_node_order() {
        let mut graph = rich_graph();
        assert!(graph.nodes.len() >= 2, "fixture needs multiple nodes");
        for node in &mut graph.nodes {
            node.properties.clear();
            node.properties
                .insert(DescriptorKey::new("k.value").unwrap(), GraphValue::F64(0.5));
        }
        let projection = GraphProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();
        // One row per node property, ordered ascending by node id (nodes are
        // id-sorted before projection) then property index -- the same ordering the
        // other row vectors carry.
        assert_eq!(projection.properties.len(), graph.nodes.len());
        let mut expected_ids = graph.nodes.iter().map(|node| node.id).collect::<Vec<_>>();
        expected_ids.sort();
        assert_eq!(
            projection
                .properties
                .iter()
                .map(|row| row.node)
                .collect::<Vec<_>>(),
            expected_ids,
        );
    }

    #[test]
    fn node_projection_slices_partition_the_port_and_property_vectors() {
        let mut graph = rich_graph();
        assert!(graph.nodes.len() >= 2, "fixture needs multiple nodes");
        // Seed exactly one property on every node so the property slices are exercised
        // deterministically (the raw fixture nodes carry an uneven property count); the
        // ports come from the fixture as-is.
        for node in &mut graph.nodes {
            node.properties.clear();
            node.properties
                .insert(DescriptorKey::new("k.value").unwrap(), GraphValue::F64(0.5));
        }
        let projection = GraphProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();

        // The per-node port/property slices tile each flat vector exactly -- the
        // contract the Slint node subtree relies on to render exactly its own rows by
        // index range (graph-port-rows[port-start + i]).
        let mut port_cursor = 0usize;
        let mut prop_cursor = 0usize;
        for node in &projection.nodes {
            // Contiguous and in node order: each slice starts where the previous ended
            // (the first at 0).
            assert_eq!(
                node.port_start, port_cursor,
                "port slices must be contiguous"
            );
            assert_eq!(
                node.prop_start, prop_cursor,
                "property slices must be contiguous"
            );
            // Every row inside a node's slice carries that node's id.
            for port in &projection.ports[node.port_start..node.port_start + node.port_count] {
                assert_eq!(
                    port.node, node.id,
                    "a port in a node's slice must carry its id"
                );
            }
            for prop in &projection.properties[node.prop_start..node.prop_start + node.prop_count] {
                assert_eq!(
                    prop.node, node.id,
                    "a property in a node's slice must carry its id"
                );
            }
            port_cursor += node.port_count;
            prop_cursor += node.prop_count;
        }
        // The slices cover each flat vector with nothing left over: the last slice's
        // end is exactly the vector length, and the counts sum to the totals.
        assert_eq!(
            port_cursor,
            projection.ports.len(),
            "port slices must cover the vector"
        );
        assert_eq!(
            prop_cursor,
            projection.properties.len(),
            "property slices must cover the vector"
        );
        assert_eq!(
            projection.properties.len(),
            projection.nodes.len(),
            "one seeded property per node"
        );
        assert!(!projection.ports.is_empty(), "fixture must exercise ports");
    }

    #[test]
    fn projection_is_stable_when_source_node_and_edge_order_changes() {
        let graph = rich_graph();
        let first = GraphProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();
        let mut reordered = graph;
        reordered.nodes.reverse();
        reordered.edges.reverse();
        let second = GraphProjector::default()
            .project(&reordered, &HashSet::new())
            .unwrap();
        // Every row vector is id-sorted before projection, so permuting the source
        // order leaves the projected geometry identical element for element.
        assert_eq!(first.nodes, second.nodes);
        assert_eq!(first.ports, second.ports);
        assert_eq!(first.wires, second.wires);
        assert_eq!(first.groups, second.groups);
        assert_eq!(first.notes, second.notes);
        assert_eq!(first.properties, second.properties);
        assert_eq!(first.element_rects, second.element_rects);
    }

    #[test]
    fn projection_fixture_is_the_strict_graph_envelope() {
        let source = String::from_utf8(RICH.to_vec()).unwrap();
        assert!(source.contains(&format!("schema = \"{GRAPH_SCHEMA}\"")));
    }

    #[test]
    fn edge_geometry_is_addressable_by_stable_edge_id() {
        let graph = rich_graph();
        let edge: EdgeId = graph.edges[0].id;
        let projection = GraphProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();
        assert!(projection
            .element_rects
            .contains_key(&GraphElementId::Edge(edge)));
    }

    #[test]
    fn manipulator_rows_share_ids_and_geometry_with_the_projection() {
        let graph = rich_graph();
        let selected = HashSet::from([
            GraphElementId::Node(graph.nodes[0].id),
            GraphElementId::Port(graph.nodes[0].ports[0].id),
            GraphElementId::Edge(graph.edges[0].id),
            GraphElementId::Group(graph.groups[0].id),
            GraphElementId::Note(graph.notes[0].id),
        ]);
        let projection = GraphProjector::default()
            .project(&graph, &selected)
            .unwrap();

        assert_eq!(projection.nodes.len(), graph.nodes.len());
        assert_eq!(projection.ports.len(), 3);
        assert_eq!(projection.wires.len(), graph.edges.len());
        assert_eq!(projection.groups.len(), graph.groups.len());
        assert_eq!(projection.notes.len(), graph.notes.len());
        assert!(projection.nodes.iter().any(|row| row.selected));
        assert!(projection.ports.iter().any(|row| row.selected));
        assert!(projection.wires.iter().any(|row| row.selected));
        assert!(projection.groups.iter().any(|row| row.selected));
        assert!(projection.notes.iter().any(|row| row.selected));

        for node in &projection.nodes {
            assert_eq!(
                projection.element_rects[&GraphElementId::Node(node.id)],
                node.rect
            );
        }
        for port in &projection.ports {
            assert_eq!(
                projection.element_rects[&GraphElementId::Port(port.id)],
                port.rect
            );
            assert_eq!(projection.port_anchors[&port.id], port.anchor);
        }
    }

    #[test]
    fn cubic_wire_hit_test_selects_nearby_wire_only() {
        let graph = rich_graph();
        let projection = GraphProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();
        let wire = &projection.wires[0];
        let tangent = ((wire.end[0] - wire.start[0]).abs() * 0.5).clamp(48.0, 180.0);
        let midpoint = cubic_point(
            wire.start,
            [wire.start[0] + tangent, wire.start[1]],
            [wire.end[0] - tangent, wire.end[1]],
            wire.end,
            0.5,
        );
        assert_eq!(
            graph_wire_at(&projection.wires, midpoint, 6.0),
            Some(wire.id)
        );
        assert_eq!(
            graph_wire_at(&projection.wires, [midpoint[0], midpoint[1] + 40.0], 6.0),
            None
        );
    }

    #[test]
    fn port_tint_is_deterministic_and_muted() {
        let graph = rich_graph();
        let key = graph.nodes[0].ports[0].data_type.key.clone();
        // Stable across calls (hand-rolled FNV-1a, not a randomized hasher)...
        assert_eq!(port_tint(&key), port_tint(&key));
        // ...and every resolved tint is one of the eight curated hues.
        for node in &graph.nodes {
            for port in &node.ports {
                assert!(TINT_PALETTE.contains(&port_tint(&port.data_type.key)));
            }
        }
        let other = DescriptorKey::new("acacia.graph.vector3").unwrap();
        assert!(TINT_PALETTE.contains(&port_tint(&other)));
    }

    #[test]
    fn wire_inherits_source_port_tint() {
        let mut graph = rich_graph();
        let edge_id = graph.edges[0].id;
        let to_port = graph.edges[0].to.port.unwrap();
        let from_port = graph.edges[0].from.port.unwrap();
        let source_tint = port_tint(&graph.port(from_port).unwrap().1.data_type.key);

        // Retint the destination to a type that hashes to a different palette
        // entry, so the assertion pins the SOURCE tint rather than the
        // equal-by-default float tint shared by both endpoints in the fixture.
        let contrast = (0u32..)
            .map(|n| DescriptorKey::new(format!("acacia.graph.contrast.{n}")).unwrap())
            .find(|key| port_tint(key) != source_tint)
            .unwrap();
        for node in &mut graph.nodes {
            for port in &mut node.ports {
                if port.id == to_port {
                    port.data_type = acacia_graph::descriptor(contrast.as_str()).unwrap();
                }
            }
        }

        let projection = GraphProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();
        let wire = projection
            .wires
            .iter()
            .find(|wire| wire.id == edge_id)
            .unwrap();
        assert_eq!(wire.tint, source_tint);
        assert_ne!(wire.tint, port_tint(&contrast));
    }

    #[test]
    fn connected_ports_marked_and_stable() {
        let graph = rich_graph();
        let first = GraphProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();

        // The fixture wires one output into one input and leaves a second output
        // unconnected, so both branches of the flag are exercised.
        assert!(first.ports.iter().any(|port| port.connected));
        assert!(first.ports.iter().any(|port| !port.connected));

        // Permuting source node/edge order must not change any connected flag.
        let mut reordered = graph;
        reordered.nodes.reverse();
        reordered.edges.reverse();
        let second = GraphProjector::default()
            .project(&reordered, &HashSet::new())
            .unwrap();

        let flags = |projection: &GraphProjection| {
            let mut rows = projection
                .ports
                .iter()
                .map(|port| (port.id, port.connected))
                .collect::<Vec<_>>();
            rows.sort_by_key(|(id, _)| *id);
            rows
        };
        assert_eq!(flags(&first), flags(&second));
        assert_eq!(first.ports, second.ports);
    }

    #[test]
    fn graph_hit_at_orders_port_over_node_over_wire_and_reports_empty() {
        let graph = rich_graph();
        let projection = GraphProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();
        let mut rects = projection.element_rects.clone();
        let wires = projection.wires.clone();

        // Empty space far from every rect and wire.
        let empty = graph_hit_at(&rects, &wires, [-10_000.0, -10_000.0]);
        assert_eq!(empty.kind, "");
        assert_eq!(empty.id, "");

        // A wire midpoint hits the edge when nothing else covers it.
        let wire = &wires[0];
        let tangent = ((wire.end[0] - wire.start[0]).abs() * 0.5).clamp(48.0, 180.0);
        let midpoint = cubic_point(
            wire.start,
            [wire.start[0] + tangent, wire.start[1]],
            [wire.end[0] - tangent, wire.end[1]],
            wire.end,
            0.5,
        );
        let edge_hit = graph_hit_at(&rects, &wires, midpoint);
        assert_eq!(edge_hit.kind, "edge");
        assert_eq!(edge_hit.id, wire.id.to_string());

        // A node rect covering that same midpoint outranks the wire behind it.
        let node_id = graph.nodes[0].id;
        rects.insert(
            GraphElementId::Node(node_id),
            GraphRect {
                x: midpoint[0] - 20.0,
                y: midpoint[1] - 20.0,
                width: 40.0,
                height: 40.0,
            },
        );
        let node_hit = graph_hit_at(&rects, &wires, midpoint);
        assert_eq!(node_hit.kind, "node");
        assert_eq!(node_hit.id, node_id.to_string());

        // A port rect at the same point outranks the node it straddles.
        let port_id = graph.nodes[0].ports[0].id;
        rects.insert(
            GraphElementId::Port(port_id),
            GraphRect {
                x: midpoint[0] - 6.0,
                y: midpoint[1] - 6.0,
                width: 12.0,
                height: 12.0,
            },
        );
        let port_hit = graph_hit_at(&rects, &wires, midpoint);
        assert_eq!(port_hit.kind, "port");
        assert_eq!(port_hit.id, port_id.to_string());
    }

    #[test]
    fn graph_hit_at_treats_rect_edges_as_inside() {
        let node_id = rich_graph().nodes[0].id;
        let mut rects = BTreeMap::new();
        rects.insert(
            GraphElementId::Node(node_id),
            GraphRect {
                x: 100.0,
                y: 100.0,
                width: 40.0,
                height: 20.0,
            },
        );
        let wires: Vec<GraphWireProjection> = Vec::new();

        // Both corners are inclusive; a hair past the far corner is outside.
        assert_eq!(graph_hit_at(&rects, &wires, [100.0, 100.0]).kind, "node");
        assert_eq!(graph_hit_at(&rects, &wires, [140.0, 120.0]).kind, "node");
        assert_eq!(graph_hit_at(&rects, &wires, [140.01, 120.0]).kind, "");
    }

    #[test]
    fn graph_hit_at_falls_through_to_group_then_note() {
        let graph = rich_graph();
        let group_id = graph.groups[0].id;
        let note_id = graph.notes[0].id;
        let wires: Vec<GraphWireProjection> = Vec::new();

        // A bare group rect classifies as a group.
        let mut rects = BTreeMap::new();
        rects.insert(
            GraphElementId::Group(group_id),
            GraphRect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 100.0,
            },
        );
        let group_hit = graph_hit_at(&rects, &wires, [50.0, 50.0]);
        assert_eq!(group_hit.kind, "group");
        assert_eq!(group_hit.id, group_id.to_string());

        // A note away from the group classifies as a note.
        rects.insert(
            GraphElementId::Note(note_id),
            GraphRect {
                x: 200.0,
                y: 200.0,
                width: 20.0,
                height: 20.0,
            },
        );
        let note_hit = graph_hit_at(&rects, &wires, [205.0, 205.0]);
        assert_eq!(note_hit.kind, "note");
        assert_eq!(note_hit.id, note_id.to_string());
    }

    #[test]
    fn graph_hit_at_resolves_overlapping_nodes_to_topmost() {
        use uuid::Uuid;

        // Two nodes covering a shared point. The greater id is pushed last to
        // the Slint model and painted on top, so a click in the overlap must
        // land on it -- not on the smaller-id node buried underneath. Ids are
        // pinned so `front > behind` is guaranteed regardless of `NodeId::new`.
        let behind = NodeId::from_uuid(Uuid::from_u128(1));
        let front = NodeId::from_uuid(Uuid::from_u128(2));
        assert!(front > behind, "front must sort after behind");

        let overlap = GraphRect {
            x: 100.0,
            y: 100.0,
            width: 60.0,
            height: 40.0,
        };
        let mut rects = BTreeMap::new();
        rects.insert(GraphElementId::Node(behind), overlap);
        rects.insert(GraphElementId::Node(front), overlap);
        let wires: Vec<GraphWireProjection> = Vec::new();

        let hit = graph_hit_at(&rects, &wires, [120.0, 120.0]);
        assert_eq!(hit.kind, "node");
        assert_eq!(
            hit.id,
            front.to_string(),
            "overlap must resolve to the topmost (greatest-id) node, not the one below"
        );
    }

    #[test]
    fn graph_elements_in_rect_selects_top_level_and_excludes_ports_and_edges() {
        let graph = rich_graph();
        let node_id = graph.nodes[0].id;
        let port_id = graph.nodes[0].ports[0].id;
        let group_id = graph.groups[0].id;
        let note_id = graph.notes[0].id;
        let edge_id = graph.edges[0].id;

        let mut rects = BTreeMap::new();
        rects.insert(
            GraphElementId::Node(node_id),
            GraphRect {
                x: 100.0,
                y: 100.0,
                width: 40.0,
                height: 20.0,
            },
        );
        // A port nested inside the node's rect.
        rects.insert(
            GraphElementId::Port(port_id),
            GraphRect {
                x: 110.0,
                y: 105.0,
                width: 12.0,
                height: 12.0,
            },
        );
        rects.insert(
            GraphElementId::Group(group_id),
            GraphRect {
                x: 300.0,
                y: 300.0,
                width: 80.0,
                height: 80.0,
            },
        );
        rects.insert(
            GraphElementId::Note(note_id),
            GraphRect {
                x: 500.0,
                y: 500.0,
                width: 30.0,
                height: 30.0,
            },
        );
        // A wire's loose bounding box that spans well beyond the node.
        rects.insert(
            GraphElementId::Edge(edge_id),
            GraphRect {
                x: 100.0,
                y: 100.0,
                width: 500.0,
                height: 500.0,
            },
        );

        // A band over the node selects the node but not the port nested inside it,
        // nor the edge whose bounding box also covers the band.
        let node_band = GraphRect {
            x: 90.0,
            y: 90.0,
            width: 60.0,
            height: 40.0,
        };
        assert_eq!(
            graph_elements_in_rect(&rects, node_band),
            vec![GraphElementId::Node(node_id)]
        );

        // A band spanning every rect selects only the node, group and note, in
        // stable id order (the BTreeMap key order).
        let all_band = GraphRect {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let mut expected = vec![
            GraphElementId::Node(node_id),
            GraphElementId::Group(group_id),
            GraphElementId::Note(note_id),
        ];
        expected.sort();
        assert_eq!(graph_elements_in_rect(&rects, all_band), expected);

        // A band far from every rect selects nothing.
        let empty_band = GraphRect {
            x: -1000.0,
            y: -1000.0,
            width: 10.0,
            height: 10.0,
        };
        assert!(graph_elements_in_rect(&rects, empty_band).is_empty());
    }

    #[test]
    fn graph_elements_in_rect_counts_edge_touching_as_intersecting() {
        let node_id = rich_graph().nodes[0].id;
        let mut rects = BTreeMap::new();
        rects.insert(
            GraphElementId::Node(node_id),
            GraphRect {
                x: 100.0,
                y: 100.0,
                width: 40.0,
                height: 20.0,
            },
        );

        // A band whose right edge exactly meets the node's left edge counts as an
        // intersection (inclusive, matching rect_contains's boundary handling).
        let touching = GraphRect {
            x: 60.0,
            y: 100.0,
            width: 40.0,
            height: 20.0,
        };
        assert_eq!(
            graph_elements_in_rect(&rects, touching),
            vec![GraphElementId::Node(node_id)]
        );

        // A hair short of touching selects nothing.
        let apart = GraphRect {
            x: 60.0,
            y: 100.0,
            width: 39.99,
            height: 20.0,
        };
        assert!(graph_elements_in_rect(&rects, apart).is_empty());
    }

    fn rect(x: f32, y: f32, width: f32, height: f32) -> GraphRect {
        GraphRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn minimap_fit_region_unions_content_and_viewport() {
        // Content sits up-left of a viewport down-right of it; the framed region
        // is the tight union of both, so the whole graph and where you're looking
        // both stay on the map.
        let content = rect(-100.0, -50.0, 200.0, 100.0);
        let viewport = rect(0.0, 0.0, 400.0, 300.0);
        // Union spans x [-100, 400] (width 500) and y [-50, 300] (height 350).
        assert_eq!(
            minimap_fit_region(content, viewport),
            rect(-100.0, -50.0, 500.0, 350.0)
        );
    }

    #[test]
    fn minimap_fit_region_ignores_empty_content_sentinel() {
        // The empty-graph sentinel (zero-size content) drops out entirely: the
        // map frames the viewport rect alone.
        let viewport = rect(10.0, 20.0, 300.0, 200.0);
        assert_eq!(
            minimap_fit_region(rect(0.0, 0.0, 0.0, 0.0), viewport),
            viewport
        );
    }

    #[test]
    fn minimap_transform_fits_uniformly_and_preserves_aspect() {
        // A 400x100 region in a 160x108 box is width-bound: scale = 160/400 =
        // 0.4 on BOTH axes (aspect preserved), and the 40px-tall projection is
        // centered vertically -> offset y = (108 - 40) / 2 = 34.
        let t = minimap_transform(rect(0.0, 0.0, 400.0, 100.0), [160.0, 108.0]);
        assert!((t.scale - 0.4).abs() < 1e-6);
        assert!((t.offset[0] - 0.0).abs() < 1e-6);
        assert!((t.offset[1] - 34.0).abs() < 1e-6);
    }

    #[test]
    fn minimap_transform_maps_region_corners_into_the_box() {
        // With the fit above, the region's far corner projects to its scaled
        // extent inside the centered box: x hits the full 160 width, y lands at
        // the centered bottom of the 40px projection.
        let region = rect(0.0, 0.0, 400.0, 100.0);
        let t = minimap_transform(region, [160.0, 108.0]);
        let map = |p: [f32; 2]| {
            [
                t.offset[0] + (p[0] - region.x) * t.scale,
                t.offset[1] + (p[1] - region.y) * t.scale,
            ]
        };
        let top_left = map([region.x, region.y]);
        assert!((top_left[0] - 0.0).abs() < 1e-6);
        assert!((top_left[1] - 34.0).abs() < 1e-6);
        let bottom_right = map([region.x + region.width, region.y + region.height]);
        assert!((bottom_right[0] - 160.0).abs() < 1e-6);
        assert!((bottom_right[1] - 74.0).abs() < 1e-6);
    }

    #[test]
    fn minimap_transform_degenerate_region_has_zero_scale() {
        // A zero-area region cannot be fitted; scale collapses to zero rather
        // than dividing by zero, and the whole box is "offset" (nothing drawn).
        let t = minimap_transform(rect(5.0, 5.0, 0.0, 0.0), [160.0, 108.0]);
        assert_eq!(t.scale, 0.0);
        assert!((t.offset[0] - 80.0).abs() < 1e-6);
        assert!((t.offset[1] - 54.0).abs() < 1e-6);
    }

    #[test]
    fn graph_drag_snap_rounds_to_grid_without_alignment() {
        // A lone element with nothing to align against rounds both axes to the
        // 8px grid: 11 -> 8 (1.375 rounds to 1) and 5 -> 8 (0.625 rounds to 1).
        let dragged = GraphElementId::Node(rich_graph().nodes[0].id);
        let mut rects = BTreeMap::new();
        rects.insert(dragged, rect(0.0, 0.0, 100.0, 40.0));

        let snap = graph_drag_snap(&rects, dragged, [11.0, 5.0], 8.0, 6.0);
        assert_eq!(snap.position, [8.0, 8.0]);
        assert!(snap.guides.is_empty());
    }

    #[test]
    fn graph_drag_snap_alignment_beats_grid_on_x() {
        let graph = rich_graph();
        let dragged = GraphElementId::Node(graph.nodes[0].id);
        let other = GraphElementId::Group(graph.groups[0].id);
        let mut rects = BTreeMap::new();
        rects.insert(dragged, rect(0.0, 0.0, 100.0, 40.0));
        // Other's left edge sits 5px right of the dragged left at the desired x
        // (300, itself an exact grid multiple), so grid alone would keep 300 --
        // alignment must override to 305 and emit a single vertical guide.
        rects.insert(other, rect(305.0, 600.0, 100.0, 40.0));

        let snap = graph_drag_snap(&rects, dragged, [300.0, 5.0], 8.0, 6.0);
        assert_eq!(snap.position[0], 305.0);
        assert_eq!(snap.position[1], 8.0); // y has no match -> grid: 5 -> 8.
        assert_eq!(snap.guides.len(), 1);
        assert_eq!(snap.guides[0].orientation, "vertical");
        assert_eq!(snap.guides[0].position, 305.0);
    }

    #[test]
    fn graph_drag_snap_axes_resolve_independently() {
        let graph = rich_graph();
        let dragged = GraphElementId::Node(graph.nodes[0].id);
        let x_match = GraphElementId::Group(graph.groups[0].id);
        let y_match = GraphElementId::Note(graph.notes[0].id);
        let mut rects = BTreeMap::new();
        rects.insert(dragged, rect(0.0, 0.0, 100.0, 40.0));
        // One element aligns only in x (left edge 305 near desired left 300), a
        // different one aligns only in y (top 62 near desired top 60). Each axis
        // snaps to its own match: x -> 305 (grid would be 304), y -> 62 (grid 64).
        rects.insert(x_match, rect(305.0, 900.0, 60.0, 60.0));
        rects.insert(y_match, rect(-900.0, 62.0, 40.0, 40.0));

        let snap = graph_drag_snap(&rects, dragged, [300.0, 60.0], 8.0, 6.0);
        assert_eq!(snap.position, [305.0, 62.0]);
        assert_eq!(snap.guides.len(), 2);
        assert!(snap.guides.iter().any(|g| g.orientation == "vertical"));
        assert!(snap.guides.iter().any(|g| g.orientation == "horizontal"));
    }

    #[test]
    fn graph_drag_snap_guide_span_covers_both_rects() {
        let graph = rich_graph();
        let dragged = GraphElementId::Node(graph.nodes[0].id);
        let other = GraphElementId::Group(graph.groups[0].id);
        let mut rects = BTreeMap::new();
        rects.insert(dragged, rect(0.0, 0.0, 100.0, 40.0));
        // Left edges align (2px apart) but the other rect sits far below in y, so
        // the vertical guide must stretch from the dragged top (0) to the other's
        // bottom (360) to visibly connect them.
        rects.insert(other, rect(2.0, 300.0, 100.0, 60.0));

        let snap = graph_drag_snap(&rects, dragged, [0.0, 0.0], 8.0, 6.0);
        assert_eq!(snap.position[0], 2.0);
        let guide = snap
            .guides
            .iter()
            .find(|g| g.orientation == "vertical")
            .expect("a vertical alignment guide");
        assert_eq!(guide.position, 2.0);
        assert_eq!(guide.span_from, 0.0);
        assert_eq!(guide.span_to, 360.0);
    }

    #[test]
    fn graph_drag_snap_excludes_the_dragged_element() {
        let dragged = GraphElementId::Node(rich_graph().nodes[0].id);
        let mut rects = BTreeMap::new();
        // The dragged rect's own left edge (200) is within threshold of the
        // desired left (205); if self-alignment were not excluded x would latch to
        // 200. With it excluded there is no other element, so x grid-snaps 205 ->
        // 208 and no guide is drawn.
        rects.insert(dragged, rect(200.0, 0.0, 100.0, 40.0));

        let snap = graph_drag_snap(&rects, dragged, [205.0, 0.0], 8.0, 6.0);
        assert_eq!(snap.position[0], 208.0);
        assert!(snap.guides.is_empty());
    }

    #[test]
    fn graph_drag_snap_threshold_boundary_is_inclusive() {
        let graph = rich_graph();
        let dragged = GraphElementId::Node(graph.nodes[0].id);
        let other = GraphElementId::Group(graph.groups[0].id);
        let mut rects = BTreeMap::new();
        rects.insert(dragged, rect(0.0, 0.0, 100.0, 40.0));
        // Other's left edge sits exactly `threshold` (6) from the dragged left at
        // the desired x, and far away in y.
        rects.insert(other, rect(6.0, 500.0, 100.0, 40.0));

        // Exactly at the threshold: inclusive, so x snaps to the alignment.
        let at = graph_drag_snap(&rects, dragged, [0.0, 0.0], 8.0, 6.0);
        assert_eq!(at.position[0], 6.0);
        assert_eq!(
            at.guides
                .iter()
                .filter(|g| g.orientation == "vertical")
                .count(),
            1
        );

        // One pixel further out (distance 7): no alignment, x grid-snaps -1 -> 0.
        let past = graph_drag_snap(&rects, dragged, [-1.0, 0.0], 8.0, 6.0);
        assert_eq!(past.position[0], 0.0);
        assert!(past.guides.iter().all(|g| g.orientation != "vertical"));
    }
}
