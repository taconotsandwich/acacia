//! Graph snapshot -> shell projection adapter.
//!
//! Kept deliberately narrow: the editor session owns authoring; this module
//! only turns its read-only snapshot into the Slint row models the native graph
//! panel paints. No panel state is ever converted back into Graph source.

use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::graph_authoring::GraphEnumOption;
use acacia_editor::session::EditorSession;
use acacia_graph::PortDirection;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::graph_projection::GraphGuide;
use crate::{
    EditorBridge, GraphContract, GraphCreateRow, GraphEnumRow, GraphGroupRow, GraphGuideRow,
    GraphNodeRow, GraphNoteRow, GraphPortRow, GraphPropertyRow, GraphWireRow, MainWindow,
};

use super::floating_windows::FloatingWindows;

use acacia_editor_host::graph_surface::{GraphPanel, GraphSurfaceState};

pub(super) fn sync_graph_surface(
    window: &MainWindow,
    session: &Rc<RefCell<EditorSession>>,
    floating_windows: &FloatingWindows,
    state: &GraphSurfaceState,
) {
    let (panel, clipboard_has_fragment) = {
        let mut session = session.borrow_mut();
        (
            state.project_session(&mut session),
            session.has_graph_clipboard(),
        )
    };
    sync_graph_target(
        &window.global::<EditorBridge>(),
        &window.global::<GraphContract>(),
        &panel,
        state,
        clipboard_has_fragment,
    );
    floating_windows.for_each(|floating| {
        sync_graph_target(
            &floating.global::<EditorBridge>(),
            &floating.global::<GraphContract>(),
            &panel,
            state,
            clipboard_has_fragment,
        )
    });
}

pub(super) fn sync_graph_target(
    bridge: &EditorBridge,
    graph: &GraphContract,
    panel: &Result<Option<GraphPanel>, String>,
    state: &GraphSurfaceState,
    clipboard_has_fragment: bool,
) {
    match panel {
        Ok(Some(panel)) => push_graph_projection(bridge, graph, panel),
        Ok(None) => clear_graph_surface(graph),
        Err(error) => {
            graph.set_graph_has_document(true);
            graph.set_graph_diagnostic_label(
                format!("Graph view projection failed: {error}").into(),
            );
        }
    }
    refresh_graph_create_rows(state, graph);
    let view = state.view();
    graph.set_graph_snap_enabled(view.snap_enabled);
    graph.set_graph_minimap_visible(view.minimap_visible);
    graph.set_graph_pending_port_id(view.pending_port.into());
    bridge.set_graph_clipboard_has_fragment(clipboard_has_fragment);
}

fn push_graph_projection(bridge: &EditorBridge, graph: &GraphContract, panel: &GraphPanel) {
    let projection = &panel.projection;
    graph.set_graph_has_document(true);
    graph.set_graph_asset_name(panel.name.as_str().into());
    graph.set_graph_domain_label(panel.domain.as_str().into());
    graph.set_graph_status_label(panel.status.as_str().into());
    graph.set_graph_diagnostic_label(panel.diagnostic.as_str().into());
    graph.set_graph_surface_width(projection.surface_size[0] as f32);
    graph.set_graph_surface_height(projection.surface_size[1] as f32);
    graph.set_graph_origin_x(projection.origin[0]);
    graph.set_graph_origin_y(projection.origin[1]);
    bridge.set_graph_pan_x(panel.pan[0]);
    bridge.set_graph_pan_y(panel.pan[1]);
    bridge.set_graph_zoom(panel.zoom);
    graph.set_graph_content_x(panel.content.x);
    graph.set_graph_content_y(panel.content.y);
    graph.set_graph_content_width(panel.content.width);
    graph.set_graph_content_height(panel.content.height);

    graph.set_graph_node_rows(vec_model(
        projection
            .nodes
            .iter()
            .map(|node| GraphNodeRow {
                id: SharedString::from(node.id.to_string()),
                title: SharedString::from(node.title.as_str()),
                kind: SharedString::from(node.kind.as_str()),
                x: node.rect.x,
                y: node.rect.y,
                width: node.rect.width,
                height: node.rect.height,
                selected: node.selected,
                port_start: node.port_start as i32,
                port_count: node.port_count as i32,
                prop_start: node.prop_start as i32,
                prop_count: node.prop_count as i32,
            })
            .collect(),
    ));
    graph.set_graph_port_rows(vec_model(
        projection
            .ports
            .iter()
            .map(|port| GraphPortRow {
                id: SharedString::from(port.id.to_string()),
                node_id: SharedString::from(port.node.to_string()),
                label: SharedString::from(port.label.as_str()),
                direction: SharedString::from(match port.direction {
                    PortDirection::Input => "input",
                    PortDirection::Output => "output",
                }),
                x: port.rect.x,
                y: port.rect.y,
                width: port.rect.width,
                height: port.rect.height,
                anchor_x: port.anchor[0],
                anchor_y: port.anchor[1],
                selected: port.selected,
                tint: slint::Color::from_rgb_u8(port.tint[0], port.tint[1], port.tint[2]),
                connected: port.connected,
                type_key: SharedString::from(port.type_key.as_str()),
                type_label: SharedString::from(port.type_label.as_str()),
            })
            .collect(),
    ));
    graph.set_graph_wire_rows(vec_model(
        projection
            .wires
            .iter()
            .map(|wire| GraphWireRow {
                id: SharedString::from(wire.id.to_string()),
                commands: SharedString::from(wire.path.as_str()),
                selected: wire.selected,
                tint: slint::Color::from_rgb_u8(wire.tint[0], wire.tint[1], wire.tint[2]),
            })
            .collect(),
    ));
    graph.set_graph_group_rows(vec_model(
        projection
            .groups
            .iter()
            .map(|group| GraphGroupRow {
                id: SharedString::from(group.id.to_string()),
                title: SharedString::from(group.title.as_str()),
                x: group.rect.x,
                y: group.rect.y,
                width: group.rect.width,
                height: group.rect.height,
                selected: group.selected,
            })
            .collect(),
    ));
    graph.set_graph_note_rows(vec_model(
        projection
            .notes
            .iter()
            .map(|note| GraphNoteRow {
                id: SharedString::from(note.id.to_string()),
                title: SharedString::from(note.title.as_str()),
                text: SharedString::from(note.text.as_str()),
                x: note.rect.x,
                y: note.rect.y,
                width: note.rect.width,
                height: note.rect.height,
                selected: note.selected,
            })
            .collect(),
    ));
    // Flat property-row data model, populated on every sync. The swatch is straight
    // `[r, g, b, a]` bytes; transparent
    // (alpha 0) for every non-color row.
    graph.set_graph_property_rows(vec_model(
        projection
            .properties
            .iter()
            .map(|property| GraphPropertyRow {
                node_id: SharedString::from(property.node.to_string()),
                property_id: SharedString::from(property.property.as_str()),
                label: SharedString::from(property.label.as_str()),
                x: property.x,
                y: property.y,
                width: property.width,
                control_kind: SharedString::from(property.control_kind),
                value: SharedString::from(property.value.as_str()),
                checked: property.checked,
                component_count: property.component_count,
                value_x: SharedString::from(property.value_x.as_str()),
                value_y: SharedString::from(property.value_y.as_str()),
                value_z: SharedString::from(property.value_z.as_str()),
                value_w: SharedString::from(property.value_w.as_str()),
                swatch: slint::Color::from_argb_u8(
                    property.swatch[3],
                    property.swatch[0],
                    property.swatch[1],
                    property.swatch[2],
                ),
                is_color: property.is_color,
            })
            .collect(),
    ));
}

fn clear_graph_surface(graph: &GraphContract) {
    graph.set_graph_has_document(false);
    graph.set_graph_asset_name(SharedString::new());
    graph.set_graph_domain_label(SharedString::new());
    graph.set_graph_status_label(SharedString::new());
    graph.set_graph_diagnostic_label(SharedString::new());
    graph.set_graph_node_rows(vec_model(Vec::<GraphNodeRow>::new()));
    graph.set_graph_port_rows(vec_model(Vec::<GraphPortRow>::new()));
    graph.set_graph_wire_rows(vec_model(Vec::<GraphWireRow>::new()));
    graph.set_graph_group_rows(vec_model(Vec::<GraphGroupRow>::new()));
    graph.set_graph_note_rows(vec_model(Vec::<GraphNoteRow>::new()));
    graph.set_graph_property_rows(vec_model(Vec::<GraphPropertyRow>::new()));
    // Reset the minimap content bounds to the empty sentinel so a stale extent
    // never lingers on the next document open.
    graph.set_graph_content_x(0.0);
    graph.set_graph_content_y(0.0);
    graph.set_graph_content_width(0.0);
    graph.set_graph_content_height(0.0);
    graph.set_graph_create_rows(vec_model(Vec::<GraphCreateRow>::new()));
    graph.set_graph_create_filter(SharedString::new());
    graph.set_graph_create_highlight(0);
}

/// Map pure alignment guides into Slint rows for the graph overlay.
pub(super) fn graph_guide_rows(guides: &[GraphGuide]) -> ModelRc<GraphGuideRow> {
    vec_model(
        guides
            .iter()
            .map(|guide| GraphGuideRow {
                orientation: SharedString::from(guide.orientation),
                position: guide.position,
                span_from: guide.span_from,
                span_to: guide.span_to,
            })
            .collect(),
    )
}

/// Re-rank the cached create-option source against the popover's current filter
/// and push the surviving rows, resetting the keyboard highlight to the first row.
/// Shared by the snapshot sync and the transient `graph-create-filter-changed`
/// handler so the popover's row model and the source list never drift. Pure
/// re-projection: it reads only the application-owned source (never the session) and
/// writes only the popover's row/highlight props, so the filter handler stays
/// non-committing and never disturbs the pointer-capture invariant.
pub(super) fn refresh_graph_create_rows(state: &GraphSurfaceState, graph: &GraphContract) {
    let filter = graph.get_graph_create_filter();
    let rows = state
        .ranked_create_options(filter.as_str())
        .into_iter()
        .map(|option| GraphCreateRow {
            kind: SharedString::from(option.kind.as_str()),
            label: SharedString::from(option.label.as_str()),
            category: SharedString::from(option.category.as_str()),
        })
        .collect::<Vec<_>>();
    graph.set_graph_create_rows(vec_model(rows));
    // A re-rank changes which row is first, so the highlight always returns to the
    // top match; keyboard nav then walks down from a well-defined start.
    graph.set_graph_create_highlight(0);
}

/// Fill the enum-dropdown popover props from a pure `graph_node_property_options`
/// result and open it. `anchor` is the field's bottom-left in surface space (the
/// popover converts it through pan/zoom, like the wire/guide overlays). Writes
/// only transient per-window popover props -- no session borrow, no command, no
/// reprojection -- so this stays non-committing; the option click commits later
/// through the existing by-text setter. Transient state, so it is deliberately
/// never mirrored to floating windows.
pub(super) fn open_graph_enum_popover(
    graph: &GraphContract,
    node: &str,
    property: &str,
    anchor: [f32; 2],
    options: &[GraphEnumOption],
) {
    graph.set_graph_enum_field_node(SharedString::from(node));
    graph.set_graph_enum_field_property(SharedString::from(property));
    graph.set_graph_enum_field_x(anchor[0]);
    graph.set_graph_enum_field_y(anchor[1]);
    graph.set_graph_enum_field_rows(vec_model(
        options
            .iter()
            .map(|option| GraphEnumRow {
                label: SharedString::from(option.label.as_str()),
                value: SharedString::from(option.value.as_str()),
                selected: option.selected,
            })
            .collect(),
    ));
    graph.set_graph_enum_field_open(true);
}

fn vec_model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

pub(super) fn sync_graph_view(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    state: &GraphSurfaceState,
) {
    let view = state.view();
    let set = |graph: GraphContract<'_>| {
        graph.set_graph_snap_enabled(view.snap_enabled);
        graph.set_graph_minimap_visible(view.minimap_visible);
        graph.set_graph_pending_port_id(view.pending_port.as_str().into());
    };
    set(window.global::<GraphContract>());
    floating_windows.for_each(|floating| set(floating.global::<GraphContract>()));
}
