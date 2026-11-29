//! Steps through nested regions: a second click enters a container, and the
//! toolbar's breadcrumbs and up button walk back out.

use crate::graph_surface::GraphPanel;
use crate::session::GraphEditing;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRow};
use acacia_ui_api::UiActionPayloadData;

use super::Graph;

/// Whether the view stands below the graph's top level.
pub(super) fn nested(panel: &GraphPanel) -> bool {
    panel.breadcrumbs.len() > 1
}

/// One row per step of the path, keyed by its depth.
pub(super) fn crumbs(panel: &GraphPanel) -> Vec<UiCollectionRow> {
    panel
        .breadcrumbs
        .iter()
        .enumerate()
        .map(|(depth, crumb)| {
            UiCollectionRow::new(depth.to_string())
                .text("label", &crumb.label)
                .text("class", if crumb.current { "current" } else { "" })
                .flag("inner", depth > 0)
        })
        .collect()
}

impl Graph {
    pub(super) fn handle_region(
        &self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if !matches!(event.payload(), Some(UiActionPayloadData::Command(_))) {
            return None;
        }
        let result = match event.authored_id() {
            "graph-crumb" => {
                let depth = event.item_text_key()?.parse().ok()?;
                session.command(move |session| session.graphs_mut().navigate_graph_region(depth))?
            }
            "graph-region-up" => {
                session.command(|session| session.graphs_mut().leave_graph_region())?
            }
            _ => return None,
        };
        Some(acacia_editor_ui::actions::result(result))
    }

    /// A node released where it was pressed. The second such click enters it, when
    /// it holds a region.
    pub(super) fn node_clicked(
        &mut self,
        node: String,
        point: [f32; 2],
        now: f64,
        session: &SessionHandle,
    ) -> Result<(), String> {
        if !self.input.second_click(now, point) {
            return Ok(());
        }
        let target = node.clone();
        let holds =
            session.with_session(move |session| session.graphs().graph_node_holds_region(&target));
        if holds != Some(true) {
            return Ok(());
        }
        let entered =
            session.command(move |session| session.graphs_mut().enter_graph_region(&node));
        entered.map_or(Ok(()), acacia_editor_ui::actions::result)
    }
}
