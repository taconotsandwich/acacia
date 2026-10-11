use std::collections::BTreeSet;

use super::{require_exact_paths, ACCEPTANCE_CATALOG_PATHS};
use crate::step_catalog::{live_catalog_steps, EnvValue};

#[test]
fn host_catalog_command_requires_every_exact_path_once_and_in_order() {
    assert!(require_exact_paths(&ACCEPTANCE_CATALOG_PATHS).is_ok());

    let mut missing = ACCEPTANCE_CATALOG_PATHS.to_vec();
    missing.pop();
    assert!(require_exact_paths(&missing).is_err());

    let mut duplicate = ACCEPTANCE_CATALOG_PATHS.to_vec();
    duplicate[6] = duplicate[5];
    assert!(require_exact_paths(&duplicate).is_err());

    let mut reordered = ACCEPTANCE_CATALOG_PATHS;
    reordered.swap(0, 1);
    assert!(require_exact_paths(&reordered).is_err());
}

#[test]
fn host_catalog_step_runs_the_command_on_every_exact_path() {
    // The catalog reads this step as test-bearing from this exact command, so
    // a reworded recipe would drop its formal evidence.
    assert_eq!(
        crate::step_catalog::recipe_lines("acceptance.host-catalog"),
        [format!(
            "cargo run -p acacia-dev -- acceptance-catalog {}",
            ACCEPTANCE_CATALOG_PATHS.join(" ")
        )]
    );
}

#[test]
fn automated_acceptance_steps_write_the_host_catalog_inputs() {
    let steps = live_catalog_steps();
    let written = steps
        .iter()
        .filter(|step| step.id.starts_with("acceptance.automated-"))
        .map(|step| match step.env.get("ACACIA_ACCEPTANCE_EVIDENCE") {
            Some(EnvValue::Workspace(path)) => path.as_str(),
            value => panic!("{} writes its evidence to {value:?}", step.id),
        })
        .collect::<Vec<_>>();
    let catalog = steps
        .iter()
        .find(|step| step.id == "acceptance.host-catalog")
        .unwrap();
    let read = catalog
        .args()
        .into_iter()
        .skip_while(|word| *word != "acceptance-catalog")
        .skip(1)
        .collect::<BTreeSet<_>>();
    assert_eq!(written.len(), 10);
    assert_eq!(read.len(), 7);
    let written = written.into_iter().collect::<BTreeSet<_>>();
    assert!(read.is_subset(&written));
    // The device platforms' scenarios run apart from the host's; the catalog counts them as
    // skipped.
    assert_eq!(
        written.difference(&read).copied().collect::<Vec<_>>(),
        [
            "target/acacia-dev/evidence/acceptance-platform-android.ndjson",
            "target/acacia-dev/evidence/acceptance-platform-ios.ndjson",
            "target/acacia-dev/evidence/acceptance-platform-windows.ndjson",
        ]
    );
}
