use super::ViewportInput;
use crate::editor_services::EditorServices;
use crate::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST;
use crate::scene_view_mode;
use crate::viewport_contract::ViewportViewMode;
use acacia_editor::project_capabilities::{
    navigation_overlay_capability_for_project, render_authoring_capabilities_for_project,
};
use acacia_editor::session::EditorSession;
use acacia_editor::state::ConsoleEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ViewportViewModeError {
    #[error("Viewport view mode failed: project packages do not enable acacia-rendering.")]
    RenderingDisabled,

    #[error("Viewport view mode failed: unknown mode {0}")]
    UnknownMode(i32),
}

impl EditorServices {
    pub fn set_viewport_view_mode(&self, index: i32) -> Result<ViewportViewMode, ViewportViewModeError> {
        let enabled = self
            .project_root()
            .and_then(|root| render_authoring_capabilities_for_project(&root).ok())
            .is_some_and(|capabilities| capabilities.0);
        if !enabled {
            return Err(ViewportViewModeError::RenderingDisabled);
        }
        let mode = ViewportViewMode::from_index(index).ok_or(ViewportViewModeError::UnknownMode(index))?;
        self.render().set_viewport_view_mode(mode);
        self.render().request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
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
            self.session().borrow_mut().push_console_entry(ConsoleEntry::error(
                format!("Scene view mode was not saved: {error}"),
                "viewport",
            ));
        }
    }

    pub fn set_follow_game_camera_effects(&self, enabled: bool) -> bool {
        let enabled = enabled
            && self
                .project_root()
                .and_then(|root| render_authoring_capabilities_for_project(&root).ok())
                .is_some_and(|capabilities| capabilities.2);
        self.render().set_follow_game_camera_effects(enabled);
        self.render().request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        self.render().follows_game_camera_effects()
    }

    pub fn set_navigation_overlay_visible(&self, visible: bool) -> bool {
        let visible = visible
            && self
                .project_root()
                .and_then(|root| navigation_overlay_capability_for_project(&root).ok())
                .unwrap_or(false);
        self.render().set_navigation_overlay_visible(visible);
        self.render().request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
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
        if self.follow_focused_game(session).is_none() {
            return;
        }
        let [x, y] = position;
        self.set_game_position(x, y);
        if let Some((button, kind)) = button {
            self.game_pointer(button, kind);
        }
        let _ = session.send_play_pointer(x, y, &self.play_buttons);
    }
}
