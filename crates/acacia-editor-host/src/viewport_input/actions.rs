use super::ViewportInput;
use crate::editor_services::EditorServices;
use crate::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST;
use crate::scene_view_mode;
use crate::viewport_contract::ViewportViewMode;
use acacia_editor::project_capabilities::{
    navigation_overlay_capability_for_project, render_authoring_capabilities_for_project,
};
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::ConsoleEntry;

impl EditorServices {
    pub fn activate_transform_tool(&self, requested: i32) -> EditorCommandResult {
        let id = match requested {
            0 => "select",
            2 => "rotate",
            3 => "scale",
            _ => "move",
        };
        self.session().borrow_mut().activate_tool(id)
    }

    pub fn set_viewport_view_mode(&self, index: i32) -> Result<ViewportViewMode, String> {
        let enabled = self
            .project_root()
            .and_then(|root| render_authoring_capabilities_for_project(&root).ok())
            .is_some_and(|capabilities| capabilities.0);
        if !enabled {
            return Err(
                "Viewport view mode failed: project packages do not enable acacia-rendering."
                    .into(),
            );
        }
        let mode = ViewportViewMode::from_index(index)
            .ok_or_else(|| format!("Viewport view mode failed: unknown mode {index}"))?;
        self.render().set_viewport_view_mode(mode);
        self.render()
            .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        self.save_scene_view_mode(mode);
        Ok(mode)
    }

    /// Keep the user's pick for the open project, reporting a failed save.
    fn save_scene_view_mode(&self, mode: ViewportViewMode) {
        let Some(root) = self.project_root() else {
            return;
        };
        let Some(paths) = self.dock().borrow().user_paths().cloned() else {
            return;
        };
        if let Err(error) = scene_view_mode::save(&paths, &root, mode) {
            self.session()
                .borrow_mut()
                .push_console_entry(ConsoleEntry::error(
                    format!("Scene view mode was not saved: {error}"),
                    "viewport",
                ));
        }
    }

    pub fn set_navigation_overlay_visible(&self, visible: bool) -> bool {
        let visible = visible
            && self
                .project_root()
                .and_then(|root| navigation_overlay_capability_for_project(&root).ok())
                .unwrap_or(false);
        self.render().set_navigation_overlay_visible(visible);
        self.render()
            .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        visible
    }
}

impl ViewportInput {
    /// Tell the game where the pointer is over the Game View, and the button
    /// edge it made. Only a focused Game View is the game's window, so a
    /// pointer over one without focus reaches nothing, as the keyboard does.
    pub fn forward_game_pointer(
        &mut self,
        session: &mut EditorSession,
        position: [f32; 2],
        button: Option<(&str, &str)>,
    ) {
        if !session.play_session_state().is_active() || !session.play_viewport().focused {
            return;
        }
        let [x, y] = position;
        self.set_game_position(x, y);
        if let Some((button, kind)) = button {
            self.game_pointer(button, kind);
        }
        let _ = session.send_play_pointer(x, y, self.play_buttons());
    }

    pub fn forward_game_key(&mut self, session: &mut EditorSession, text: &str, pressed: bool) {
        if !session.play_session_state().is_active() {
            return;
        }
        let update = self.game_key(text, pressed);
        if let Some(text) = update.text {
            let _ = session.send_play_text(&text);
        }
        if let Some(keys) = update.keys {
            let _ = session.send_play_input(&keys);
        }
    }
}
