use std::{
    future::Future,
    pin::Pin,
    sync::Mutex,
    task::{Context, Poll},
};

use acacia_app::{App, FrameDemand};
use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_launcher_ui::state::{FolderTarget, LauncherState};
use acacia_window::{NativeWindowHandle, NativeWindowHandles, PRIMARY_WINDOW_ID};

struct PendingDialog {
    target: FolderTarget,
    picker: Pin<Box<dyn Future<Output = Option<rfd::FileHandle>> + Send>>,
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
    let request = world.resource_mut::<LauncherState>().folder_request.take();
    if let Some(target) = request {
        let root = world
            .resource::<LauncherState>()
            .controller
            .project_root()
            .to_owned();
        let mut dialog = rfd::AsyncFileDialog::new();
        let parent = world
            .get_resource::<NativeWindowHandles>()
            .and_then(|handles| handles.get(PRIMARY_WINDOW_ID));
        if let Some(parent) = &parent {
            dialog = dialog.set_parent(parent.as_ref());
        }
        if root.is_dir() {
            dialog = dialog.set_directory(root);
        }
        *world.resource_mut::<NativeDialog>().0.get_mut().unwrap() = Some(PendingDialog {
            target,
            picker: Box::pin(dialog.pick_folder()),
            _parent: parent,
        });
    }
    // The picker wakes the host when the user answers it, and the script
    // that shows the answer runs on the frame after this one.
    let demand = world.resource::<FrameDemand>().clone();
    let state = world.resource_mut::<NativeDialog>().0.get_mut().unwrap();
    if let Some(pending) = state.as_mut() {
        if let Poll::Ready(path) = pending
            .picker
            .as_mut()
            .poll(&mut Context::from_waker(&demand.waker()))
        {
            let target = state.take().unwrap().target;
            world
                .resource_mut::<LauncherState>()
                .folder_result(target, path.map(|path| path.path().to_owned()));
            demand.request_frame();
        }
    }
}
