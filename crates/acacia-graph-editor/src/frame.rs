use crate::session::GraphEditing;
use acacia_editor::dock::controller::DockWindow;
use acacia_editor_host::session_thread::SessionHandle;

use crate::graph_surface::{
    GraphMenuView, GraphPanel, GraphSurfaceState, GraphView, project_node_preview,
};

pub struct GraphFrame {
    pub panel: Result<Option<GraphPanel>, String>,
    pub view: GraphView,
    pub menus: Option<GraphMenuView>,
    pub clipboard: bool,
    pub compatible_ports: Vec<String>,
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
    ) -> Option<GraphFrame>;
}

impl GraphSessionHandle for SessionHandle {
    fn graph_frame(
        &self,
        owner: Option<DockWindow>,
        preview: Option<GraphNodePreview>,
        wire_source: Option<String>,
    ) -> Option<GraphFrame> {
        self.query_services(move |services| {
            let surface = services.domain::<GraphSurfaceState>();
            let mut session = services.session().borrow_mut();
            let previous_pan = session
                .graphs()
                .graph_snapshot()
                .map(|graph| graph.view.pan);
            let panel = surface.project_session(&mut session).and_then(|mut panel| {
                if panel
                    .as_ref()
                    .is_some_and(|panel| Some(panel.pan) != previous_pan)
                {
                    session.publish_snapshot();
                }
                if let (Some(panel), Some(preview), Some(snapshot)) =
                    (panel.as_mut(), preview, session.graphs().graph_snapshot())
                    && preview.asset == snapshot.asset_id
                    && preview.revision == snapshot.revision
                {
                    panel.projection = project_node_preview(
                        &snapshot,
                        panel.projection.origin,
                        &preview.node,
                        preview.position,
                    )?;
                }
                Ok(panel)
            });
            let compatible_ports = wire_source
                .as_ref()
                .and_then(|source| {
                    panel.as_ref().ok().and_then(Option::as_ref).map(|panel| {
                        let ports: Vec<String> = panel
                            .projection
                            .ports
                            .iter()
                            .map(|port| port.id.to_string())
                            .collect();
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
            }
        })
    }
}
