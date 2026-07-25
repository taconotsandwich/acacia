//! Cucumber acceptance runner driving the headless play-mode backend.
//!
//! An [`AcceptanceWorld`] owns a live engine world through `RuntimePlayBackend`,
//! which is not `Send`. The runner is therefore capped to a single scenario at a
//! time and polled by `futures::executor::block_on` on one thread, so the
//! not-`Send` world never crosses a thread boundary and no async runtime is
//! required.

mod steps;

use std::path::{Path, PathBuf};

use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;
use cucumber::World;

/// Environment variable overriding the feature directory, a relocation escape
/// hatch; unset, the runner reads this crate's `tests/features`.
const FEATURES_ENV: &str = "ACACIA_ACCEPTANCE_FEATURES";

/// State threaded through the steps of one scenario.
#[derive(Debug, Default, World)]
pub struct AcceptanceWorld {
    /// The live headless engine backend that runs play mode.
    pub backend: RuntimePlayBackend,
    /// Root of the fixture project whose assets and scripts resolve against it.
    pub project_root: PathBuf,
    /// The world document parsed from the fixture, entered into play mode.
    pub world: Option<NodeFile>,
    /// The world read back after stepping, which the `Then` steps assert on.
    pub snapshot: Option<NodeFile>,
}

fn features_path() -> PathBuf {
    if let Some(dir) = std::env::var_os(FEATURES_ENV) {
        return PathBuf::from(dir);
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/features")
}

fn main() {
    futures::executor::block_on(
        AcceptanceWorld::cucumber()
            .max_concurrent_scenarios(1)
            .run_and_exit(features_path()),
    );
}
