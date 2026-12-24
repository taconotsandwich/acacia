use std::path::PathBuf;

use acacia_app::{App, FrameDemand};
use acacia_ecs::{Phase, World};
use acacia_launcher::presentation::ProjectRemoval;
use acacia_launcher_ui::state::{DeleteRequest, FolderTarget, LauncherState};
use acacia_window::native_dialogs::{ActiveNativeDialog, FileDialogAction, PendingNativeDialog};
use rfd::{MessageButtons, MessageDialogResult};

#[cfg(test)]
#[path = "tests/native_dialogs/mod.rs"]
mod tests;

const REMOVE: &str = "Remove from List";
const TRASH: &str = "Move to Trash";
const CANCEL: &str = "Cancel";

enum Answer {
    Folder(FolderTarget, Option<PathBuf>),
    Delete(DeleteRequest, Option<ProjectRemoval>),
}

type NativeDialog = ActiveNativeDialog<PendingNativeDialog<Answer>>;

pub fn install(app: &mut App) {
    app.add_resource(NativeDialog::default());
    app.add_exclusive_system(Phase::LateUpdate, update);
    acacia_window::native_dialogs::serve_file_dialogs(app);
}

fn update(world: &mut World) {
    if world.resource_mut::<NativeDialog>().get_mut().is_none() {
        let mut state = world.resource_mut::<LauncherState>();
        let dialog = if let Some(target) = state.folder_request.take() {
            let root = match &target {
                FolderTarget::PackageRoot => state.controller.package_root(),
                FolderTarget::ProjectRoot | FolderTarget::Import | FolderTarget::Relocate(_) => {
                    state.controller.project_root()
                }
            }
            .to_owned();
            let mut picker = rfd::AsyncFileDialog::new().set_title(match &target {
                FolderTarget::ProjectRoot => "Choose the Projects Folder",
                FolderTarget::PackageRoot => "Choose the Packages Folder",
                FolderTarget::Import => "Import a Project Folder",
                FolderTarget::Relocate(_) => "Locate Project Folder",
            });
            if root.is_dir() {
                picker = picker.set_directory(root);
            }
            Some(PendingNativeDialog::file(
                world,
                picker,
                FileDialogAction::Folder,
                move |path| Answer::Folder(target, path),
            ))
        } else if let Some(request) = state.delete_request.take() {
            let prompt = rfd::AsyncMessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("Delete Project")
                .set_buttons(delete_buttons(&request))
                .set_description(&request.message);
            Some(PendingNativeDialog::message(world, prompt, move |response| {
                Answer::Delete(request, removal(response))
            }))
        } else {
            None
        };
        if let Some(dialog) = dialog {
            world.resource_mut::<NativeDialog>().set(Some(dialog));
        }
    }
    // The dialog wakes the host when the user answers it, and the script
    // that shows the answer runs on the frame after this one.
    let demand = world.resource::<FrameDemand>().clone();
    let answer = world
        .resource_mut::<NativeDialog>()
        .get_mut()
        .as_mut()
        .and_then(|pending| pending.poll(&demand));
    if let Some(answer) = answer {
        world.resource_mut::<NativeDialog>().set(None);
        let mut launcher = world.resource_mut::<LauncherState>();
        match answer {
            Answer::Folder(target, path) => launcher.folder_result(target, path),
            Answer::Delete(request, removal) => launcher.delete_result(request, removal),
        }
        demand.request_frame();
    }
}

/// Offer only the removals the project allows.
fn delete_buttons(request: &DeleteRequest) -> MessageButtons {
    match (request.remove, request.trash) {
        (true, true) => MessageButtons::YesNoCancelCustom(REMOVE.into(), TRASH.into(), CANCEL.into()),
        (true, false) => MessageButtons::OkCancelCustom(REMOVE.into(), CANCEL.into()),
        _ => MessageButtons::OkCancelCustom(TRASH.into(), CANCEL.into()),
    }
}

/// NSAlert and zenity both answer a custom button with its label. rfd answers
/// anything else only for a dialog that failed to open or closed without an
/// answer, and the project stays then.
fn removal(response: MessageDialogResult) -> Option<ProjectRemoval> {
    match response {
        MessageDialogResult::Custom(label) if label == REMOVE => Some(ProjectRemoval::Unregister),
        MessageDialogResult::Custom(label) if label == TRASH => Some(ProjectRemoval::Trash),
        MessageDialogResult::Custom(label) if label == CANCEL => None,
        response => {
            tracing::error!(%response, "the delete dialog gave no answer; the project stays");
            None
        }
    }
}
