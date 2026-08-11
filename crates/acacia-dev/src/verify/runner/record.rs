//! Rewrites the recorded passed-test inventories from a completed run.
//!
//! Every measurement comes out of the passed-inventory review a step writes.
//! Reviewers refuse to write one when a test or test process actually failed,
//! so the recorder cannot turn a red green. It does take from a step that failed
//! on inventory drift alone, because once the recorded names are the contract,
//! drift is exactly the failure this command exists to resolve. Anything else —
//! a step that was skipped, timed out, ran while the tree moved, or left no
//! review covering the suites it declared — keeps the inventory it already had,
//! and the run still reports its own failure.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::Path,
};

use crate::{
    process_helpers::step_inventory_path,
    verify::verify_steps::inventories::{self, InventoryKey, Shard},
};

use super::cache_identity::is_source_stability_failure;

use super::super::{
    evidence::{
        current_host_triple, parse_dotnet_review, parse_libtest_review, DotnetTestTarget,
        EvidencePolicy, LibtestTarget,
    },
    report::StepOutcome,
    step::Step,
};

/// One target's measured passed tests, routed to the shard that owns its step.
struct Observation {
    batch: &'static str,
    key: InventoryKey,
    names: Vec<String>,
}

/// What one section gained and lost, for the summary the operator reads.
struct Change {
    key: InventoryKey,
    added: Vec<String>,
    removed: Vec<String>,
    fresh: bool,
}

pub(super) fn record_passed_inventories(
    root: &Path,
    log_dir: &Path,
    steps: &[Step],
    outcomes: &[(usize, StepOutcome)],
    output: &mut dyn Write,
) -> Result<(), String> {
    let mut observations = Vec::new();
    let mut withheld = Vec::new();
    for (index, outcome) in outcomes {
        let step = &steps[*index];
        if step.evidence_policy.libtest_target().is_none()
            && dotnet_test_target(&step.evidence_policy).is_none()
        {
            continue;
        }
        let step_id = step.id.as_str();
        let passed = match outcome {
            StepOutcome::Passed => true,
            StepOutcome::Failed(reason) if !is_source_stability_failure(reason) => false,
            _ => {
                withheld.push(format!("{step_id} ({})", outcome.label()));
                continue;
            }
        };
        let batch = inventories::shard_for(step_id)?;
        let found = if let Some(target) = step.evidence_policy.libtest_target() {
            observe_libtest_step(log_dir, *index, step_id, target, batch)
        } else if let Some(target) = dotnet_test_target(&step.evidence_policy) {
            observe_dotnet_step(log_dir, *index, step_id, target, batch)
                .map(|observation| vec![observation])
        } else {
            unreachable!("recordable evidence target disappeared")
        };
        match found {
            Ok(found) => observations.extend(found),
            Err(Refusal(reason)) if passed => return Err(format!("step `{step_id}` {reason}")),
            Err(Refusal(reason)) => withheld.push(format!("{step_id} (failed: {reason})")),
        }
    }
    write_shards(root, observations, output)?;
    if !withheld.is_empty() {
        writeln!(
            output,
            "\nheld back {} step{} that did not pass, keeping their recorded inventories:",
            withheld.len(),
            if withheld.len() == 1 { "" } else { "s" }
        )
        .and_then(|()| {
            withheld
                .iter()
                .try_for_each(|step| writeln!(output, "  {step}"))
        })
        .map_err(|error| format!("write withheld passed inventories: {error}"))?;
    }
    Ok(())
}

fn dotnet_test_target(policy: &EvidencePolicy) -> Option<&DotnetTestTarget> {
    match policy {
        EvidencePolicy::DotnetTestTarget(target) => Some(target),
        EvidencePolicy::RequiredCapability(required) => dotnet_test_target(&required.oracle),
        _ => None,
    }
}

/// Why a step yielded nothing to record. On a step that passed this is a hard
/// error, because a passing step must have executed everything it declared. On
/// a step that failed it is only a reason to withhold: a genuine red leaves no
/// review behind, and that is what keeps the recorder from turning one green.
struct Refusal(String);

/// Reads back the review this step wrote and pairs it with the suites the step
/// declared, so a suite that stopped being executed is refused outright rather
/// than a section quietly left behind at its old contents.
fn observe_libtest_step(
    log_dir: &Path,
    index: usize,
    step_id: &str,
    target: &LibtestTarget,
    batch: &'static str,
) -> Result<Vec<Observation>, Refusal> {
    let path = step_inventory_path(log_dir, index, step_id);
    let payload = std::fs::read_to_string(&path).map_err(|error| {
        Refusal(format!(
            "wrote no readable passed-inventory review at {}: {error}",
            path.display()
        ))
    })?;
    let mut reviewed = parse_libtest_review(&payload)
        .map_err(|error| Refusal(format!("wrote {}, which {error}", path.display())))?;
    let mut observations = Vec::new();
    for suite in &target.required_suites {
        let descriptor = suite.descriptor();
        let names = reviewed
            .remove(&descriptor)
            .ok_or_else(|| Refusal(format!("did not execute cargo test target `{descriptor}`")))?;
        observations.push(Observation {
            batch,
            key: InventoryKey {
                step_id: step_id.to_owned(),
                package: suite.package.to_owned(),
                target_key: suite.target.descriptor(),
                host: None,
            },
            names,
        });
    }
    if let Some(undeclared) = reviewed.keys().next() {
        return Err(Refusal(format!(
            "executed undeclared cargo test target `{undeclared}`"
        )));
    }
    Ok(observations)
}

fn observe_dotnet_step(
    log_dir: &Path,
    index: usize,
    step_id: &str,
    target: &DotnetTestTarget,
    batch: &'static str,
) -> Result<Observation, Refusal> {
    let path = step_inventory_path(log_dir, index, step_id);
    let payload = std::fs::read_to_string(&path).map_err(|error| {
        Refusal(format!(
            "wrote no readable passed-inventory review at {}: {error}",
            path.display()
        ))
    })?;
    let names = parse_dotnet_review(&payload)
        .map_err(|error| Refusal(format!("wrote {}, which {error}", path.display())))?;
    let package = target.command.project_name().ok_or_else(|| {
        Refusal(format!(
            "declared project `{}` without a csproj project name",
            target.command.project
        ))
    })?;
    Ok(Observation {
        batch,
        key: InventoryKey {
            step_id: step_id.to_owned(),
            package: package.to_owned(),
            target_key: inventories::DOTNET_TARGET_KEY.to_owned(),
            host: None,
        },
        names,
    })
}

fn write_shards(
    root: &Path,
    observations: Vec<Observation>,
    output: &mut dyn Write,
) -> Result<(), String> {
    let mut batches: BTreeMap<&'static str, Vec<Observation>> = BTreeMap::new();
    for observation in observations {
        batches
            .entry(observation.batch)
            .or_default()
            .push(observation);
    }
    for (batch, observations) in batches {
        let path = inventories::shard_path(root, batch);
        let source = std::fs::read_to_string(&path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        let mut shard = inventories::parse(batch, &source)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let mut changes = Vec::new();
        for observation in observations {
            let key = resolve_key(&shard, observation.key)?;
            changes.extend(apply(&mut shard, key, observation.names));
        }
        let rendered = inventories::render(batch, &shard)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if rendered == source {
            continue;
        }
        std::fs::write(&path, rendered)
            .map_err(|error| format!("write {}: {error}", path.display()))?;
        write_changes(&path, &changes, output)?;
    }
    Ok(())
}

/// Whether a suite is recorded once or once per host is a human's call, so the
/// recorder fills whichever form the file already carries and only decides for
/// a suite nobody has recorded yet.
fn resolve_key(shard: &Shard, key: InventoryKey) -> Result<InventoryKey, String> {
    if shard.contains_key(&key) {
        return Ok(key);
    }
    let split_per_host = shard.keys().any(|recorded| {
        recorded.step_id == key.step_id
            && recorded.package == key.package
            && recorded.target_key == key.target_key
    });
    if !split_per_host {
        return Ok(key);
    }
    let host = current_host_triple().ok_or_else(|| {
        format!(
            "{} is recorded per host, and this host is not one the verifier models",
            inventories::describe(&key)
        )
    })?;
    Ok(InventoryKey {
        host: Some(host.to_owned()),
        ..key
    })
}

fn apply(shard: &mut Shard, key: InventoryKey, names: Vec<String>) -> Option<Change> {
    let previous = shard.insert(key.clone(), names.clone());
    let fresh = previous.is_none();
    let previous = previous.unwrap_or_default();
    let recorded = previous.iter().map(String::as_str).collect::<BTreeSet<_>>();
    let observed = names.iter().map(String::as_str).collect::<BTreeSet<_>>();
    let added = observed
        .difference(&recorded)
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    let removed = recorded
        .difference(&observed)
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    (fresh || !added.is_empty() || !removed.is_empty()).then_some(Change {
        key,
        added,
        removed,
        fresh,
    })
}

/// Names every test that moved, because the whole point of storing names rather
/// than a digest is that a drift report can say which test it was.
fn write_changes(path: &Path, changes: &[Change], output: &mut dyn Write) -> Result<(), String> {
    writeln!(output, "\nrecorded {}", path.display())
        .and_then(|()| {
            changes.iter().try_for_each(|change| {
                let Change {
                    key,
                    added,
                    removed,
                    fresh,
                } = change;
                writeln!(
                    output,
                    "  {} +{} -{}{}",
                    inventories::describe(key),
                    added.len(),
                    removed.len(),
                    if *fresh { " (first recording)" } else { "" }
                )?;
                if *fresh {
                    return Ok(());
                }
                added
                    .iter()
                    .try_for_each(|name| writeln!(output, "    + {name}"))?;
                removed
                    .iter()
                    .try_for_each(|name| writeln!(output, "    - {name}"))
            })
        })
        .map_err(|error| format!("write recorded passed inventories: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::evidence::{
        CargoTestTarget, EvidencePolicy, LibtestSelection, LibtestSuite,
    };

    const EMPTY_SHARD: &str = "acacia-passed-inventory-v1\n";
    const SHARD: &str = concat!(
        "acacia-passed-inventory-v1\n",
        "# fast.dev-tests\tacacia-dev\tbin:acacia-dev\taarch64-apple-darwin\n",
        "verify::tests::metal\n",
        "# fast.dev-tests\tacacia-dev\tbin:acacia-dev\tx86_64-unknown-linux-gnu\n",
        "# fast.dev-tests\tacacia-dev\tlib\n",
        "verify::tests::alpha\n",
    );

    fn key(target_key: &str, host: Option<&str>) -> InventoryKey {
        InventoryKey {
            step_id: "fast.dev-tests".to_owned(),
            package: "acacia-dev".to_owned(),
            target_key: target_key.to_owned(),
            host: host.map(str::to_owned),
        }
    }

    fn shard() -> Shard {
        inventories::parse("steps", SHARD).expect("fixture shard parses")
    }

    #[test]
    fn keeps_a_host_independent_section_host_independent() {
        let resolved = resolve_key(&shard(), key("lib", None)).expect("a recorded suite resolves");
        assert_eq!(resolved.host, None);
    }

    #[test]
    fn fills_the_current_host_of_a_suite_the_file_splits() {
        let Some(host) = current_host_triple() else {
            return;
        };
        let resolved =
            resolve_key(&shard(), key("bin:acacia-dev", None)).expect("a modeled host resolves");
        assert_eq!(resolved.host.as_deref(), Some(host));
    }

    #[test]
    fn records_an_unknown_suite_once_rather_than_per_host() {
        let resolved =
            resolve_key(&shard(), key("test:dependency_contract", None)).expect("a new suite");
        assert_eq!(resolved.host, None);
    }

    #[test]
    fn reports_the_tests_that_moved_and_leaves_an_unchanged_suite_alone() {
        let mut shard = shard();
        let change = apply(
            &mut shard,
            key("lib", None),
            vec!["verify::tests::beta".to_owned()],
        )
        .expect("a replaced name is a change");
        assert!(!change.fresh);
        assert_eq!(change.added, vec!["verify::tests::beta".to_owned()]);
        assert_eq!(change.removed, vec!["verify::tests::alpha".to_owned()]);

        assert!(
            apply(
                &mut shard,
                key("lib", None),
                vec!["verify::tests::beta".to_owned()]
            )
            .is_none(),
            "recording the same names again is not a change"
        );
    }

    #[test]
    fn records_a_new_suite_without_listing_every_name() {
        let mut shard = shard();
        let change = apply(
            &mut shard,
            key("doc-tests:acacia-dev", None),
            vec!["src/lib.rs - (line 1)".to_owned()],
        )
        .expect("a new section is a change");
        assert!(change.fresh);
        assert_eq!(change.added.len(), 1);
        assert!(change.removed.is_empty());

        let mut rendered = Vec::new();
        write_changes(Path::new("steps.txt"), &[change], &mut rendered).unwrap();
        let rendered = String::from_utf8(rendered).unwrap();
        assert!(rendered.contains("+1 -0 (first recording)"), "{rendered}");
        assert!(!rendered.contains("src/lib.rs"), "{rendered}");
    }

    fn fixture_step() -> Step {
        Step::command(
            "record.fixture",
            "record fixture",
            "cargo",
            vec!["test", "-p", "fixture", "--lib"],
        )
        .with_evidence(EvidencePolicy::libtest(
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "fixture",
                CargoTestTarget::Lib,
                vec!["proves_behavior"],
            )],
        ))
    }

    fn fixture_review(suite: &str, names: &[&str]) -> String {
        serde_json::json!({
            "format": "acacia-passed-inventory-review-v1",
            "kind": "libtest",
            "suites": [{ "suite": suite }],
            "rows": names
                .iter()
                .map(|name| serde_json::json!({ "suite": suite, "passedName": name }))
                .collect::<Vec<_>>(),
        })
        .to_string()
    }

    /// A workspace holding one shard and one step's review, laid out the way a
    /// real run leaves them.
    fn workspace(review: &str) -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        let shards = temp
            .path()
            .join("crates/acacia-dev/src/verify_steps/inventories");
        std::fs::create_dir_all(&shards).unwrap();
        std::fs::write(shards.join("steps.txt"), EMPTY_SHARD).unwrap();
        let logs = temp.path().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(step_inventory_path(&logs, 0, "record.fixture"), review).unwrap();
        temp
    }

    fn record(temp: &tempfile::TempDir, outcome: StepOutcome) -> Result<String, String> {
        let mut reported = Vec::new();
        record_passed_inventories(
            temp.path(),
            &temp.path().join("logs"),
            &[fixture_step()],
            &[(0, outcome)],
            &mut reported,
        )?;
        Ok(String::from_utf8(reported).unwrap())
    }

    fn recorded_shard(temp: &tempfile::TempDir) -> String {
        std::fs::read_to_string(
            temp.path()
                .join("crates/acacia-dev/src/verify_steps/inventories/steps.txt"),
        )
        .unwrap()
    }

    #[test]
    fn records_the_names_a_passing_step_reported() {
        let temp = workspace(&fixture_review("fixture:lib", &["proves_behavior"]));
        let reported = record(&temp, StepOutcome::Passed).expect("a passing step records");
        assert_eq!(
            recorded_shard(&temp),
            concat!(
                "acacia-passed-inventory-v1\n",
                "# record.fixture\tfixture\tlib\n",
                "proves_behavior\n",
            )
        );
        assert!(reported.contains("+1 -0 (first recording)"), "{reported}");
    }

    #[test]
    fn takes_nothing_from_a_step_the_run_never_measured() {
        for outcome in [
            StepOutcome::Unreadable("output was malformed".to_owned()),
            StepOutcome::Unavailable("wrong host".to_owned()),
            StepOutcome::TimedOut(std::time::Duration::from_secs(1)),
            StepOutcome::Cached,
            StepOutcome::Failed(super::super::cache_identity::SOURCES_MOVED.to_owned()),
        ] {
            let temp = workspace(&fixture_review("fixture:lib", &["proves_behavior"]));
            let label = outcome.label();
            let reported = record(&temp, outcome).expect("withholding is not a recorder fault");
            assert_eq!(
                recorded_shard(&temp),
                EMPTY_SHARD,
                "a {label} step must leave the recorded inventory alone"
            );
            assert!(reported.contains("record.fixture"), "{reported}");
            assert!(reported.contains(label), "{reported}");
        }
    }

    /// Drift is how a changed inventory reports itself, so the step the
    /// recorder most needs to read is one that failed.
    #[test]
    fn records_from_a_step_that_failed_on_drift() {
        let temp = workspace(&fixture_review(
            "fixture:lib",
            &["proves_behavior", "proves_more_behavior"],
        ));
        let reported = record(
            &temp,
            StepOutcome::Failed("cargo test target `fixture:lib` executed 2 tests".to_owned()),
        )
        .expect("a drifted step records");
        assert_eq!(
            recorded_shard(&temp),
            concat!(
                "acacia-passed-inventory-v1\n",
                "# record.fixture\tfixture\tlib\n",
                "proves_behavior\n",
                "proves_more_behavior\n",
            )
        );
        assert!(reported.contains("+2 -0 (first recording)"), "{reported}");
    }

    /// The safety property the carve-out rests on: `review_libtest` writes no
    /// review when a test actually failed, so a genuine red has nothing to copy.
    #[test]
    fn takes_nothing_from_a_step_that_left_no_review() {
        let temp = workspace(&fixture_review("fixture:lib", &["proves_behavior"]));
        std::fs::remove_file(step_inventory_path(
            &temp.path().join("logs"),
            0,
            "record.fixture",
        ))
        .unwrap();
        let reported = record(&temp, StepOutcome::Failed("a test failed".to_owned()))
            .expect("withholding is not a recorder fault");
        assert_eq!(recorded_shard(&temp), EMPTY_SHARD);
        assert!(
            reported.contains("no readable passed-inventory"),
            "{reported}"
        );
    }

    #[test]
    fn refuses_when_a_declared_cargo_target_did_not_execute() {
        let temp = workspace(&fixture_review("fixture:test:other", &["proves_behavior"]));
        let error = record(&temp, StepOutcome::Passed)
            .expect_err("a suite that stopped running is not a recording");
        assert!(error.contains("did not execute"), "{error}");
        assert!(error.contains("fixture:lib"), "{error}");
        assert_eq!(recorded_shard(&temp), EMPTY_SHARD);
    }

    /// The same shape only withholds on a step that failed, because a red step
    /// legitimately abandons the targets that never got to run.
    #[test]
    fn withholds_rather_than_refuses_when_a_failed_step_ran_only_some_targets() {
        let temp = workspace(&fixture_review("fixture:test:other", &["proves_behavior"]));
        let reported = record(&temp, StepOutcome::Failed("a test failed".to_owned()))
            .expect("withholding is not a recorder fault");
        assert_eq!(recorded_shard(&temp), EMPTY_SHARD);
        assert!(reported.contains("did not execute"), "{reported}");
    }

    #[test]
    fn refuses_when_an_undeclared_cargo_target_executed() {
        let temp = workspace(&fixture_review("fixture:lib", &["proves_behavior"]));
        std::fs::write(
            step_inventory_path(&temp.path().join("logs"), 0, "record.fixture"),
            serde_json::json!({
                "format": "acacia-passed-inventory-review-v1",
                "kind": "libtest",
                "suites": [
                    { "suite": "fixture:lib" },
                    { "suite": "fixture:bin:extra" },
                ],
                "rows": [{ "suite": "fixture:lib", "passedName": "proves_behavior" }],
            })
            .to_string(),
        )
        .unwrap();
        let error =
            record(&temp, StepOutcome::Passed).expect_err("an unexpected suite is not a recording");
        assert!(error.contains("undeclared"), "{error}");
        assert_eq!(recorded_shard(&temp), EMPTY_SHARD);
    }
}
