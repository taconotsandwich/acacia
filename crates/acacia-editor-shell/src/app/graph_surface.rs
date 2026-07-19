//! Graph snapshot -> shell projection adapter.
//!
//! Kept deliberately narrow: the service owns the authoring session; this module
//! only turns its read-only snapshot into the Slint row models the native graph
//! panel paints. No panel state is ever converted back into Graph source.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use acacia_core::AssetId;
use acacia_editor::graph_authoring::{
    GraphEditorSnapshot, GraphEnumOption, GraphImportState, GraphNodeCreateOption,
};
use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorService;
use acacia_graph::{GraphElementId, PortDirection};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::graph_projection::{
    graph_bounds, graph_drag_snap, graph_elements_in_rect, graph_hit_at, rank_graph_create_options,
    GraphCreateCandidate, GraphGuide, GraphHit, GraphProjection, GraphProjector, GraphRect,
    GraphSnap, GraphWireProjection, GRAPH_ALIGN_THRESHOLD, GRAPH_SNAP_GRID,
};
use crate::{
    EditorBridge, GraphCreateRow, GraphEnumRow, GraphGroupRow, GraphGuideRow, GraphNodeRow,
    GraphNoteRow, GraphPortRow, GraphPropertyRow, GraphWireRow, MainWindow,
};

use super::dock_floating::for_each_floating_window;
use super::surface_sync::copy_bridge_view_state;

/// Owned copy of the last projection's hit geometry, kept thread-local so pure
/// pointer queries (`graph_hit_at_surface`, `graph_elements_in_rect_surface`) never
/// borrow the service. Carries the element rects (nodes/ports/groups/notes/edges)
/// and wires, both already in surface space.
struct GraphHitProjection {
    element_rects: BTreeMap<GraphElementId, GraphRect>,
    wires: Vec<GraphWireProjection>,
}

thread_local! {
    static GRAPH_HIT_PROJECTION: RefCell<Option<GraphHitProjection>> = const { RefCell::new(None) };
}

// The unfiltered create-popover options from the last graph sync, kept
// thread-local so the transient `graph-create-filter-changed` handler can re-rank
// them without borrowing the service. The service owns the authoritative source
// order (its categorized palette); this is only a shell-side cache the search
// popover filters against, so an empty filter reproduces the source list exactly.
thread_local! {
    static GRAPH_CREATE_SOURCE: RefCell<Vec<GraphNodeCreateOption>> = const { RefCell::new(Vec::new()) };
}

// The projection origin from the previous graph sync, keyed to the document it was
// computed against. The projection origin is `GRAPH_MARGIN - graph_bounds.min`, so
// any bounds-changing edit (moving the bounds-defining node, create, paste,
// duplicate, delete) shifts the origin -- and with it every authored element rect,
// since each rect is `authored_pos + origin` -- by the same delta. Recording the
// previous origin lets the next sync detect that shift and slide the session pan by
// the opposite amount so the whole view never jumps after the commit lands.
//
// Keyed by `AssetId` so opening a *different* graph is never mistaken for an origin
// shift: a document switch re-seeds the stored origin without compensating. The
// slot is reset in `clear_graph_surface` when the graph closes.
//
// Invariant: after every sync, the stored origin equals the origin the live session
// pan is expressed against (see `reconcile_graph_origin_shift`).
thread_local! {
    static LAST_GRAPH_ORIGIN: Cell<Option<(AssetId, [f32; 2])>> = const { Cell::new(None) };
}

/// Cancel a projection-origin shift by sliding the open graph's session pan, so the
/// on-screen position of every element is unchanged across a bounds-changing edit.
/// Returns the pan the caller should hand to `push_graph_projection` this sync: the
/// compensated pan when a shift is detected against the same document, otherwise the
/// snapshot's own pan.
///
/// The compensation is persisted into the *session* view (not merely the bridge) via
/// the non-journaling `set_graph_viewport`, which creates no undo entry and triggers
/// no re-entrant sync. Persisting through the session is essential: a bridge-only pan
/// nudge would be wiped by the next unrelated sync -- whose own delta is zero, so it
/// would restore the stale committed pan and snap the view straight back. Writing the
/// compensated pan into the session means the *next* snapshot already carries it.
///
/// `new_origin` is the origin the just-computed projection used; `snapshot.view.pan`
/// / `.zoom` are the pre-compensation session values. The stored origin is refreshed
/// to `new_origin` on every sync and keyed to the document, upholding the invariant
/// that the stored origin always matches the origin the session pan is expressed
/// against -- so paths that already set the pan for the new origin (e.g.
/// `frame_graph_selection_in_viewport`, which computes pan from the current
/// projection origin and then triggers a fresh sync) see a zero delta here and are
/// never double-compensated.
pub(super) fn reconcile_graph_origin_shift(
    service: &mut EditorService,
    snapshot: &GraphEditorSnapshot,
    new_origin: [f32; 2],
) -> [f32; 2] {
    let document = snapshot.asset_id;
    let pan = snapshot.view.pan;
    let zoom = snapshot.view.zoom;
    let previous = LAST_GRAPH_ORIGIN.with(|slot| slot.get());
    let pan = match previous {
        // Same document as the last sync: a non-zero origin delta means a
        // bounds-changing edit shifted every rect, so slide the pan the opposite way
        // and persist it so the next snapshot already carries the compensation.
        Some((prev_document, prev_origin)) if prev_document == document => {
            let delta = [
                new_origin[0] - prev_origin[0],
                new_origin[1] - prev_origin[1],
            ];
            if delta[0] != 0.0 || delta[1] != 0.0 {
                let compensated = [pan[0] - delta[0] * zoom, pan[1] - delta[1] * zoom];
                service.set_graph_viewport(compensated, zoom);
                compensated
            } else {
                pan
            }
        }
        // First sync of this document (fresh open) or a switch from another document:
        // seed the stored origin without compensating so the new document's pan is
        // never disturbed by the previous document's origin.
        _ => pan,
    };
    LAST_GRAPH_ORIGIN.with(|slot| slot.set(Some((document, new_origin))));
    pan
}

pub(super) fn sync_graph_surface(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let (snapshot, create_source, clipboard_has_fragment) = {
        let host = host.borrow();
        let service = host.service();
        (
            service.graph_snapshot(),
            service.graph_node_create_options(),
            service.has_graph_clipboard(),
        )
    };
    // The read-only borrow above is dropped before `sync_graph_projection` re-borrows
    // the host mutably, so the origin-shift compensation can persist through the
    // session viewport without a double borrow.
    sync_graph_projection(window, host, snapshot.as_ref());
    // Cache the unfiltered options and re-push the popover rows ranked against the
    // popover's current filter (an empty filter reproduces the categorized source
    // order). Keeping the source in Rust lets the transient filter handler re-rank
    // without a service borrow.
    GRAPH_CREATE_SOURCE.with(|slot| *slot.borrow_mut() = create_source);
    refresh_graph_create_rows(&window.global::<EditorBridge>());

    let source = window.global::<EditorBridge>();
    // Keep Paste enablement in step with service-owned clipboard state on every
    // sync (a copy in another window, an undo, or a project switch). Set before
    // the floating mirror so floated windows inherit the same value.
    source.set_graph_clipboard_has_fragment(clipboard_has_fragment);
    for_each_floating_window(|floating| {
        copy_bridge_view_state(&source, &floating.global::<EditorBridge>());
    });
}

pub(super) fn project_graph_snapshot(
    snapshot: &GraphEditorSnapshot,
) -> Result<GraphProjection, String> {
    let selected = snapshot
        .view
        .selection
        .iter()
        .copied()
        .collect::<HashSet<_>>();
    GraphProjector::default().project(&snapshot.document, &selected)
}

/// Project the open graph, compensate the session pan for any projection-origin
/// shift, and push the result to the bridge (plus the pure hit surface).
///
/// Split out of `sync_graph_surface` so the read-only snapshot borrow is already
/// dropped by the time `reconcile_graph_origin_shift` needs the mutable service
/// borrow to persist the compensation. The projection is computed once, up front,
/// so the compensation reads the same origin the push then carries to the bridge.
fn sync_graph_projection(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    snapshot: Option<&GraphEditorSnapshot>,
) {
    let bridge = window.global::<EditorBridge>();
    let Some(snapshot) = snapshot else {
        clear_graph_surface(&bridge);
        clear_graph_hit_projection();
        return;
    };
    let projection = match project_graph_snapshot(snapshot) {
        Ok(projection) => projection,
        Err(error) => {
            bridge.set_graph_has_document(true);
            bridge.set_graph_diagnostic_label(SharedString::from(format!(
                "Graph view projection failed: {error}"
            )));
            clear_graph_hit_projection();
            return;
        }
    };
    // Compensate the session pan for an origin shift *before* the push, then push the
    // compensated pan so the bridge and the persisted session viewport agree. The
    // mutable service borrow is scoped so it never overlaps the push.
    let pan = {
        let mut host = host.borrow_mut();
        reconcile_graph_origin_shift(host.service_mut(), snapshot, projection.origin)
    };
    push_graph_projection(&bridge, snapshot, &projection, pan);
    set_graph_hit_projection(&projection);
}

fn push_graph_projection(
    bridge: &EditorBridge,
    snapshot: &GraphEditorSnapshot,
    projection: &GraphProjection,
    pan: [f32; 2],
) {
    bridge.set_graph_has_document(true);
    bridge.set_graph_asset_name(SharedString::from(graph_asset_name(snapshot)));
    bridge.set_graph_domain_label(SharedString::from(snapshot.document.domain.key.as_str()));
    bridge.set_graph_status_label(SharedString::from(graph_status(snapshot)));
    bridge.set_graph_diagnostic_label(SharedString::from(graph_diagnostic_summary(snapshot)));
    bridge.set_graph_surface_width(projection.surface_size[0] as f32);
    bridge.set_graph_surface_height(projection.surface_size[1] as f32);
    bridge.set_graph_origin_x(projection.origin[0]);
    bridge.set_graph_origin_y(projection.origin[1]);
    // The pan is origin-shift-compensated by `reconcile_graph_origin_shift`, which
    // also persisted it to the session, so bridge and session agree this sync.
    bridge.set_graph_pan_x(pan[0]);
    bridge.set_graph_pan_y(pan[1]);
    bridge.set_graph_zoom(snapshot.view.zoom);

    // Minimap content bounds: the graph's authored extent (graph_bounds) shifted
    // into surface space by the projection origin, so it shares the coordinate
    // space of the node rows below. An empty graph has no meaningful extent, so
    // push the zero-size sentinel and let the minimap frame the viewport alone.
    let has_content = !snapshot.document.nodes.is_empty()
        || !snapshot.document.groups.is_empty()
        || !snapshot.document.notes.is_empty();
    if has_content {
        let bounds = graph_bounds(&snapshot.document);
        bridge.set_graph_content_x(bounds.x + projection.origin[0]);
        bridge.set_graph_content_y(bounds.y + projection.origin[1]);
        bridge.set_graph_content_width(bounds.width);
        bridge.set_graph_content_height(bounds.height);
    } else {
        bridge.set_graph_content_x(0.0);
        bridge.set_graph_content_y(0.0);
        bridge.set_graph_content_width(0.0);
        bridge.set_graph_content_height(0.0);
    }

    bridge.set_graph_node_rows(vec_model(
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
    bridge.set_graph_port_rows(vec_model(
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
    bridge.set_graph_wire_rows(vec_model(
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
    bridge.set_graph_group_rows(vec_model(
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
    bridge.set_graph_note_rows(vec_model(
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
    // Flat property-row data model (Commit 4): populated on every sync, consumed by
    // a later commit. The swatch is straight `[r, g, b, a]` bytes; transparent
    // (alpha 0) for every non-color row.
    bridge.set_graph_property_rows(vec_model(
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

fn clear_graph_surface(bridge: &EditorBridge) {
    bridge.set_graph_has_document(false);
    bridge.set_graph_asset_name(SharedString::new());
    bridge.set_graph_domain_label(SharedString::new());
    bridge.set_graph_status_label(SharedString::new());
    bridge.set_graph_diagnostic_label(SharedString::new());
    bridge.set_graph_node_rows(vec_model(Vec::<GraphNodeRow>::new()));
    bridge.set_graph_port_rows(vec_model(Vec::<GraphPortRow>::new()));
    bridge.set_graph_wire_rows(vec_model(Vec::<GraphWireRow>::new()));
    bridge.set_graph_group_rows(vec_model(Vec::<GraphGroupRow>::new()));
    bridge.set_graph_note_rows(vec_model(Vec::<GraphNoteRow>::new()));
    bridge.set_graph_property_rows(vec_model(Vec::<GraphPropertyRow>::new()));
    // Reset the minimap content bounds to the empty sentinel so a stale extent
    // never lingers on the next document open.
    bridge.set_graph_content_x(0.0);
    bridge.set_graph_content_y(0.0);
    bridge.set_graph_content_width(0.0);
    bridge.set_graph_content_height(0.0);
    bridge.set_graph_create_rows(vec_model(Vec::<GraphCreateRow>::new()));
    // The source cache and the popover search state belong to the (now closed)
    // document; drop them so a later document opens with a fresh, unfiltered palette.
    GRAPH_CREATE_SOURCE.with(|slot| slot.borrow_mut().clear());
    // Forget the previous projection origin so the next document to open is never
    // compensated against a closed document's origin (the reopen re-seeds it).
    LAST_GRAPH_ORIGIN.with(|slot| slot.set(None));
    bridge.set_graph_create_filter(SharedString::new());
    bridge.set_graph_create_highlight(0);
    bridge.set_graph_pending_port_id(SharedString::new());
}

fn set_graph_hit_projection(projection: &GraphProjection) {
    GRAPH_HIT_PROJECTION.with(|slot| {
        *slot.borrow_mut() = Some(GraphHitProjection {
            element_rects: projection.element_rects.clone(),
            wires: projection.wires.clone(),
        });
    });
}

fn clear_graph_hit_projection() {
    GRAPH_HIT_PROJECTION.with(|slot| *slot.borrow_mut() = None);
}

/// Classify the element under a surface-space graph point using the last pushed
/// projection. Pure with respect to the editor: it never touches the service and
/// never reprojects, so the `graph-hit-test` callback can call it on every idle
/// pointer move. Returns an empty hit when no document is projected.
pub(super) fn graph_hit_at_surface(point: [f32; 2]) -> GraphHit {
    GRAPH_HIT_PROJECTION.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|projection| graph_hit_at(&projection.element_rects, &projection.wires, point))
            .unwrap_or_default()
    })
}

/// Marquee hit-test over the last pushed projection: the top-level elements whose
/// rects intersect the surface-space band `(x, y, w, h)`. Like
/// `graph_hit_at_surface` this is pure with respect to the editor -- it reads the
/// thread-local geometry and never touches the service or reprojects -- so the
/// `graph-marquee-select` release handler can classify the band without a borrow.
pub(super) fn graph_elements_in_rect_surface(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> Vec<GraphElementId> {
    let band = GraphRect {
        x,
        y,
        width: w,
        height: h,
    };
    GRAPH_HIT_PROJECTION.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|projection| graph_elements_in_rect(&projection.element_rects, band))
            .unwrap_or_default()
    })
}

/// Snap a dragged node against the last pushed projection. `dragged` is the node
/// id string the `graph-drag-preview` callback carries; `desired` is the surface
/// top-left the raw drag would place it at. Pure with respect to the editor -- it
/// reads only the thread-local geometry, never the service -- so the transient
/// preview handler can call it on every pointer move without a borrow or
/// reprojection. Falls back to the desired position with no guides when no
/// document is projected or the id is unknown, so the caller keeps the raw drag.
pub(super) fn graph_drag_snap_surface(dragged: &str, desired: [f32; 2]) -> GraphSnap {
    GRAPH_HIT_PROJECTION.with(|slot| {
        let projection = slot.borrow();
        let Some(projection) = projection.as_ref() else {
            return GraphSnap {
                position: desired,
                guides: Vec::new(),
            };
        };
        let dragged_id = projection.element_rects.keys().copied().find(
            |element| matches!(element, GraphElementId::Node(node) if node.to_string() == dragged),
        );
        match dragged_id {
            Some(id) => graph_drag_snap(
                &projection.element_rects,
                id,
                desired,
                GRAPH_SNAP_GRID,
                GRAPH_ALIGN_THRESHOLD,
            ),
            None => GraphSnap {
                position: desired,
                guides: Vec::new(),
            },
        }
    })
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
/// re-projection: it reads only the thread-local source (never the service) and
/// writes only the popover's row/highlight props, so the filter handler stays
/// non-committing and never disturbs the pointer-capture invariant.
pub(super) fn refresh_graph_create_rows(bridge: &EditorBridge) {
    let filter = bridge.get_graph_create_filter();
    let rows = GRAPH_CREATE_SOURCE.with(|slot| {
        let source = slot.borrow();
        let candidates = source
            .iter()
            .map(|option| GraphCreateCandidate {
                label: option.label.as_str(),
                category: option.category.as_str(),
            })
            .collect::<Vec<_>>();
        rank_graph_create_options(&candidates, filter.as_str())
            .into_iter()
            .map(|index| {
                let option = &source[index];
                GraphCreateRow {
                    kind: SharedString::from(option.kind.as_str()),
                    label: SharedString::from(option.label.as_str()),
                    category: SharedString::from(option.category.as_str()),
                }
            })
            .collect::<Vec<_>>()
    });
    bridge.set_graph_create_rows(vec_model(rows));
    // A re-rank changes which row is first, so the highlight always returns to the
    // top match; keyboard nav then walks down from a well-defined start.
    bridge.set_graph_create_highlight(0);
}

/// Fill the enum-dropdown popover props from a pure `graph_node_property_options`
/// result and open it. `anchor` is the field's bottom-left in surface space (the
/// popover converts it through pan/zoom, like the wire/guide overlays). Writes
/// only transient per-window popover props -- no service borrow, no command, no
/// reprojection -- so this stays non-committing; the option click commits later
/// through the existing by-text setter. Transient state, so it is deliberately
/// never mirrored to floating windows.
pub(super) fn open_graph_enum_popover(
    bridge: &EditorBridge,
    node: &str,
    property: &str,
    anchor: [f32; 2],
    options: &[GraphEnumOption],
) {
    bridge.set_graph_enum_field_node(SharedString::from(node));
    bridge.set_graph_enum_field_property(SharedString::from(property));
    bridge.set_graph_enum_field_x(anchor[0]);
    bridge.set_graph_enum_field_y(anchor[1]);
    bridge.set_graph_enum_field_rows(vec_model(
        options
            .iter()
            .map(|option| GraphEnumRow {
                label: SharedString::from(option.label.as_str()),
                value: SharedString::from(option.value.as_str()),
                selected: option.selected,
            })
            .collect(),
    ));
    bridge.set_graph_enum_field_open(true);
}

fn graph_asset_name(snapshot: &GraphEditorSnapshot) -> String {
    snapshot
        .source_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Graph")
        .to_string()
}

fn graph_status(snapshot: &GraphEditorSnapshot) -> String {
    match &snapshot.import_state {
        GraphImportState::NotAttempted => format!("Revision {} | not compiled", snapshot.revision),
        GraphImportState::Imported => format!("Revision {} | compiled", snapshot.revision),
        GraphImportState::Failed(error) => {
            format!(
                "Revision {} | last-good output retained: {error}",
                snapshot.revision
            )
        }
    }
}

fn graph_diagnostic_summary(snapshot: &GraphEditorSnapshot) -> String {
    match snapshot.diagnostics.as_slice() {
        [] => String::new(),
        [only] => format!("{}: {}", only.code, only.message),
        diagnostics => format!(
            "{} diagnostics | {}: {}",
            diagnostics.len(),
            diagnostics[0].code,
            diagnostics[0].message
        ),
    }
}

fn vec_model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_graph::GraphSourceDocument;
    use std::path::PathBuf;

    const RICH: &[u8] = include_bytes!("../../../acacia-graph/tests/fixtures/rich.acaciadata");

    fn snapshot() -> GraphEditorSnapshot {
        let document = GraphSourceDocument::parse(RICH).unwrap().into_graph();
        GraphEditorSnapshot {
            asset_id: AssetId::from_stable_name("test://graph"),
            source_path: PathBuf::from("assets/graphs/example.acaciadata"),
            source_hash: "hash".to_string(),
            revision: 7,
            document,
            view: Default::default(),
            diagnostics: Vec::new(),
            import_state: GraphImportState::Imported,
        }
    }

    #[test]
    fn snapshot_projection_keeps_stable_rows() {
        let snapshot = snapshot();
        let projection = project_graph_snapshot(&snapshot).unwrap();
        assert_eq!(projection.nodes.len(), snapshot.document.nodes.len());
        assert_eq!(projection.ports.len(), 3);
        assert_eq!(projection.wires.len(), snapshot.document.edges.len());
    }

    #[test]
    fn graph_status_reports_last_good_retention_on_compile_failure() {
        let mut snapshot = snapshot();
        snapshot.import_state = GraphImportState::Failed("bad edge".to_string());
        let status = graph_status(&snapshot);
        assert!(status.contains("last-good output retained"));
        assert!(status.contains("bad edge"));
    }
}
