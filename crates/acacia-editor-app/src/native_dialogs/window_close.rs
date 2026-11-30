use super::*;
use acacia_editor_host::managed_editor::WindowClosePrompt;
use acacia_editor_host::notifications::{EditorNotification, NotificationKind};

const SAVE: &str = "Save";
const DISCARD: &str = "Discard";
const CANCEL: &str = "Cancel";

pub(super) fn prompt(world: &World, prompt: WindowClosePrompt) -> PendingDialog {
    let dialog = rfd::AsyncMessageDialog::new()
        .set_level(rfd::MessageLevel::Info)
        .set_title(&prompt.title)
        .set_description(&prompt.message)
        .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
            SAVE.into(),
            DISCARD.into(),
            CANCEL.into(),
        ));
    PendingDialog::message(DialogKind::WindowClose(prompt), world, dialog, |response| {
        DialogResponse::SaveChanges(decision(response))
    })
}

pub(super) fn decision(response: rfd::MessageDialogResult) -> SaveDecision {
    match response {
        rfd::MessageDialogResult::Custom(label) if label == SAVE => SaveDecision::Save,
        rfd::MessageDialogResult::Custom(label) if label == DISCARD => SaveDecision::Discard,
        _ => SaveDecision::Cancel,
    }
}

pub(super) fn decide(world: &mut World, session: &SessionHandle, prompt: WindowClosePrompt, decision: SaveDecision) {
    let title = prompt.title.clone();
    let closed = session.with_services(
        move |services| match services.complete_window_close(&prompt, decision) {
            Ok(()) => true,
            Err(message) => {
                services
                    .session()
                    .borrow_mut()
                    .push_console_entry(acacia_editor::state::ConsoleEntry::error(message, "editor windows"));
                false
            }
        },
    );
    if closed == Some(false) {
        world
            .resource_mut::<EditorPlatform>()
            .notifications
            .push(EditorNotification {
                kind: NotificationKind::Error,
                message: format!("Could not close {title}. See the Console for details."),
            });
    }
}
