//! Cucumber acceptance runner driving the headless play-mode backend.
//!
//! An [`AcceptanceWorld`] owns a live engine world through `RuntimePlayBackend`,
//! which is not `Send`. The runner is therefore capped to a single scenario at a
//! time and polled by `futures::executor::block_on` on one thread, so the
//! not-`Send` world never crosses a thread boundary and no async runtime is
//! required.

#[path = "acceptance/provenance.rs"]
mod provenance;
#[path = "acceptance/rejection_controls.rs"]
mod rejection_controls;
#[path = "acceptance/runner_support.rs"]
mod runner_support;
mod steps;

use std::{
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use acacia_acceptance::{
    collect_host_capability_probes, default_features_path, default_local_fixtures_path,
    default_shared_samples_path, plan_runner_capability_environment, qualify_acceptance_report,
    required_runner_capabilities, resolve_scenario_fixtures, review_feature_corpus,
    runtime_scenario_execution_id, validate_feature_suite, AcceptanceWorld,
    AutomatedEvidenceEnvelope, EvidenceOutput, ExecutionPartition, FeatureCorpusSnapshot,
    ScenarioEvidenceCollector,
};
use cucumber::{feature::Ext as _, gherkin::Feature, parser, writer::Basic, World, WriterExt as _};
use futures::FutureExt as _;
use provenance::qualification_run;
use runner_support::execution_target;

#[derive(Clone, Copy, Debug, Default)]
struct SnapshotParser;

impl parser::Parser<Vec<Feature>> for SnapshotParser {
    type Cli = cucumber::cli::Empty;
    type Output = futures::stream::Iter<std::vec::IntoIter<parser::Result<Feature>>>;

    fn parse(self, input: Vec<Feature>, _cli: Self::Cli) -> Self::Output {
        let parsed = input
            .into_iter()
            .map(|feature| Ok::<Feature, parser::Error>(feature))
            .collect::<Vec<_>>();
        futures::stream::iter(parsed)
    }
}

fn main() {
    if !rejection_controls::is_rejection_child() {
        rejection_controls::run().unwrap_or_else(|error| {
            eprintln!("acceptance rejection controls failed: {error}");
            std::process::exit(1);
        });
    }
    let output = EvidenceOutput::prepare_from_env().unwrap_or_else(|error| {
        eprintln!("acceptance evidence setup failed: {error}");
        std::process::exit(1);
    });
    let target = execution_target().unwrap_or_else(|error| {
        eprintln!("acceptance execution selection failed: {error}");
        std::process::exit(1);
    });
    let snapshot =
        FeatureCorpusSnapshot::capture(default_features_path()).unwrap_or_else(|error| {
            eprintln!("acceptance feature snapshot failed: {error}");
            std::process::exit(1);
        });
    let validated_metadata =
        validate_feature_suite(snapshot.features(), &AcceptanceWorld::collection()).unwrap_or_else(
            |error| {
                eprintln!("{error}");
                std::process::exit(1);
            },
        );
    let repository_root = repository_root().unwrap_or_else(|error| {
        eprintln!("acceptance repository root failed: {error}");
        std::process::exit(1);
    });
    let reviewed = review_feature_corpus(&repository_root, snapshot).unwrap_or_else(|error| {
        eprintln!("acceptance scenario review failed: {error}");
        std::process::exit(1);
    });
    if validated_metadata != reviewed.metadata() {
        eprintln!("acceptance schema validation disagreed with the reviewed feature snapshot");
        std::process::exit(1);
    }
    let metadata = reviewed.metadata().to_vec();
    let partition = ExecutionPartition::from_reviewed(&reviewed, target).unwrap_or_else(|error| {
        eprintln!("acceptance execution partition failed: {error}");
        std::process::exit(1);
    });
    let capabilities =
        required_runner_capabilities(&metadata, &partition).unwrap_or_else(|error| {
            eprintln!("acceptance runner capability policy failed: {error}");
            std::process::exit(1);
        });
    let probes = collect_host_capability_probes(&capabilities).unwrap_or_else(|error| {
        eprintln!("acceptance runner capability probes failed: {error}");
        std::process::exit(1);
    });
    let capability_plan = plan_runner_capability_environment(&metadata, &partition, &probes)
        .unwrap_or_else(|error| {
            eprintln!("acceptance runner capability plan failed: {error}");
            std::process::exit(1);
        });
    let runnable_ids = capability_plan.available_ids().clone();
    let fixtures = resolve_scenario_fixtures(
        reviewed.features(),
        &default_local_fixtures_path(),
        &default_shared_samples_path(),
    )
    .unwrap_or_else(|error| {
        eprintln!("acceptance fixture identity failed: {error}");
        std::process::exit(1);
    });
    let collector = ScenarioEvidenceCollector::new(
        &reviewed,
        fixtures.clone(),
        partition.clone(),
        capability_plan,
    )
    .unwrap_or_else(|error| {
        eprintln!("acceptance evidence metadata failed: {error}");
        std::process::exit(1);
    });
    let human_writer = Basic::stdout::<AcceptanceWorld>().fail_on_skipped();
    let evidence_writer = collector.writer().assert_normalized();
    let scope_plans = collector.clone();

    let selected_partition = partition.clone();
    let reviewed_execution = reviewed
        .materialize_for_execution()
        .unwrap_or_else(|error| {
            eprintln!("acceptance reviewed source materialization failed: {error}");
            std::process::exit(1);
        });
    let executable_snapshot = FeatureCorpusSnapshot::capture(reviewed_execution.path())
        .unwrap_or_else(|error| {
            eprintln!("acceptance reviewed source reload failed: {error}");
            std::process::exit(1);
        });
    let executable_features = executable_snapshot
        .features()
        .iter()
        .cloned()
        .map(|feature| feature.expand_examples())
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_else(|error| {
            eprintln!("acceptance reviewed Scenario Outline expansion failed: {error}");
            std::process::exit(1);
        });
    let writer = futures::executor::block_on(
        AcceptanceWorld::cucumber::<PathBuf>()
            .with_parser::<SnapshotParser, Vec<Feature>>(SnapshotParser)
            .max_concurrent_scenarios(1)
            .before(move |_, _, scenario, world| {
                let plans = scope_plans.clone();
                async move {
                    let execution_id = runtime_scenario_execution_id(scenario)
                        .unwrap_or_else(|error| panic!("install scenario scope: {error}"));
                    let plan = plans
                        .take_scenario_plan(&execution_id)
                        .unwrap_or_else(|error| panic!("install scenario scope: {error}"));
                    world
                        .scope
                        .install(plan)
                        .unwrap_or_else(|error| panic!("install scenario scope: {error}"));
                }
                .boxed_local()
            })
            .after(|_, _, scenario, _, world| {
                async move {
                    let execution_id = runtime_scenario_execution_id(scenario)
                        .unwrap_or_else(|error| panic!("teardown scenario scope: {error}"));
                    let world = world.unwrap_or_else(|| {
                        panic!(
                            "execution identity `{execution_id}` finished without an initialized \
                             world"
                        )
                    });
                    world
                        .scope
                        .complete()
                        .unwrap_or_else(|error| panic!("complete scenario evidence: {error}"));
                }
                .boxed_local()
            })
            .with_writer(human_writer.tee::<AcceptanceWorld, _>(evidence_writer))
            .with_default_cli()
            .filter_run(executable_features, move |_, _, scenario| {
                selected_partition.matches_tags(&scenario.tags)
                    && runtime_scenario_execution_id(scenario)
                        .is_ok_and(|execution_id| runnable_ids.contains(&execution_id))
            }),
    );
    drop(writer);

    let report = collector.finish().unwrap_or_else(|error| {
        emit_marker(&error.marker());
        eprintln!("acceptance evidence aggregation failed: {error}");
        std::process::exit(1);
    });
    let qualified_fixtures = resolve_scenario_fixtures(
        reviewed.features(),
        &default_local_fixtures_path(),
        &default_shared_samples_path(),
    )
    .unwrap_or_else(|error| {
        eprintln!("acceptance fixture revalidation failed: {error}");
        std::process::exit(1);
    });
    if qualified_fixtures != fixtures {
        eprintln!("acceptance fixture sources changed while scenarios were running");
        std::process::exit(1);
    }
    let (run, subject) = qualification_run(
        &reviewed,
        &qualified_fixtures,
        &repository_root,
        target,
        &report,
    )
    .unwrap_or_else(|error| {
        eprintln!("acceptance run identity failed: {error}");
        std::process::exit(1);
    });
    let revision = subject.repository_revision().to_owned();
    let envelope = AutomatedEvidenceEnvelope::new(report, run, subject).unwrap_or_else(|error| {
        eprintln!("acceptance evidence envelope failed: {error}");
        std::process::exit(1);
    });
    let qualification = qualify_acceptance_report(
        &reviewed,
        &qualified_fixtures,
        &envelope,
        &revision,
        &output_path(),
    )
    .unwrap_or_else(|error| {
        eprintln!("acceptance formal qualification failed: {error}");
        std::process::exit(1);
    });
    if !envelope.report().is_success() || !qualification.qualifies_scope() {
        emit_marker(&envelope.report().marker());
        if !qualification.qualifies_scope() {
            eprintln!(
                "acceptance scope is not qualified: {}",
                qualification.assessment.outcome().as_str()
            );
        }
        std::process::exit(1);
    }
    output
        .publish(envelope.encode().as_bytes())
        .unwrap_or_else(|error| {
            eprintln!("acceptance evidence publication failed: {error}");
            std::process::exit(1);
        });
    emit_marker(&envelope.report().marker());
}

fn repository_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            format!(
                "compile-time manifest directory {} has no workspace root",
                env!("CARGO_MANIFEST_DIR")
            )
        })
}

fn output_path() -> String {
    std::env::var_os(acacia_acceptance::EVIDENCE_ENV)
        .map(|value| PathBuf::from(value).display().to_string())
        .unwrap_or_else(|| "<missing evidence output>".to_owned())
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
