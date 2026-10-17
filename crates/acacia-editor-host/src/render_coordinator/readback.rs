impl super::RenderCoordinator {
    pub fn capture_session_game_view(
        &self,
        session: &mut acacia_editor::session::EditorSession,
        width: Option<u32>,
        height: Option<u32>,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let (capture_width, capture_height) = capture_size(width, height, self.game_view_size());
        if session.play_session_state().is_active() {
            session.set_play_viewport(acacia_editor::play::PlayViewport {
                width: capture_width,
                height: capture_height,
                ..session.play_viewport()
            })?;
            let frame = session.play_frame()?;
            let mut report = |error: String| {
                session
                    .push_console_entry(acacia_editor::state::ConsoleEntry::error(error, "play"));
            };
            self.capture_game_view(
                width,
                height,
                super::GameViewCapture::Play(&frame, &mut report),
            )
        } else {
            let world = session
                .to_node_file()
                .map_err(|err| format!("game view serialize failed: {err}"))?;
            self.capture_game_view(width, height, super::GameViewCapture::Authoring(&world))
        }
    }
}

pub fn capture_size(width: Option<u32>, height: Option<u32>, current: (u32, u32)) -> (u32, u32) {
    match (width, height) {
        (Some(width), Some(height)) => (width.clamp(1, 4096), height.clamp(1, 4096)),
        _ => current,
    }
}

#[cfg(test)]
#[path = "../tests/render_capture.rs"]
mod tests;

#[cfg(all(test, feature = "editor-package-acacia-rendering3d"))]
#[path = "../tests/readback_presentation.rs"]
mod presentation_tests;
