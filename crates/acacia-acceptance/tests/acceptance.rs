//! Cucumber acceptance runner driving the headless play-mode backend.
//!
//! An [`AcceptanceWorld`] owns a live engine world through `RuntimePlayBackend`,
//! which is not `Send`. The runner is therefore capped to a single scenario at a
//! time and polled by `futures::executor::block_on` on one thread, so the
//! not-`Send` world never crosses a thread boundary and no async runtime is
//! required.

mod steps;

use std::{
    io::{self, Write as _},
    path::PathBuf,
};

use acacia_acceptance::{
    default_features_path, load_features, validate_feature_suite, AcceptanceWorld, EvidenceOutput,
    ScenarioEvidenceCollector,
};
use cucumber::{writer::Basic, World, WriterExt as _};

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
    let output = EvidenceOutput::prepare_from_env().unwrap_or_else(|error| {
        eprintln!("acceptance evidence setup failed: {error}");
        std::process::exit(1);
    });
    let features_path = features_path();
    let features = load_features(&features_path).unwrap_or_else(|error| {
        eprintln!("acceptance feature loading failed: {error}");
        std::process::exit(1);
    });
    let metadata = validate_feature_suite(&features, &AcceptanceWorld::collection())
        .unwrap_or_else(|error| {
            eprintln!("{error}");
            std::process::exit(1);
        });
    let collector = ScenarioEvidenceCollector::new(metadata).unwrap_or_else(|error| {
        eprintln!("acceptance evidence metadata failed: {error}");
        std::process::exit(1);
    });
    let human_writer = Basic::stdout::<AcceptanceWorld>().fail_on_skipped();
    let evidence_writer = collector.writer().assert_normalized();

    let writer = futures::executor::block_on(
        AcceptanceWorld::cucumber()
            .max_concurrent_scenarios(1)
            .with_writer(human_writer.tee::<AcceptanceWorld, _>(evidence_writer))
            .run(features_path),
    );
    drop(writer);

    let report = collector.finish().unwrap_or_else(|error| {
        emit_marker(&error.marker());
        eprintln!("acceptance evidence aggregation failed: {error}");
        std::process::exit(1);
    });
    output.publish(&report).unwrap_or_else(|error| {
        eprintln!("acceptance evidence publication failed: {error}");
        std::process::exit(1);
    });
    emit_marker(&report.marker());
    if !report.is_success() {
        std::process::exit(1);
    }
}

fn emit_marker(marker: &str) {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{marker}").unwrap_or_else(|error| {
        eprintln!("write acceptance evidence marker: {error}");
        std::process::exit(1);
    });
    stdout.flush().unwrap_or_else(|error| {
        eprintln!("flush acceptance evidence marker: {error}");
        std::process::exit(1);
    });
}
