use std::time::{Duration, Instant};

use acacia_editor::play::frame_ring::FrameRing;
use acacia_editor::session::EditorSession;

use crate::viewport_contract::Presentation;

/// How long a capture waits for the play session to present a frame at the
/// capture's size: as long as the session's own answers may take.
const PRESENTED_FRAME_TIMEOUT: Duration = Duration::from_secs(10);

impl super::RenderCoordinator {
    pub fn capture_session_game_view(
        &self,
        session: &mut EditorSession,
        width: Option<u32>,
        height: Option<u32>,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let (capture_width, capture_height) =
            capture_size(width, height, self.game_view_frame_size(session));
        if session.play_session_state().is_active() {
            session.set_play_viewport(acacia_editor::play::PlayViewport {
                width: capture_width,
                height: capture_height,
                ..session.play_viewport()
            })?;
            if session.play_frames().is_none() {
                return Err("the play session draws no frames for the Game View to show".into());
            }
            self.capture_presented_game_view(session, capture_width, capture_height)
        } else {
            let world = session
                .to_node_file()
                .map_err(|err| format!("game view serialize failed: {err}"))?;
            self.capture_game_view(width, height, &world)
        }
    }

    /// The frame the session presented at the capture's size, read back as
    /// the Game View shows it.
    fn capture_presented_game_view(
        &self,
        session: &mut EditorSession,
        width: u32,
        height: u32,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let at_size = |ring: &FrameRing| {
            (ring.width(), ring.height()) == (width, height) && ring.newest_sequence() > 0
        };
        // A new target repaints without an update. Only a running session
        // still at frame zero advances, to draw its first frame; a paused one
        // stays on its frame while the repaint completes, and a later frame
        // missing from the ring is still being presented.
        if !session.play_session_state().is_paused()
            && session.play_status().frame == 0
            && !session.play_frames().is_some_and(at_size)
        {
            session.step_play_mode(1)?;
        }
        let deadline = Instant::now() + PRESENTED_FRAME_TIMEOUT;
        let mut state = self.state_mut();
        loop {
            let Some(ring) = session.play_frames() else {
                return Err("play stopped before it presented a frame".to_string());
            };
            if at_size(ring) {
                match state
                    .game_view
                    .present_ring_frame(ring, session.play_frame_textures())
                {
                    Presentation::Published(_) => break,
                    Presentation::Unavailable if state.game_view.shows_ring_frame(ring) => break,
                    Presentation::Unavailable => {
                        return Err("the Game View cannot show the play session's frames".into());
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
