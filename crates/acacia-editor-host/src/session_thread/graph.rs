use acacia_editor::dock::controller::DockWindow;

use super::{mpsc, EditorHostResponse, SessionHandle};
use crate::graph_surface::{project_node_preview, GraphMenuView, GraphPanel, GraphView};

pub struct GraphFrame {
    pub panel: Result<Option<GraphPanel>, String>,
    pub view: GraphView,
    pub menus: Option<GraphMenuView>,
    pub clipboard: bool,
}

pub struct GraphNodePreview {
    pub asset: acacia_core::AssetId,
    pub revision: u64,
    pub node: String,
    pub position: [f32; 2],
}

impl SessionHandle {
    /// Project the graph without publishing a new editor snapshot for a read.
    /// Origin compensation is the one view mutation and publishes only when it changes pan.
    pub fn graph_frame(
        &self,
        owner: Option<DockWindow>,
        preview: Option<GraphNodePreview>,
    ) -> Option<GraphFrame> {
        let (produced, values) = mpsc::channel();
        self.run_state(move |state| {
            if let Some(services) = state.services() {
                let surface = services.graph_surface();
                let mut session = services.session().borrow_mut();
                let previous_pan = session.graph_snapshot().map(|graph| graph.view.pan);
                let panel = surface.project_session(&mut session).and_then(|mut panel| {
                    if panel
                        .as_ref()
                        .is_some_and(|panel| Some(panel.pan) != previous_pan)
                    {
                        session.publish_snapshot();
                    }
                    if let (Some(panel), Some(preview), Some(snapshot)) =
                        (panel.as_mut(), preview, session.graph_snapshot())
                    {
                        if preview.asset == snapshot.asset_id
                            && preview.revision == snapshot.revision
                        {
                            panel.projection = project_node_preview(
                                &snapshot,
                                panel.projection.origin,
                                &preview.node,
                                preview.position,
                            )?;
                        }
                    }
                    Ok(panel)
                });
                let _ = produced.send(GraphFrame {
                    panel,
                    view: surface.view(),
                    menus: owner.map(|owner| surface.menu_view(&owner)),
                    clipboard: session.has_graph_clipboard(),
                });
            }
            EditorHostResponse::success(None)
        });
        values.try_recv().ok()
    }
}
