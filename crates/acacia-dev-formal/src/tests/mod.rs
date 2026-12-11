use super::*;

/// The steps as their recipes write them: what formal judges, whatever
/// engine profile the runner exports.
fn catalog_as_written() -> Vec<acacia_dev_catalog::step_catalog::CatalogStep> {
    acacia_dev_catalog::step_catalog::full_catalog_steps(&acacia_dev_support::workspace_root().unwrap()).unwrap()
}

include!("cli.rs");
include!("coverage.rs");
include!("formal.rs");
include!("formal_materializer.rs");
include!("formal_report.rs");
