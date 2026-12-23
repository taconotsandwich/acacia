use std::time::{Duration, Instant};

use acacia_editor::play::frame_ring::FrameRing;
use acacia_editor::session::{EditorSession, SessionPlayError};
use acacia_project::play_plan::InstanceView;

use super::RenderCoordinatorError;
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
    ) -> Result<(Vec<u8>, u32, u32), RenderCoordinatorError> {
        let (capture_width, capture_height) = capture_size(width, height, self.game_view_frame_size(session));
        if let Some(focused) = session.focused_play_instance() {
            if session.play_instances()[focused].view == InstanceView::Headless {
                return Err(SessionPlayError::GameHasNoPicture.into());
            }
            session.set_play_viewport(acacia_editor::play::PlayViewport {
                width: capture_width,
                height: capture_height,
                ..session.play_viewport()
            })?;
            if session.play_frames().is_none() {
                return Err(RenderCoordinatorError::PlayDrawsNoFrames);
            }
            self.capture_presented_game_view(session, capture_width, capture_height)
        } else {
            let world = session
                .to_node_file()
                .map_err(RenderCoordinatorError::GameViewSerialize)?;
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
    ) -> Result<(Vec<u8>, u32, u32), RenderCoordinatorError> {
        let at_size = |ring: &FrameRing| (ring.width(), ring.height()) == (width, height) && ring.newest_sequence() > 0;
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
        let game_view = &mut state
            .views
            .as_mut()
            .ok_or(RenderCoordinatorError::Unavailable)?
            .game_view;
        loop {
            let Some(ring) = session.play_frames() else {
                return Err(RenderCoordinatorError::PlayStoppedBeforeFrame);
            };
            if at_size(ring) {
                match game_view.present_ring_frame(ring) {
                    Presentation::Published(_) => break,
                    Presentation::Unavailable if game_view.shows_ring_frame(ring) => break,
                    Presentation::Unavailable => {
                        return Err(RenderCoordinatorError::GameViewCannotShowFrames);
                    }
                    Presentation::Busy => {}
                }
            }
            if Instant::now() >= deadline {
                return Err(RenderCoordinatorError::PlayFrameTimeout {
                    width,
                    height,
                    timeout: PRESENTED_FRAME_TIMEOUT,
                });
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        game_view.read_presented_frame().map_err(RenderCoordinatorError::from)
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
