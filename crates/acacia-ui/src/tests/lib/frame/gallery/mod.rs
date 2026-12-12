use super::*;
use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringObligation};
use std::collections::BTreeSet;

mod claims;
mod core;
mod debugger;
mod package;
mod part_two;
mod pickers;
mod samples;
mod selectors;
mod styles;

struct Scenario {
    assert: fn(),
    entries: &'static [(UiAuthoringEntryKind, &'static str)],
}

#[test]
fn every_core_authoring_entry_runs_its_behavior_assertion() {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let mut executed = BTreeSet::new();
    for scenario in claims::SCENARIOS
        .iter()
        .chain(selectors::SCENARIOS)
        .chain(pickers::SCENARIOS)
    {
        (scenario.assert)();
        executed.extend(scenario.entries.iter().map(|(kind, name)| (*kind, (*name).to_owned())));
    }
    styles::run(&mut executed);
    let missing: Vec<_> = manifest
        .entries()
        .iter()
        .filter(|entry| {
            matches!(entry.obligation(), UiAuthoringObligation::Core { .. })
                && !executed.contains(&(entry.kind(), entry.name().to_owned()))
        })
        .map(|entry| entry.key().as_str())
        .collect();
    assert!(
        missing.is_empty(),
        "authoring entries need executable behavior assertions: {missing:?}"
    );
}
