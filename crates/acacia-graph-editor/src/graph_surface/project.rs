use super::GraphSurfaceState;
use crate::graph_authoring::{GraphEditorSnapshot, GraphImportState};
use crate::graph_projection::{
    GraphPointPlane, GraphProjection, GraphProjector, GraphRect, GraphVariableTypeProjection,
    graph_bounds, graph_point_plane, graph_variable_types,
};
use crate::session::GraphEditing;
use acacia_editor::session::EditorSession;
use std::collections::HashSet;

/// One step of the path the view stands on, the top level first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphCrumb {
    pub label: String,
    pub current: bool,
}

#[derive(Clone)]
pub struct GraphPanel {
    pub asset: acacia_core::AssetId,
    pub revision: u64,
    pub projection: GraphProjection,
    pub pan: [f32; 2],
    pub zoom: f32,
    pub name: String,
    pub domain: String,
    pub status: String,
    pub diagnostic: String,
    pub content: GraphRect,
    /// The path to the region the view stands in. The top level alone at the
    /// top level.
    pub breadcrumbs: Vec<GraphCrumb>,
    /// The types of variable the graph can add.
    pub variable_types: Vec<GraphVariableTypeProjection>,
    /// The surface of the selected node, when its kind declares one.
    pub point_plane: Option<GraphPointPlane>,
}

impl GraphSurfaceState {
    pub fn project_session(
        &self,
        session: &mut EditorSession,
    ) -> Result<Option<GraphPanel>, String> {
        let Some(snapshot) = session.graphs().graph_snapshot() else {
            self.clear_document();
            return Ok(None);
        };
        self.reconcile_menus(session);
        let pending = self.view.borrow().pending_port.clone();
        let document = snapshot.region_document();
        if self
            .last_origin
            .get()
            .is_some_and(|(id, _)| id != snapshot.asset_id)
            || !document
                .nodes
                .iter()
                .flat_map(|node| &node.ports)
                .any(|port| port.id.to_string() == pending)
        {
            self.clear_pending_port();
        }
        self.replace_create_source(session.graphs().graph_node_create_options());
        let projection = match project_graph_snapshot(&snapshot) {
            Ok(projection) => projection,
            Err(error) => {
                self.clear_projection();
                return Err(error);
            }
        };
        // Each region's pan answers to its own origin, so a step to another is no shift.
        let region = snapshot.view.region.last().copied();
        if self.last_region.replace(region) != region {
            self.last_origin.set(None);
        }
        let pan = reconcile_graph_origin_shift(self, session, &snapshot, projection.origin);
        let has_content =
            !document.nodes.is_empty() || !document.groups.is_empty() || !document.notes.is_empty();
        let content = if has_content {
            let bounds = graph_bounds(&document, snapshot.schema.as_deref());
            GraphRect {
                x: bounds.x + projection.origin[0],
                y: bounds.y + projection.origin[1],
                ..bounds
            }
        } else {
            GraphRect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            }
        };
        self.set_projection(&projection);
        Ok(Some(GraphPanel {
            asset: snapshot.asset_id,
            revision: snapshot.revision,
            projection,
            pan,
            zoom: snapshot.view.zoom,
            name: graph_asset_name(&snapshot),
            domain: snapshot.document.domain.key.to_string(),
            status: graph_status(&snapshot),
            diagnostic: graph_diagnostic_summary(&snapshot),
            content,
            breadcrumbs: breadcrumbs(&snapshot),
            variable_types: graph_variable_types(snapshot.schema.as_deref()),
            point_plane: graph_point_plane(
                &document,
                snapshot.schema.as_deref(),
                &snapshot.view.selection.iter().copied().collect::<Vec<_>>(),
            ),
        }))
    }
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
pub fn reconcile_graph_origin_shift(
    state: &GraphSurfaceState,
    session: &mut EditorSession,
    snapshot: &GraphEditorSnapshot,
    new_origin: [f32; 2],
) -> [f32; 2] {
    let document = snapshot.asset_id;
    let pan = snapshot.view.pan;
    let zoom = snapshot.view.zoom;
    let compensated = state.compensate_origin(document, pan, zoom, new_origin);
    if compensated != pan {
        session.graphs_mut().set_graph_viewport(compensated, zoom);
    }
    compensated
}

pub fn project_graph_snapshot(snapshot: &GraphEditorSnapshot) -> Result<GraphProjection, String> {
    let selected = snapshot
        .view
        .selection
        .iter()
        .copied()
        .collect::<HashSet<_>>();
    let mut projection = GraphProjector::new(snapshot.schema.as_deref())
        .project(&snapshot.region_document(), &selected)?;
    projection.add_document_rows(&snapshot.document, snapshot.schema.as_deref());
    Ok(projection)
}

pub fn project_node_preview(
    snapshot: &GraphEditorSnapshot,
    origin: [f32; 2],
    node: &str,
    position: [f32; 2],
) -> Result<GraphProjection, String> {
    let mut document = snapshot.region_document().into_owned();
    let node = document
        .nodes
        .iter_mut()
        .find(|candidate| candidate.id.to_string() == node)
        .ok_or("The dragged graph node no longer exists")?;
    node.position = [position[0] - origin[0], position[1] - origin[1]];
    let mut projection = GraphProjector::new(snapshot.schema.as_deref()).project_at_origin(
        &document,
        &snapshot.view.selection.iter().copied().collect(),
        origin,
    )?;
    projection.add_document_rows(&snapshot.document, snapshot.schema.as_deref());
    Ok(projection)
}

fn breadcrumbs(snapshot: &GraphEditorSnapshot) -> Vec<GraphCrumb> {
    let path = &snapshot.view.region;
    let inner = path.iter().enumerate().map(|(index, id)| GraphCrumb {
        label: snapshot
            .document
            .node(*id)
            .map_or_else(String::new, |node| {
                let declared = snapshot
                    .schema
                    .as_deref()
                    .and_then(|schema| schema.node_kind(&node.kind.key));
                declared.map_or_else(
                    || {
                        node.kind
                            .key
                            .as_str()
                            .rsplit('.')
                            .next()
                            .unwrap_or("")
                            .to_string()
                    },
                    |kind| kind.title.clone(),
                )
            }),
        current: index + 1 == path.len(),
    });
    std::iter::once(GraphCrumb {
        label: graph_asset_name(snapshot),
        current: path.is_empty(),
    })
    .chain(inner)
    .collect()
}

fn graph_asset_name(snapshot: &GraphEditorSnapshot) -> String {
    snapshot
        .source_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Graph")
        .to_string()
}

pub(super) fn graph_status(snapshot: &GraphEditorSnapshot) -> String {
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
