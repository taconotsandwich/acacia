//! Every promise of the behavior contract has a step, and that step can pass only by running the
//! one test that keeps the promise: its runner kind fails a run that ran no test, so a test that
//! is gone or ignored fails it, and `--exact` keeps another test from standing in.

use super::*;

const PROMISES: &[&str] = &[
    "behavior.lifecycle.success",
    "behavior.lifecycle.failure",
    "behavior.lifecycle.immediate-completion",
    "behavior.lifecycle.cancellation",
    "behavior.lifecycle.nested-teardown",
    "behavior.lifecycle.parallel-teardown",
    "behavior.lifecycle.reset",
    "behavior.lifecycle.replacement",
    "behavior.lifecycle.root-repetition",
    "behavior.lifecycle.owner-destruction",
    "behavior.lifecycle.owner-component",
    "behavior.scheduling.ownership",
    "behavior.scheduling.feedback-order",
    "behavior.scheduling.duplicate-advance",
    "behavior.scheduling.native-abi",
    "behavior.scheduling.script-lifecycle",
    "behavior.identity.reentry",
    "behavior.identity.stale-completion",
    "behavior.identity.graph-revision",
    "behavior.identity.inspection-revision",
    "behavior.identity.invalidated-handle",
    "behavior.native-managed.matching-results",
    "behavior.native-managed.failing-callbacks",
    "behavior.native-managed.parallel-regions",
    "behavior.native-managed.owner-cleanup",
    "behavior.native-managed.abi-contract",
    "behavior.native-managed.task-exit",
    "behavior.editor.authored-graph-runs",
    "coreclr.behavior-inspection",
];

/// The tiers the dev hosts run.
const GATHERED: &[&str] = &["any", "host", "dev-only-host"];

fn unenforced(steps: &[CatalogStep]) -> Vec<String> {
    PROMISES
        .iter()
        .filter_map(|id| {
            let Some(step) = steps.iter().find(|step| step.id == *id) else {
                return Some(format!("{id}: no step keeps it"));
            };
            let problem = if step.kind.as_deref() != Some("libtest") {
                "its step can pass without running a test"
            } else if !step.args().contains(&"--exact") {
                "its step does not name one test exactly"
            } else if !step
                .tiers
                .iter()
                .any(|tier| GATHERED.contains(&tier.as_str()))
            {
                "no gathered tier runs its step"
            } else {
                return None;
            };
            Some(format!("{id}: {problem}"))
        })
        .collect()
}

#[test]
fn every_behavior_promise_has_a_step_that_must_run_its_test() {
    let unenforced = unenforced(&live_catalog_steps());
    assert!(
        unenforced.is_empty(),
        "behavior promises not enforced:\n{}",
        unenforced.join("\n")
    );
}

#[test]
fn a_promise_whose_step_is_gone_or_can_pass_without_its_test_is_named() {
    let live = live_catalog_steps();
    let promise = PROMISES[0];
    let changed = |change: fn(&mut CatalogStep)| {
        let mut steps = live.clone();
        change(steps.iter_mut().find(|step| step.id == promise).unwrap());
        unenforced(&steps)
    };

    let without = live
        .iter()
        .filter(|step| step.id != promise)
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(
        unenforced(&without),
        [format!("{promise}: no step keeps it")]
    );
    assert_eq!(
        changed(|step| step.kind = None),
        [format!(
            "{promise}: its step can pass without running a test"
        )]
    );
    assert_eq!(
        changed(|step| step.command.retain(|word| word != "--exact")),
        [format!(
            "{promise}: its step does not name one test exactly"
        )]
    );
    assert_eq!(
        changed(|step| step.tiers = vec!["behavior".to_owned()]),
        [format!("{promise}: no gathered tier runs its step")]
    );
}
