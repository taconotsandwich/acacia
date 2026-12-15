use acacia_editor::{
    presentation::build::{BuildActions, BuildPanel},
    session::{EditorJobKind, EditorJobStatus},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UiActionId, UiDocumentInstanceId, UiEventId, UiEventPhase, UiPropertyId};
use acacia_ui_script::{
    UICollectionRow, UICollectionRows, UiActionEvent, UiPresentationCommands, UiPresentationSnapshot,
};

use crate::{
    combo::ComboList,
    elements::Elements,
    presentation::{flag, text},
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
        event: &UiActionEvent,
        session: &SessionHandle,
        workflow: &EditorWorkflow,
        snapshot: Option<&UiPresentationSnapshot>,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let release = match (event.authored_id(), event.what()) {
            ("build-dev", (UiEventId::Change, UiEventPhase::End)) if event.changed() == Some(UiPropertyId::VALUE) => {
                Some(false)
            }
            ("build-release", (UiEventId::Change, UiEventPhase::End))
                if event.changed() == Some(UiPropertyId::VALUE) =>
            {
                Some(true)
            }
            ("build-target", (UiEventId::Command, UiEventPhase::End)) => {
                self.list.ask(event, snapshot);
                return Some(Ok(()));
            }
            ("build-target-popup", (UiEventId::Popup, UiEventPhase::End)) => {
                self.list.close();
                return Some(Ok(()));
            }
            ("build-target-option", (UiEventId::Command, UiEventPhase::End)) => {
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
            let Some(token) = event.item_text_key().map(str::to_owned) else {
                return Some(Ok(()));
            };
            session.command(move |session| session.set_build_target(&token))?
        };
        Some(crate::actions::result(result))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        workflow: &EditorWorkflow,
        rows: &mut UICollectionRows,
        elements: &Elements,
    ) {
        let panel = BuildPanel::from_snapshot(snapshot);
        let actions = BuildActions::new(
            !panel.targets.is_empty(),
            panel.run_supported,
            workflow.is_building,
            snapshot.play_session_state.is_active(),
        );
        rows.publish(
            commands,
            document,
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
            commands,
            document,
            "build-target-label",
            selected.map_or("No platform targets enabled", |target| target.label),
        );
        text(
            commands,
            document,
            "build-run-tooltip",
            if panel.run_supported {
                "Build and launch the selected target"
            } else {
                "Build & Run is unavailable for this target"
            },
        );
        text(
            commands,
            document,
            "build-detail",
            if panel.targets.is_empty() {
                "No platform targets"
            } else {
                "Platform output"
            },
        );
        flag(commands, document, "build-dev", !panel.release);
        flag(commands, document, "build-release", panel.release);
        text(
            commands,
            document,
            "build-dev-class",
            if panel.release { "" } else { "active" },
        );
        text(
            commands,
            document,
            "build-release-class",
            if panel.release { "active" } else { "" },
        );
        text(commands, document, "build-error", &panel.error);
        flag(commands, document, "build-error-visible", !panel.error.is_empty());
        flag(commands, document, "build-configure", actions.configure);
        flag(commands, document, "build-enabled", actions.build);
        flag(commands, document, "build-run-enabled", actions.run);
        flag(commands, document, "build-running", workflow.is_building);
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
        text(commands, document, "build-status", status);
        if !actions.build {
            self.list.close();
        }
        self.list.show(
            commands,
            document,
            "build-target-popup",
            elements.get("build-target"),
            elements.get("build-target-popup"),
            panel.targets.len(),
        );
    }
}

pub fn command(
    action: UiActionId,
    session: &SessionHandle,
    workflow: &mut EditorWorkflow,
) -> Option<Result<(), crate::actions::ShellActionError>> {
    use crate::actions::ShellActionError;
    let run = if action == UiActionId::from_name("--build-player") {
        false
    } else if action == UiActionId::from_name("--build-player-run") {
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
    let start = session.with_services(move |services| services.start_player_build(run));
    Some(match start {
        Some(start) => {
            workflow.is_building |= start.worker_started;
            crate::actions::result(start.result)
        }
        None => Err(ShellActionError::refused("Editor build services are unavailable.")),
    })
}
