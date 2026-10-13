use acacia_editor::{
    presentation::build::{BuildActions, BuildPanel},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{
    UiActionEvent, UiCollectionRow, UiCollectionRows, UiPresentationCommands,
    UiPresentationSnapshot,
};
use acacia_ui_api::{
    UiActionId, UiActionKind, UiDocumentInstanceId, UiElementId, UiLengthPercentage, UiStyleValue,
    UiStyleValueData,
};

use crate::{
    elements::Elements,
    presentation::{flag, text},
    workflow::EditorWorkflow,
};

/// The platform field's option list, which opens under the field as Slint's
/// combo list does.
#[derive(Clone, Default)]
pub struct Build {
    /// The field's width while its list is asked open.
    open: Option<f32>,
    /// The list's popup while it is shown.
    shown: Option<UiElementId>,
}

impl Build {
    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
        workflow: &EditorWorkflow,
        snapshot: Option<&UiPresentationSnapshot>,
    ) -> Option<Result<(), String>> {
        let release = match (event.authored_id(), event.kind()) {
            ("build-dev", UiActionKind::Command) => Some(false),
            ("build-release", UiActionKind::Command) => Some(true),
            ("build-target", UiActionKind::Command) => {
                let width = snapshot
                    .and_then(|snapshot| snapshot.element(event.source()))
                    .and_then(|record| record.rect.get())
                    .map_or(0.0, |rect| rect.width.get());
                self.open = Some(width);
                return Some(Ok(()));
            }
            ("build-target-popup", UiActionKind::PopupClosed) => {
                self.open = None;
                return Some(Ok(()));
            }
            ("build-target-option", UiActionKind::Command) => {
                self.open = None;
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
        rows: &mut UiCollectionRows,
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
                    let current =
                        i32::try_from(index).is_ok_and(|index| index == panel.selected_index);
                    UiCollectionRow::new(target.token)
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
        text(
            commands,
            document,
            "build-dev",
            if panel.release { "" } else { "active" },
        );
        text(
            commands,
            document,
            "build-release",
            if panel.release { "active" } else { "" },
        );
        text(commands, document, "build-error", &panel.error);
        flag(
            commands,
            document,
            "build-error-visible",
            !panel.error.is_empty(),
        );
        flag(commands, document, "build-configure", actions.configure);
        flag(commands, document, "build-enabled", actions.build);
        flag(commands, document, "build-run-enabled", actions.run);
        flag(commands, document, "build-running", workflow.is_building);
        if !actions.build {
            self.open = None;
        }
        self.show(commands, elements, panel.targets.len());
    }

    /// Opens the list under the field, at least 120 pixels wide and a 24
    /// pixel row per target up to 260, or closes it.
    fn show(&mut self, commands: &mut UiPresentationCommands, elements: &Elements, count: usize) {
        let (Some(field), Some(popup)) = (
            elements.get("build-target"),
            elements.get("build-target-popup"),
        ) else {
            return;
        };
        let Some(width) = self.open else {
            if self.shown.take().is_some() {
                commands.close_popup(popup);
                commands.set_class(field, "picker-open", false);
            }
            return;
        };
        if self.shown.is_some() {
            return;
        }
        let height = (count as f32 * 24.0 + 2.0).min(260.0);
        for (name, value) in [("width", width.max(120.0)), ("height", height)] {
            commands.set_style(
                popup,
                acacia_ui::longhand_id(name).unwrap(),
                UiStyleValue::new(UiStyleValueData::LengthPercentage(UiLengthPercentage::px(
                    value,
                ))),
            );
        }
        commands.set_class(field, "picker-open", true);
        commands.open_popup(popup, Some(field));
        self.shown = Some(popup);
    }
}

pub fn command(
    action: UiActionId,
    session: &SessionHandle,
    workflow: &mut EditorWorkflow,
) -> Option<Result<(), String>> {
    let run = if action == UiActionId::from_name("build-player") {
        false
    } else if action == UiActionId::from_name("build-player-run") {
        true
    } else {
        return None;
    };
    if workflow.is_building || session.read().snapshot.play_session_state.is_active() {
        return Some(Err(
            "Stop Play and wait for the current build before starting another build.".into(),
        ));
    }
    if run && !BuildPanel::from_snapshot(&session.read().snapshot).run_supported {
        return Some(Err("Build & Run is unavailable for this target.".into()));
    }
    let start = session.with_services(move |services| {
        services
            .background()
            .start_selected_platform_build(&mut services.session().borrow_mut(), run)
    });
    Some(match start {
        Some(start) => {
            workflow.is_building |= start.worker_started;
            crate::actions::result(start.result)
        }
        None => Err("Editor build services are unavailable.".into()),
    })
}
