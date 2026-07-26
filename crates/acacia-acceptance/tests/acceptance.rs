//! Cucumber acceptance runner driving the headless play-mode backend.
//!
//! An [`AcceptanceWorld`] owns a live engine world through `RuntimePlayBackend`,
//! which is not `Send`. The runner is therefore capped to a single scenario at a
//! time and polled by `futures::executor::block_on` on one thread, so the
//! not-`Send` world never crosses a thread boundary and no async runtime is
//! required.

mod steps;

use std::path::PathBuf;

use acacia_acceptance::{
    default_features_path, load_features, validate_feature_suite, AcceptanceWorld,
};
use cucumber::World;

/// Environment variable overriding the feature directory, a relocation escape
/// hatch; unset, the runner reads this crate's `tests/features`.
const FEATURES_ENV: &str = "ACACIA_ACCEPTANCE_FEATURES";

fn features_path() -> PathBuf {
    if let Some(dir) = std::env::var_os(FEATURES_ENV) {
        return PathBuf::from(dir);
    }
    default_features_path()
}

fn main() {
    let features_path = features_path();
    let features = load_features(&features_path).unwrap_or_else(|error| {
        eprintln!("acceptance feature loading failed: {error}");
        std::process::exit(1);
    });
    validate_feature_suite(&features, &AcceptanceWorld::collection()).unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(1);
    });

    futures::executor::block_on(
        AcceptanceWorld::cucumber()
            .max_concurrent_scenarios(1)
            .fail_on_skipped()
            .run_and_exit(features_path),
    );
}
