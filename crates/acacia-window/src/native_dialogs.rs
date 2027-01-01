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
    FileDialogFilter, NativeWindowHandle, NativeWindowHandles, PRIMARY_WINDOW_ID, WindowFileDialogId,
    WindowFileDialogMode, WindowFileDialogs, Windows,
};
use acacia_core::WindowId;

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
/// files the user chose. Idempotent when called more than once on the same app.
pub fn serve_file_dialogs(app: &mut App) {
    if app.world.get_resource::<WindowFileDialogs>().is_none() {
        app.add_resource(WindowFileDialogs::default());
    }
    app.world.resource_mut::<WindowFileDialogs>().set_native(true);
    if app.world.get_resource::<ShownFileDialogs>().is_some() {
        return;
    }
    app.add_resource(ShownFileDialogs::default());
    app.add_exclusive_system(Phase::LateUpdate, show_file_dialogs);
}

fn show_file_dialogs(world: &mut World) {
    let closed: Vec<WindowId> = world
        .get_resource::<Windows>()
        .map(|windows| {
            world
                .resource::<ShownFileDialogs>()
                .0
                .iter()
                .filter(|shown| !windows.contains(shown.window))
                .map(|shown| shown.window)
                .collect()
        })
        .unwrap_or_default();
    if !closed.is_empty() {
        world
            .resource_mut::<ShownFileDialogs>()
            .0
            .retain(|shown| !closed.contains(&shown.window));
        let mut dialogs = world.resource_mut::<WindowFileDialogs>();
        for window in closed {
            dialogs.remove_window(window);
        }
    }

    if world.resource::<WindowFileDialogs>().has_pending_requests() {
        for request in world.resource_mut::<WindowFileDialogs>().take_requests() {
            let mut dialog = rfd::AsyncFileDialog::new();
            if let Some(title) = &request.title {
                dialog = dialog.set_title(title);
            }
            if let Some(directory) = &request.directory {
                dialog = dialog.set_directory(directory);
            }
            if let Some(default_name) = &request.default_name {
                dialog = dialog.set_file_name(default_name);
            }
            for filter in rfd_filters(&request.filters, FilterPlatform::CURRENT) {
                dialog = dialog.add_filter(&filter.name, &filter.extensions);
            }
            let parent = world
                .get_resource::<NativeWindowHandles>()
                .and_then(|handles| handles.get(request.window));
            if let Some(parent) = &parent {
                dialog = dialog.set_parent(parent.as_ref());
            }
            let mode = request.mode;
            let multiple = request.multiple;
            let files = PendingNativeDialog {
                _parent: parent,
                future: Mutex::new(Box::pin(async move {
                    match mode {
                        WindowFileDialogMode::Open => {
                            let chosen = if multiple {
                                dialog.pick_files().await
                            } else {
                                dialog.pick_file().await.map(|file| vec![file])
                            };
                            chosen.map(|files| files.iter().map(|file| file.path().to_owned()).collect())
                        }
                        WindowFileDialogMode::Save => dialog.save_file().await.map(|file| vec![file.path().to_owned()]),
                    }
                })),
            };
            world.resource_mut::<ShownFileDialogs>().0.push(ShownFileDialog {
                window: request.window,
                id: request.id,
                files,
            });
        }
    }

    if world.resource::<ShownFileDialogs>().0.is_empty() {
        return;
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

/// The platform whose `rfd` backend decides which filters a dialog can take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilterPlatform {
    MacOs,
    Windows,
    Other,
}

impl FilterPlatform {
    const CURRENT: Self = if cfg!(target_os = "macos") {
        Self::MacOs
    } else if cfg!(target_os = "windows") {
        Self::Windows
    } else {
        Self::Other
    };
}

/// Filters forwarded to `rfd::AsyncFileDialog::add_filter`, in the order the
/// dialog lists them.
///
/// On macOS, `rfd` flattens every filter's extensions into a single
/// `setAllowedFileTypes` array without wildcard expansion, so any `"*"`
/// wildcard omits filters altogether so the panel accepts every file.
///
/// On Windows, `rfd` writes each extension as `*.<extension>`, so a `"*"`
/// matches every file wherever it stands, but it also hands the first
/// extension of the first filter to `SetDefaultExtension`, and `"*"` is not
/// an extension a saved file can take. Filters that lead with `"*"` follow
/// the ones that name an extension, which keeps every choice the caller
/// offered and gives the dialog a real default extension. When every filter
/// leads with `"*"` none is forwarded, and `rfd` lists every file without a
/// default extension.
fn rfd_filters(filters: &[FileDialogFilter], platform: FilterPlatform) -> Vec<&FileDialogFilter> {
    let leads_with_wildcard =
        |filter: &&FileDialogFilter| filter.extensions.first().is_some_and(|extension| extension == "*");
    match platform {
        FilterPlatform::MacOs
            if filters
                .iter()
                .any(|filter| filter.extensions.iter().any(|extension| extension == "*")) =>
        {
            Vec::new()
        }
        FilterPlatform::Windows if filters.first().is_some_and(|filter| leads_with_wildcard(&filter)) => {
            let (wildcard, mut named): (Vec<_>, Vec<_>) = filters.iter().partition(leads_with_wildcard);
            if named.is_empty() {
                return named;
            }
            named.extend(wildcard);
            named
        }
        FilterPlatform::MacOs | FilterPlatform::Windows | FilterPlatform::Other => filters.iter().collect(),
    }
}

#[cfg(test)]
#[path = "tests/native_dialogs.rs"]
mod tests;
