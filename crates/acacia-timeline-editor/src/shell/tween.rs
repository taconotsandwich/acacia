use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::presentation::{flag, text};
use acacia_tweening_editor::session::{TweenControls as _, TweenPreviewing};
use acacia_ui_api::{UiDocumentInstanceId, UiEventId, UiEventPhase};
use acacia_ui_script::{UiActionEvent, UiPresentationCommands};

const KINDS: [&str; 9] = [
    "Float",
    "Vector2",
    "Vector3",
    "Vector4",
    "Quaternion",
    "Delay",
    "Callback",
    "Sequence",
    "Color",
];

#[derive(Clone)]
pub(super) struct TweenControls {
    kind: usize,
    offset: String,
    time: String,
    asset: String,
    revision: String,
    previewing: bool,
}
impl Default for TweenControls {
    fn default() -> Self {
        Self {
            kind: 0,
            offset: "0".into(),
            time: "0".into(),
            asset: String::new(),
            revision: String::new(),
            previewing: false,
        }
    }
}
impl TweenControls {
    pub(super) fn is_previewing(&self) -> bool {
        self.previewing
    }

    pub(super) fn cancel(&mut self, session: &SessionHandle) -> Result<(), String> {
        if std::mem::take(&mut self.previewing) {
            stop(session)?;
        }
        Ok(())
    }

    fn preview(&mut self, session: &SessionHandle) -> Result<(), String> {
        let time = seconds(&self.time)?;
        sample(session, &self.revision, time)?;
        self.previewing = true;
        Ok(())
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
    ) {
        let view = snapshot.timeline_panel.as_ref().filter(|view| view.is_tween);
        let asset = view.map_or("", |view| view.asset_id.as_str());
        if self.asset != asset {
            *self = Self {
                asset: asset.into(),
                ..Default::default()
            };
        }
        self.revision = view.map_or(String::new(), |view| view.revision.clone());
        flag(commands, document, "timeline-tween", view.is_some());
        flag(
            commands,
            document,
            "timeline-ordinary",
            snapshot.timeline_panel.as_ref().is_some_and(|view| !view.is_tween),
        );
        text(commands, document, "tween-kind", KINDS[self.kind]);
        text(commands, document, "tween-parent", &snapshot.timeline_selection.track);
        text(commands, document, "tween-offset", &self.offset);
        text(commands, document, "tween-time", &self.time);
    }

    pub(super) fn handle(&mut self, event: &UiActionEvent, session: &SessionHandle) -> Option<Result<(), String>> {
        let id = event.authored_id().strip_prefix("timeline-tween-")?;
        if id == "stop" && event.what() == (UiEventId::Command, UiEventPhase::End) {
            self.previewing = false;
            return Some(stop(session));
        }
        let snapshot = session.read().snapshot;
        let Some(view) = snapshot
            .timeline_panel
            .as_ref()
            .filter(|view| view.is_tween && view.revision == self.revision)
        else {
            return Some(Err("The tween changed. Use the refreshed controls.".into()));
        };
        if matches!(id, "offset" | "time") {
            if event.what() == (UiEventId::Change, UiEventPhase::End) {
                let value = event.text()?.to_owned();
                if id == "offset" {
                    self.offset = value;
                } else {
                    self.time = value;
                }
            }
            if id == "time" && event.what() == (UiEventId::Submit, UiEventPhase::End) {
                return Some(self.preview(session));
            }
            return Some(Ok(()));
        }
        if event.what() != (UiEventId::Command, UiEventPhase::End) {
            return None;
        }
        if id == "kind" {
            self.kind = (self.kind + 1) % KINDS.len();
            return Some(Ok(()));
        }
        if id == "preview" {
            return Some(self.preview(session));
        }
        if !view.editable || snapshot.play_session_state.is_active() {
            return Some(Ok(()));
        }
        let placement = match id {
            "append" => "Append",
            "join" => "Join",
            "insert" => "Insert",
            _ => return None,
        };
        let at = if placement == "Insert" {
            match seconds(&self.offset) {
                Ok(at) => at,
                Err(error) => return Some(Err(error)),
            }
        } else {
            0.
        };
        let revision = self.revision.clone();
        let kind = KINDS[self.kind];
        Some(
            session
                .command(move |session| session.compose_selected_tween(&revision, kind, placement, at))
                .map(acacia_editor_ui::actions::result)
                .unwrap_or_else(|| Err("The editor services are unavailable.".into())),
        )
    }
}
fn seconds(text: &str) -> Result<f64, String> {
    text.parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.)
        .ok_or_else(|| "Enter a finite, nonnegative time in seconds.".into())
}
pub(super) fn sample(session: &SessionHandle, revision: &str, time: f64) -> Result<(), String> {
    let revision = revision.to_owned();
    session
        .with_services(move |services| {
            let session = services.session().borrow();
            let (clip, bindings) = session.tween_preview_request(&revision)?;
            acacia_tweening_editor::tween_preview::frame::preview(services.render(), &session, &clip, &bindings, time)
        })
        .unwrap_or_else(|| Err("The editor services are unavailable.".into()))
}
pub(super) fn stop(session: &SessionHandle) -> Result<(), String> {
    session
        .with_services(|services| {
            services.render().end_frame_preview();
        })
        .ok_or_else(|| "The editor services are unavailable.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_editor::session::EditorSession;
    use acacia_editor_host::session_thread::SessionThread;

    #[test]
    fn cancel_clears_previewing_and_fails_when_services_are_stopped() {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("tween-cancel");
        let thread = SessionThread::spawn(move || EditorSession::create_project(&project, None).unwrap().0).unwrap();
        let handle = thread.handle();

        let mut controls = TweenControls::default();
        assert!(controls.cancel(&handle).is_ok());

        controls.previewing = true;
        let error = controls.cancel(&handle).unwrap_err();
        assert!(error.contains("unavailable"), "{error}");
        assert!(!controls.is_previewing());

        thread.stop().unwrap();
        assert!(controls.cancel(&handle).is_ok());
        controls.previewing = true;
        assert!(controls.cancel(&handle).is_err());
        assert!(!controls.is_previewing());
    }
}
