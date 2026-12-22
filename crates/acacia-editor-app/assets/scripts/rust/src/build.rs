use acacia_editor::{
    presentation::build::{BuildActions, BuildPanel},
    session::{EditorJobKind, EditorJobStatus},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UIActionId, UIEvent, UIPropertyId};
use acacia_ui_mount::dom::{Document, UICollectionRow, UICollectionRows};

use crate::{
    combo::ComboList,
    presentation::{flag, text},
    ui_event,
    workflow::EditorWorkflow,
};

/// The platform field's option list, which opens under the field as Slint's
/// combo list does.
#[derive(Clone, Default)]
pub struct Build {
    list: ComboList,
}

impl Build {
    pub fn handle(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
        workflow: &EditorWorkflow,
        doc: Option<&Document<'_>>,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let release = match (event.authored_id(), event.event_type()) {
            ("build-dev", "change") if event.changed() == Some(UIPropertyId::VALUE) => Some(false),
            ("build-release", "change") if event.changed() == Some(UIPropertyId::VALUE) => Some(true),
            ("build-target", "command") => {
                self.list.ask(event, doc);
                return Some(Ok(()));
            }
            ("build-target-popup", "toggle") if ui_event::is_popup_close(event) => {
                self.list.close();
                return Some(Ok(()));
            }
            ("build-target-option", "command") => {
                self.list.close();
                None
            }
            _ => return None,
        };
        if workflow.is_building || session.read().snapshot.play_session_state.is_active() {
            return Some(Ok(()));
        }
        let result = if let Some(release) = release {
            session.command(move |session| session.set_build_release(release))?
        } else {
            let Some(token) = ui_event::item_text_key(event).map(str::to_owned) else {
                return Some(Ok(()));
            };
            session.command(move |session| session.set_build_target(&token))?
        };
        Some(crate::actions::result(result))
    }

    pub fn publish(
        &mut self,
        doc: &Document<'_>,
        snapshot: &EditorPanelSnapshot,
        workflow: &EditorWorkflow,
        rows: &mut UICollectionRows,
    ) {
        let panel = BuildPanel::from_snapshot(snapshot);
        let actions = BuildActions::new(
            !panel.targets.is_empty(),
            panel.run_supported,
            workflow.is_building,
            snapshot.play_session_state.is_active(),
        );
        rows.publish(
            doc,
            "build-targets",
            panel
                .targets
                .iter()
                .enumerate()
                .map(|(index, target)| {
                    let current = i32::try_from(index).is_ok_and(|index| index == panel.selected_index);
                    UICollectionRow::new(target.token)
                        .text("label", target.label)
                        .text("state", if current { "current" } else { "" })
                })
                .collect(),
        );
        let selected = usize::try_from(panel.selected_index)
            .ok()
            .and_then(|index| panel.targets.get(index));
        text(
            doc,
            "build-target-label",
            selected.map_or("No platform targets enabled", |target| target.label),
        );
        text(
            doc,
            "build-run-tooltip",
            if panel.run_supported {
                "Build and launch the selected target"
            } else {
                "Build & Run is unavailable for this target"
            },
        );
        text(
            doc,
            "build-detail",
            if panel.targets.is_empty() {
                "No platform targets"
            } else {
                "Platform output"
            },
        );
        flag(doc, "build-dev", !panel.release);
        flag(doc, "build-release", panel.release);
        text(doc, "build-dev-class", if panel.release { "" } else { "active" });
        text(doc, "build-release-class", if panel.release { "active" } else { "" });
        text(doc, "build-error", &panel.error);
        flag(doc, "build-error-visible", !panel.error.is_empty());
        flag(doc, "build-configure", actions.configure);
        flag(doc, "build-enabled", actions.build);
        flag(doc, "build-run-enabled", actions.run);
        flag(doc, "build-running", workflow.is_building);
        let status = snapshot
            .jobs
            .iter()
            .rev()
            .find(|job| {
                matches!(&job.kind, EditorJobKind::Custom(kind) if kind == "PlatformBuild")
                    && matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running)
                    && !job.message.is_empty()
            })
            .map_or("Build running in Tasks", |job| job.message.as_str());
        text(doc, "build-status", status);
        if !actions.build {
            self.list.close();
        }
        self.list.show(
            doc,
            "build-target-popup",
            doc.get_element_by_id("build-target").map(|el| el.entity()),
            doc.get_element_by_id("build-target-popup").map(|el| el.entity()),
            panel.targets.len(),
        );
    }
}

pub fn command(
    action: UIActionId,
    session: &SessionHandle,
    workflow: &mut EditorWorkflow,
) -> Option<Result<(), crate::actions::ShellActionError>> {
    use crate::actions::ShellActionError;
    let run = if action == UIActionId::from_name("--build-player") {
        false
    } else if action == UIActionId::from_name("--build-player-run") {
        true
    } else {
        return None;
    };
    if workflow.is_building || session.read().snapshot.play_session_state.is_active() {
        return Some(Err(ShellActionError::refused(
            "Stop Play and wait for the current build before starting another build.",
        )));
    }
    if run && !BuildPanel::from_snapshot(&session.read().snapshot).run_supported {
        return Some(Err(ShellActionError::refused(
            "Build & Run is unavailable for this target.",
        )));
    }
    let selection = session.with_session(|session| {
        let build = &session.presentation().build;
        let project = std::path::Path::new(session.project_path());
        match build.target_for_project(project) {
            Ok(target) => Ok((target.token, build.release)),
            Err(error) => {
                let message = error.to_string();
                session.presentation_mut().build.error = message.clone();
                Err(message)
            }
        }
    });
    let (token, release) = match selection {
        Some(Ok(selection)) => selection,
        Some(Err(message)) => return Some(Err(ShellActionError::CommandRejected(message))),
        None => return Some(Err(ShellActionError::refused("Editor build services are unavailable."))),
    };
    let id = format!("{token}-{}", if release { "release" } else { "dev" });
    let options = std::collections::BTreeMap::from([
        (
            "runAfterBuild".to_owned(),
            acacia_editor_protocol::EditorHostValue::Bool(run),
        ),
        (
            "waitForCompletion".to_owned(),
            acacia_editor_protocol::EditorHostValue::Bool(false),
        ),
    ]);
    let request =
        acacia_editor_protocol::EditorHostRequest::new(acacia_editor_protocol::routes::api::BUILD_BUILD_PLAYER)
            .with_argument("id", id.into())
            .with_argument("options", acacia_editor_protocol::EditorHostValue::Object(options));
    let response = session.dispatch(request);
    if let Some(error) = response.error {
        return Some(Err(ShellActionError::RouteRejected(error.message)));
    }
    if let Some(acacia_editor_protocol::EditorHostValue::Object(fields)) = response.value
        && fields
            .get("jobId")
            .and_then(acacia_editor_protocol::EditorHostValue::as_u64)
            .is_some()
    {
        workflow.is_building = true;
    }
    Some(Ok(()))
}
