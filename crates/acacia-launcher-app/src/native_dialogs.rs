use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::Mutex,
    task::{Context, Poll},
};

use acacia_app::{App, FrameDemand};
use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_launcher::presentation::ProjectRemoval;
use acacia_launcher_ui::state::{DeleteRequest, FolderTarget, LauncherState};
use acacia_window::{NativeWindowHandle, NativeWindowHandles, PRIMARY_WINDOW_ID};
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

type AnswerFuture = Pin<Box<dyn Future<Output = Answer> + Send>>;

struct PendingDialog {
    answer: AnswerFuture,
    _parent: Option<NativeWindowHandle>,
}
#[derive(Default)]
struct NativeDialog(Mutex<Option<PendingDialog>>);
impl Resource for NativeDialog {}

pub fn install(app: &mut App) {
    app.add_resource(NativeDialog::default());
    app.add_exclusive_system(Phase::LateUpdate, update);
}

fn update(world: &mut World) {
    if world
        .resource_mut::<NativeDialog>()
        .0
        .get_mut()
        .unwrap()
        .is_none()
    {
        let parent = world
            .get_resource::<NativeWindowHandles>()
            .and_then(|handles| handles.get(PRIMARY_WINDOW_ID));
        let state = world.resource_mut::<LauncherState>();
        let answer: Option<AnswerFuture> = if let Some(target) = state.folder_request.take() {
            let root = state.controller.project_root().to_owned();
            let mut dialog = rfd::AsyncFileDialog::new();
            if let Some(parent) = &parent {
                dialog = dialog.set_parent(parent.as_ref());
            }
            if root.is_dir() {
                dialog = dialog.set_directory(root);
            }
            let picker = dialog.pick_folder();
            Some(Box::pin(async move {
                Answer::Folder(target, picker.await.map(|path| path.path().to_owned()))
            }))
        } else if let Some(request) = state.delete_request.take() {
            let mut dialog = rfd::AsyncMessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("Delete Project")
                .set_buttons(delete_buttons(&request))
                .set_description(&request.message);
            if let Some(parent) = &parent {
                dialog = dialog.set_parent(parent.as_ref());
            }
            Some(Box::pin(async move {
                Answer::Delete(request, removal(dialog.show().await))
            }))
        } else {
            None
        };
        if let Some(answer) = answer {
            *world.resource_mut::<NativeDialog>().0.get_mut().unwrap() = Some(PendingDialog {
                answer,
                _parent: parent,
            });
        }
    }
    // The dialog wakes the host when the user answers it, and the script
    // that shows the answer runs on the frame after this one.
    let demand = world.resource::<FrameDemand>().clone();
    let state = world.resource_mut::<NativeDialog>().0.get_mut().unwrap();
    if let Some(pending) = state.as_mut() {
        if let Poll::Ready(answer) = pending
            .answer
            .as_mut()
            .poll(&mut Context::from_waker(&demand.waker()))
        {
            *state = None;
            let launcher = world.resource_mut::<LauncherState>();
            match answer {
                Answer::Folder(target, path) => launcher.folder_result(target, path),
                Answer::Delete(request, removal) => launcher.delete_result(request, removal),
            }
            demand.request_frame();
        }
    }
}

/// Offer only the removals the project allows.
fn delete_buttons(request: &DeleteRequest) -> MessageButtons {
    match (request.remove, request.trash) {
        (true, true) => {
            MessageButtons::YesNoCancelCustom(REMOVE.into(), TRASH.into(), CANCEL.into())
        }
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
