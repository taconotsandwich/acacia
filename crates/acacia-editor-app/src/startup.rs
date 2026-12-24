use std::ffi::OsStr;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_editor_host::notifications::{EditorNotification, NotificationKind};
use acacia_editor_protocol::startup::report::StartupReport;
use acacia_editor_protocol::startup::{STARTUP_DIR_ENV, StartupEvent, StartupFiles, StartupStep};
use acacia_editor_ui::platform::EditorPlatform;
use acacia_ui_mount::{UICanvas, UIDocumentStore};
use acacia_window::PRIMARY_WINDOW_ID;

/// Where the editor reports its startup to the launcher that started it, and
/// why the start failed, if it did.
#[derive(Clone)]
pub(crate) struct EditorStartup {
    report: Arc<StartupReport>,
    failure: Arc<OnceLock<String>>,
}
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
        let startup = Self {
            report: Arc::new(report),
            failure: Arc::default(),
        };
        startup.report(StartupEvent::Step {
            step: StartupStep::Boot,
            detail: backend_label(backend).to_owned(),
        });
        startup
    }

    pub fn failed(&self, reason: String) {
        tracing::error!(%reason, "editor startup failed");
        self.failure.get_or_init(|| reason.clone());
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
        self.report.record(event);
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

/// Report the first frame of the shell. An editor that goes on without the
/// project it was started on tells the reason in its window.
pub fn install(app: &mut acacia_app::App, startup: EditorStartup) {
    if let Some(reason) = startup.failure.get() {
        app.world
            .resource_mut::<EditorPlatform>()
            .notifications
            .push(EditorNotification {
                kind: NotificationKind::Error,
                message: format!("The project could not be opened: {reason}"),
            });
    }
    app.add_resource(startup);
    app.add_exclusive_system(Phase::PostRender, ready_reporter());
}

/// The system that reports Ready once the shell shows its status line. It
/// looks at the documents after every frame until then, and never after.
fn ready_reporter() -> impl FnMut(&mut World) + Send + 'static {
    let mut reported = false;
    move |world| {
        if !reported {
            reported = report_ready(world);
        }
    }
}

/// Report Ready if the shell shows its status line, and say whether it does.
fn report_ready(world: &mut World) -> bool {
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
    mounted
}

#[cfg(test)]
#[path = "tests/startup/mod.rs"]
mod tests;
