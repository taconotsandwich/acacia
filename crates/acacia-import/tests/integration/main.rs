//! The crate's one integration test binary.

#[cfg(feature = "import-worker-fixtures")]
mod integration;
#[cfg(feature = "import-worker-fixtures")]
mod native_importer_workflow;
#[cfg(feature = "import-worker-fixtures")]
mod strict_contract;
#[cfg(feature = "import-worker-fixtures")]
mod support;
#[cfg(feature = "import-worker-fixtures")]
mod worker_process;
