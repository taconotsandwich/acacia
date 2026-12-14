//! Cucumber acceptance runner driving the headless play-mode backend.
//!
//! An [`AcceptanceWorld`] owns a live engine world through `RuntimePlayBackend`,
//! which is not `Send`. The runner is therefore capped to a single scenario at a
//! time and polled by `futures::executor::block_on` on one thread, so the
//! not-`Send` world never crosses a thread boundary and no async runtime is
//! required.

#[path = "../../acacia-editor-test-support/tests/support/editor_registry.rs"]
mod editor_registry;
#[path = "acceptance/rejection_controls.rs"]
mod rejection_controls;
#[path = "acceptance/runner_support.rs"]
mod runner_support;
mod steps;

use std::{cell::RefCell, collections::BTreeMap, path::PathBuf, rc::Rc};

use acacia_acceptance::{
    AcceptanceWorld, ScenarioPlan, collect_host_capability_probes, default_features_path, default_local_fixtures_path,
    default_shared_samples_path, load_features, parse_feature_metadata, plan_runner_capability_environment,
    required_runner_capabilities, resolve_scenario_fixtures, runtime_scenario_execution_id,
};
use cucumber::{
    World,
    feature::Ext as _,
    gherkin::Feature,
    parser,
    writer::{Basic, Ext as _, Stats as _},
};
use futures::FutureExt as _;
use runner_support::execution_target;

#[derive(Clone, Copy, Debug, Default)]
struct SnapshotParser;

impl parser::Parser<Vec<Feature>> for SnapshotParser {
    type Cli = cucumber::cli::Empty;
    type Output = futures::stream::Iter<std::vec::IntoIter<parser::Result<Feature>>>;

    fn parse(self, input: Vec<Feature>, _cli: Self::Cli) -> Self::Output {
        let parsed = input.into_iter().map(Ok::<Feature, parser::Error>).collect::<Vec<_>>();
        futures::stream::iter(parsed)
    }
}

fn main() {
    editor_registry::install(|_registry| {
        #[cfg(all(unix, feature = "world-view-tests", not(feature = "acacia-rendering3d")))]
        acacia_rendering3d_editor::register(_registry);
    });
    if !rejection_controls::is_rejection_child() {
        rejection_controls::run().unwrap_or_else(|error| {
            eprintln!("acceptance rejection controls failed: {error}");
            std::process::exit(1);
        });
    }
    let target = execution_target().unwrap_or_else(|error| {
        eprintln!("acceptance execution selection failed: {error}");
        std::process::exit(1);
    });
    let features = load_features(default_features_path()).unwrap_or_else(|error| {
        eprintln!("acceptance feature load failed: {error}");
        std::process::exit(1);
    });
    let metadata = parse_feature_metadata(&features).unwrap_or_else(|error| {
        eprintln!("acceptance feature metadata failed: {error}");
        std::process::exit(1);
    });
    let capabilities = required_runner_capabilities(&metadata, target).unwrap_or_else(|error| {
        eprintln!("acceptance runner capability policy failed: {error}");
        std::process::exit(1);
    });
    let probes = collect_host_capability_probes(&capabilities, target).unwrap_or_else(|error| {
        eprintln!("acceptance runner capability probes failed: {error}");
        std::process::exit(1);
    });
    let capability_plan = plan_runner_capability_environment(&metadata, target, &probes).unwrap_or_else(|error| {
        eprintln!("acceptance runner capability plan failed: {error}");
        std::process::exit(1);
    });
    let runnable_ids = capability_plan.available_ids().clone();
    let fixtures = resolve_scenario_fixtures(
        &features,
        &default_local_fixtures_path(),
        &default_shared_samples_path(),
    )
    .unwrap_or_else(|error| {
        eprintln!("acceptance fixture identity failed: {error}");
        std::process::exit(1);
    });
    let metadata_by_id = metadata
        .into_iter()
        .map(|entry| (entry.scenario_id.clone(), entry))
        .collect::<BTreeMap<_, _>>();
    let mut plans = BTreeMap::new();
    for execution_id in &runnable_ids {
        let scenario_metadata = metadata_by_id
            .get(execution_id.scenario_id())
            .cloned()
            .unwrap_or_else(|| {
                eprintln!("missing metadata for runnable scenario `{execution_id}`");
                std::process::exit(1);
            });
        let fixture = fixtures.get(execution_id.scenario_id().as_str()).cloned();
        let decision = capability_plan.decision(execution_id).cloned().unwrap_or_else(|| {
            eprintln!("missing capability decision for runnable scenario `{execution_id}`");
            std::process::exit(1);
        });
        let plan =
            ScenarioPlan::new(execution_id.clone(), scenario_metadata, fixture, decision).unwrap_or_else(|error| {
                eprintln!("construct scenario plan for `{execution_id}`: {error}");
                std::process::exit(1);
            });
        plans.insert(execution_id.clone(), plan);
    }
    let plans = Rc::new(RefCell::new(plans));
    let executable_features = features
        .into_iter()
        .map(|feature| feature.expand_examples())
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_else(|error| {
            eprintln!("acceptance Scenario Outline expansion failed: {error}");
            std::process::exit(1);
        });
    let teardown_failed = Rc::new(RefCell::new(false));
    let after_teardown_failed = Rc::clone(&teardown_failed);
    let writer = Basic::stdout::<AcceptanceWorld>().summarized().fail_on_skipped();
    let writer = futures::executor::block_on(
        AcceptanceWorld::cucumber::<PathBuf>()
            .with_parser::<SnapshotParser, Vec<Feature>>(SnapshotParser)
            .max_concurrent_scenarios(1)
            .before(move |_, _, scenario, world| {
                let plans = Rc::clone(&plans);
                async move {
                    let execution_id = runtime_scenario_execution_id(scenario)
                        .unwrap_or_else(|error| panic!("install scenario scope: {error}"));
                    let plan = plans
                        .borrow_mut()
                        .remove(&execution_id)
                        .unwrap_or_else(|| panic!("no scenario plan available for `{execution_id}`"));
                    world
                        .scope
                        .install(plan)
                        .unwrap_or_else(|error| panic!("install scenario scope: {error}"));
                }
                .boxed_local()
            })
            .after(move |_, _, scenario, _, world| {
                let teardown_failed = Rc::clone(&after_teardown_failed);
                async move {
                    let execution_id = runtime_scenario_execution_id(scenario)
                        .unwrap_or_else(|error| panic!("teardown scenario scope: {error}"));
                    let world = world.unwrap_or_else(|| {
                        panic!(
                            "execution identity `{execution_id}` finished without an initialized \
                             world"
                        )
                    });
                    match world.scope.complete() {
                        Ok(report) if report.is_success() => {}
                        Ok(report) => {
                            *teardown_failed.borrow_mut() = true;
                            eprintln!("scenario `{execution_id}` teardown failed: {report}");
                        }
                        Err(error) => {
                            *teardown_failed.borrow_mut() = true;
                            eprintln!("complete scenario `{execution_id}` teardown: {error}");
                        }
                    }
                }
                .boxed_local()
            })
            .with_writer(writer)
            .with_default_cli()
            .filter_run(executable_features, move |_, _, scenario| {
                target.matches_tags(&scenario.tags)
                    && runtime_scenario_execution_id(scenario)
                        .is_ok_and(|execution_id| runnable_ids.contains(&execution_id))
            }),
    );
    if writer.execution_has_failed() || *teardown_failed.borrow() {
        std::process::exit(1);
    }
}
