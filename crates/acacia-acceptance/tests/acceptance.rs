//! Cucumber acceptance runner driving the headless play-mode backend.
//!
//! An [`AcceptanceWorld`] owns a live engine world through `RuntimePlayBackend`,
//! which is not `Send`. The runner is therefore capped to a single scenario at a
//! time and polled by `futures::executor::block_on` on one thread, so the
//! not-`Send` world never crosses a thread boundary and no async runtime is
//! required.

#[path = "support/editor_registry.rs"]
mod editor_registry;
#[path = "acceptance/rejection_controls.rs"]
mod rejection_controls;
#[path = "acceptance/runner_support.rs"]
mod runner_support;
mod steps;

use std::{
    collections::BTreeMap,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use acacia_acceptance::{
    AcceptanceQualification, AcceptanceRunAuthoritySeed, AcceptanceWorld,
    AutomatedEvidenceEnvelope, AutomatedEvidenceReport, AutomatedRunAuthority, EvidenceOutput,
    ExecutionPartition, FeatureCorpusSnapshot, FixtureIdentity, ReviewedFeatureCorpus,
    ScenarioEvidenceCollector, collect_host_capability_probes, default_features_path,
    default_local_fixtures_path, default_shared_samples_path, plan_runner_capability_environment,
    qualify_acceptance_report, required_runner_capabilities, resolve_scenario_fixtures,
    review_feature_corpus, runtime_scenario_execution_id, validate_feature_suite,
};
use cucumber::{World, WriterExt as _, feature::Ext as _, gherkin::Feature, parser, writer::Basic};
use futures::FutureExt as _;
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
    editor_registry::install();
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
    let probes = collect_host_capability_probes(&capabilities, target).unwrap_or_else(|error| {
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
        &reviewed,
        &default_local_fixtures_path(),
        &default_shared_samples_path(),
    )
    .unwrap_or_else(|error| {
        eprintln!("acceptance fixture identity failed: {error}");
        std::process::exit(1);
    });
    let authority_seed = AcceptanceRunAuthoritySeed::capture(&reviewed, &fixtures, target)
        .unwrap_or_else(|error| {
            eprintln!("acceptance authority capture failed: {error}");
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
    if executable_snapshot.digest() != reviewed.digest() {
        eprintln!("materialized acceptance feature bytes differ from the reviewed feature corpus");
        std::process::exit(1);
    }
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

    let mut report = collector.finish().unwrap_or_else(|error| {
        eprintln!("acceptance evidence aggregation failed: {error}");
        std::process::exit(1);
    });
    record_fixture_revalidation(&reviewed, &fixtures, &mut report).unwrap_or_else(|error| {
        eprintln!("acceptance fixture revalidation evidence failed: {error}");
        std::process::exit(1);
    });
    let passed = qualify_and_publish(&reviewed, &fixtures, &authority_seed, report, output)
        .unwrap_or_else(|error| {
            eprintln!("acceptance evidence completion failed: {error}");
            std::process::exit(1);
        });
    if !passed {
        std::process::exit(1);
    }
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

fn record_fixture_revalidation(
    reviewed: &ReviewedFeatureCorpus,
    original: &BTreeMap<String, FixtureIdentity>,
    report: &mut AutomatedEvidenceReport,
) -> Result<(), String> {
    match resolve_scenario_fixtures(
        reviewed,
        &default_local_fixtures_path(),
        &default_shared_samples_path(),
    ) {
        Ok(observed) if observed == *original => Ok(()),
        Ok(_) => report.record_run_failure(
            "run.fixture-drift",
            "fixture sources changed after the original run authority was captured",
        ),
        Err(error) => report.record_run_failure("run.fixture-revalidation", error.to_string()),
    }
}

struct BoundCanonicalEvidence {
    document: AutomatedEvidenceEnvelope,
    authority: AutomatedRunAuthority,
}

fn bind_canonical_evidence(
    report: &AutomatedEvidenceReport,
    seed: &AcceptanceRunAuthoritySeed,
) -> Result<BoundCanonicalEvidence, String> {
    let authority = seed.bind(report)?;
    let constructed = AutomatedEvidenceEnvelope::from_authority(report.clone(), &authority)?;
    let exact_bytes = constructed.encode();
    let document = AutomatedEvidenceEnvelope::parse(&exact_bytes)?;
    if document.as_bytes() != exact_bytes {
        return Err("parsed canonical evidence differs from its constructed bytes".to_owned());
    }
    Ok(BoundCanonicalEvidence {
        document,
        authority,
    })
}

fn qualify_and_publish(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    seed: &AcceptanceRunAuthoritySeed,
    mut report: AutomatedEvidenceReport,
    output: EvidenceOutput,
) -> Result<bool, String> {
    let locator = output.path().display().to_string();
    let first = bind_canonical_evidence(&report, seed)?;
    match qualify_bound(reviewed, fixtures, seed, &locator, &first) {
        Ok(qualification) if qualification.qualifies_scope() == first.document.is_success() => {
            return publish_qualified(
                output,
                &first.document,
                Ok(qualification),
                &report.failure_lines(),
            );
        }
        Ok(qualification) => {
            report.record_run_failure(
                "run.qualification-invalid",
                format!(
                    "canonical document success={} but formal qualification success={}",
                    first.document.is_success(),
                    qualification.qualifies_scope()
                ),
            )?;
        }
        Err(error) => {
            report.record_run_failure("run.qualification-invalid", error)?;
        }
    }

    let rebuilt = bind_canonical_evidence(&report, seed)?;
    let qualification = qualify_bound(reviewed, fixtures, seed, &locator, &rebuilt);
    publish_qualified(
        output,
        &rebuilt.document,
        qualification,
        &report.failure_lines(),
    )
}

fn qualify_bound(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    seed: &AcceptanceRunAuthoritySeed,
    locator: &str,
    bound: &BoundCanonicalEvidence,
) -> Result<AcceptanceQualification, String> {
    qualify_acceptance_report(
        reviewed,
        fixtures,
        &bound.document,
        &bound.authority,
        seed.repository_revision(),
        locator,
    )
    .map_err(|error| error.to_string())
}

/// Publish the evidence and say whether the scope qualifies. A run that does
/// not qualify also prints `failure_lines`, the report's reasons, since the
/// cucumber steps only record observations and can all show as passed.
fn publish_qualified(
    output: EvidenceOutput,
    document: &AutomatedEvidenceEnvelope,
    qualification: Result<AcceptanceQualification, String>,
    failure_lines: &[String],
) -> Result<bool, String> {
    let marker = document.marker();
    output.publish(document.as_bytes())?;
    emit_marker(&marker);

    let qualified = match qualification {
        Ok(qualification) => {
            let document_success = document.is_success();
            let qualification_success = qualification.qualifies_scope();
            if document_success != qualification_success {
                eprintln!(
                    "acceptance document/qualification mismatch: document={document_success}, \
                     qualification={qualification_success}"
                );
                false
            } else {
                if !qualification_success {
                    eprintln!(
                        "acceptance scope is not qualified: {}",
                        qualification.outcome().as_str()
                    );
                }
                qualification_success
            }
        }
        Err(error) => {
            eprintln!("acceptance formal qualification failed: {error}");
            false
        }
    };
    if !qualified {
        for line in failure_lines {
            eprintln!("  {line}");
        }
    }
    Ok(qualified)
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
