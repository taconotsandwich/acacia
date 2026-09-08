#[path = "host/dispatch.rs"]
mod dispatch;
#[path = "host/ffi.rs"]
mod ffi;
#[path = "host/launcher_project_command.rs"]
mod launcher_project_command;
#[path = "host/queries.rs"]
mod queries;
#[path = "host/route_args.rs"]
mod route_args;
#[path = "host/routes/mod.rs"]
mod routes;
#[path = "host/values.rs"]
mod values;

pub use ffi::{
    acacia_editor_host_create, acacia_editor_host_destroy, acacia_editor_host_dispatch_json,
    acacia_editor_host_free_buffer, AcaciaEditorHostBuffer, AcaciaEditorHostHandle,
};
pub use launcher_project_command::LauncherProjectCommand;
pub(crate) use route_args::*;
pub use values::command_response;
pub(crate) use values::*;

#[cfg(test)]
use crate::state::NodeDimension;

#[cfg(test)]
use crate::play::{PlayLog, PlayLogLevel, PlaySessionState, PlayStepResult};
#[derive(Clone, Copy, Debug, Default)]
pub struct EditorHost;

impl EditorHost {
    pub const fn new() -> Self {
        Self
    }
}

#[cfg(test)]
#[path = "tests/host/mod.rs"]
mod tests;
