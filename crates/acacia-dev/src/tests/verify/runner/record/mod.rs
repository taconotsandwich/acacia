use super::*;
use crate::verify::evidence::{CargoTestTarget, EvidencePolicy, LibtestSelection, LibtestSuite};

const EMPTY_SHARD: &str = "acacia-passed-inventory-v2\n";
const SHARD: &str = concat!(
    "acacia-passed-inventory-v2\n",
    "fast.dev-tests\tacacia-dev\tbin:acacia-dev\taarch64-apple-darwin\tverify::tests::metal\n",
    "fast.dev-tests\tacacia-dev\tbin:acacia-dev\tx86_64-unknown-linux-gnu\t\n",
    "fast.dev-tests\tacacia-dev\tlib\t\tverify::tests::alpha\n",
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
    inventories::parse("fast.dev-tests", SHARD).expect("fixture shard parses")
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
    write_changes(
        "recorded",
        Path::new("fast.dev-tests.txt"),
        &[change],
        &mut rendered,
    )
    .unwrap();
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

/// A workspace holding one step shard and one step's review, laid out the way a
/// real run leaves them.
fn workspace(review: &str) -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let shards = temp
        .path()
        .join("crates/acacia-dev/src/verify_steps/inventories");
    std::fs::create_dir_all(&shards).unwrap();
    std::fs::write(shards.join("record.fixture.txt"), EMPTY_SHARD).unwrap();
    let logs = temp.path().join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(step_inventory_path(&logs, 0, "record.fixture"), review).unwrap();
    temp
}

fn record(temp: &tempfile::TempDir, outcome: StepOutcome) -> Result<String, String> {
    record_with(temp, outcome, false)
}

fn record_with(
    temp: &tempfile::TempDir,
    outcome: StepOutcome,
    record_removals: bool,
) -> Result<String, String> {
    let (result, reported) = record_attempt(temp, outcome, record_removals);
    result?;
    Ok(reported)
}

fn record_attempt(
    temp: &tempfile::TempDir,
    outcome: StepOutcome,
    record_removals: bool,
) -> (Result<(), String>, String) {
    let mut reported = Vec::new();
    let result = record_passed_inventories(
        temp.path(),
        &temp.path().join("logs"),
        &[fixture_step()],
        &[(0, outcome)],
        record_removals,
        &mut reported,
    );
    (result, String::from_utf8(reported).unwrap())
}

fn recorded_shard(temp: &tempfile::TempDir) -> String {
    shard_text(temp, "record.fixture")
}

fn shard_text(temp: &tempfile::TempDir, step_id: &str) -> String {
    std::fs::read_to_string(inventories::shard_path(temp.path(), step_id)).unwrap()
}

/// Also the first-recording case of the removal guard: a section nobody has
/// recorded yet drops nothing, so it needs no authorisation.
#[test]
fn records_the_names_a_passing_step_reported() {
    let temp = workspace(&fixture_review("fixture:lib", &["proves_behavior"]));
    let reported = record(&temp, StepOutcome::Passed).expect("a passing step records");
    assert_eq!(
        recorded_shard(&temp),
        concat!(
            "acacia-passed-inventory-v2\n",
            "record.fixture\tfixture\tlib\t\tproves_behavior\n",
        )
    );
    assert!(reported.contains("+1 -0 (first recording)"), "{reported}");
}

#[test]
fn creates_a_step_file_on_its_first_recording() {
    let temp = workspace(&fixture_review("fixture:lib", &["proves_behavior"]));
    let path = inventories::shard_path(temp.path(), "record.fixture");
    std::fs::remove_file(&path).unwrap();

    let reported = record(&temp, StepOutcome::Passed).expect("a first recording creates its file");

    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        concat!(
            "acacia-passed-inventory-v2\n",
            "record.fixture\tfixture\tlib\t\tproves_behavior\n",
        )
    );
    assert!(reported.contains("record.fixture.txt"), "{reported}");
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
            "acacia-passed-inventory-v2\n",
            "record.fixture\tfixture\tlib\t\tproves_behavior\n",
            "record.fixture\tfixture\tlib\t\tproves_more_behavior\n",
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

const RECORDED_SHARD: &str = concat!(
    "acacia-passed-inventory-v2\n",
    "record.fixture\tfixture\tlib\t\tproves_behavior\n",
    "record.fixture\tfixture\tlib\t\tproves_more_behavior\n",
);

/// A workspace whose inventory already names some tests, so a recording can
/// shrink it.
fn recorded_workspace(review: &str) -> tempfile::TempDir {
    let temp = workspace(review);
    std::fs::write(
        inventories::shard_path(temp.path(), "record.fixture"),
        RECORDED_SHARD,
    )
    .unwrap();
    temp
}

#[test]
fn grows_a_recorded_section_without_being_authorised() {
    let temp = workspace(&fixture_review(
        "fixture:lib",
        &["proves_behavior", "proves_more_behavior"],
    ));
    std::fs::write(
        inventories::shard_path(temp.path(), "record.fixture"),
        concat!(
            "acacia-passed-inventory-v2\n",
            "record.fixture\tfixture\tlib\t\tproves_behavior\n",
        ),
    )
    .unwrap();
    let reported = record(&temp, StepOutcome::Passed).expect("an addition needs no permission");
    assert_eq!(recorded_shard(&temp), RECORDED_SHARD);
    assert!(reported.contains("+1 -0"), "{reported}");
}

#[test]
fn refuses_to_drop_a_recorded_name_without_being_authorised() {
    let temp = recorded_workspace(&fixture_review("fixture:lib", &["proves_behavior"]));
    let (result, reported) = record_attempt(&temp, StepOutcome::Passed, false);
    let error = result.expect_err("a test that stopped running is not a recording");
    assert!(error.contains("record.fixture fixture:lib"), "{error}");
    assert!(error.contains("--record-removals"), "{error}");
    assert!(reported.contains("recording preview"), "{reported}");
    assert!(reported.contains("nothing was written"), "{reported}");
    assert!(reported.contains("would record"), "{reported}");
    assert!(
        reported.contains("    - proves_more_behavior"),
        "{reported}"
    );
    assert_eq!(
        recorded_shard(&temp),
        RECORDED_SHARD,
        "a refused recording writes nothing"
    );
}

#[test]
fn drops_a_recorded_name_once_authorised() {
    let temp = recorded_workspace(&fixture_review("fixture:lib", &["proves_behavior"]));
    let reported = record_with(&temp, StepOutcome::Passed, true)
        .expect("--record-removals authorises the deletion");
    assert_eq!(
        recorded_shard(&temp),
        concat!(
            "acacia-passed-inventory-v2\n",
            "record.fixture\tfixture\tlib\t\tproves_behavior\n",
        )
    );
    assert!(reported.contains("- proves_more_behavior"), "{reported}");
}

fn breadth_step() -> Step {
    Step::command(
        "breadth.e9.fixture",
        "breadth fixture",
        "cargo",
        vec!["test", "-p", "breadth-fixture", "--lib"],
    )
    .with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "breadth-fixture",
            CargoTestTarget::Lib,
            vec!["proves_breadth"],
        )],
    ))
}

#[test]
fn records_two_changed_steps_in_exactly_two_files() {
    let temp = workspace(&fixture_review("fixture:lib", &["proves_behavior"]));
    std::fs::write(
        step_inventory_path(&temp.path().join("logs"), 1, "breadth.e9.fixture"),
        fixture_review("breadth-fixture:lib", &["proves_breadth"]),
    )
    .unwrap();

    let mut reported = Vec::new();
    record_passed_inventories(
        temp.path(),
        &temp.path().join("logs"),
        &[fixture_step(), breadth_step()],
        &[(0, StepOutcome::Passed), (1, StepOutcome::Passed)],
        false,
        &mut reported,
    )
    .expect("two passing steps record");
    let reported = String::from_utf8(reported).unwrap();

    let directory = temp
        .path()
        .join("crates/acacia-dev/src/verify_steps/inventories");
    assert_eq!(std::fs::read_dir(directory).unwrap().count(), 2);
    assert_eq!(reported.matches("\nrecorded ").count(), 2, "{reported}");
    assert!(
        shard_text(&temp, "breadth.e9.fixture").contains("proves_breadth"),
        "{reported}"
    );
}

/// The property the two-pass write exists for. The breadth step sorts before
/// the fixture step, so a recorder that wrote each shard as it built it would have landed this
/// addition before ever reaching the removal that refuses the run.
#[test]
fn a_refused_removal_holds_back_an_addition_in_another_shard() {
    let temp = recorded_workspace(&fixture_review("fixture:lib", &["proves_behavior"]));
    std::fs::write(
        inventories::shard_path(temp.path(), "breadth.e9.fixture"),
        EMPTY_SHARD,
    )
    .unwrap();
    std::fs::write(
        step_inventory_path(&temp.path().join("logs"), 1, "breadth.e9.fixture"),
        fixture_review("breadth-fixture:lib", &["proves_breadth"]),
    )
    .unwrap();

    let mut reported = Vec::new();
    let error = record_passed_inventories(
        temp.path(),
        &temp.path().join("logs"),
        &[fixture_step(), breadth_step()],
        &[(0, StepOutcome::Passed), (1, StepOutcome::Passed)],
        false,
        &mut reported,
    )
    .expect_err("one removal refuses the whole run");
    assert!(error.contains("--record-removals"), "{error}");
    assert_eq!(recorded_shard(&temp), RECORDED_SHARD);
    assert_eq!(
        shard_text(&temp, "breadth.e9.fixture"),
        EMPTY_SHARD,
        "one refusal is one decision, so an unrelated addition waits too"
    );
}
