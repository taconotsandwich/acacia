use crate::render3d_bindings::render3d::{Fixture, shader_library};
mod pipeline_lifetime;
mod pipeline_warmup;

#[allow(
    dead_code,
    reason = "benchmark entrypoints also use preparation and measurement events"
)]
#[path = "../../../benches/support/pipeline_warmup.rs"]
pub(crate) mod workload;
