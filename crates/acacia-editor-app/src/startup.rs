use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;

use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_editor_protocol::startup::report::StartupReport;
use acacia_editor_protocol::startup::{STARTUP_DIR_ENV, StartupEvent, StartupFiles, StartupStep};
use acacia_ui_mount::{UICanvas, UIDocumentStore};
use acacia_window::PRIMARY_WINDOW_ID;

/// Where the editor reports its startup to the launcher that started it. The
/// report holds the editor lock, which tells launchers the editor runs, so
/// this lives as long as the app.
#[derive(Clone)]
pub(crate) struct EditorStartup(Arc<StartupReport>);
impl Resource for EditorStartup {}

impl EditorStartup {
    /// Begin reporting into the directory the launcher named in
    /// `STARTUP_DIR_ENV`, with the boot step on the graphics `backend`. An
    /// editor started without one reports nothing.
    pub fn from_env(backend: &str) -> Self {
        Self::open(std::env::var_os(STARTUP_DIR_ENV).as_deref(), backend)
    }

    fn open(dir: Option<&OsStr>, backend: &str) -> Self {
        let report = match dir {
            Some(dir) => StartupReport::to_dir(StartupFiles::in_dir(dir), std::process::id()).unwrap_or_else(|error| {
                tracing::warn!(%error, dir = %Path::new(dir).display(), "editor startup report unavailable");
                StartupReport::disabled()
            }),
            None => StartupReport::disabled(),
        };
        let startup = Self(Arc::new(report));
        startup.report(StartupEvent::Step {
            step: StartupStep::Boot,
            detail: backend_label(backend).to_owned(),
        });
        startup
    }

    pub fn failed(&self, reason: String) {
        tracing::error!(%reason, "editor startup failed");
        self.report(StartupEvent::Failed { reason });
    }

    /// Report that the start has reached `step`.
    pub fn step(&self, step: StartupStep) {
        self.report(StartupEvent::Step {
            step,
            detail: String::new(),
        });
    }

    /// Report `event` to the launcher. The editor never waits on it.
    pub fn report(&self, event: StartupEvent) {
        self.0.record(event);
    }
}

/// What people call the graphics backend the GPU registered as `name`.
fn backend_label(name: &str) -> &str {
    match name {
        "metal" => "Metal",
        "ash" => "Vulkan",
        other => other,
    }
}

pub fn install(app: &mut acacia_app::App, startup: EditorStartup) {
    app.add_resource(startup);
    app.add_exclusive_system(Phase::PostRender, report_ready);
}

fn report_ready(world: &mut World) {
    let mounted = world.resource::<UIDocumentStore>().iter().any(|(entity, document)| {
        world.get_component::<UICanvas>(*entity).is_some_and(|canvas| {
            canvas.target_window() == PRIMARY_WINDOW_ID
                && document.element_handle(world, "status-context").is_some_and(|title| {
                    acacia_ui_mount::presentation_text(world, document, title).is_ok_and(|text| !text.is_empty())
                })
        })
    });
    if mounted {
        world.resource::<EditorStartup>().report(StartupEvent::Ready);
    }
}

#[cfg(test)]
#[path = "tests/startup/mod.rs"]
mod tests;
