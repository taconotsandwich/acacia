//! Cucumber acceptance runner driving the headless play-mode backend.
//!
//! An [`AcceptanceWorld`] owns a live engine world through `RuntimePlayBackend`,
//! which is not `Send`. The runner is therefore capped to a single scenario at a
//! time and polled by `futures::executor::block_on` on one thread, so the
//! not-`Send` world never crosses a thread boundary and no async runtime is
//! required.

#[path = "acceptance/runner_support.rs"]
mod runner_support;
mod steps;

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use acacia_acceptance::{
    acceptance_catalog_digest, default_features_path, default_local_fixtures_path,
    default_shared_samples_path, fixture_inventory_digest, qualify_acceptance_report,
    required_runner_capabilities, resolve_scenario_fixtures, review_feature_corpus,
    validate_feature_suite, validate_runner_capability_environment, AcceptanceEnvironment,
    AcceptanceWorld, AutomatedEvidenceEnvelope, AutomatedRunSubject, AutomationMode,
    EvidenceOutput, EvidenceReport, ExecutionPartition, ExecutionTarget, FeatureCorpusSnapshot,
    FixtureIdentity, ReviewedFeatureCorpus, ScenarioEvidenceCollector,
};
use acacia_validation::{
    EvidenceDigest, GitCommit, NamedDigest, RepositoryState, RunIdentity, RunProvenance,
    RunProvenanceInput, ToolVersion,
};
use cucumber::{gherkin::Feature, parser, writer::Basic, World, WriterExt as _};
use futures::FutureExt as _;
use runner_support::runtime_scenario_id;

const AUTOMATION_ENV: &str = "ACACIA_ACCEPTANCE_AUTOMATION";
const ENVIRONMENT_ENV: &str = "ACACIA_ACCEPTANCE_ENVIRONMENT";
const TARGET_ENV: &str = "ACACIA_ACCEPTANCE_TARGET";
const REJECTION_CHILD_ENV: &str = "ACACIA_ACCEPTANCE_REJECTION_CHILD";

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
    if std::env::var_os(REJECTION_CHILD_ENV).is_none() {
        run_rejection_controls().unwrap_or_else(|error| {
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
    validate_runner_capability_environment(&capabilities).unwrap_or_else(|error| {
        eprintln!("acceptance runner capability validation failed: {error}");
        std::process::exit(1);
    });
    let fixtures = resolve_scenario_fixtures(
        reviewed.features(),
        &default_local_fixtures_path(),
        &default_shared_samples_path(),
    )
    .unwrap_or_else(|error| {
        eprintln!("acceptance fixture identity failed: {error}");
        std::process::exit(1);
    });
    let collector =
        ScenarioEvidenceCollector::new(metadata.clone(), fixtures.clone(), partition.clone())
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
    let executable_features = executable_snapshot.features().to_vec();
    let writer = futures::executor::block_on(
        AcceptanceWorld::cucumber::<PathBuf>()
            .with_parser::<SnapshotParser, Vec<Feature>>(SnapshotParser)
            .max_concurrent_scenarios(1)
            .before(move |_, _, scenario, world| {
                let plans = scope_plans.clone();
                async move {
                    let scenario_id = runtime_scenario_id(&scenario.tags)
                        .unwrap_or_else(|error| panic!("install scenario scope: {error}"));
                    let plan = plans
                        .scenario_plan(&scenario_id)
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
                    let scenario_id = runtime_scenario_id(&scenario.tags)
                        .unwrap_or_else(|error| panic!("teardown scenario scope: {error}"));
                    let world = world.unwrap_or_else(|| {
                        panic!("scenario `{scenario_id}` finished without an initialized world")
                    });
                    let report = world
                        .scope
                        .teardown()
                        .unwrap_or_else(|error| panic!("record scenario teardown: {error}"));
                    assert!(
                        report.is_success(),
                        "scenario `{scenario_id}` teardown failed: {report}"
                    );
                }
                .boxed_local()
            })
            .with_writer(human_writer.tee::<AcceptanceWorld, _>(evidence_writer))
            .with_default_cli()
            .filter_run(executable_features, move |_, _, scenario| {
                selected_partition.matches_tags(&scenario.tags)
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
    output.publish(&envelope).unwrap_or_else(|error| {
        eprintln!("acceptance evidence publication failed: {error}");
        std::process::exit(1);
    });
    emit_marker(&envelope.report().marker());
}

fn run_rejection_controls() -> Result<(), String> {
    struct Probe {
        name: &'static str,
        automation: Option<&'static str>,
        environment: Option<&'static str>,
        target: Option<&'static str>,
        arguments: &'static [&'static str],
        expected_error: &'static str,
    }

    let probes = [
        Probe {
            name: "invalid-automation",
            automation: Some("automatic"),
            environment: Some("headless"),
            target: None,
            arguments: &[],
            expected_error: "unknown automation mode",
        },
        Probe {
            name: "missing-automation",
            automation: None,
            environment: Some("headless"),
            target: None,
            arguments: &[],
            expected_error: "must select `automated`",
        },
        Probe {
            name: "missing-environment",
            automation: Some("automated"),
            environment: None,
            target: None,
            arguments: &[],
            expected_error: "must select a primary environment",
        },
        Probe {
            name: "manual-automation",
            automation: Some("manual"),
            environment: Some("headless"),
            target: None,
            arguments: &[],
            expected_error: "requires explicit human evidence",
        },
        Probe {
            name: "invalid-environment",
            automation: Some("automated"),
            environment: Some("terminal"),
            target: None,
            arguments: &[],
            expected_error: "unknown acceptance environment",
        },
        Probe {
            name: "runner-filter",
            automation: Some("automated"),
            environment: Some("headless"),
            target: None,
            arguments: &["--tags", "@smoke"],
            expected_error: "runner arguments are not permitted",
        },
        Probe {
            name: "target-outside-platform",
            automation: Some("automated"),
            environment: Some("headless"),
            target: Some("windows"),
            arguments: &[],
            expected_error: "is forbidden outside the platform environment",
        },
        Probe {
            name: "missing-platform-target",
            automation: Some("automated"),
            environment: Some("platform"),
            target: None,
            arguments: &[],
            expected_error: "must select an exact platform target",
        },
        Probe {
            name: "invalid-platform-target",
            automation: Some("automated"),
            environment: Some("platform"),
            target: Some("linux"),
            arguments: &[],
            expected_error: "unknown platform target",
        },
    ];
    let executable = std::env::current_exe()
        .map_err(|error| format!("resolve rejection-control executable: {error}"))?;
    let directory = std::env::temp_dir().join(format!(
        "acacia-acceptance-rejection-controls-{}",
        std::process::id()
    ));
    if directory.exists() {
        fs::remove_dir_all(&directory).map_err(|error| {
            format!(
                "remove stale rejection-control directory {}: {error}",
                directory.display()
            )
        })?;
    }
    fs::create_dir(&directory).map_err(|error| {
        format!(
            "create rejection-control directory {}: {error}",
            directory.display()
        )
    })?;

    let result = probes.into_iter().try_for_each(|probe| {
        let evidence = directory.join(format!("{}.evidence", probe.name));
        fs::write(&evidence, "forged preseeded passing evidence").map_err(|error| {
            format!(
                "preseed rejection-control evidence {}: {error}",
                evidence.display()
            )
        })?;
        let mut command = Command::new(&executable);
        command
            .env(REJECTION_CHILD_ENV, "1")
            .env(acacia_acceptance::EVIDENCE_ENV, &evidence)
            .env_remove(AUTOMATION_ENV)
            .env_remove(ENVIRONMENT_ENV)
            .env_remove(TARGET_ENV)
            .args(probe.arguments);
        if let Some(automation) = probe.automation {
            command.env(AUTOMATION_ENV, automation);
        }
        if let Some(environment) = probe.environment {
            command.env(ENVIRONMENT_ENV, environment);
        }
        if let Some(target) = probe.target {
            command.env(TARGET_ENV, target);
        }
        let output = command
            .output()
            .map_err(|error| format!("run rejection control `{}`: {error}", probe.name))?;
        if output.status.success() {
            return Err(format!(
                "rejection control `{}` unexpectedly succeeded",
                probe.name
            ));
        }
        if evidence.exists() {
            return Err(format!(
                "rejection control `{}` retained preseeded evidence {}",
                probe.name,
                evidence.display()
            ));
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.contains(probe.expected_error) {
            return Err(format!(
                "rejection control `{}` emitted unexpected stderr: {stderr}",
                probe.name
            ));
        }
        Ok(())
    });
    fs::remove_dir_all(&directory).map_err(|error| {
        format!(
            "remove rejection-control directory {}: {error}",
            directory.display()
        )
    })?;
    result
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

fn qualification_run(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    repository_root: &Path,
    target: ExecutionTarget,
    report: &EvidenceReport,
) -> Result<(RunIdentity, AutomatedRunSubject), String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("resolve acceptance executable: {error}"))?;
    let executable_bytes = fs::read(&executable).map_err(|error| {
        format!(
            "read acceptance executable {}: {error}",
            executable.display()
        )
    })?;
    let executable_digest = EvidenceDigest::from_bytes(&executable_bytes);
    let feature_digest = reviewed.digest().clone();
    for fixture in fixtures.values() {
        for file in &fixture.files {
            let path = fixture.source_path.join(&file.relative_path);
            let bytes = fs::read(&path).map_err(|error| {
                format!("read fixture identity file {}: {error}", path.display())
            })?;
            let metadata = fs::metadata(&path).map_err(|error| {
                format!("inspect fixture identity file {}: {error}", path.display())
            })?;
            let observed_digest = EvidenceDigest::from_bytes(&bytes);
            if observed_digest != file.content_digest
                || bytes.len() as u64 != file.byte_length
                || bytes != file.contents
                || permission_mode(&metadata) != file.permission_mode
            {
                return Err(format!(
                    "fixture identity file {} changed before run identity was constructed",
                    path.display()
                ));
            }
        }
    }
    let fixture_digest = fixture_inventory_digest(fixtures).map_err(|error| error.to_string())?;
    let (repository_revision, repository_state) =
        trusted_repository_identity(repository_root, &feature_digest, &fixture_digest)?;
    let catalog_digest = acceptance_catalog_digest(reviewed, &repository_revision, target)
        .map_err(|error| format!("construct acceptance catalog digest: {error}"))?;
    let report_digest = EvidenceDigest::from_bytes(report.encode().as_bytes());
    let subject = AutomatedRunSubject::new(
        target,
        executable_digest,
        feature_digest,
        fixture_digest.clone(),
        repository_revision,
    );
    let provenance = RunProvenance::new(RunProvenanceInput {
        repository: repository_state,
        catalog_digest,
        host_triple: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
        tool_versions: vec![
            ToolVersion::new("acacia-acceptance", env!("CARGO_PKG_VERSION"))
                .map_err(|error| format!("construct acceptance tool provenance: {error}"))?,
        ],
        features: Vec::new(),
        seed: None,
        fixture_digests: vec![NamedDigest::new("fixture-inventory", fixture_digest)
            .map_err(|error| format!("construct acceptance fixture provenance: {error}"))?],
        log_digests: vec![NamedDigest::new("acceptance-report", report_digest)
            .map_err(|error| format!("construct acceptance report provenance: {error}"))?],
    })
    .map_err(|error| format!("construct acceptance run provenance: {error}"))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("read system clock: {error}"))?
        .as_nanos();
    let run = RunIdentity::new(
        format!("acceptance-{}-{now}", std::process::id()),
        subject.digest(),
        executable.display().to_string(),
        target.environment().as_str(),
        provenance,
    )
    .map_err(|error| format!("construct acceptance run identity: {error}"))?;
    Ok((run, subject))
}

fn trusted_repository_identity(
    repository_root: &Path,
    feature_digest: &EvidenceDigest,
    fixture_digest: &EvidenceDigest,
) -> Result<(String, RepositoryState), String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repository_root)
        .args(["rev-parse", "--verify", "HEAD^{commit}"])
        .output()
        .map_err(|error| format!("derive trusted Git HEAD revision: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "derive trusted Git HEAD revision: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let raw = std::str::from_utf8(&output.stdout)
        .map_err(|error| format!("trusted Git HEAD revision is not UTF-8: {error}"))?;
    let commit = raw
        .strip_suffix('\n')
        .ok_or_else(|| "trusted Git HEAD revision is not newline-terminated".to_owned())?;
    if !matches!(commit.len(), 40 | 64)
        || !commit
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        return Err(format!(
            "trusted Git HEAD revision `{commit}` is not a canonical object ID"
        ));
    }
    let commit = GitCommit::parse(commit)
        .map_err(|error| format!("parse trusted Git HEAD revision: {error}"))?;
    let status = Command::new("git")
        .arg("-C")
        .arg(repository_root)
        .args(["status", "--porcelain=v1", "--untracked-files=all"])
        .output()
        .map_err(|error| format!("derive trusted Git worktree status: {error}"))?;
    if !status.status.success() {
        return Err(format!(
            "derive trusted Git worktree status: {}",
            String::from_utf8_lossy(&status.stderr).trim()
        ));
    }
    let revision = format!(
        "git-head:{commit};feature-corpus:{feature_digest};fixture-inventory:{fixture_digest}"
    );
    Ok((
        revision,
        RepositoryState::new(commit, !status.stdout.is_empty()),
    ))
}

fn execution_target() -> Result<ExecutionTarget, String> {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    if !arguments.is_empty() {
        return Err(format!(
            "runner arguments are not permitted; select execution only with {AUTOMATION_ENV} and \
             {ENVIRONMENT_ENV}; received {arguments:?}"
        ));
    }
    let automation = std::env::var_os(AUTOMATION_ENV)
        .ok_or_else(|| format!("{AUTOMATION_ENV} must select `automated`"))?
        .into_string()
        .map_err(|_| format!("{AUTOMATION_ENV} must be valid UTF-8"))?
        .parse::<AutomationMode>()?;
    if automation != AutomationMode::Automated {
        return Err(format!(
            "{AUTOMATION_ENV}=manual requires explicit human evidence and cannot use the \
             automated Cucumber runner"
        ));
    }
    let environment = std::env::var_os(ENVIRONMENT_ENV)
        .ok_or_else(|| format!("{ENVIRONMENT_ENV} must select a primary environment"))?
        .into_string()
        .map_err(|_| format!("{ENVIRONMENT_ENV} must be valid UTF-8"))?
        .parse::<AcceptanceEnvironment>()?;
    let platform_target = std::env::var_os(TARGET_ENV)
        .map(|value| {
            value
                .into_string()
                .map_err(|_| format!("{TARGET_ENV} must be valid UTF-8"))?
                .parse::<acacia_acceptance::PlatformTarget>()
        })
        .transpose()?;
    match (environment, platform_target) {
        (AcceptanceEnvironment::Platform, Some(platform_target)) => {
            Ok(ExecutionTarget::for_platform(automation, platform_target))
        }
        (AcceptanceEnvironment::Platform, None) => Err(format!(
            "{TARGET_ENV} must select an exact platform target for the platform environment"
        )),
        (_, Some(_)) => Err(format!(
            "{TARGET_ENV} is forbidden outside the platform environment"
        )),
        (_, None) => Ok(ExecutionTarget::new(automation, environment)),
    }
}

#[cfg(unix)]
fn permission_mode(metadata: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;

    metadata.permissions().mode() & 0o7777
}

#[cfg(not(unix))]
fn permission_mode(metadata: &fs::Metadata) -> u32 {
    u32::from(metadata.permissions().readonly())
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
