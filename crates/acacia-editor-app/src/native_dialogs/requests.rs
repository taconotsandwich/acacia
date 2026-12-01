use super::*;
use acacia_window::native_dialogs::{FileDialogAction, PendingNativeDialog};

pub(super) type FileAction = FileDialogAction;

pub(super) struct PendingDialog {
    pub kind: DialogKind,
    pub dialog: PendingNativeDialog<DialogResponse>,
}

impl PendingDialog {
    pub fn file(kind: DialogKind, world: &World, dialog: rfd::AsyncFileDialog, action: FileAction) -> Self {
        Self {
            kind,
            dialog: PendingNativeDialog::file(world, dialog, action, DialogResponse::File),
        }
    }

    pub fn message(
        kind: DialogKind,
        world: &World,
        dialog: rfd::AsyncMessageDialog,
        response: impl FnOnce(rfd::MessageDialogResult) -> DialogResponse + Send + 'static,
    ) -> Self {
        Self {
            kind,
            dialog: PendingNativeDialog::message(world, dialog, response),
        }
    }
}
