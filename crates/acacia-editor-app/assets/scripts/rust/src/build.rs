use acacia_editor::{
    presentation::build::{BuildActions, BuildPanel},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{
    arena_slice, arena_str, UiActionEvent, UiCollectionRow, UiCollectionRows,
    UiPresentationCommands,
};
use acacia_ui_api::{
    UiActionId, UiActionKind, UiActionPayloadData, UiCollectionKeyKind, UiDocumentInstanceId,
};

use crate::{
    presentation::{flag, text},
    workflow::EditorWorkflow,
};

pub fn handle(
    event: &UiActionEvent,
    session: &SessionHandle,
    workflow: &EditorWorkflow,
) -> Option<Result<(), String>> {
    let release = match (event.authored_id(), event.kind()) {
        ("build-dev", UiActionKind::Command) => Some(false),
        ("build-release", UiActionKind::Command) => Some(true),
        ("build-target", UiActionKind::SelectionChanged) => None,
        _ => return None,
    };
    if workflow.is_building || session.read().snapshot.play_session_state.is_active() {
        return Some(Ok(()));
    }
    let result = if let Some(release) = release {
        session.command(move |session| session.set_build_release(release))?
    } else {
        let UiActionPayloadData::Selection(selection) = event.payload()? else {
            return None;
        };
        let key = arena_slice(event.arena(), selection.selected_keys)?
            .into_iter()
            .next()?;
        if key.kind != UiCollectionKeyKind::Text {
            return None;
        }
        let token = arena_str(event.arena(), key.text)?.to_owned();
        session.command(move |session| session.set_build_target(&token))?
    };
    Some(crate::actions::result(result))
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

pub fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    workflow: &EditorWorkflow,
    rows: &mut UiCollectionRows,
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
            .map(|target| UiCollectionRow::new(target.token).text("label", target.label))
            .collect(),
    );
    let selected = usize::try_from(panel.selected_index)
        .ok()
        .and_then(|index| panel.targets.get(index));
    text(
        commands,
        document,
        "build-target",
        selected.map_or("", |target| target.token),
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
        if panel.release { "" } else { "selected" },
    );
    text(
        commands,
        document,
        "build-release",
        if panel.release { "selected" } else { "" },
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
}
