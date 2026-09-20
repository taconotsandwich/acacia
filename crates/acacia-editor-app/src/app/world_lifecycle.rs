use super::{apply_refresh, ActionContext};
use crate::MainWindow;
use acacia_editor_host::document_workflow::{DocumentIntent, DocumentRequest, SaveDecision};

/// Present host requests and feed native dialog results back to the shared workflow.
/// Returns true only when the host authorizes quitting.
pub(super) fn run_document_transition(
    context: &ActionContext,
    window: &MainWindow,
    intent: DocumentIntent,
) -> bool {
    let mut update = context
        .documents()
        .borrow_mut()
        .begin(&mut context.session().borrow_mut(), intent);
    loop {
        let hints = update
            .commands
            .iter()
            .flat_map(|command| command.refresh_hints.iter().cloned())
            .collect::<Vec<_>>();
        if !hints.is_empty() {
            apply_refresh(window, context, &hints);
        }
        for notification in update.notifications {
            context
                .ui()
                .toasts()
                .push(window, notification.kind, notification.message);
        }
        update = match update.request {
            DocumentRequest::None => return false,
            DocumentRequest::Quit => return true,
            DocumentRequest::SaveChanges(intent) => {
                let description = if intent == DocumentIntent::Quit {
                    "Save changes to the current world before quitting?"
                } else {
                    "Save changes to the current world?"
                };
                let decision = match rfd::MessageDialog::new()
                    .set_level(rfd::MessageLevel::Warning)
                    .set_title("Unsaved Changes")
                    .set_description(description)
                    .set_buttons(rfd::MessageButtons::YesNoCancel)
                    .show()
                {
                    rfd::MessageDialogResult::Yes => SaveDecision::Save,
                    rfd::MessageDialogResult::No => SaveDecision::Discard,
                    _ => SaveDecision::Cancel,
                };
                context
                    .documents()
                    .borrow_mut()
                    .decide(&mut context.session().borrow_mut(), decision)
            }
            DocumentRequest::ChooseWorld => {
                let mut dialog = rfd::FileDialog::new();
                if let Some(root) = context.project_root() {
                    dialog = dialog.set_directory(root);
                }
                let picked = dialog.pick_file();
                context
                    .documents()
                    .borrow_mut()
                    .choose_world(&mut context.session().borrow_mut(), picked.as_deref())
            }
        };
    }
}
