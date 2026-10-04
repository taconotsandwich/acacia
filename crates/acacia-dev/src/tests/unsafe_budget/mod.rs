use std::process::{Command, Stdio};

use super::*;

const ECS: &str = "acacia-ecs";
const ECS_ROOT: &str = "crates/acacia-ecs/src/lib.rs";
const SCRIPT_RS: &str = "acacia-script-rs";

/// A scratch tree holding one crate whose single non-test source spells the
/// keyword on `lines` lines, plus a test source that spells it once more and
/// must stay outside the budget.
fn synthetic_crate(package: &str, lines: usize) -> tempfile::TempDir {
    let tree = tempfile::tempdir().expect("create a scratch tree");
    let source = tree.path().join("crates").join(package).join("src");
    std::fs::create_dir_all(&source).expect("create the scratch crate sources");
    let body = (0..lines)
        .map(|index| format!("unsafe fn raw_{index}() {{}}"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(source.join("lib.rs"), body).expect("write the scratch crate root");
    std::fs::write(source.join("tests.rs"), "unsafe fn raw_in_tests() {}\n")
        .expect("write the scratch crate test source");
    let status = Command::new("git")
        .current_dir(tree.path())
        .arg("init")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("run git init in the scratch tree");
    assert!(
        status.success(),
        "git init must succeed in the scratch tree"
    );
    tree
}

#[test]
fn unsafe_lines_counts_keyword_uses_and_ignores_look_alikes() {
    let source = "\
#![forbid(unsafe_code)]
let unsafely = 1;
unsafe fn raw() {}
fn pair() { unsafe { one() }; unsafe { two() } }
// a comment that spells unsafe counts as well
";
    assert_eq!(unsafe_lines(source), 3);
    assert_eq!(unsafe_lines(""), 0);
}

#[test]
fn test_sources_are_test_directories_and_test_named_files() {
    for path in [
        "crates/acacia-ecs/src/tests/world/mod.rs",
        "crates/acacia-ecs/src/column/byte/tests.rs",
        "crates/acacia-dev/src/verify_steps/managed_tests.rs",
    ] {
        assert!(is_test_source(Path::new(path)), "{path}");
    }
    for path in [
        ECS_ROOT,
        "crates/acacia-ecs/src/query/state.rs",
        "crates/acacia-ecs/src/contests.rs",
    ] {
        assert!(!is_test_source(Path::new(path)), "{path}");
    }
}

#[test]
fn acacia_ecs_crate_root_forbids_unsafe_code() {
    let root = crate::workspace_root().expect("find workspace root");
    let path = root.join(ECS_ROOT);
    let contents = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    assert_eq!(
        contents.lines().next(),
        Some("#![forbid(unsafe_code)]"),
        "{ECS_ROOT} must open with #![forbid(unsafe_code)]"
    );
}

#[test]
fn acacia_ecs_uses_no_unsafe_keyword() {
    let root = crate::workspace_root().expect("find workspace root");
    let sources = crate_rust_sources(&root, ECS).expect("list acacia-ecs Rust sources");
    assert!(
        sources.contains(&PathBuf::from(ECS_ROOT)),
        "the acacia-ecs source enumeration must reach {ECS_ROOT}"
    );
    let counts = unsafe_line_counts(&root, &sources).expect("count unsafe lines in acacia-ecs");
    assert!(
        counts.is_empty(),
        "acacia-ecs forbids unsafe code, so none of its {} Rust sources may spell the keyword:\n{}",
        sources.len(),
        counts
            .iter()
            .map(|(path, lines)| format!("{}: {lines} line(s)", path.display()))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn acacia_ecs_non_test_sources_drop_its_tests_and_benches() {
    let root = crate::workspace_root().expect("find workspace root");
    let sources = crate_rust_sources(&root, ECS).expect("list acacia-ecs Rust sources");
    let non_test = crate_non_test_sources(&root, ECS).expect("list acacia-ecs non-test sources");

    for path in [ECS_ROOT, "crates/acacia-ecs/src/world.rs"] {
        assert!(non_test.contains(&PathBuf::from(path)), "{path}");
    }
    for path in [
        "crates/acacia-ecs/src/column/byte/tests.rs",
        "crates/acacia-ecs/src/tests/world/mod.rs",
        "crates/acacia-ecs/tests/integration/transform_2d.rs",
        "crates/acacia-ecs/benches/ecs_bench.rs",
    ] {
        assert!(
            sources.contains(&PathBuf::from(path)),
            "{path} must stay tracked"
        );
        assert!(!non_test.contains(&PathBuf::from(path)), "{path}");
    }
}

#[test]
fn budget_table_is_package_sorted_and_pins_both_ratcheted_crates() {
    for pair in BUDGETS.windows(2) {
        assert!(
            pair[0].0 < pair[1].0,
            "{} must sort before {}",
            pair[0].0,
            pair[1].0
        );
    }
    assert_eq!(
        BUDGETS
            .iter()
            .map(|(package, _)| *package)
            .collect::<Vec<_>>(),
        vec![ECS, SCRIPT_RS]
    );
    assert_eq!(
        BUDGETS[0].1, 0,
        "{ECS} is already at zero and only the forbid attribute is left to add"
    );
}

#[test]
fn every_budget_matches_the_count_measured_on_this_tree() {
    let root = crate::workspace_root().expect("find workspace root");
    let report = measure_budgets(&root).expect("measure the budgeted crates");
    assert_eq!(report.len(), BUDGETS.len());
    for (package, budget, measured) in &report {
        assert_eq!(
            measured, budget,
            "{package} measures {measured} unsafe line(s) against a budget of {budget}; a removal \
             lowers the budget in the same commit, and an addition is refused outright"
        );
    }
    let messages = violations(&report);
    assert!(messages.is_empty(), "{messages:?}");
}

#[test]
fn a_tree_one_line_above_or_below_its_budget_is_rejected() {
    const BUDGET: usize = 3;
    for (spelled, expected) in [
        (BUDGET - 1, Verdict::Unratcheted),
        (BUDGET, Verdict::Ok),
        (BUDGET + 1, Verdict::Added),
    ] {
        let tree = synthetic_crate(SCRIPT_RS, spelled);
        let measured = measure(tree.path(), SCRIPT_RS).expect("measure the scratch crate");
        assert_eq!(
            measured, spelled,
            "the scratch crate must measure the lines it spells, its test source excluded"
        );
        assert_eq!(verdict_for(BUDGET, measured), expected);
        let messages = violations(&[(SCRIPT_RS, BUDGET, measured)]);
        assert_eq!(messages.len(), usize::from(expected != Verdict::Ok));
    }
}

#[test]
fn each_rejection_names_the_direction_to_move() {
    let added =
        verdict_message(SCRIPT_RS, 3, 4, Verdict::Added).expect("an addition must be a violation");
    assert!(added.contains(SCRIPT_RS), "{added}");
    assert!(added.contains("ratchets down"), "{added}");
    let unratcheted = verdict_message(SCRIPT_RS, 3, 2, Verdict::Unratcheted)
        .expect("a removal that leaves the budget behind must be a violation");
    assert!(
        unratcheted.contains("lower the BUDGETS entry to 2"),
        "{unratcheted}"
    );
    assert_eq!(verdict_message(SCRIPT_RS, 3, 3, Verdict::Ok), None);
}

#[test]
fn the_subcommand_reports_every_budgeted_crate() {
    let root = crate::workspace_root().expect("find workspace root");
    let report = measure_budgets(&root).expect("measure the budgeted crates");
    let lines = report_lines(&report);
    assert_eq!(lines.len(), BUDGETS.len());
    for ((package, budget, measured), line) in report.iter().zip(&lines) {
        assert_eq!(
            line,
            &format!("unsafe budget: {package} {budget}/{measured} (budget/measured)")
        );
    }
    assert_eq!(
        unsafe_budget(vec!["extra".to_string()]).unwrap_err(),
        "usage: just unsafe-budget"
    );
    unsafe_budget(Vec::new()).expect("this tree must sit exactly on every budget");
}
