use super::*;
use acacia_editor_host::{
    notifications::{EditorNotification, NotificationKind},
    play_builds::PlayBuildPrompt,
};
use acacia_editor_ui::surfaces::EditorSurfaces;

const BUILD: &str = "Rebuild and Play";
const PLAY_ANYWAY: &str = "Play Anyway";
const CANCEL: &str = "Cancel";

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
/// answer, and Play is not entered then.
pub(super) fn decision(response: rfd::MessageDialogResult) -> RebuildDecision {
    match response {
        rfd::MessageDialogResult::Custom(label) if label == BUILD => RebuildDecision::Build,
        rfd::MessageDialogResult::Custom(label) if label == PLAY_ANYWAY => {
            RebuildDecision::PlayAnyway
        }
        rfd::MessageDialogResult::Custom(label) if label == CANCEL => RebuildDecision::Cancel,
        response => {
            tracing::error!(%response, "the rebuild prompt gave no answer; Play is canceled");
            RebuildDecision::Cancel
        }
    }
}

pub(super) fn decide(world: &mut World, session: &SessionHandle, decision: RebuildDecision) {
    let metrics = world.resource::<EditorSurfaces>().metrics;
    if let Err(message) = acacia_editor_ui::workflow::decide_rebuild(decision, session, metrics) {
        world
            .resource_mut::<EditorPlatform>()
            .notifications
            .push(EditorNotification {
                kind: NotificationKind::Error,
                message,
            });
    }
}
