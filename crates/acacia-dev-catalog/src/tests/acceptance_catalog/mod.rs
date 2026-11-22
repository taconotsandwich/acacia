use std::collections::BTreeSet;

use crate::step_catalog::{CatalogStep, EnvValue, live_catalog_steps};

/// The evidence paths the host-catalog step passes to `acacia-acceptance catalog`.
fn host_catalog_paths(steps: &[CatalogStep]) -> Vec<&str> {
    steps
        .iter()
        .find(|step| step.id == "acceptance.host-catalog")
        .unwrap()
        .args()
        .into_iter()
        .skip_while(|word| *word != "catalog")
        .skip(1)
        .collect()
}

#[test]
fn host_catalog_step_runs_the_command_on_every_exact_path() {
    // The catalog reads this step as test-bearing from this exact command, so
    // a reworded recipe would drop its formal evidence.
    let steps = live_catalog_steps();
    let paths = host_catalog_paths(&steps);
    assert_eq!(paths.len(), 7);
    assert_eq!(
        crate::step_catalog::recipe_lines("acceptance.host-catalog"),
        [format!(
            "cargo run -p acacia-acceptance --locked -- catalog {}",
            paths.join(" ")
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
    let read = host_catalog_paths(&steps)
        .into_iter()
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
