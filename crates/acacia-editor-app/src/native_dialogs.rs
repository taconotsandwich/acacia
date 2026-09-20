use std::{
    future::Future,
    pin::Pin,
    sync::Mutex,
    task::{Context, Poll, Waker},
};

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_editor_host::{activity_actions::TraceExport, session_thread::SessionHandle};
use acacia_editor_ui::platform::{EditorPlatform, PlatformRequest};

struct PendingDialog {
    trace: TraceExport,
    picker: Pin<Box<dyn Future<Output = Option<rfd::FileHandle>> + Send>>,
}

#[derive(Default)]
struct NativeDialogs(Mutex<Option<PendingDialog>>);
impl Resource for NativeDialogs {}

pub fn install(app: &mut App) {
    app.add_resource(EditorPlatform::default());
    app.add_resource(NativeDialogs::default());
    app.add_exclusive_system(Phase::LateUpdate, update);
}

fn update(world: &mut World) {
    let requests = std::mem::take(&mut world.resource_mut::<EditorPlatform>().requests);
    let session = world.resource::<SessionHandle>().clone();
    let state = world.resource_mut::<NativeDialogs>().0.get_mut().unwrap();
    for request in requests {
        if state.is_some() {
            continue;
        }
        match request {
            PlatformRequest::ExportTrace => {
                let Some(trace) = session.with_services(|services| services.prepare_trace_export())
                else {
                    continue;
                };
                *state = Some(PendingDialog {
                    trace,
                    picker: Box::pin(
                        rfd::AsyncFileDialog::new()
                            .set_file_name("profile.json")
                            .save_file(),
                    ),
                });
            }
        }
    }
    if let Some(pending) = state.as_mut() {
        if let Poll::Ready(path) = pending
            .picker
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            let pending = state.take().unwrap();
            if let Some(path) = path {
                let path = path.path().to_owned();
                session.with_services(move |services| services.export_trace(pending.trace, &path));
            }
        }
    }
    let open = state.is_some();
    world.resource_mut::<EditorPlatform>().dialog_open = open;
}
