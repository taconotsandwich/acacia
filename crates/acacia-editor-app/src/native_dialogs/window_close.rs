use super::*;
use acacia_editor_host::managed_editor::WindowClosePrompt;
use acacia_editor_host::notifications::{EditorNotification, NotificationKind};

const BUTTONS: ThreeChoiceButtons = ThreeChoiceButtons {
    save: "Save",
    discard: "Discard",
    cancel: "Cancel",
};

pub(super) fn prompt(world: &World, prompt: WindowClosePrompt) -> PendingDialog {
    let dialog = rfd::AsyncMessageDialog::new()
        .set_level(rfd::MessageLevel::Info)
        .set_title(&prompt.title)
        .set_description(&prompt.message)
        .set_buttons(three_choice_buttons(BUTTONS));
    PendingDialog::message(DialogKind::WindowClose(prompt), world, dialog, |response| {
        DialogResponse::SaveChanges(decision(response))
    })
}

pub(super) fn decision(response: rfd::MessageDialogResult) -> SaveDecision {
    three_choice_decision(BUTTONS, response)
}

pub(super) fn decide(world: &mut World, session: &SessionHandle, prompt: WindowClosePrompt, decision: SaveDecision) {
    let title = prompt.title.clone();
    let closed = session.with_services(
        move |services| match services.complete_window_close(&prompt, decision) {
            Ok(()) => true,
            Err(error) => {
                services
                    .session()
                    .borrow_mut()
                    .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                        error.to_string(),
                        "editor windows",
                    ));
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
