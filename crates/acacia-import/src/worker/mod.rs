#[cfg(any(test, feature = "import-worker"))]
#[cfg_attr(test, allow(dead_code))]
mod builtins;
#[cfg(any(test, feature = "import-worker"))]
#[cfg_attr(test, allow(dead_code))]
mod capabilities;
mod client;
mod config;
mod containment;
mod executable;
mod failure;
mod process;
mod process_error;
mod process_retirement;
#[cfg(any(test, feature = "import-worker"))]
#[cfg_attr(test, allow(dead_code))]
mod runtime;
#[cfg(feature = "import-worker-fixtures")]
pub(crate) mod test_importers;

pub(crate) use client::WorkerSupervisor;
#[cfg(not(feature = "import-worker-fixtures"))]
pub(crate) use config::WorkerPoolConfig;
#[cfg(feature = "import-worker-fixtures")]
pub use config::{WorkerPoolConfig, WorkerPoolConfigError};
pub(crate) use executable::resolve_worker_executable;
#[cfg(feature = "import-worker-fixtures")]
pub(crate) use executable::validate_worker_executable;
#[cfg(not(feature = "import-worker-fixtures"))]
pub(crate) use process_error::WorkerStartupError;
#[cfg(feature = "import-worker-fixtures")]
pub use process_error::WorkerStartupError;

#[cfg(feature = "import-worker")]
pub use runtime::{run_stdio, WorkerProcessError};

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "../tests/worker/mod.rs"]
mod tests;
