use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::Mutex,
    task::{Context, Poll},
};

use acacia_app::{App, FrameDemand};
use acacia_ecs::{Phase, Resource, World};

use crate::{
    NativeWindowHandle, NativeWindowHandles, PRIMARY_WINDOW_ID, WindowFileDialogId, WindowFileDialogs, WindowId,
    Windows,
};

pub enum FileDialogAction {
    Open,
    Save,
    Folder,
}

/// Find the focused window handle if `Windows` tracks focus, or fall back to
/// the primary window handle.
pub fn dialog_parent_handle(world: &World) -> Option<NativeWindowHandle> {
    let handles = world.get_resource::<NativeWindowHandles>()?;
    if let Some(windows) = world.get_resource::<Windows>()
        && let Some(focused) = windows
            .states
            .values()
            .find_map(|window| window.focused.then(|| handles.get(window.id)).flatten())
    {
        return Some(focused);
    }
    handles.get(PRIMARY_WINDOW_ID)
}

pub struct PendingNativeDialog<T> {
    future: Mutex<Pin<Box<dyn Future<Output = T> + Send>>>,
    _parent: Option<NativeWindowHandle>,
}

impl<T: 'static> PendingNativeDialog<T> {
    pub fn file(
        world: &World,
        mut dialog: rfd::AsyncFileDialog,
        action: FileDialogAction,
        map: impl FnOnce(Option<PathBuf>) -> T + Send + 'static,
    ) -> Self {
        let parent = dialog_parent_handle(world);
        if let Some(parent) = &parent {
            dialog = dialog.set_parent(parent.as_ref());
        }
        Self {
            _parent: parent,
            future: Mutex::new(Box::pin(async move {
                let selected = match action {
                    FileDialogAction::Open => dialog.pick_file().await,
                    FileDialogAction::Save => dialog.save_file().await,
                    FileDialogAction::Folder => dialog.pick_folder().await,
                };
                map(selected.map(|file| file.path().to_owned()))
            })),
        }
    }

    pub fn message(
        world: &World,
        mut dialog: rfd::AsyncMessageDialog,
        map: impl FnOnce(rfd::MessageDialogResult) -> T + Send + 'static,
    ) -> Self {
        let parent = dialog_parent_handle(world);
        if let Some(parent) = &parent {
            dialog = dialog.set_parent(parent.as_ref());
        }
        Self {
            _parent: parent,
            future: Mutex::new(Box::pin(async move { map(dialog.show().await) })),
        }
    }

    pub fn poll(&mut self, demand: &FrameDemand) -> Option<T> {
        match self
            .future
            .get_mut()
            .unwrap()
            .as_mut()
            .poll(&mut Context::from_waker(&demand.waker()))
        {
            Poll::Ready(response) => Some(response),
            Poll::Pending => None,
        }
    }
}

pub struct ActiveNativeDialog<T>(Mutex<Option<T>>);

impl<T> Default for ActiveNativeDialog<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T: Send + Sync + 'static> Resource for ActiveNativeDialog<T> {}

impl<T> ActiveNativeDialog<T> {
    pub fn take(&mut self) -> Option<T> {
        self.0.get_mut().unwrap().take()
    }

    pub fn set(&mut self, value: Option<T>) {
        *self.0.get_mut().unwrap() = value;
    }

    pub fn get_mut(&mut self) -> &mut Option<T> {
        self.0.get_mut().unwrap()
    }
}

/// One file dialog `serve_file_dialogs` shows: the window and request it
/// answers, and the files the user will choose in it.
struct ShownFileDialog {
    window: WindowId,
    id: WindowFileDialogId,
    files: PendingNativeDialog<Option<Vec<PathBuf>>>,
}

/// The file dialogs `serve_file_dialogs` shows.
#[derive(Default)]
struct ShownFileDialogs(Vec<ShownFileDialog>);

impl Resource for ShownFileDialogs {}

/// Show the platform's file dialog for each one a window asks for in
/// `WindowFileDialogs`, over the window that asked, and answer it with the
/// files the user chose.
pub fn serve_file_dialogs(app: &mut App) {
    if app.world.get_resource::<WindowFileDialogs>().is_none() {
        app.add_resource(WindowFileDialogs::default());
    }
    app.world.resource_mut::<WindowFileDialogs>().set_native(true);
    app.add_resource(ShownFileDialogs::default());
    app.add_exclusive_system(Phase::LateUpdate, show_file_dialogs);
}

fn show_file_dialogs(world: &mut World) {
    for request in world.resource_mut::<WindowFileDialogs>().take_requests() {
        let mut dialog = rfd::AsyncFileDialog::new();
        if !request.extensions.is_empty() {
            dialog = dialog.add_filter("Accepted files", &request.extensions);
        }
        let parent = world
            .get_resource::<NativeWindowHandles>()
            .and_then(|handles| handles.get(request.window));
        if let Some(parent) = &parent {
            dialog = dialog.set_parent(parent.as_ref());
        }
        let multiple = request.multiple;
        let files = PendingNativeDialog {
            _parent: parent,
            future: Mutex::new(Box::pin(async move {
                let chosen = if multiple {
                    dialog.pick_files().await
                } else {
                    dialog.pick_file().await.map(|file| vec![file])
                };
                chosen.map(|files| files.iter().map(|file| file.path().to_owned()).collect())
            })),
        };
        world.resource_mut::<ShownFileDialogs>().0.push(ShownFileDialog {
            window: request.window,
            id: request.id,
            files,
        });
    }
    // The dialog wakes the host when the user answers it.
    let demand = world.resource::<FrameDemand>().clone();
    let mut answered = Vec::new();
    world.resource_mut::<ShownFileDialogs>().0.retain_mut(|shown| {
        let Some(files) = shown.files.poll(&demand) else {
            return true;
        };
        answered.push((shown.window, shown.id, files));
        false
    });
    for (window, id, files) in answered {
        world.resource_mut::<WindowFileDialogs>().finish(window, id, Ok(files));
        demand.request_frame();
    }
}
