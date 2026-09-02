use super::*;
use crate::verify::{
    all_steps, headless_validation_steps, soundness_steps, HostPlatform, Step, StepKind,
};

const STEP: &str = "soundness.miri-script-rs";

fn step() -> Step {
    all_steps()
        .into_iter()
        .find(|step| step.id.as_str() == STEP)
        .expect("the miri pass must be registered in the all-available catalog")
}

#[test]
fn the_pass_is_an_advisory_catalog_member_and_never_a_headless_gate() {
    assert_eq!(
        soundness_steps()
            .iter()
            .map(|step| step.id.as_str())
            .collect::<Vec<_>>(),
        vec![STEP],
        "the advisory soundness group holds the miri pass and nothing else"
    );
    assert!(
        !headless_validation_steps()
            .iter()
            .any(|step| step.id.as_str() == STEP),
        "an advisory pass in the headless gate would let a miri finding turn the gate red"
    );
    let step = step();
    assert_eq!(
        step.kind,
        StepKind::HostRequired(HostPlatform::LinuxX86_64),
        "the pass is pinned to the host that provisions the nightly miri toolchain"
    );
    assert!(
        step.no_cache,
        "a report of what miri finds today cannot be served from an earlier pass"
    );
    assert!(
        step.timeout >= std::time::Duration::from_secs(3_600),
        "interpretation runs orders of magnitude slower than the native suite"
    );
}

#[test]
fn the_pass_runs_the_advisory_subcommand() {
    let step = step();
    assert_eq!(step.program, "cargo");
    assert_eq!(step.args, vec!["run", "-p", "acacia-dev", "--", "miri"]);
}

#[test]
fn the_pinned_suites_are_sorted_named_and_free_of_the_thread_rendezvous() {
    assert!(
        !SUITES.is_empty(),
        "an empty filter list interprets nothing"
    );
    let mut sorted = SUITES.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(
        SUITES, sorted,
        "the pinned suites are sorted and unique so a reader can diff them"
    );
    for suite in SUITES {
        assert!(
            suite.ends_with("::"),
            "{suite} must name a module prefix, not a single test"
        );
        assert!(
            !suite.contains("parallel"),
            "{suite}: the parallel suites rendezvous real worker threads, out of scope here"
        );
    }
}

#[test]
fn the_miri_command_names_the_nightly_toolchain_and_every_pinned_suite() {
    let args = test_args();
    assert_eq!(
        args[..7],
        [TOOLCHAIN, "miri", "test", "-p", PACKAGE, "--lib", "--"]
    );
    assert_eq!(args[7..], SUITES[..]);
    assert_eq!(
        probe_args(),
        vec![TOOLCHAIN.to_string(), "miri".into(), "--version".into()]
    );
    assert!(
        MIRIFLAGS.contains("-Zmiri-ignore-leaks"),
        "leak reports are not undefined behaviour and would bury the aliasing diagnostics"
    );
}

#[test]
fn a_run_is_read_for_its_findings_and_for_the_pinned_baseline() {
    let clean = "test result: ok. 13 passed; 0 failed\n";
    assert_eq!(
        read(clean),
        Report {
            output: clean.to_string(),
            findings: 0,
            baseline_seen: false,
        }
    );
    let elsewhere = format!(
        "{FINDING}: trying to retag from <1>, but that tag {BASELINE_DIAGNOSTIC}\n   \
         --> crates/acacia-script-rs/src/attach.rs:174:26\n"
    );
    let found = read(&elsewhere);
    assert_eq!(found.findings, 1);
    assert!(
        !found.baseline_seen,
        "a finding in another source is not the pinned baseline"
    );
    let baseline = format!(
        "{elsewhere}{FINDING}: that tag {BASELINE_DIAGNOSTIC}\n   --> {BASELINE_SOURCE}:95:22\n"
    );
    let found = read(&baseline);
    assert_eq!(found.findings, 2);
    assert!(found.baseline_seen);
}

#[test]
fn a_finding_a_clean_run_and_a_missing_toolchain_all_report_and_succeed() {
    let clean = Report {
        output: "test result: ok. 13 passed; 0 failed\n".to_string(),
        findings: 0,
        baseline_seen: false,
    };
    assert_eq!(
        report_lines(Ok(clean.clone())),
        vec![
            "test result: ok. 13 passed; 0 failed".to_string(),
            summary_line(&clean),
        ]
    );
    let summary = summary_line(&clean);
    assert!(
        summary.contains("0 undefined-behaviour finding(s)"),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("`{BASELINE_DIAGNOSTIC}` not seen")),
        "{summary}"
    );
    let found = Report {
        output: String::new(),
        findings: 3,
        baseline_seen: true,
    };
    let summary = summary_line(&found);
    assert!(
        summary.contains("3 undefined-behaviour finding(s)"),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("{BASELINE_SOURCE} `{BASELINE_DIAGNOSTIC}` seen")),
        "{summary}"
    );
    let unavailable = report_lines(Err("no nightly toolchain".to_string()));
    assert_eq!(unavailable.len(), 1);
    assert!(
        unavailable[0].contains("no nightly toolchain") && unavailable[0].contains(INSTALL_HINT),
        "{}",
        unavailable[0]
    );

    // The pass reports; it never gates. Every outcome above leaves the process
    // exiting successfully, including the one that saw undefined behaviour.
    report(Ok(clean)).expect("a clean run reports and succeeds");
    report(Ok(found)).expect("a run with findings reports and succeeds");
    report(Err("miri is unavailable: no such file".to_string()))
        .expect("a host without miri reports and succeeds");
    assert_eq!(
        miri(vec!["extra".to_string()]).unwrap_err(),
        "usage: just miri"
    );
}
