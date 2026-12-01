use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::Mutex,
    task::{Context, Poll},
};

use acacia_app::FrameDemand;
use acacia_ecs::{Resource, World};

use crate::{NativeWindowHandle, NativeWindowHandles, PRIMARY_WINDOW_ID, Windows};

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
