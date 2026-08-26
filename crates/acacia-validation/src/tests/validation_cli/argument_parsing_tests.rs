use super::*;

#[test]
fn help_and_version_are_reported_on_stdout_and_succeed() {
    for arguments in [
        vec!["--help"],
        vec!["--version"],
        vec!["check-structure", "--help"],
        vec!["run", "--help"],
        vec!["merge", "--help"],
        vec!["spec-diff", "--help"],
    ] {
        let result = invoke(owned(&arguments));
        assert_eq!(result.code, 0, "{arguments:?}");
        assert!(result.stderr.is_none(), "{arguments:?}");
        let reported = result
            .stdout
            .as_str()
            .unwrap_or_else(|| panic!("{arguments:?} did not report text: {:?}", result.stdout));
        assert!(!reported.trim().is_empty(), "{arguments:?}");
    }
}

#[test]
fn every_subcommand_rejects_a_repeated_option() {
    for arguments in [
        vec![
            "check-structure",
            "--inventory",
            "first.json",
            "--inventory",
            "second.json",
            "catalog.json",
        ],
        vec![
            "check-structure",
            "--inventory",
            "inventory.json",
            "--report-only",
            "--report-only",
            "catalog.json",
        ],
        vec![
            "run",
            "--scope",
            "host",
            "--scope",
            "host",
            "--inventory",
            "inventory.json",
            "catalog.json",
            "bundle.json",
        ],
        vec![
            "merge",
            "bundle.json",
            "--mode",
            "development",
            "--mode",
            "release",
        ],
        vec![
            "spec-diff",
            "--repository",
            ".",
            "--from",
            "HEAD",
            "--to",
            "first",
            "--to",
            "second",
        ],
    ] {
        assert_rejected_before_execution(&arguments);
    }
}

#[test]
fn an_option_never_swallows_a_following_flag_as_its_value() {
    for arguments in [
        vec![
            "check-structure",
            "--inventory",
            "--report-only",
            "catalog.json",
        ],
        vec![
            "run",
            "--scope",
            "--report-only",
            "--inventory",
            "inventory.json",
            "catalog.json",
            "bundle.json",
        ],
        vec![
            "spec-diff",
            "--repository",
            "--from",
            "HEAD",
            "--to",
            "target",
        ],
    ] {
        assert_rejected_before_execution(&arguments);
    }
}

#[test]
fn empty_path_and_revision_values_are_rejected() {
    for arguments in [
        vec!["check-structure", "--inventory", "", "catalog.json"],
        vec!["check-structure", "--inventory", "inventory.json", ""],
        vec![
            "run",
            "--scope",
            "",
            "--inventory",
            "inventory.json",
            "catalog.json",
            "bundle.json",
        ],
        vec!["merge", ""],
        vec![
            "spec-diff",
            "--repository",
            "",
            "--from",
            "HEAD",
            "--to",
            "target",
        ],
        vec![
            "spec-diff",
            "--repository",
            ".",
            "--from",
            "",
            "--to",
            "target",
        ],
        vec![
            "spec-diff",
            "--repository",
            ".",
            "--from",
            "HEAD",
            "--to",
            "",
        ],
        vec![
            "spec-diff",
            "--repository",
            ".",
            "--from",
            "HEAD",
            "--worktree",
            "",
        ],
    ] {
        assert_rejected_before_execution(&arguments);
    }
}

#[test]
fn each_subcommand_pins_its_positional_arity() {
    for arguments in [
        vec!["check-structure", "--inventory", "inventory.json"],
        vec![
            "check-structure",
            "--inventory",
            "inventory.json",
            "catalog.json",
            "extra.json",
        ],
        vec![
            "run",
            "--scope",
            "host",
            "--inventory",
            "inventory.json",
            "catalog.json",
        ],
        vec![
            "run",
            "--scope",
            "host",
            "--inventory",
            "inventory.json",
            "catalog.json",
            "bundle.json",
            "extra.json",
        ],
        vec!["merge"],
        vec!["merge", "--mode", "release"],
    ] {
        assert_rejected_before_execution(&arguments);
    }
}

#[test]
fn spec_diff_admits_exactly_one_comparison_target() {
    for arguments in [
        vec!["spec-diff", "--repository", ".", "--from", "HEAD"],
        vec![
            "spec-diff",
            "--repository",
            ".",
            "--from",
            "HEAD",
            "--to",
            "target",
            "--worktree",
            ".",
        ],
    ] {
        assert_rejected_before_execution(&arguments);
    }
}

#[test]
fn merge_accepts_only_the_documented_modes() {
    assert_rejected_before_execution(&["merge", "bundle.json", "--mode", "staging"]);
}

/// Asserts the arguments were refused while parsing, before any command ran.
///
/// A parse refusal renders as clap text; a command failure renders as the JSON
/// error report, so the shape of stderr distinguishes the two.
fn assert_rejected_before_execution(arguments: &[&str]) {
    let result = invoke(owned(arguments));
    assert_eq!(result.code, 2, "{arguments:?}");
    assert!(result.stdout.is_null(), "{arguments:?}");
    let reported = result
        .stderr
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "{arguments:?} reached execution instead: {:?}",
                result.stderr
            )
        });
    assert!(
        reported.starts_with("error:"),
        "{arguments:?} reported {reported}"
    );
}

fn owned(arguments: &[&str]) -> Vec<String> {
    arguments.iter().map(|part| (*part).to_owned()).collect()
}
