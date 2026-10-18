use std::time::{Duration, Instant};

use acacia_editor::play::frame_ring::FrameRing;
use acacia_editor::session::EditorSession;

use crate::viewport_contract::Presentation;

/// How long a capture waits for a session that draws its own frames to
/// present one at the capture's size: as long as the session's own answers
/// may take.
const PRESENTED_FRAME_TIMEOUT: Duration = Duration::from_secs(10);

impl super::RenderCoordinator {
    pub fn capture_session_game_view(
        &self,
        session: &mut EditorSession,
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
            if session.play_frames().is_some() {
                return self.capture_presented_game_view(session, capture_width, capture_height);
            }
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

    /// The frame a session that draws its own frames presented at the
    /// capture's size, read back as the Game View shows it.
    fn capture_presented_game_view(
        &self,
        session: &mut EditorSession,
        width: u32,
        height: u32,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let at_size = |ring: &FrameRing| {
            (ring.width(), ring.height()) == (width, height) && ring.newest_sequence() > 0
        };
        // A session draws its current frame into a new ring as it gets one,
        // so only one that has not drawn its first frame yet advances, to
        // draw it.
        if !session.play_frames().is_some_and(at_size) {
            session.step_play_mode(1)?;
        }
        let deadline = Instant::now() + PRESENTED_FRAME_TIMEOUT;
        let mut state = self.state_mut();
        loop {
            let Some(ring) = session.play_frames() else {
                return Err("play stopped before it presented a frame".to_string());
            };
            if at_size(ring) {
                match state.game_view.present_ring_frame(ring) {
                    Presentation::Published(_) => break,
                    Presentation::Unavailable if state.game_view.shows_ring_frame(ring) => break,
                    Presentation::Unavailable => {
                        return Err("the Game View cannot show the play session's frames".into())
                    }
                    Presentation::Busy => {}
                }
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "play presented no {width}x{height} frame within {PRESENTED_FRAME_TIMEOUT:?}"
                ));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        state.game_view.read_presented_frame()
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

#[cfg(all(test, feature = "editor-package-acacia-rendering3d"))]
#[path = "../tests/presented_game_view.rs"]
mod presented_tests;
