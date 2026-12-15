use crate::graph_surface::GraphSurfaceState;
use crate::session::GraphEditing;
use crate::snapshot::GraphSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UiActionId, UiEventId, UiEventPhase};
use acacia_ui_script::UiActionEvent;

use super::Graph;

impl Graph {
    pub fn observe_event(&mut self, event: &UiActionEvent) -> bool {
        if matches!(
            event.what(),
            (UiEventId::Focus, UiEventPhase::Start) | (UiEventId::Press, UiEventPhase::Start)
        ) && !matches!(
            event.authored_id(),
            "graph-canvas" | "graph-node" | "graph-port" | "graph-minimap"
        ) && !event.authored_id().starts_with("menu-")
        {
            return self.edit_target.take().is_some();
        }
        false
    }

    /// Slint's Edit menu shows Copy and Paste only in the graph edit context,
    /// where its focused graph also enables Duplicate (`main.slint` 219-252,
    /// `EditCommandState::commands`). Delete keeps acting on the world.
    pub fn configure_menu(&self, menus: &mut [acacia_window::WindowMenu], session: &SessionHandle) {
        use acacia_window::{WindowMenuEntry, WindowMenuItem, WindowShortcut};
        let Some(menu) = menus.iter_mut().find(|menu| menu.id == "menu-edit") else {
            return;
        };
        if !self.edit_context(session) {
            return;
        }
        let editable = !session.read().snapshot.play_session_state.is_active();
        for entry in &mut menu.entries {
            if let WindowMenuEntry::Item(item) = entry
                && item.id == "duplicate"
            {
                item.enabled = editable;
            }
        }
        for (offset, id, label, key, enabled) in [
            (0, "copy", "Copy", "KeyC", true),
            (1, "paste", "Paste", "KeyV", self.clipboard),
        ] {
            let mut item = WindowMenuItem::new(id, label, editable && enabled);
            item.shortcut = Some(WindowShortcut::new(format!("Keyboard/{key}"), true, false));
            item.allow_in_text = false;
            menu.entries.insert(3 + offset, WindowMenuEntry::Item(item));
        }
    }

    pub fn edit_context(&self, session: &SessionHandle) -> bool {
        self.bounds[2] > 0.0
            && self.bounds[3] > 0.0
            && self.edit_target.is_some()
            && self.edit_target
                == session
                    .read()
                    .snapshot
                    .graph_panel()
                    .graph_editor
                    .as_ref()
                    .map(|graph| graph.asset_id)
    }

    pub fn command(
        &mut self,
        action: UiActionId,
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        if !self.edit_context(session) {
            return None;
        }
        let name = ["copy", "paste", "duplicate"]
            .into_iter()
            .find(|name| action == UiActionId::from_name(&format!("--{name}")))?;
        let center = [self.bounds[2] / 2.0, self.bounds[3] / 2.0];
        session.with_services(move |services| {
            let mut session = services.session().borrow_mut();
            let result = match name {
                "copy" => session.graphs_mut().copy_graph_selection(),
                "duplicate" => services.domain::<GraphSurfaceState>().duplicate(&mut session),
                _ => {
                    let view = session
                        .graphs()
                        .graph_snapshot()
                        .ok_or_else(|| acacia_editor_ui::actions::ShellActionError::refused("No graph is selected"))?
                        .view;
                    services.domain::<GraphSurfaceState>().paste_at(
                        &mut session,
                        [
                            (center[0] - view.pan[0]) / view.zoom,
                            (center[1] - view.pan[1]) / view.zoom,
                        ],
                    )
                }
            };
            services.render().refresh_editor(&mut session, &result.refresh_hints);
            acacia_editor_ui::actions::result(result)
        })
    }
}
