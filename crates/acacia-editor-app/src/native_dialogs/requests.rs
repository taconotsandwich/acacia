use super::*;
use acacia_window::{NativeWindowHandle, NativeWindowHandles, Windows};

pub(super) enum FileAction {
    Open,
    Save,
    Folder,
}

pub(super) struct PendingDialog {
    pub kind: DialogKind,
    pub future: Pin<Box<dyn Future<Output = DialogResponse> + Send>>,
    _parent: Option<NativeWindowHandle>,
}

fn parent(world: &World) -> Option<NativeWindowHandle> {
    let windows = world.get_resource::<Windows>()?;
    let handles = world.get_resource::<NativeWindowHandles>()?;
    windows
        .states
        .values()
        .find_map(|window| window.focused.then(|| handles.get(window.id)).flatten())
        .or_else(|| handles.get(PRIMARY_WINDOW_ID))
}

impl PendingDialog {
    pub fn file(
        kind: DialogKind,
        world: &World,
        mut dialog: rfd::AsyncFileDialog,
        action: FileAction,
    ) -> Self {
        let parent = parent(world);
        if let Some(parent) = &parent {
            dialog = dialog.set_parent(parent.as_ref());
        }
        Self {
            kind,
            _parent: parent,
            future: Box::pin(async move {
                let selected = match action {
                    FileAction::Open => dialog.pick_file().await,
                    FileAction::Save => dialog.save_file().await,
                    FileAction::Folder => dialog.pick_folder().await,
                };
                DialogResponse::File(selected.map(|file| file.path().to_owned()))
            }),
        }
    }

    pub fn message(
        kind: DialogKind,
        world: &World,
        mut dialog: rfd::AsyncMessageDialog,
        response: impl FnOnce(rfd::MessageDialogResult) -> DialogResponse + Send + 'static,
    ) -> Self {
        let parent = parent(world);
        if let Some(parent) = &parent {
            dialog = dialog.set_parent(parent.as_ref());
        }
        Self {
            kind,
            _parent: parent,
            future: Box::pin(async move { response(dialog.show().await) }),
        }
    }
}
