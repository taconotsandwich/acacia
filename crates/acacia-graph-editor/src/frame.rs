use crate::session::GraphEditing;
use acacia_editor::dock::controller::DockWindow;
use acacia_editor_host::session_thread::SessionHandle;

use crate::graph_surface::{
    GraphMenuView, GraphPanel, GraphProjectionError, GraphSurfaceState, GraphView, project_node_preview,
};
use acacia_graph::GraphLiveState;

pub struct GraphFrame {
    pub panel: Result<Option<GraphPanel>, GraphProjectionError>,
    pub view: GraphView,
    pub menus: Option<GraphMenuView>,
    pub clipboard: bool,
    pub compatible_ports: Vec<String>,
    pub live: Option<GraphLiveState>,
}

pub struct GraphNodePreview {
    pub asset: acacia_core::AssetId,
    pub revision: u64,
    pub node: String,
    pub position: [f32; 2],
}

pub trait GraphSessionHandle {
    fn graph_frame(
        &self,
        owner: Option<DockWindow>,
        preview: Option<GraphNodePreview>,
        wire_source: Option<String>,
        capture_live: bool,
    ) -> Option<GraphFrame>;
}

impl GraphSessionHandle for SessionHandle {
    fn graph_frame(
        &self,
        owner: Option<DockWindow>,
        preview: Option<GraphNodePreview>,
        wire_source: Option<String>,
        capture_live: bool,
    ) -> Option<GraphFrame> {
        self.query_services(move |services| {
            let surface = services.domain::<GraphSurfaceState>();
            let mut session = services.session().borrow_mut();
            let previous_pan = session.graphs().graph_snapshot().map(|graph| graph.view.pan);
            let mut panel = surface.project_session(&mut session);
            if panel.as_ref().is_some_and(|panel| Some(panel.pan) != previous_pan) {
                session.publish_snapshot();
            }
            let mut panel = match (panel.as_mut(), preview, session.graphs().graph_snapshot()) {
                (Some(open_panel), Some(preview), Some(snapshot))
                    if preview.asset == snapshot.asset_id && preview.revision == snapshot.revision =>
                {
                    match project_node_preview(&snapshot, open_panel.projection.origin, &preview.node, preview.position)
                    {
                        Ok(projection) => {
                            open_panel.projection = projection;
                            Ok(panel)
                        }
                        Err(error) => Err(error),
                    }
                }
                _ => Ok(panel),
            };
            let live = if capture_live && panel.as_ref().ok().and_then(Option::as_ref).is_some() {
                let state = session.graphs_mut().graph_live_state();
                if let Ok(Some(open_panel)) = panel.as_mut() {
                    open_panel.projection.apply_live_state(&state);
                }
                Some(state)
            } else {
                None
            };
            if let Ok(Some(open_panel)) = panel.as_mut()
                && let Some(session_id) = session.graphs().active_session_id()
                && let Some(snapshot) = session.graphs().snapshot_for_session(session_id)
                && snapshot
                    .schema
                    .as_ref()
                    .is_some_and(|schema| !schema.node_previews.is_empty())
                && session
                    .graphs()
                    .node_preview_provider(snapshot.document.domain.key.as_str())
                    .is_some()
                && let Ok((answers, logged_error)) = session.graphs_mut().evaluate_node_previews(session_id, None)
            {
                open_panel.projection.apply_node_previews(&answers);
                if logged_error {
                    session.publish_snapshot();
                }
            }
            let compatible_ports = wire_source
                .as_ref()
                .and_then(|source| {
                    panel.as_ref().ok().and_then(Option::as_ref).map(|panel| {
                        let ports: Vec<String> =
                            panel.projection.ports.iter().map(|port| port.id.to_string()).collect();
                        session.graphs().graph_connectable_ports(source, &ports)
                    })
                })
                .unwrap_or_default();
            GraphFrame {
                panel,
                view: surface.view(),
                menus: owner.map(|owner| surface.menu_view(&owner)),
                clipboard: session.graphs().has_graph_clipboard(),
                compatible_ports,
                live,
            }
        })
    }
}
