use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostResponse, routes::TimelineScrubAction};

use super::{RenderCoordinator, TimelineScrubState};
use crate::live_response::live_error_response;
#[cfg(feature = "editor-package-acacia-timeline")]
use crate::{frame_diagnostics::encode_frame, live_response::live_success_response};

pub struct TimelineScrubUpdate {
    pub response: EditorHostResponse,
    pub playhead: Option<f32>,
    pub restore_errors: Vec<String>,
}

pub struct TimelineScrubEnd {
    pub was_scrubbing: bool,
    pub restore_error: Option<String>,
}

impl TimelineScrubState {
    #[cfg(any(
        feature = "editor-package-acacia-timeline",
        feature = "editor-package-acacia-tweening"
    ))]
    pub fn begin(&mut self) {
        self.active = true;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn end(&mut self) -> bool {
        std::mem::take(&mut self.active)
    }
}

impl RenderCoordinator {
    pub fn reflect_authoring(&self, session: &EditorSession) -> Result<(), String> {
        if session.play_session_state().is_active() {
            return Ok(());
        }
        if self.timeline_scrub_active() {
            // The preview holds the viewport until it ends. Whatever changed is
            // evaluated at the time it shows.
            #[cfg(feature = "editor-package-acacia-timeline")]
            if let Some(time) = session.timeline_preview_time() {
                self.preview_timeline_at(session, time);
            }
            return Ok(());
        }
        let world = match session.to_node_file() {
            Ok(world) => world,
            Err(acacia_editor::state::EditorStateError::NoWorldDocument) => {
                crate::viewport_preview::empty_authoring_world()
            }
            Err(error) => return Err(format!("reflect serialize failed: {error}")),
        };
        self.reload_authoring_world(&world)?;
        if !session.has_world() {
            self.state_mut().active_viewport_preview =
                Some(crate::viewport_preview_key::ViewportPreviewKey::Empty { context: "world" });
        }
        Ok(())
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    pub fn preview_timeline_at(&self, session: &EditorSession, time: f32) {
        if session.play_session_state().is_active() {
            return;
        }
        if let Ok(scene) = session.preview_timeline_scene(time) {
            // Pointer-move previews remain best effort; ending the scrub reports
            // any failure to restore the authoritative authored scene.
            self.preview_timeline_world(&scene);
        }
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    pub fn finish_timeline_scrub(&self, session: &EditorSession) -> TimelineScrubEnd {
        let was_scrubbing = self.state_mut().timeline_scrub.end();
        let restore_error = if was_scrubbing {
            self.reflect_authoring(session).err()
        } else {
            None
        };
        TimelineScrubEnd {
            was_scrubbing,
            restore_error,
        }
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    pub fn scrub_timeline(
        &self,
        session: &EditorSession,
        action: TimelineScrubAction,
    ) -> TimelineScrubUpdate {
        let mut update = TimelineScrubUpdate {
            response: live_success_response(serde_json::Value::Null),
            playhead: None,
            restore_errors: Vec::new(),
        };
        let (action, time) = match action {
            TimelineScrubAction::End => {
                let restored = self.finish_timeline_scrub(session);
                update.restore_errors.extend(restored.restore_error);
                update.response = live_success_response(serde_json::json!({
                    "action": "end", "restored": restored.was_scrubbing,
                }));
                return update;
            }
            TimelineScrubAction::Begin { time } => {
                if session.play_session_state().is_active() {
                    update.response = live_error_response(
                        "TimelineScrub cannot begin while play mode is active.",
                    );
                    return update;
                }
                if self.timeline_scrub_active() {
                    update
                        .restore_errors
                        .extend(self.finish_timeline_scrub(session).restore_error);
                }
                ("begin", time)
            }
            TimelineScrubAction::Update { time } => {
                if !self.timeline_scrub_active() {
                    update.response =
                        live_error_response("TimelineScrub update requires an active begin.");
                    return update;
                }
                ("update", time)
            }
        };
        update.playhead = Some(time);
        let capture = (|| {
            let scene = session
                .preview_timeline_scene(time)
                .map_err(|err| format!("TimelineScrub preview failed: {err}"))?;
            let (bytes, width, height) = self
                .render_timeline_frame(&scene)
                .map_err(|err| format!("TimelineScrub reload failed: {err}"))?;
            let mut frame = encode_frame(&bytes, width, height)
                .map_err(|err| format!("TimelineScrub encode failed: {err}"))?;
            frame["action"] = action.into();
            frame["time"] = time.into();
            Ok::<_, String>(frame)
        })();
        update.response = match capture {
            Ok(frame) => live_success_response(frame),
            Err(err) => {
                update
                    .restore_errors
                    .extend(self.finish_timeline_scrub(session).restore_error);
                live_error_response(&err)
            }
        };
        update
    }

    #[cfg(not(feature = "editor-package-acacia-timeline"))]
    pub fn scrub_timeline(
        &self,
        _session: &EditorSession,
        _action: TimelineScrubAction,
    ) -> TimelineScrubUpdate {
        TimelineScrubUpdate {
            response: live_error_response(
                "Timeline scrub preview is unavailable: acacia-timeline is not enabled.",
            ),
            playhead: None,
            restore_errors: Vec::new(),
        }
    }
}

#[cfg(all(
    test,
    feature = "editor-package-acacia-timeline",
    feature = "editor-package-acacia-rendering3d"
))]
#[path = "../tests/timeline_scrub.rs"]
mod tests;
