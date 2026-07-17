//! Editor-only projection of an authored Graph model into ordinary Acacia HTML.
//!
//! Graph semantics are expressed through `data-graph-role` and stable
//! `data-acacia-id` attributes. Providers may use any element accepted by the
//! UI document parser; there is deliberately no runtime `<graph-node>` widget
//! or source-mutation surface.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use acacia_editor::ui_document::{
    embedded_style_blocks, parse_ui_document, render_ui_element, UiDocumentElement,
};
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

// Multi-component property fields tile the same span a single `.graph-field`
// occupies, side by side inside the one 30px property row. `LEFT`/`RIGHT` mirror
// the single-field span for the default node (`.graph-field` left:86px; right:0
// inside a `NODE_WIDTH - 16` properties panel), so a Vec/Color/Rect row keeps the
// exact geometry of a scalar row. Fixed px (rather than the scalar's `right:0`)
// keeps the sub-fields an even grid; an authored-size node still lays them out
// against the default span.
const COMPONENT_FIELD_LEFT: f32 = 86.0;
const COMPONENT_FIELD_RIGHT: f32 = NODE_WIDTH - 16.0;
const COMPONENT_FIELD_GAP: f32 = 2.0;
const COMPONENT_SWATCH_WIDTH: f32 = 14.0;
const COMPONENT_SWATCH_GAP: f32 = 4.0;

/// Editor theme hexes mirrored into the projected HTML surface. Each constant is
/// the exact value of the matching Slint `Theme` token in `ui/theme.slint`;
/// `graph_css_tokens_match_editor_theme` pins the two sides together so neither
/// can drift without the other.
mod tok {
    pub const WINDOW_BG: &str = "#050505";
    pub const PANEL_BG: &str = "#0a0a0a";
    pub const HEADER_BG: &str = "#111111";
    pub const BORDER: &str = "#343434";
    pub const SOFT_BORDER: &str = "#202020";
    pub const LOUD_BORDER: &str = "#505050";
    pub const FIELD_BG: &str = "#0c0c0c";
    pub const TEXT: &str = "#eeeeee";
    pub const DIM_TEXT: &str = "#9a9a9a";
    pub const ACCENT: &str = "#ffffff";
    pub const HOVER_BG: &str = "#181818";
    // Group cards use the toolbar surface tint (`Theme.toolbar-bg`).
    pub const GROUP_BG: &str = "#080808";
}

/// Exact editor theme values mirrored into the HTML surface. These are kept in
/// one string so the rendered nodes and surrounding Slint dock use the same
/// visual language: near-black flat surfaces, one-pixel neutral borders, 2px
/// corners, compact spacing, and a monochrome accent. Every hex is assembled
/// from `tok::*` so no color can diverge from the Slint theme unnoticed.
static GRAPH_EDITOR_CSS: LazyLock<String> = LazyLock::new(|| {
    format!(
        r#"
html, body {{ width: 100%; height: 100%; margin: 0; padding: 0; overflow: hidden; background-color: {window_bg}; color: {text}; font-family: "JetBrains Mono"; font-size: 11px; }}
.graph-root {{ position: relative; width: 100%; height: 100%; background-color: {window_bg}; }}
.graph-node {{ position: absolute; width: 216px; min-height: 74px; overflow: visible; background-color: {panel_bg}; border-width: 1px; border-color: {border}; border-radius: 2px; color: {text}; box-shadow: 0 3px 8px rgba(0, 0, 0, 0.7); }}
.graph-node:hover {{ border-color: {loud_border}; }}
.graph-node.selected {{ border-color: {accent}; }}
.graph-node-header {{ position: absolute; left: 0; top: 0; width: 100%; height: 28px; padding-left: 8px; padding-right: 8px; background-color: {header_bg}; border-bottom-width: 1px; border-bottom-color: {border}; color: {text}; font-size: 11px; display: flex; align-items: center; justify-content: space-between; }}
.graph-node-title {{ color: {text}; font-size: 11px; font-weight: 700; }}
.graph-node-kind {{ color: {dim_text}; font-size: 10px; font-weight: 400; text-align: right; }}
.graph-port {{ position: absolute; width: 12px; height: 12px; padding: 0; background-color: {field_bg}; border-width: 1px; border-color: {dim_text}; border-radius: 6px; }}
.graph-port:hover {{ background-color: {hover_bg}; border-color: {text}; }}
.graph-port.input {{ left: -7px; }}
.graph-port.output {{ right: -7px; }}
.graph-port.connected {{ background-color: {text}; }}
.graph-port-label {{ position: absolute; height: 20px; color: {dim_text}; font-size: 10px; }}
.graph-port-label.input {{ left: 10px; text-align: left; }}
.graph-port-label.output {{ right: 10px; text-align: right; }}
.graph-properties {{ position: absolute; left: 8px; right: 8px; border-top-width: 1px; border-top-color: {soft_border}; }}
.graph-property {{ position: relative; width: 100%; height: 30px; border-bottom-width: 1px; border-bottom-color: {soft_border}; }}
.graph-property-label {{ position: absolute; left: 0; top: 0; width: 82px; height: 100%; color: {dim_text}; font-size: 10px; }}
.graph-field {{ position: absolute; left: 86px; right: 0; top: 4px; height: 22px; background-color: {field_bg}; border-width: 1px; border-color: {border}; border-radius: 2px; color: {text}; font-family: "JetBrains Mono"; font-size: 10px; }}
.graph-field:hover {{ background-color: {hover_bg}; border-color: {loud_border}; }}
.graph-enum-field {{ padding-left: 6px; padding-right: 6px; text-align: left; }}
.graph-component-field {{ position: absolute; top: 4px; height: 22px; background-color: {field_bg}; border-width: 1px; border-color: {border}; border-radius: 2px; color: {text}; font-family: "JetBrains Mono"; font-size: 10px; text-align: center; }}
.graph-component-field:hover {{ background-color: {hover_bg}; border-color: {loud_border}; }}
.graph-swatch {{ position: absolute; top: 6px; width: 14px; height: 18px; background-color: {field_bg}; border-width: 1px; border-color: {loud_border}; border-radius: 2px; }}
.graph-note {{ position: absolute; overflow: hidden; padding: 8px; background-color: {header_bg}; border-width: 1px; border-color: {loud_border}; border-radius: 2px; color: {text}; }}
.graph-note-title {{ color: {text}; font-size: 11px; font-weight: 700; }}
.graph-note-body {{ color: {dim_text}; font-size: 10px; line-height: 1.4; }}
.graph-group {{ position: absolute; background-color: {group_bg}; border-width: 1px; border-color: {border}; border-radius: 2px; color: {dim_text}; }}
.graph-group-bar {{ position: absolute; left: 0; top: 0; width: 100%; height: 20px; background-color: {panel_bg}; border-bottom-width: 1px; border-bottom-color: {soft_border}; color: {dim_text}; font-size: 10px; }}
.graph-empty {{ position: absolute; left: 0; right: 0; top: 44%; text-align: center; color: {dim_text}; font-size: 11px; }}
"#,
        window_bg = tok::WINDOW_BG,
        panel_bg = tok::PANEL_BG,
        header_bg = tok::HEADER_BG,
        border = tok::BORDER,
        soft_border = tok::SOFT_BORDER,
        loud_border = tok::LOUD_BORDER,
        field_bg = tok::FIELD_BG,
        text = tok::TEXT,
        dim_text = tok::DIM_TEXT,
        accent = tok::ACCENT,
        hover_bg = tok::HOVER_BG,
        group_bg = tok::GROUP_BG,
    )
});

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GraphRect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// Geometry and labels the Slint shell needs for hit targets and lightweight
/// overlays around the actual HTML-rendered graph surface. These rows never
/// become an alternate authoring model: their stable ids and coordinates are
/// derived from the `GraphDocument` on every projection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GraphNodeProjection {
    pub(crate) id: NodeId,
    pub(crate) title: String,
    pub(crate) kind: String,
    pub(crate) rect: GraphRect,
    pub(crate) selected: bool,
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
    /// order-independent set so the projected markup stays stable.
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
/// surface-space geometry instead of hanging off its node. Classification and
/// value text reuse the same predicates and formatting the HTML `property_row`
/// emitter uses, so the two surfaces agree (and the by-text setters parse the
/// value strings back). This commit only builds the model; nothing renders it.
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
    /// unless the row is a color. Same clamp/round as `color_swatch_hex`.
    pub(crate) swatch: [u8; 4],
    pub(crate) is_color: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct GraphHtmlProjection {
    pub(crate) markup: String,
    pub(crate) surface_size: [u32; 2],
    pub(crate) origin: [f32; 2],
    pub(crate) element_rects: BTreeMap<GraphElementId, GraphRect>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) port_anchors: BTreeMap<PortId, [f32; 2]>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) wire_path: String,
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

pub(crate) struct GraphNodeViewContext<'a> {
    pub(crate) node: &'a GraphNode,
    pub(crate) position: [f32; 2],
    pub(crate) size: [f32; 2],
    pub(crate) selected: bool,
    /// Ports (across the whole document) that terminate at least one edge, used
    /// to mark connected ports in every provider's rendered markup.
    pub(crate) connected_ports: &'a HashSet<PortId>,
}

/// Package-owned editor view provider. Returning HTML rather than a widget
/// subclass is what makes arbitrary Acacia HTML elements authorable in nodes.
pub(crate) trait GraphViewProvider: Send + Sync {
    fn render_node(&self, context: &GraphNodeViewContext<'_>) -> Result<String, String>;

    fn stylesheet(&self) -> &str {
        ""
    }
}

/// A project-authored Graph node view loaded from an ordinary UIDocument.
///
/// The source document remains a normal authoring asset. Projection clones its
/// sole body subtree, namespaces every stable element id by the owning Graph
/// node, resolves read-only bindings, and injects the model's ports into the
/// authored input/output slots. None of these ephemeral changes are written
/// back to the UIDocument or Graph source.
#[derive(Debug)]
pub(crate) struct AuthoredGraphViewProvider {
    root: UiDocumentElement,
    stylesheet: String,
}

impl AuthoredGraphViewProvider {
    pub(crate) fn from_uidocument(
        markup: &str,
        linked_stylesheets: impl IntoIterator<Item = String>,
    ) -> Result<Self, String> {
        let document = parse_ui_document(markup)
            .map_err(|error| format!("Graph view UIDocument is invalid: {error}"))?;
        let body = document
            .children
            .iter()
            .find(|element| element.tag.eq_ignore_ascii_case("body"))
            .ok_or_else(|| "Graph view UIDocument has no <body>.".to_string())?;
        if body.children.len() != 1 {
            return Err(format!(
                "Graph view UIDocument body must contain exactly one template root; found {}.",
                body.children.len()
            ));
        }
        let root = body.children[0].clone();
        if graph_attr(&root, "data-graph-role") != Some("node") {
            return Err(format!(
                "Graph view template root '{}' must declare data-graph-role=\"node\".",
                root.id
            ));
        }
        let node_roles = graph_role_count(&root, "node");
        if node_roles != 1 {
            return Err(format!(
                "Graph view template must contain exactly one data-graph-role=\"node\"; found {node_roles}."
            ));
        }

        let mut stylesheet = embedded_style_blocks(markup)
            .into_iter()
            .map(|block| block.css)
            .collect::<Vec<_>>();
        stylesheet.extend(
            linked_stylesheets
                .into_iter()
                .filter(|css| !css.trim().is_empty()),
        );
        Ok(Self {
            root,
            stylesheet: stylesheet.join("\n"),
        })
    }
}

impl GraphViewProvider for AuthoredGraphViewProvider {
    fn render_node(&self, context: &GraphNodeViewContext<'_>) -> Result<String, String> {
        let mut root = self.root.clone();
        project_authored_element(&mut root, context, true)?;
        inject_authored_ports(&mut root, context.node, context.connected_ports);
        Ok(render_ui_element(&root))
    }

    fn stylesheet(&self) -> &str {
        &self.stylesheet
    }
}

#[derive(Default)]
pub(crate) struct GraphViewRegistry {
    providers: HashMap<DescriptorKey, Arc<dyn GraphViewProvider>>,
}

impl GraphViewRegistry {
    pub(crate) fn register(
        &mut self,
        kind: DescriptorKey,
        provider: Arc<dyn GraphViewProvider>,
    ) -> Result<(), String> {
        if self.providers.contains_key(&kind) {
            return Err(format!(
                "Graph view provider conflict for node kind '{kind}'"
            ));
        }
        self.providers.insert(kind, provider);
        Ok(())
    }

    fn get(&self, kind: &DescriptorKey) -> Option<&Arc<dyn GraphViewProvider>> {
        self.providers.get(kind)
    }
}

#[derive(Default)]
pub(crate) struct GraphHtmlProjector {
    views: GraphViewRegistry,
    fallback: DefaultGraphViewProvider,
}

impl GraphHtmlProjector {
    pub(crate) fn views_mut(&mut self) -> &mut GraphViewRegistry {
        &mut self.views
    }

    pub(crate) fn project(
        &self,
        graph: &GraphDocument,
        selected: &HashSet<GraphElementId>,
    ) -> Result<GraphHtmlProjection, String> {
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
        // Built once before the node loop so both the raster markup and the row
        // projections observe the same stable connectivity.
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
        let mut node_html = String::new();
        let mut view_stylesheets = BTreeMap::<DescriptorKey, String>::new();
        let mut element_rects = BTreeMap::new();
        let mut port_anchors = BTreeMap::new();
        let mut node_views = Vec::with_capacity(nodes.len());
        let mut port_views = Vec::new();
        let mut property_views = Vec::new();

        for node in nodes {
            let layout = node_layout(node, origin);
            let node_selected = selected.contains(&GraphElementId::Node(node.id));
            let context = GraphNodeViewContext {
                node,
                position: [layout.x, layout.y],
                size: [layout.width, layout.height],
                selected: node_selected,
                connected_ports: &connected_ports,
            };
            let provider = self
                .views
                .get(&node.kind.key)
                .map(Arc::as_ref)
                .unwrap_or(&self.fallback);
            if !provider.stylesheet().trim().is_empty() {
                view_stylesheets
                    .entry(node.kind.key.clone())
                    .or_insert_with(|| provider.stylesheet().to_string());
            }
            let rendered = provider.render_node(&context)?;
            validate_node_projection(node, &rendered)?;
            node_html.push_str(&rendered);
            node_html.push('\n');
            element_rects.insert(GraphElementId::Node(node.id), layout);
            node_views.push(GraphNodeProjection {
                id: node.id,
                title: descriptor_label(&node.kind.key).to_string(),
                kind: node.kind.key.to_string(),
                rect: layout,
                selected: node_selected,
            });
            collect_port_geometry(
                node,
                layout,
                selected,
                &connected_ports,
                &mut element_rects,
                &mut port_anchors,
                &mut port_views,
            );
            property_views.extend(node_property_rows(node, layout));
        }

        let mut decoration_html = String::new();
        let mut group_views = Vec::with_capacity(graph.groups.len());
        let mut groups = graph.groups.iter().collect::<Vec<_>>();
        groups.sort_by_key(|group| group.id);
        for group in groups {
            let x = group.bounds[0] + origin[0];
            let y = group.bounds[1] + origin[1];
            let width = group.bounds[2];
            let height = group.bounds[3];
            decoration_html.push_str(&format!(
                "<section class=\"graph-group\" data-acacia-id=\"{}\" data-graph-role=\"group\" style=\"left:{}px;top:{}px;width:{}px;height:{}px\"><header class=\"graph-group-bar\" data-acacia-id=\"{}/title\">{}</header></section>\n",
                group.id,
                css_number(x),
                css_number(y),
                css_number(width),
                css_number(height),
                group.id,
                escape_text(&group.title.to_ascii_uppercase()),
            ));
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
            decoration_html.push_str(&format!(
                "<article class=\"graph-note\" data-acacia-id=\"{}\" data-graph-role=\"note\" style=\"left:{}px;top:{}px;width:{}px;height:{}px\"><header class=\"graph-note-title\" data-acacia-id=\"{}/header\">{}</header><p class=\"graph-note-body\" data-acacia-id=\"{}/text\">{}</p></article>\n",
                note.id,
                css_number(x),
                css_number(y),
                css_number(note.size[0]),
                css_number(note.size[1]),
                note.id,
                escape_text(note.title.as_deref().unwrap_or("Note")),
                note.id,
                escape_text(&note.text),
            ));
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
        let mut wire_paths = Vec::with_capacity(graph.edges.len());
        let mut edges = graph.edges.iter().collect::<Vec<_>>();
        edges.sort_by_key(|edge| edge.id);
        for edge in edges {
            if let (Some(from), Some(to)) = (edge.from.port, edge.to.port) {
                if let (Some(start), Some(end)) = (port_anchors.get(&from), port_anchors.get(&to)) {
                    let path = graph_wire_segment(*start, *end);
                    wire_paths.push(path.clone());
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
        let wire_path = wire_paths.join(" ");

        let empty = if graph.nodes.is_empty() {
            "<p class=\"graph-empty\" data-acacia-id=\"graph-empty\">Press Space or use + to create a node.</p>"
        } else {
            ""
        };
        let view_css = view_stylesheets
            .values()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        let markup = format!(
            "<!doctype html><html><head><style>{editor_css}\n{view_css}</style></head><body><main class=\"graph-root\" data-acacia-id=\"graph-root\" data-graph-role=\"graph\" style=\"width:{surface_width}px;height:{surface_height}px\">{decoration_html}{node_html}{empty}</main></body></html>",
            editor_css = &*GRAPH_EDITOR_CSS,
        );
        let (_, diagnostics) =
            acacia_ui::document_loader::parse_ui_document_with_diagnostics(&markup);
        if !diagnostics.is_empty() {
            return Err(format!(
                "Graph HTML projection contains unsupported CSS: {}",
                diagnostics
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
        }

        Ok(GraphHtmlProjection {
            markup,
            surface_size: [surface_width, surface_height],
            origin,
            element_rects,
            port_anchors,
            wire_path,
            nodes: node_views,
            ports: port_views,
            wires: wire_views,
            groups: group_views,
            notes: note_views,
            properties: property_views,
        })
    }
}

#[derive(Default)]
struct DefaultGraphViewProvider;

impl GraphViewProvider for DefaultGraphViewProvider {
    fn render_node(&self, context: &GraphNodeViewContext<'_>) -> Result<String, String> {
        let node = context.node;
        let selected_class = if context.selected { " selected" } else { "" };
        let title = descriptor_label(&node.kind.key);
        let port_rows = node.ports.len().max(1) as f32;
        let property_top = NODE_HEADER_HEIGHT + 10.0 + port_rows * PORT_ROW_HEIGHT;
        let mut ports = node.ports.iter().collect::<Vec<_>>();
        ports.sort_by_key(|port| (port.order, port.id));
        let mut input_index = 0usize;
        let mut output_index = 0usize;
        let mut port_html = String::new();
        for port in ports {
            let (side, row) = match port.direction {
                PortDirection::Input => {
                    let row = input_index;
                    input_index += 1;
                    ("input", row)
                }
                PortDirection::Output => {
                    let row = output_index;
                    output_index += 1;
                    ("output", row)
                }
            };
            let top = NODE_HEADER_HEIGHT + 10.0 + row as f32 * PORT_ROW_HEIGHT;
            let label = descriptor_label(&port.definition.key);
            let tint = tint_hex(port_tint(&port.data_type.key));
            let connected = context.connected_ports.contains(&port.id);
            let connected_class = if connected { " connected" } else { "" };
            // Inline the tint ring on every port and the tint fill on connected
            // ports; CSS classes cannot reference a per-port color.
            let fill = if connected {
                format!(";background-color:{tint}")
            } else {
                String::new()
            };
            port_html.push_str(&format!(
                "<button class=\"graph-port {side}{connected_class}\" data-acacia-id=\"{}\" data-graph-role=\"port\" data-graph-port-direction=\"{side}\" style=\"top:{}px;border-color:{tint}{fill}\"></button><label class=\"graph-port-label {side}\" data-acacia-id=\"{}/label\" style=\"top:{}px\">{}</label>",
                port.id,
                css_number(top + 4.0),
                port.id,
                css_number(top),
                escape_text(label),
            ));
        }

        let mut property_html = String::new();
        for (index, (key, value)) in node.properties.iter().enumerate() {
            property_html.push_str(&property_row(node.id, index, key, value));
        }
        Ok(format!(
            "<section class=\"graph-node{selected_class}\" data-acacia-id=\"{}\" data-graph-role=\"node\" data-graph-node-kind=\"{}\" style=\"left:{}px;top:{}px;width:{}px;height:{}px\"><header class=\"graph-node-header\" data-acacia-id=\"{}/header\" data-graph-role=\"drag-handle\"><label class=\"graph-node-title\" data-acacia-id=\"{}/title\">{}</label><small class=\"graph-node-kind\" data-acacia-id=\"{}/kind\">{}</small></header>{port_html}<panel class=\"graph-properties\" data-acacia-id=\"{}/properties\" data-graph-slot=\"body\" style=\"top:{}px\">{property_html}</panel></section>",
            node.id,
            escape_attr(node.kind.key.as_str()),
            css_number(context.position[0]),
            css_number(context.position[1]),
            css_number(context.size[0]),
            css_number(context.size[1]),
            node.id,
            node.id,
            escape_text(title),
            node.id,
            escape_text(&node.kind.key.as_str().to_ascii_uppercase()),
            node.id,
            css_number(property_top),
        ))
    }
}

fn graph_attr<'a>(element: &'a UiDocumentElement, name: &str) -> Option<&'a str> {
    element
        .attrs
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn set_graph_attr(element: &mut UiDocumentElement, name: &str, value: impl Into<String>) {
    let value = value.into();
    if let Some((_, current)) = element
        .attrs
        .iter_mut()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
    {
        *current = value;
    } else {
        element.attrs.push((name.to_string(), value));
    }
}

fn graph_role_count(element: &UiDocumentElement, role: &str) -> usize {
    usize::from(graph_attr(element, "data-graph-role") == Some(role))
        + element
            .children
            .iter()
            .map(|child| graph_role_count(child, role))
            .sum::<usize>()
}

fn project_authored_element(
    element: &mut UiDocumentElement,
    context: &GraphNodeViewContext<'_>,
    is_root: bool,
) -> Result<(), String> {
    if let Some(binding) = graph_attr(element, "data-graph-bind-text").map(str::to_string) {
        element.text = resolve_graph_binding(context.node, &binding)?;
    }

    let attribute_bindings = element
        .attrs
        .iter()
        .filter_map(|(name, binding)| {
            name.strip_prefix("data-graph-bind-attr:")
                .map(|target| (target.to_string(), binding.clone()))
        })
        .collect::<Vec<_>>();
    for (target, binding) in attribute_bindings {
        let value = resolve_graph_binding(context.node, &binding)?;
        set_graph_attr(element, &target, value);
    }

    if let Some(property) = graph_attr(element, "data-graph-property").map(str::to_string) {
        let value = context
            .node
            .properties
            .iter()
            .find(|(key, _)| key.as_str() == property)
            .map(|(_, value)| value)
            .ok_or_else(|| {
                format!(
                    "Graph view element '{}' binds missing property '{}' on node kind '{}'.",
                    element.id, property, context.node.kind.key
                )
            })?;
        set_graph_attr(element, "value", graph_value_text(value));
        if let GraphValue::Bool(checked) = value {
            set_graph_attr(element, "checked", checked.to_string());
        }
    }

    let source_id = element.id.clone();
    let projected_id = if is_root {
        context.node.id.to_string()
    } else {
        format!("{}/{}", context.node.id, source_id)
    };
    element.id.clone_from(&projected_id);
    set_graph_attr(element, "data-acacia-id", projected_id);

    for child in &mut element.children {
        project_authored_element(child, context, false)?;
    }

    if is_root {
        let mut classes = graph_attr(element, "class").unwrap_or_default().to_string();
        for class in [
            "graph-node",
            context.selected.then_some("selected").unwrap_or(""),
        ] {
            if !class.is_empty() && !classes.split_ascii_whitespace().any(|item| item == class) {
                if !classes.is_empty() {
                    classes.push(' ');
                }
                classes.push_str(class);
            }
        }
        set_graph_attr(element, "class", classes);
        set_graph_attr(
            element,
            "data-graph-node-kind",
            context.node.kind.key.as_str(),
        );
        let authored_style = graph_attr(element, "style").unwrap_or_default().trim();
        let separator = (!authored_style.is_empty() && !authored_style.ends_with(';'))
            .then_some(';')
            .unwrap_or_default();
        set_graph_attr(
            element,
            "style",
            format!(
                "{authored_style}{separator}position:absolute;left:{}px;top:{}px;width:{}px;height:{}px",
                css_number(context.position[0]),
                css_number(context.position[1]),
                css_number(context.size[0]),
                css_number(context.size[1]),
            ),
        );
    }
    Ok(())
}

fn resolve_graph_binding(node: &GraphNode, binding: &str) -> Result<String, String> {
    match binding {
        "node.id" => Ok(node.id.to_string()),
        "node.kind" => Ok(node.kind.key.to_string()),
        "node.title" => Ok(descriptor_label(&node.kind.key).to_string()),
        _ => {
            let property = binding
                .strip_prefix("node.")
                .or_else(|| binding.strip_prefix("property."));
            let Some(property) = property else {
                return Err(format!("Unsupported Graph view binding '{binding}'."));
            };
            node.properties
                .iter()
                .find(|(key, _)| key.as_str() == property)
                .map(|(_, value)| graph_value_text(value))
                .ok_or_else(|| {
                    format!(
                        "Graph view binding '{binding}' targets a missing property on node kind '{}'.",
                        node.kind.key
                    )
                })
        }
    }
}

fn inject_authored_ports(
    root: &mut UiDocumentElement,
    node: &GraphNode,
    connected_ports: &HashSet<PortId>,
) {
    let mut ports = node.ports.iter().collect::<Vec<_>>();
    ports.sort_by_key(|port| (port.order, port.id));
    let mut input_index = 0usize;
    let mut output_index = 0usize;
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    for port in ports {
        let (side, row, target) = match port.direction {
            PortDirection::Input => {
                let row = input_index;
                input_index += 1;
                ("input", row, &mut inputs)
            }
            PortDirection::Output => {
                let row = output_index;
                output_index += 1;
                ("output", row, &mut outputs)
            }
        };
        let top = NODE_HEADER_HEIGHT + 10.0 + row as f32 * PORT_ROW_HEIGHT;
        let port_id = port.id.to_string();
        let tint = tint_hex(port_tint(&port.data_type.key));
        let connected = connected_ports.contains(&port.id);
        let connected_class = if connected { " connected" } else { "" };
        // Mirror the default provider: tint ring inline on every port, tint fill
        // inline on connected ones (CSS can't key off a per-port color).
        let fill = if connected {
            format!(";background-color:{tint}")
        } else {
            String::new()
        };
        target.push(UiDocumentElement {
            id: port_id.clone(),
            tag: "button".to_string(),
            attrs: vec![
                (
                    "class".to_string(),
                    format!("graph-port {side}{connected_class}"),
                ),
                ("data-acacia-id".to_string(), port_id.clone()),
                ("data-graph-role".to_string(), "port".to_string()),
                ("data-graph-port-direction".to_string(), side.to_string()),
                (
                    "style".to_string(),
                    format!("top:{}px;border-color:{tint}{fill}", css_number(top + 4.0)),
                ),
            ],
            text: String::new(),
            children: Vec::new(),
        });
        let label_id = format!("{}/label", port.id);
        target.push(UiDocumentElement {
            id: label_id.clone(),
            tag: "label".to_string(),
            attrs: vec![
                ("class".to_string(), format!("graph-port-label {side}")),
                ("data-acacia-id".to_string(), label_id),
                ("style".to_string(), format!("top:{}px", css_number(top))),
            ],
            text: descriptor_label(&port.definition.key).to_string(),
            children: Vec::new(),
        });
    }

    inject_graph_slot(root, "inputs", inputs);
    inject_graph_slot(root, "outputs", outputs);
}

fn inject_graph_slot(root: &mut UiDocumentElement, slot: &str, children: Vec<UiDocumentElement>) {
    if children.is_empty() {
        return;
    }
    if let Some(target) = find_graph_slot_mut(root, slot) {
        target.children.extend(children);
    } else {
        root.children.extend(children);
    }
}

fn find_graph_slot_mut<'a>(
    element: &'a mut UiDocumentElement,
    slot: &str,
) -> Option<&'a mut UiDocumentElement> {
    if graph_attr(element, "data-graph-slot") == Some(slot) {
        return Some(element);
    }
    element
        .children
        .iter_mut()
        .find_map(|child| find_graph_slot_mut(child, slot))
}

fn property_row(node: NodeId, index: usize, key: &DescriptorKey, value: &GraphValue) -> String {
    let id = format!("{node}/property/{}", key.as_str());
    let label = descriptor_label(key);
    let control = match value {
        GraphValue::Bool(checked) => format!(
            "<toggle class=\"graph-field\" data-acacia-id=\"{}/control\" data-graph-property=\"{}\" checked=\"{}\"></toggle>",
            escape_attr(&id),
            escape_attr(key.as_str()),
            checked,
        ),
        GraphValue::F64(value) if (0.0..=1.0).contains(value) => format!(
            "<slider class=\"graph-field\" data-acacia-id=\"{}/control\" data-graph-property=\"{}\" min=\"0\" max=\"1\" value=\"{}\"></slider>",
            escape_attr(&id),
            escape_attr(key.as_str()),
            value,
        ),
        // An enum renders as a raster field (not a committing text input): a
        // `<button>` never takes text focus, so its click routes to the popover-open
        // path instead of committing its unchanged value. It shows the current
        // option's short label plus a plain chevron glyph, carries the current value
        // for the interaction descriptor, and is tagged `data-graph-enum` so the
        // shell opens the dropdown rather than treating it as a value edit.
        GraphValue::Enum(current) => format!(
            "<button class=\"graph-field graph-enum-field\" data-acacia-id=\"{}/control\" data-graph-property=\"{}\" data-graph-enum=\"1\" value=\"{}\">{} \u{25be}</button>",
            escape_attr(&id),
            escape_attr(key.as_str()),
            escape_attr(current.as_str()),
            escape_text(descriptor_label(current)),
        ),
        _ if component_layout(value).is_some() => component_fields_control(&id, key, value),
        _ => format!(
            "<input class=\"graph-field\" data-acacia-id=\"{}/control\" data-graph-property=\"{}\" value=\"{}\">{}</input>",
            escape_attr(&id),
            escape_attr(key.as_str()),
            escape_attr(&graph_value_text(value)),
            escape_text(&graph_value_text(value)),
        ),
    };
    format!(
        "<div class=\"graph-property\" data-acacia-id=\"{}\" data-graph-role=\"property\" style=\"top:{}px\"><label class=\"graph-property-label\" data-acacia-id=\"{}/label\">{}</label>{control}</div>",
        escape_attr(&id),
        css_number(index as f32 * PROPERTY_ROW_HEIGHT),
        escape_attr(&id),
        escape_text(label),
    )
}

/// Per-component tooltip labels for the multi-component value kinds, or `None`
/// for scalar/string/bool values that keep the single-control rendering. The
/// slice length is the sub-field count. Color also reports `true` so its row
/// gains a display-only swatch before the fields.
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

/// One 30px row of side-by-side numeric sub-fields for a multi-component value.
/// Each field carries `data-graph-component="i"` (0-based) so an input-commit
/// routes to the single-component setter, and its per-axis name rides a `title`
/// tooltip (the 114px field span is too narrow for an inline glyph). A Color row
/// leads with a display-only swatch tinted by the current color (plain inline
/// background-color, never a gradient; a real picker is a later commit).
fn component_fields_control(id: &str, key: &DescriptorKey, value: &GraphValue) -> String {
    let (labels, is_color) = match component_layout(value) {
        Some(layout) => layout,
        None => return String::new(),
    };
    let values = component_values(value).unwrap_or(&[]);
    let mut html = String::new();
    let mut fields_left = COMPONENT_FIELD_LEFT;
    if is_color {
        if let GraphValue::Color(color) = value {
            html.push_str(&format!(
                "<div class=\"graph-swatch\" data-acacia-id=\"{}/swatch\" style=\"left:{}px;background-color:{}\"></div>",
                escape_attr(id),
                css_number(COMPONENT_FIELD_LEFT),
                color_swatch_hex(color),
            ));
        }
        fields_left = COMPONENT_FIELD_LEFT + COMPONENT_SWATCH_WIDTH + COMPONENT_SWATCH_GAP;
    }
    let count = labels.len() as f32;
    let field_width =
        ((COMPONENT_FIELD_RIGHT - fields_left) - (count - 1.0) * COMPONENT_FIELD_GAP) / count;
    for (component, (axis, item)) in labels.iter().zip(values.iter()).enumerate() {
        let left = fields_left + component as f32 * (field_width + COMPONENT_FIELD_GAP);
        // Full-precision f64 text, matching how `graph_value_text` renders each
        // component of the joined single-field value, so an untouched field
        // round-trips byte-for-byte.
        let text = item.to_string();
        html.push_str(&format!(
            "<input class=\"graph-component-field\" data-acacia-id=\"{}/control/{component}\" data-graph-property=\"{}\" data-graph-component=\"{component}\" title=\"{}\" style=\"left:{}px;width:{}px\" value=\"{}\">{}</input>",
            escape_attr(id),
            escape_attr(key.as_str()),
            escape_attr(axis),
            css_number(left),
            css_number(field_width),
            escape_attr(&text),
            escape_text(&text),
        ));
    }
    html
}

/// Quantize a `[f64; 4]` color (0..1 per channel) into straight `[r, g, b, a]`
/// bytes. Out-of-range channels clamp. Shared by the HTML swatch hex and the
/// native `GraphPropertyRow` swatch so the two surfaces round identically.
fn swatch_rgba(color: &[f64; 4]) -> [u8; 4] {
    let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        channel(color[3]),
    ]
}

/// Pack a `[f64; 4]` color (0..1 per channel) into an 8-digit `#rrggbbaa` hex for
/// the display-only swatch. Out-of-range channels clamp; the alpha nibble keeps
/// translucent colors readable without a separate opacity control.
fn color_swatch_hex(color: &[f64; 4]) -> String {
    let [r, g, b, a] = swatch_rgba(color);
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

fn validate_node_projection(node: &GraphNode, html: &str) -> Result<(), String> {
    let wrapped = format!("<html><body>{html}</body></html>");
    let document = acacia_ui::parse_ui_document(&wrapped);
    let node_id = node.id.to_string();
    let roots = document
        .dom
        .nodes
        .iter()
        .filter(|candidate| {
            candidate.attribute("data-graph-role") == Some("node")
                && candidate.attribute("data-acacia-id") == Some(node_id.as_str())
        })
        .count();
    if roots != 1 {
        return Err(format!(
            "Graph view for node {} must contain exactly one root with data-graph-role=node and its stable data-acacia-id",
            node.id
        ));
    }
    for port in &node.ports {
        let port_id = port.id.to_string();
        let matches = document.dom.nodes.iter().filter(|candidate| {
            candidate.attribute("data-graph-role") == Some("port")
                && candidate.attribute("data-acacia-id") == Some(port_id.as_str())
        });
        if matches.count() != 1 {
            return Err(format!(
                "Graph view for node {} must project port {} exactly once",
                node.id, port.id
            ));
        }
    }
    Ok(())
}

/// Vertical offset, within a node, at which its property panel begins. Pinned to
/// the exact expression `node_layout` reserves for the header plus the port stack
/// (header height + an 18px gap + the taller of the input/output columns), so a
/// property row's absolute `y` always lands inside the node rect the rows are
/// drawn over.
///
/// This deliberately follows `node_layout` -- the geometry authority for the node
/// rect -- and NOT the HTML `render_node`, which drifts here: `render_node` places
/// its property panel with the TOTAL port count and a 10px gap
/// (`NODE_HEADER_HEIGHT + 10 + node.ports.len() * PORT_ROW_HEIGHT`), whereas
/// `node_layout` (and this) use `max(inputs, outputs)` and an 18px gap. This commit
/// adds only the native data model; `render_node` and the raster are untouched, so
/// the two intentionally disagree until a later commit removes the raster.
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

/// Classify one property into its native control row, reusing the exact predicates
/// and formatting the HTML `property_row` emitter uses so both surfaces agree:
/// `Bool` -> "bool" (state on `checked`); a `0..=1` `F64` -> "slider" and any other
/// `F64` -> "text" (the same `(0.0..=1.0).contains` slider predicate); `Enum` ->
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
            // Full-precision f64 text per channel, exactly like
            // `component_fields_control`, so an untouched channel round-trips
            // byte-for-byte through the by-text component setter.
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
/// and toolchains and the projected markup never churns. This is also the seam
/// for a future authored-color override (`GraphTypeDescriptor.color`).
fn port_tint(key: &DescriptorKey) -> [u8; 3] {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.as_str().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    TINT_PALETTE[(hash % 8) as usize]
}

fn tint_hex(tint: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", tint[0], tint[1], tint[2])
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

fn escape_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attr(value: &str) -> String {
    escape_text(value)
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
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
    fn default_projection_uses_editor_theme_and_ordinary_html_controls() {
        let graph = rich_graph();
        let projection = GraphHtmlProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();

        for token in [
            "background-color: #050505",
            "background-color: #0a0a0a",
            "border-width: 1px",
            "border-color: #343434",
            "border-radius: 2px",
            "JetBrains Mono",
            "<section",
            "<header",
            "<button",
            "<label",
            "<panel",
            "data-graph-role=\"node\"",
            "data-graph-role=\"port\"",
        ] {
            assert!(projection.markup.contains(token), "missing {token}");
        }
        assert!(!projection.markup.contains("gradient"));
        assert!(!projection.markup.contains("#3a6ea5"));
        assert!(!projection.wire_path.is_empty());
        assert_eq!(projection.port_anchors.len(), 3);
        assert!(projection.surface_size[0] >= MIN_SURFACE_WIDTH as u32);
        assert!(projection.surface_size[1] >= MIN_SURFACE_HEIGHT as u32);
        assert!(projection.origin[0].is_finite() && projection.origin[1].is_finite());
    }

    #[test]
    fn multi_component_property_rows_emit_tagged_numeric_fields() {
        let node = NodeId::new();
        let key = DescriptorKey::new("test.prop").unwrap();
        // (value, sub-field count, whether a leading swatch precedes the fields).
        let cases: [(GraphValue, usize, bool); 5] = [
            (GraphValue::Vec2([1.0, 2.0]), 2, false),
            (GraphValue::Vec3([1.0, 2.0, 3.0]), 3, false),
            (GraphValue::Vec4([1.0, 2.0, 3.0, 4.0]), 4, false),
            (GraphValue::Rect([1.0, 2.0, 3.0, 4.0]), 4, false),
            (GraphValue::Color([0.1, 0.2, 0.3, 0.4]), 4, true),
        ];
        for (value, count, has_swatch) in cases {
            let html = property_row(node, 0, &key, &value);
            for component in 0..count {
                assert!(
                    html.contains(&format!("data-graph-component=\"{component}\"")),
                    "{value:?} is missing component {component}"
                );
            }
            assert!(
                !html.contains(&format!("data-graph-component=\"{count}\"")),
                "{value:?} emitted an extra component field"
            );
            assert_eq!(
                html.matches("class=\"graph-component-field\"").count(),
                count,
                "{value:?} field count"
            );
            assert_eq!(
                html.contains("class=\"graph-swatch\""),
                has_swatch,
                "{value:?} swatch presence"
            );
            // Every sub-field carries the property key so a commit routes back to
            // the right property, and the row is still a single 30px property row.
            assert!(html.contains("data-graph-property=\"test.prop\""));
            assert!(html.contains("data-graph-role=\"property\""));
            // The swatch tint is a plain inline color, never a gradient.
            assert!(!html.contains("gradient"));
        }
    }

    #[test]
    fn color_property_row_swatch_uses_current_color_hex() {
        let node = NodeId::new();
        let key = DescriptorKey::new("tint").unwrap();
        let html = property_row(node, 0, &key, &GraphValue::Color([1.0, 0.0, 0.5, 1.0]));
        // 8-digit rgba hex of the current color as a plain inline background-color:
        // r=255, g=0, b=128 (0.5 rounds up), a=255.
        assert!(html.contains("background-color:#ff0080ff"), "{html}");
        assert!(html.contains("class=\"graph-swatch\""));
        // The four numeric fields still accompany the swatch.
        assert_eq!(html.matches("class=\"graph-component-field\"").count(), 4);
    }

    #[test]
    fn scalar_property_rows_keep_single_control_rendering() {
        let node = NodeId::new();
        let key = DescriptorKey::new("amount").unwrap();
        // A plain float keeps the single graph-field input, no component tags.
        let float = property_row(node, 0, &key, &GraphValue::F64(4.5));
        assert!(float.contains("class=\"graph-field\""));
        assert!(!float.contains("data-graph-component"));
        assert!(!float.contains("graph-component-field"));
        // A 0..1 float still renders the slider; a bool still the toggle.
        let slider = property_row(node, 0, &key, &GraphValue::F64(0.5));
        assert!(slider.contains("<slider"));
        assert!(!slider.contains("data-graph-component"));
        let toggle = property_row(node, 0, &key, &GraphValue::Bool(true));
        assert!(toggle.contains("<toggle"));
        assert!(!toggle.contains("data-graph-component"));
        // A string keeps the single text input.
        let string = property_row(node, 0, &key, &GraphValue::String("hi".to_string()));
        assert!(string.contains("class=\"graph-field\""));
        assert!(!string.contains("data-graph-component"));
    }

    #[test]
    fn color_property_projection_has_swatch_without_gradient_or_transition() {
        // Reuse a known-projectable document and add a color property so the whole
        // surface (CSS + markup) is asserted, not just the row fragment.
        let mut graph = rich_graph();
        graph.nodes[0].properties.insert(
            DescriptorKey::new("test.editor.tint").unwrap(),
            GraphValue::Color([1.0, 0.0, 0.5, 1.0]),
        );
        let projection = GraphHtmlProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();

        assert!(projection.markup.contains("class=\"graph-swatch\""));
        assert!(projection.markup.contains("background-color:#ff0080ff"));
        assert!(projection.markup.contains("data-graph-component=\"3\""));
        // The inline swatch color is plain: the surface still bans gradients and
        // CSS transitions.
        assert!(!projection.markup.contains("gradient"));
        assert!(!projection.markup.contains("transition"));
    }

    #[test]
    fn enum_property_row_is_a_tagged_field_not_a_committing_input() {
        let node = NodeId::new();
        let key = DescriptorKey::new("test.editor.mode").unwrap();
        let value = GraphValue::Enum(DescriptorKey::new("test.editor.mode.linear").unwrap());
        let html = property_row(node, 0, &key, &value);
        // The enum value renders as a raster field tagged with the enum role, carrying
        // the property key and the current descriptor value.
        assert!(html.contains("data-graph-enum=\"1\""));
        assert!(html.contains("class=\"graph-field graph-enum-field\""));
        assert!(html.contains("data-graph-property=\"test.editor.mode\""));
        assert!(html.contains("value=\"test.editor.mode.linear\""));
        // The current option's short label is shown.
        assert!(html.contains("linear"));
        // It is a <button> (which does not take text focus), never an <input> that
        // would commit its unchanged value on click.
        assert!(html.contains("<button"));
        assert!(!html.contains("<input"));
        // Still one 30px property row, with no gradients or transitions.
        assert!(html.contains("data-graph-role=\"property\""));
        assert!(!html.contains("gradient"));
        assert!(!html.contains("transition"));
    }

    #[test]
    fn enum_property_projection_emits_enum_field_without_committing_input() {
        // Add an enum property to a known-projectable document so the whole surface
        // (CSS + markup) is asserted, not just the row fragment.
        let mut graph = rich_graph();
        graph.nodes[0].properties.insert(
            DescriptorKey::new("test.editor.mode").unwrap(),
            GraphValue::Enum(DescriptorKey::new("test.editor.mode.linear").unwrap()),
        );
        let projection = GraphHtmlProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();

        assert!(projection.markup.contains("data-graph-enum=\"1\""));
        assert!(projection.markup.contains("graph-enum-field"));
        assert!(projection
            .markup
            .contains("value=\"test.editor.mode.linear\""));
        // The CSS declares the enum-field rule, and the surface still bans gradients
        // and CSS transitions.
        assert!(GRAPH_EDITOR_CSS.contains(".graph-enum-field"));
        assert!(!projection.markup.contains("gradient"));
        assert!(!projection.markup.contains("transition"));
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
        // The slider predicate is the same `(0.0..=1.0).contains` the HTML emitter
        // uses: a unit-range F64 (including the 0.0/1.0 bounds) is a slider; any
        // other F64 is plain text. Every non-F64 scalar is also text.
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
        // Non-transparent swatch, quantized like the HTML swatch hex: r=255, g=0,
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
        let projection = GraphHtmlProjector::default()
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
    fn graph_css_tokens_match_editor_theme() {
        // Both ends of the token bridge: the Slint theme declares each color and
        // the projected CSS is assembled from the mirrored `tok` constants. If a
        // hex moves on one side without the other, one of these assertions fails.
        let theme = include_str!("../ui/theme.slint");
        let css: &str = &GRAPH_EDITOR_CSS;
        for (slint_prop, hex) in [
            ("window-bg", tok::WINDOW_BG),
            ("panel-bg", tok::PANEL_BG),
            ("header-bg", tok::HEADER_BG),
            ("border", tok::BORDER),
            ("soft-border", tok::SOFT_BORDER),
            ("loud-border", tok::LOUD_BORDER),
            ("field-bg", tok::FIELD_BG),
            ("text", tok::TEXT),
            ("dim-text", tok::DIM_TEXT),
            ("accent", tok::ACCENT),
            ("hover-bg", tok::HOVER_BG),
            ("toolbar-bg", tok::GROUP_BG),
        ] {
            let declaration = format!("{slint_prop}: {hex};");
            assert!(
                theme.contains(&declaration),
                "theme.slint no longer declares `{declaration}`"
            );
            assert!(
                css.contains(hex),
                "projected CSS never uses {slint_prop} ({hex})"
            );
        }
    }

    struct ArbitraryHtmlProvider;

    impl GraphViewProvider for ArbitraryHtmlProvider {
        fn render_node(&self, context: &GraphNodeViewContext<'_>) -> Result<String, String> {
            let node = context.node;
            let mut ports = String::new();
            for port in &node.ports {
                ports.push_str(&format!(
                    "<custom-port data-acacia-id=\"{}\" data-graph-role=\"port\"></custom-port>",
                    port.id
                ));
            }
            Ok(format!(
                "<article data-acacia-id=\"{}\" data-graph-role=\"node\"><nav data-acacia-id=\"{}/nav\"></nav><video data-acacia-id=\"{}/video\"></video><custom-widget data-acacia-id=\"{}/custom\">{ports}</custom-widget></article>",
                node.id, node.id, node.id, node.id
            ))
        }
    }

    #[test]
    fn provider_can_author_any_html_element_the_ui_parser_accepts() {
        let graph = rich_graph();
        let mut projector = GraphHtmlProjector::default();
        for node in &graph.nodes {
            projector
                .views_mut()
                .register(node.kind.key.clone(), Arc::new(ArbitraryHtmlProvider))
                .unwrap();
        }
        let projection = projector.project(&graph, &HashSet::new()).unwrap();
        for tag in [
            "<article",
            "<nav",
            "<video",
            "<custom-widget",
            "<custom-port",
        ] {
            assert!(
                projection.markup.contains(tag),
                "missing arbitrary tag {tag}"
            );
        }
        let parsed = acacia_ui::parse_ui_document(&projection.markup);
        assert!(parsed.dom.nodes.iter().any(|node| node.tag == "video"));
        assert!(parsed
            .dom
            .nodes
            .iter()
            .any(|node| node.tag == "custom-widget"));
    }

    #[test]
    fn authored_uidocument_provider_namespaces_ids_binds_values_and_injects_ports() {
        let graph = rich_graph();
        let authored_kind = graph.nodes[0].kind.key.clone();
        let node_id = graph.nodes[0].id;
        let provider = AuthoredGraphViewProvider::from_uidocument(
            r#"<html>
                <head><style>.authored-node { background-color: #101010; }</style></head>
                <body>
                    <article data-acacia-id="node" data-graph-role="node" class="authored-node">
                        <nav data-acacia-id="header" data-graph-role="drag-handle">
                            <label data-acacia-id="title" data-graph-bind-text="node.title"></label>
                        </nav>
                        <video data-acacia-id="preview"></video>
                        <custom-widget data-acacia-id="content">
                            <div data-acacia-id="outputs" data-graph-slot="outputs"></div>
                        </custom-widget>
                        <slider data-acacia-id="factor" data-graph-property="factor"></slider>
                    </article>
                </body>
            </html>"#,
            [".package-extra { color: #eeeeee; }".to_string()],
        )
        .unwrap();
        let mut projector = GraphHtmlProjector::default();
        projector
            .views_mut()
            .register(authored_kind, Arc::new(provider))
            .unwrap();

        let projection = projector.project(&graph, &HashSet::new()).unwrap();
        for fragment in [
            &format!("<article data-acacia-id=\"{node_id}\""),
            &format!("data-acacia-id=\"{node_id}/header\""),
            &format!("data-acacia-id=\"{node_id}/preview\""),
            &format!("data-acacia-id=\"{node_id}/content\""),
            "<video",
            "<custom-widget",
            ">source</label>",
            "value=\"0.5\"",
            ".authored-node { background-color: #101010; }",
            ".package-extra { color: #eeeeee; }",
        ] {
            assert!(projection.markup.contains(fragment), "missing {fragment}");
        }
        for port in &graph.nodes[0].ports {
            assert!(projection
                .markup
                .contains(&format!("data-acacia-id=\"{}\"", port.id)));
        }
        assert!(!projection.markup.contains("data-acacia-id=\"node\""));
    }

    #[test]
    fn authored_uidocument_provider_requires_one_semantic_root() {
        let error = AuthoredGraphViewProvider::from_uidocument(
            r#"<html><body>
                <section data-acacia-id="one" data-graph-role="node"></section>
                <section data-acacia-id="two" data-graph-role="node"></section>
            </body></html>"#,
            Vec::new(),
        )
        .unwrap_err();
        assert!(error.contains("exactly one template root"), "{error}");
    }

    struct MissingRolesProvider;

    impl GraphViewProvider for MissingRolesProvider {
        fn render_node(&self, context: &GraphNodeViewContext<'_>) -> Result<String, String> {
            Ok(format!(
                "<section data-acacia-id=\"{}\"></section>",
                context.node.id
            ))
        }
    }

    #[test]
    fn projection_rejects_templates_that_drop_graph_semantics() {
        let graph = rich_graph();
        let mut projector = GraphHtmlProjector::default();
        projector
            .views_mut()
            .register(
                graph.nodes[0].kind.key.clone(),
                Arc::new(MissingRolesProvider),
            )
            .unwrap();
        let error = projector.project(&graph, &HashSet::new()).unwrap_err();
        assert!(error.contains("data-graph-role=node"), "{error}");
    }

    #[test]
    fn projection_is_stable_when_source_node_and_edge_order_changes() {
        let graph = rich_graph();
        let first = GraphHtmlProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();
        let mut reordered = graph;
        reordered.nodes.reverse();
        reordered.edges.reverse();
        let second = GraphHtmlProjector::default()
            .project(&reordered, &HashSet::new())
            .unwrap();
        assert_eq!(first.markup, second.markup);
        assert_eq!(first.wire_path, second.wire_path);
    }

    #[test]
    fn selected_node_uses_the_same_white_accent_as_editor_chrome() {
        let graph = rich_graph();
        let selected = HashSet::from([GraphElementId::Node(graph.nodes[0].id)]);
        let projection = GraphHtmlProjector::default()
            .project(&graph, &selected)
            .unwrap();
        assert!(projection.markup.contains("graph-node selected"));
        assert!(projection
            .markup
            .contains(".graph-node.selected { border-color: #ffffff; }"));
    }

    #[test]
    fn header_kind_and_group_bar_labels_are_uppercased_in_rust() {
        // The engine parser has no text-transform, so the uppercase treatment is
        // applied in Rust before the markup is emitted. Pin both surfaces.
        let graph = rich_graph();
        let projection = GraphHtmlProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();

        for node in &graph.nodes {
            let upper = escape_text(&node.kind.key.as_str().to_ascii_uppercase());
            assert!(
                projection.markup.contains(&format!(">{upper}</small>")),
                "kind label for node {} is not uppercased",
                node.id
            );
        }

        for group in &graph.groups {
            let upper = escape_text(&group.title.to_ascii_uppercase());
            let expected = format!(
                "class=\"graph-group-bar\" data-acacia-id=\"{}/title\">{}</header>",
                group.id, upper
            );
            assert!(
                projection.markup.contains(&expected),
                "group bar for {} missing or not uppercased",
                group.id
            );
        }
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
        let projection = GraphHtmlProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();
        assert!(projection
            .element_rects
            .contains_key(&GraphElementId::Edge(edge)));
    }

    #[test]
    fn manipulator_rows_share_ids_and_geometry_with_the_html_projection() {
        let graph = rich_graph();
        let selected = HashSet::from([
            GraphElementId::Node(graph.nodes[0].id),
            GraphElementId::Port(graph.nodes[0].ports[0].id),
            GraphElementId::Edge(graph.edges[0].id),
            GraphElementId::Group(graph.groups[0].id),
            GraphElementId::Note(graph.notes[0].id),
        ]);
        let projection = GraphHtmlProjector::default()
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
        let projection = GraphHtmlProjector::default()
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

        let projection = GraphHtmlProjector::default()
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
        let first = GraphHtmlProjector::default()
            .project(&graph, &HashSet::new())
            .unwrap();

        // The fixture wires one output into one input and leaves a second output
        // unconnected, so both branches of the flag are exercised.
        assert!(first.ports.iter().any(|port| port.connected));
        assert!(first.ports.iter().any(|port| !port.connected));

        // Permuting source node/edge order must not change any connected flag,
        // and the rendered markup (with the additive `connected` class) stays
        // byte-identical.
        let mut reordered = graph;
        reordered.nodes.reverse();
        reordered.edges.reverse();
        let second = GraphHtmlProjector::default()
            .project(&reordered, &HashSet::new())
            .unwrap();

        let flags = |projection: &GraphHtmlProjection| {
            let mut rows = projection
                .ports
                .iter()
                .map(|port| (port.id, port.connected))
                .collect::<Vec<_>>();
            rows.sort_by_key(|(id, _)| *id);
            rows
        };
        assert_eq!(flags(&first), flags(&second));
        assert_eq!(first.markup, second.markup);
    }

    #[test]
    fn graph_hit_at_orders_port_over_node_over_wire_and_reports_empty() {
        let graph = rich_graph();
        let projection = GraphHtmlProjector::default()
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
