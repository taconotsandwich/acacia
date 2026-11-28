use std::sync::{Arc, Mutex};

use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_editor_protocol::startup::{StartupReport, StartupStatus};
use acacia_ui_mount::{UICanvas, UiDocumentStore};
use acacia_window::PRIMARY_WINDOW_ID;

#[derive(Clone, Default)]
pub(crate) struct EditorStartup(Arc<Mutex<StartupReport>>);
impl Resource for EditorStartup {}

impl EditorStartup {
    pub fn failed(&self, reason: String) {
        self.report(StartupStatus::Failed(reason));
    }

    fn report(&self, status: StartupStatus) {
        if let Some(line) = self.0.lock().unwrap().record(status) {
            eprintln!("{line}");
        }
    }
}

pub fn install(app: &mut acacia_app::App, startup: EditorStartup) {
    app.add_resource(startup);
    app.add_exclusive_system(Phase::PostRender, report_ready);
}

fn report_ready(world: &mut World) {
    let mounted = world
        .resource::<UiDocumentStore>()
        .iter()
        .any(|(entity, document)| {
            world
                .get_component::<UICanvas>(*entity)
                .is_some_and(|canvas| {
                    canvas.target_window == PRIMARY_WINDOW_ID
                        && document
                            .element_handle("status-context")
                            .is_some_and(|title| {
                                acacia_ui_mount::presentation_text(document, title)
                                    .is_ok_and(|text| !text.is_empty())
                            })
                })
        });
    if mounted {
        world
            .resource::<EditorStartup>()
            .report(StartupStatus::Ready);
    }
}
