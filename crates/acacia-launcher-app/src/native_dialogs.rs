use std::{
    future::Future,
    pin::Pin,
    sync::Mutex,
    task::{Context, Poll, Waker},
};

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_launcher_ui::state::{FolderTarget, LauncherState};

struct PendingDialog {
    target: FolderTarget,
    picker: Pin<Box<dyn Future<Output = Option<rfd::FileHandle>> + Send>>,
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
        if root.is_dir() {
            dialog = dialog.set_directory(root);
        }
        *world.resource_mut::<NativeDialog>().0.get_mut().unwrap() = Some(PendingDialog {
            target,
            picker: Box::pin(dialog.pick_folder()),
        });
    }
    let state = world.resource_mut::<NativeDialog>().0.get_mut().unwrap();
    if let Some(pending) = state.as_mut() {
        if let Poll::Ready(path) = pending
            .picker
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            let target = state.take().unwrap().target;
            world
                .resource_mut::<LauncherState>()
                .folder_result(target, path.map(|path| path.path().to_owned()));
        }
    }
}
