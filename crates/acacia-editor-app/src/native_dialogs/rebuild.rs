use super::*;
use acacia_editor_host::{
    notifications::{EditorNotification, NotificationKind},
    play_builds::PlayBuildPrompt,
};
use acacia_editor_ui::surfaces::EditorSurfaces;

const BUILD: &str = "Rebuild and Play";
const PLAY_ANYWAY: &str = "Play Anyway";
const CANCEL: &str = "Cancel";
pub(super) const NO_ANSWER: &str =
    "Play is canceled: the editor could not ask whether to rebuild first. On Linux it asks through zenity.";

pub(super) fn prompt(world: &World, prompt: PlayBuildPrompt) -> PendingDialog {
    PendingDialog::message(
        DialogKind::Rebuild,
        world,
        rfd::AsyncMessageDialog::new()
            .set_level(rfd::MessageLevel::Info)
            .set_title(prompt.title)
            .set_description(description(&prompt.reason))
            .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
                BUILD.into(),
                PLAY_ANYWAY.into(),
                CANCEL.into(),
            )),
        |response| DialogResponse::Rebuild(decision(response)),
    )
}

/// Slint's question under the reason the build check gave
/// (`script_rebuild_dialog.slint` 12-60). zenity shows the title only on its
/// window frame, so the question goes in the message.
pub(super) fn description(reason: &str) -> String {
    format!("{reason}\n\nRebuild before entering Play?")
}

/// NSAlert and zenity both answer a custom button with its label. rfd answers
/// anything else only for a prompt that failed to open or closed without an
/// answer.
pub(super) fn decision(response: rfd::MessageDialogResult) -> Option<RebuildDecision> {
    match response {
        rfd::MessageDialogResult::Custom(label) if label == BUILD => Some(RebuildDecision::Build),
        rfd::MessageDialogResult::Custom(label) if label == PLAY_ANYWAY => Some(RebuildDecision::PlayAnyway),
        rfd::MessageDialogResult::Custom(label) if label == CANCEL => Some(RebuildDecision::Cancel),
        _ => None,
    }
}

/// Carry out `decision`. Without one Play is not entered, and the window says
/// why.
pub(super) fn decide(world: &mut World, session: &SessionHandle, decision: Option<RebuildDecision>) {
    if decision.is_none() {
        tracing::error!("{NO_ANSWER}");
        notify(world, NO_ANSWER.into());
    }
    let metrics = world.resource::<EditorSurfaces>().metrics;
    let decision = decision.unwrap_or(RebuildDecision::Cancel);
    if let Err(error) = acacia_editor_ui::workflow::decide_rebuild(decision, session, metrics) {
        notify(world, error.to_string());
    }
}

fn notify(world: &mut World, message: String) {
    world
        .resource_mut::<EditorPlatform>()
        .notifications
        .push(EditorNotification {
            kind: NotificationKind::Error,
            message,
        });
}
