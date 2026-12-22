#[path = "host/dispatch.rs"]
mod dispatch;
pub mod package_routes;
#[path = "host/queries.rs"]
mod queries;
#[path = "host/route_args.rs"]
pub mod route_args;
#[path = "host/routes/mod.rs"]
mod routes;
pub use routes::profiler as profiler_routes;
#[path = "host/values.rs"]
mod values;

pub(crate) use route_args::*;
pub(crate) use values::*;
pub use values::{
    AssetImportRequest, NavBakeRequest, asset_import_report, asset_import_request, command_response, job_error_kind,
    nav_bake_message, nav_bake_report_value, nav_bake_request, object,
};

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
pub(crate) mod tests;
