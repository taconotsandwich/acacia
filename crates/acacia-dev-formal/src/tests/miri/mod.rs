use std::ffi::OsStr;

use super::*;

#[test]
fn a_completed_run_passes() {
    let run = read("test result: ok. 13 passed; 0 failed\n", true);
    assert_eq!(run.tests, 13);
    report(Ok(run)).unwrap();
}

#[test]
fn undefined_behavior_fails_even_if_the_process_reports_success() {
    let run = read(
        "error: Undefined Behavior: invalid access\ntest result: ok. 1 passed; 0 failed\n",
        true,
    );
    assert!(report(Ok(run)).unwrap_err().contains("undefined-behavior"));
}

#[test]
fn unsupported_coverage_is_incomplete_instead_of_passing() {
    let run = read("unsupported operation: extern static\n", false);
    assert!(report(Ok(run)).unwrap_err().contains("incomplete"));
}

#[test]
fn failed_tests_and_empty_selections_cannot_pass() {
    for run in [
        read("assertion failed\n", false),
        read("test result: ok. 0 passed; 0 failed\n", true),
    ] {
        assert!(report(Ok(run)).is_err());
    }
}

#[test]
fn a_missing_toolchain_reports_how_to_complete_validation() {
    let error = report(Err("toolchain unavailable".to_owned())).unwrap_err();
    assert!(error.contains("not run"));
    assert!(error.contains(INSTALL_HINT));
}

#[test]
fn rustup_may_not_install_the_pinned_nightly() {
    let command = command("cargo", Path::new("/workspace"), &probe_args());
    let envs = command.get_envs().collect::<Vec<_>>();
    assert!(envs.contains(&(OsStr::new("RUSTUP_AUTO_INSTALL"), Some(OsStr::new("0")))));
    assert!(envs.contains(&(OsStr::new("RUSTUP_TOOLCHAIN"), None)));
}

#[test]
fn miri_runs_without_a_compiler_wrapper() {
    let command = command("cargo", Path::new("/workspace"), &probe_args());
    let envs = command.get_envs().collect::<Vec<_>>();
    assert!(envs.contains(&(OsStr::new("RUSTC_WRAPPER"), None)));
}

#[test]
fn miri_builds_without_the_dev_opt_level() {
    let command = command("cargo", Path::new("/workspace"), &test_args(&PACKAGES[0]));
    let envs = command.get_envs().collect::<Vec<_>>();
    assert!(envs.contains(&(
        OsStr::new("CARGO_PROFILE_DEV_OPT_LEVEL"),
        Some(OsStr::new("0"))
    )));
}

#[test]
fn cargo_miri_runs_the_tests_despite_a_host_runner() {
    let (variable, value) = runner("/rust/sysroot\naarch64-apple-darwin\n").unwrap();
    assert_eq!(variable, "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER");
    assert_eq!(
        value,
        format!(
            "/rust/sysroot/bin/cargo-miri{} runner",
            std::env::consts::EXE_SUFFIX
        )
    );
}

#[test]
fn a_host_without_a_sysroot_and_tuple_is_unavailable() {
    assert!(runner("/rust/sysroot\n").is_err());
}
