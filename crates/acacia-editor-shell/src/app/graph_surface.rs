//! Graph snapshot -> shell projection adapter.
//!
//! Kept deliberately narrow: the service owns the authoring session and the
//! HTML projector owns view templates; this module only turns their read-only
//! result into Slint rows. No DOM state is ever converted back into Graph source.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
#[cfg(all(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-ui"
))]
use std::time::Duration;

use acacia_core::AssetId;
use acacia_editor::graph_authoring::{
    GraphEditorSnapshot, GraphEnumOption, GraphImportState, GraphNodeCreateOption,
};
use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorService;
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use acacia_graph::{DescriptorKey, GraphElementId, PortDirection};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::graph_projection::{
    graph_bounds, graph_drag_snap, graph_elements_in_rect, graph_hit_at, graph_wire_at,
    rank_graph_create_options, AuthoredGraphViewProvider, GraphCreateCandidate, GraphGuide,
    GraphHit, GraphHtmlProjection, GraphHtmlProjector, GraphRect, GraphSnap, GraphWireProjection,
    GRAPH_ALIGN_THRESHOLD, GRAPH_SNAP_GRID,
};
use crate::{
    EditorBridge, GraphCreateRow, GraphEnumRow, GraphGroupRow, GraphGuideRow, GraphNodeRow,
    GraphNoteRow, GraphPortRow, GraphPropertyRow, GraphWireRow, MainWindow,
};

use super::dock_floating::for_each_floating_window;
use super::surface_sync::copy_bridge_view_state;
use crate::dock::bind::DockState;
#[cfg(all(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-ui"
))]
use crate::viewport_contract::ViewportRenderer;

#[cfg(all(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-ui"
))]
struct GraphHtmlRenderState {
    renderer: ViewportRenderer,
    markup: String,
    pending_frames: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct GraphHtmlInteraction {
    pub(super) target_role: Option<String>,
    pub(super) target_id: Option<String>,
    pub(super) node_id: Option<String>,
    pub(super) property: Option<String>,
    /// 0-based component index when the committed field is one sub-input of a
    /// multi-component property; `None` for whole-value controls.
    pub(super) component: Option<usize>,
    pub(super) value: Option<String>,
    /// True when the clicked control is a projected enum field; the pointer handler
    /// opens the enum dropdown for it instead of committing.
    pub(super) enum_field: bool,
    /// Surface-space rect `[x, y, width, height]` of the enum field, used to anchor
    /// the dropdown. `None` unless `enum_field` is set.
    pub(super) field_rect: Option<[f32; 4]>,
    pub(super) clicked: bool,
    pub(super) text_focused: bool,
}

#[cfg(all(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-ui"
))]
thread_local! {
    static GRAPH_HTML_RENDERER: RefCell<Option<Rc<RefCell<GraphHtmlRenderState>>>> = const { RefCell::new(None) };
}

/// Owned copy of the last projection's hit geometry, kept thread-local so pure
/// pointer queries (`graph_wire_at_normalized`, `graph_hit_at_surface`) never
/// borrow the service. Carries the element rects (nodes/ports/groups/notes/edges)
/// and wires; the surface size converts a normalized point into surface space.
struct GraphHitProjection {
    surface_size: [u32; 2],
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
    let (snapshot, panel_snapshot, create_source, clipboard_has_fragment) = {
        let host = host.borrow();
        let service = host.service();
        (
            service.graph_snapshot(),
            service.snapshot(),
            service.graph_node_create_options(),
            service.has_graph_clipboard(),
        )
    };
    // The read-only borrow above is dropped before `sync_graph_projection` re-borrows
    // the host mutably, so the origin-shift compensation can persist through the
    // session viewport without a double borrow.
    sync_graph_projection(window, host, snapshot.as_ref(), &panel_snapshot);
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

/// Start the optional ordinary-HTML raster backend. The Slint graph geometry is
/// always available as a render-disabled fallback; this renderer becomes the
/// visual source of truth when the project's editor build includes UI+render.
pub(super) fn start_graph_surface_renderer(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
) -> Option<slint::Timer> {
    #[cfg(not(all(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-ui"
    )))]
    {
        let _ = (window, dock, host);
        None
    }

    #[cfg(all(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-ui"
    ))]
    {
        let state = Rc::new(RefCell::new(GraphHtmlRenderState {
            renderer: ViewportRenderer::new(1024, 720),
            markup: String::new(),
            pending_frames: 0,
        }));
        GRAPH_HTML_RENDERER.with(|slot| *slot.borrow_mut() = Some(Rc::clone(&state)));
        sync_graph_surface(window, host);

        let timer = slint::Timer::default();
        let weak = window.as_weak();
        let dock = Rc::clone(dock);
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(33),
            move || {
                let Some(window) = weak.upgrade() else {
                    return;
                };
                if !dock.borrow().is_graph_visible() {
                    return;
                }

                let mut state = state.borrow_mut();
                if state.pending_frames == 0 && !state.renderer.has_pending_readback() {
                    return;
                }
                if !state.renderer.gpu_ready() {
                    state.pending_frames = 0;
                    return;
                }

                let completed = if state.renderer.has_pending_readback() {
                    state.renderer.poll_pending_frame()
                } else {
                    state.pending_frames = state.pending_frames.saturating_sub(1);
                    let _ = state.renderer.render_runtime();
                    None
                };
                let Some(bytes) = completed else {
                    return;
                };
                let width = state.renderer.width();
                let height = state.renderer.height();
                drop(state);
                let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &bytes, width, height,
                );
                let bridge = window.global::<EditorBridge>();
                bridge.set_graph_frame(slint::Image::from_rgba8(buffer));
                bridge.set_graph_frame_ready(true);
                let source = window.global::<EditorBridge>();
                for_each_floating_window(|floating| {
                    copy_bridge_view_state(&source, &floating.global::<EditorBridge>());
                });
            },
        );
        Some(timer)
    }
}

fn queue_html_projection(window: &MainWindow, projection: &GraphHtmlProjection) {
    #[cfg(not(all(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-ui"
    )))]
    {
        let _ = (window, projection);
    }

    #[cfg(all(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-ui"
    ))]
    GRAPH_HTML_RENDERER.with(|slot| {
        let renderer = slot.borrow().as_ref().cloned();
        let Some(renderer) = renderer else {
            return;
        };
        let mut renderer = renderer.borrow_mut();
        if renderer.markup == projection.markup {
            return;
        }
        renderer.markup.clone_from(&projection.markup);
        renderer.renderer.reload_ui_document_surface(
            acacia_core::AssetId::from_stable_name("acacia://editor/graph/canvas-node"),
            acacia_ui::parse_ui_document(&projection.markup),
            projection.surface_size,
        );
        renderer.pending_frames = 8;
        window.global::<EditorBridge>().set_graph_frame_ready(false);
        window
            .global::<EditorBridge>()
            .set_graph_html_text_focused(false);
    });
}

fn clear_queued_html_surface() {
    #[cfg(all(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-ui"
    ))]
    GRAPH_HTML_RENDERER.with(|slot| {
        if let Some(renderer) = slot.borrow().as_ref() {
            let mut renderer = renderer.borrow_mut();
            renderer.markup.clear();
            renderer.pending_frames = 0;
        }
    });
}

pub(super) fn dispatch_graph_html_pointer(
    kind: &str,
    normalized: [f32; 2],
    held: bool,
) -> GraphHtmlInteraction {
    #[cfg(not(all(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-ui"
    )))]
    let mut interaction = {
        let _ = (kind, normalized, held);
        GraphHtmlInteraction::default()
    };

    #[cfg(all(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-ui"
    ))]
    let mut interaction = GRAPH_HTML_RENDERER.with(|slot| {
        let renderer = slot.borrow().as_ref().cloned();
        let Some(renderer) = renderer else {
            return GraphHtmlInteraction::default();
        };
        let mut renderer = renderer.borrow_mut();
        let width = renderer.renderer.width() as f32;
        let height = renderer.renderer.height() as f32;
        let inside = (0.0..=1.0).contains(&normalized[0]) && (0.0..=1.0).contains(&normalized[1]);
        let position = [normalized[0] * width, normalized[1] * height];
        let mut frame = acacia_ui::UiCanvasInputFrame {
            canvas_position: inside.then_some(position),
            event_position: position,
            pointer_held: held,
            ..acacia_ui::UiCanvasInputFrame::default()
        };
        match kind {
            "down" => frame.pointer_down = Some(0),
            "up" => frame.pointer_up = Some(0),
            "cancel" => {
                frame.canvas_position = None;
                frame.pointer_up = Some(0);
            }
            _ => {}
        }
        let interaction = renderer.renderer.dispatch_ui_document_surface_input(frame);
        renderer.pending_frames = renderer.pending_frames.max(2);
        GraphHtmlInteraction {
            target_role: interaction.target_role,
            target_id: interaction.target_id,
            node_id: interaction.node_id,
            property: interaction.property,
            component: interaction.component,
            value: interaction.value,
            enum_field: interaction.enum_field,
            field_rect: interaction.field_rect,
            clicked: interaction.clicked,
            text_focused: interaction.text_focused,
        }
    });

    if kind == "up" && interaction.target_id.is_none() {
        if let Some(edge) = graph_wire_at_normalized(normalized) {
            interaction.target_role = Some("edge".to_string());
            interaction.target_id = Some(edge.to_string());
            interaction.clicked = true;
        }
    }
    interaction
}

pub(super) fn dispatch_graph_html_key(key: &str) -> GraphHtmlInteraction {
    #[cfg(not(all(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-ui"
    )))]
    {
        let _ = key;
        GraphHtmlInteraction::default()
    }

    #[cfg(all(
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-ui"
    ))]
    {
        GRAPH_HTML_RENDERER.with(|slot| {
            let renderer = slot.borrow().as_ref().cloned();
            let Some(renderer) = renderer else {
                return GraphHtmlInteraction::default();
            };
            let mut renderer = renderer.borrow_mut();
            let mut frame = acacia_ui::UiCanvasInputFrame::default();
            match key {
                "Backspace" => frame.edit_keys.backspace = true,
                "Delete" => frame.edit_keys.delete = true,
                "ArrowLeft" => frame.edit_keys.left = true,
                "ArrowRight" => frame.edit_keys.right = true,
                "Home" => frame.edit_keys.home = true,
                "End" => frame.edit_keys.end = true,
                text => frame.committed_text.push_str(text),
            }
            let interaction = renderer.renderer.dispatch_ui_document_surface_input(frame);
            renderer.pending_frames = renderer.pending_frames.max(2);
            GraphHtmlInteraction {
                target_role: interaction.target_role,
                target_id: interaction.target_id,
                node_id: interaction.node_id,
                property: interaction.property,
                component: interaction.component,
                value: interaction.value,
                enum_field: interaction.enum_field,
                field_rect: interaction.field_rect,
                clicked: interaction.clicked,
                text_focused: interaction.text_focused,
            }
        })
    }
}

#[cfg(test)]
pub(super) fn project_graph_snapshot(
    snapshot: &GraphEditorSnapshot,
) -> Result<GraphHtmlProjection, String> {
    project_graph_snapshot_with_project(snapshot, None)
}

fn project_graph_snapshot_with_project(
    snapshot: &GraphEditorSnapshot,
    panel_snapshot: Option<&EditorPanelSnapshot>,
) -> Result<GraphHtmlProjection, String> {
    let selected = snapshot
        .view
        .selection
        .iter()
        .copied()
        .collect::<HashSet<_>>();
    let mut projector = GraphHtmlProjector::default();
    if let Some(panel_snapshot) = panel_snapshot {
        register_project_graph_views(&mut projector, panel_snapshot)?;
    }
    projector.project(&snapshot.document, &selected)
}

/// Project the open graph, compensate the session pan for any projection-origin
/// shift, and push the result to the bridge (plus the pure hit/raster surfaces).
///
/// Split out of `sync_graph_surface` so the read-only snapshot borrow is already
/// dropped by the time `reconcile_graph_origin_shift` needs the mutable service
/// borrow to persist the compensation. The projection is computed once, up front,
/// so the compensation reads the same origin the push then carries to the bridge.
fn sync_graph_projection(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    snapshot: Option<&GraphEditorSnapshot>,
    panel_snapshot: &EditorPanelSnapshot,
) {
    let bridge = window.global::<EditorBridge>();
    let Some(snapshot) = snapshot else {
        clear_graph_surface(&bridge);
        clear_graph_hit_projection();
        clear_queued_html_surface();
        return;
    };
    let projection = match project_graph_snapshot_with_project(snapshot, Some(panel_snapshot)) {
        Ok(projection) => projection,
        Err(error) => {
            bridge.set_graph_has_document(true);
            bridge.set_graph_frame_ready(false);
            bridge.set_graph_diagnostic_label(SharedString::from(format!(
                "Graph view projection failed: {error}"
            )));
            clear_graph_hit_projection();
            clear_queued_html_surface();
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
    queue_html_projection(window, &projection);
}

/// Register project-authored node templates. A UIDocument opts in with one
/// asset label per node kind: `graph-view:<descriptor-key>`. This keeps the
/// node view independently authorable through the existing UIDocument tools;
/// packages can ship the same assets in their project template without a
/// shell-specific Rust widget registration path.
fn register_project_graph_views(
    projector: &mut GraphHtmlProjector,
    snapshot: &EditorPanelSnapshot,
) -> Result<(), String> {
    for asset in &snapshot.assets {
        for label in &asset.labels {
            let Some(kind_text) = label.strip_prefix("graph-view:") else {
                continue;
            };
            let kind = DescriptorKey::new(kind_text).map_err(|error| {
                format!(
                    "UIDocument asset '{}' has invalid Graph view label '{}': {error}",
                    asset.path, label
                )
            })?;
            let (source_file, markup) = read_graph_view_source(snapshot, asset)?;
            let linked_css =
                read_graph_view_stylesheets(&snapshot.project_path, &source_file, &markup)?;
            let provider = AuthoredGraphViewProvider::from_uidocument(&markup, linked_css)
                .map_err(|error| format!("Graph view '{}': {error}", asset.path))?;
            projector
                .views_mut()
                .register(kind, Arc::new(provider))
                .map_err(|error| format!("{error}; conflicting asset '{}'.", asset.path))?;
        }
    }
    Ok(())
}

fn read_graph_view_source(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<(PathBuf, String), String> {
    let source = asset
        .path
        .split_once('#')
        .map(|(file, _)| file)
        .unwrap_or(&asset.path);
    let extension = Path::new(source)
        .extension()
        .and_then(|value| value.to_str());
    if asset.kind != "UIDocument" && !matches!(extension, Some("html" | "htm")) {
        return Err(format!(
            "Asset '{}' uses a graph-view label but is not a UIDocument.",
            asset.path
        ));
    }
    let source_file = project_source_file(&snapshot.project_path, source).ok_or_else(|| {
        format!(
            "Graph view UIDocument source '{}' was not found inside the project.",
            source
        )
    })?;
    let markup = std::fs::read_to_string(&source_file)
        .map_err(|error| format!("Failed to read {}: {error}", source_file.display()))?;
    Ok((source_file, markup))
}

fn project_source_file(project_path: &str, source: &str) -> Option<PathBuf> {
    let root = Path::new(project_path).canonicalize().ok()?;
    for candidate in [root.join(source), root.join("assets").join(source)] {
        if let Ok(canonical) = candidate.canonicalize() {
            if canonical.starts_with(&root) && canonical.is_file() {
                return Some(canonical);
            }
        }
    }
    None
}

fn read_graph_view_stylesheets(
    project_path: &str,
    document: &Path,
    markup: &str,
) -> Result<Vec<String>, String> {
    let hrefs = acacia_editor::ui_document::linked_stylesheet_hrefs(markup)
        .map_err(|error| format!("Failed to read Graph view stylesheet links: {error}"))?;
    if hrefs.is_empty() {
        return Ok(Vec::new());
    }
    let project_root = Path::new(project_path)
        .canonicalize()
        .map_err(|error| format!("Failed to resolve project root '{project_path}': {error}"))?;
    let document_dir = document.parent().ok_or_else(|| {
        format!(
            "Graph view '{}' has no parent directory.",
            document.display()
        )
    })?;
    hrefs
        .into_iter()
        .map(|href| {
            if href.contains("://") || Path::new(&href).is_absolute() {
                return Err(format!(
                    "Graph view stylesheet '{href}' must be project-local."
                ));
            }
            let path = document_dir.join(&href).canonicalize().map_err(|error| {
                format!(
                    "Graph view stylesheet '{href}' linked by '{}' was not found: {error}",
                    document.display()
                )
            })?;
            if !path.starts_with(&project_root)
                || path.extension().and_then(|value| value.to_str()) != Some("css")
            {
                return Err(format!(
                    "Graph view stylesheet '{}' must resolve to a project-local .css file.",
                    path.display()
                ));
            }
            std::fs::read_to_string(&path)
                .map_err(|error| format!("Failed to read {}: {error}", path.display()))
        })
        .collect()
}

fn push_graph_projection(
    bridge: &EditorBridge,
    snapshot: &GraphEditorSnapshot,
    projection: &GraphHtmlProjection,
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
    bridge.set_graph_frame_ready(false);
    bridge.set_graph_html_text_focused(false);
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

fn set_graph_hit_projection(projection: &GraphHtmlProjection) {
    GRAPH_HIT_PROJECTION.with(|slot| {
        *slot.borrow_mut() = Some(GraphHitProjection {
            surface_size: projection.surface_size,
            element_rects: projection.element_rects.clone(),
            wires: projection.wires.clone(),
        });
    });
}

fn clear_graph_hit_projection() {
    GRAPH_HIT_PROJECTION.with(|slot| *slot.borrow_mut() = None);
}

fn graph_wire_at_normalized(normalized: [f32; 2]) -> Option<acacia_graph::EdgeId> {
    if !(0.0..=1.0).contains(&normalized[0]) || !(0.0..=1.0).contains(&normalized[1]) {
        return None;
    }
    GRAPH_HIT_PROJECTION.with(|slot| {
        let projection = slot.borrow();
        let projection = projection.as_ref()?;
        graph_wire_at(
            &projection.wires,
            [
                normalized[0] * projection.surface_size[0] as f32,
                normalized[1] * projection.surface_size[1] as f32,
            ],
            7.0,
        )
    })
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
    use acacia_editor::state::EditorState;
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
    fn snapshot_projection_keeps_stable_rows_and_html_contract_together() {
        let snapshot = snapshot();
        let projection = project_graph_snapshot(&snapshot).unwrap();
        assert_eq!(projection.nodes.len(), snapshot.document.nodes.len());
        assert_eq!(projection.ports.len(), 3);
        assert_eq!(projection.wires.len(), snapshot.document.edges.len());
        for node in &projection.nodes {
            assert!(projection
                .markup
                .contains(&format!("data-acacia-id=\"{}\"", node.id)));
        }
    }

    #[test]
    fn graph_status_reports_last_good_retention_on_compile_failure() {
        let mut snapshot = snapshot();
        snapshot.import_state = GraphImportState::Failed("bad edge".to_string());
        let status = graph_status(&snapshot);
        assert!(status.contains("last-good output retained"));
        assert!(status.contains("bad edge"));
    }

    #[test]
    fn labeled_project_uidocument_registers_an_authored_node_view() {
        let project = tempfile::tempdir().unwrap();
        let ui_dir = project.path().join("assets/ui");
        std::fs::create_dir_all(&ui_dir).unwrap();
        std::fs::write(
            ui_dir.join("shader-node.css"),
            ".project-node { color: #eeeeee; }",
        )
        .unwrap();
        std::fs::write(
            ui_dir.join("shader-node.html"),
            r#"<html>
                <head><link rel="stylesheet" href="shader-node.css"></link></head>
                <body><article data-acacia-id="node" data-graph-role="node" class="project-node">
                    <label data-acacia-id="title" data-graph-bind-text="node.title"></label>
                    <div data-acacia-id="outputs" data-graph-slot="outputs"></div>
                    <slider data-acacia-id="factor" data-graph-property="factor"></slider>
                </article></body>
            </html>"#,
        )
        .unwrap();
        let mut state = EditorState::default();
        state.set_project(
            "Graph View Test",
            project.path().display().to_string(),
            "ready",
        );
        state.set_assets(vec![AssetEntry::new(
            "view",
            "shader-node.html",
            "UIDocument",
            "assets/ui/shader-node.html",
        )
        .with_labels(vec!["graph-view:acacia.test.node.source".to_string()])]);

        let projection = project_graph_snapshot_with_project(&snapshot(), Some(&state.snapshot()))
            .expect("labeled UIDocument should register as the source-node view");
        assert!(projection.markup.contains("project-node graph-node"));
        assert!(projection.markup.contains(">source</label>"));
        assert!(projection.markup.contains("value=\"0.5\""));
        assert!(projection
            .markup
            .contains(".project-node { color: #eeeeee; }"));
    }

    #[test]
    fn duplicate_project_view_labels_report_the_conflicting_kind() {
        let project = tempfile::tempdir().unwrap();
        let ui_dir = project.path().join("assets/ui");
        std::fs::create_dir_all(&ui_dir).unwrap();
        let template = r#"<html><body><section data-acacia-id="node" data-graph-role="node"></section></body></html>"#;
        std::fs::write(ui_dir.join("one.html"), template).unwrap();
        std::fs::write(ui_dir.join("two.html"), template).unwrap();
        let label = vec!["graph-view:acacia.test.node.source".to_string()];
        let mut state = EditorState::default();
        state.set_project(
            "Graph View Test",
            project.path().display().to_string(),
            "ready",
        );
        state.set_assets(vec![
            AssetEntry::new("one", "one.html", "UIDocument", "assets/ui/one.html")
                .with_labels(label.clone()),
            AssetEntry::new("two", "two.html", "UIDocument", "assets/ui/two.html")
                .with_labels(label),
        ]);

        let error =
            project_graph_snapshot_with_project(&snapshot(), Some(&state.snapshot())).unwrap_err();
        assert!(error.contains("provider conflict"), "{error}");
        assert!(error.contains("acacia.test.node.source"), "{error}");
    }
}
