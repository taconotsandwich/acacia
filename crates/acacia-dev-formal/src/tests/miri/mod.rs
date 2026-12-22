use std::ffi::OsStr;

use super::*;

#[test]
fn a_completed_run_passes() {
    let run = read("acacia-ffi-abi", "test result: ok. 13 passed; 0 failed\n", true);
    assert_eq!(run.tests, 13);
    report(Ok(vec![run])).unwrap();
}

#[test]
fn undefined_behavior_fails_even_if_the_process_reports_success() {
    let run = read(
        "acacia-ffi-abi",
        "error: Undefined Behavior: invalid access\ntest result: ok. 1 passed; 0 failed\n",
        true,
    );
    assert!(report(Ok(vec![run])).unwrap_err().contains("undefined-behavior"));
}

#[test]
fn unsupported_coverage_is_incomplete_instead_of_passing() {
    let run = read("acacia-ffi-abi", "unsupported operation: extern static\n", false);
    assert!(report(Ok(vec![run])).unwrap_err().contains("incomplete"));
}

#[test]
fn failed_tests_and_empty_selections_cannot_pass() {
    for run in [
        read("acacia-ffi-abi", "assertion failed\n", false),
        read("acacia-ffi-abi", "test result: ok. 0 passed; 0 failed\n", true),
    ] {
        assert!(report(Ok(vec![run])).is_err());
    }
}

#[test]
fn one_failing_package_fails_the_run() {
    let passed = read("acacia-ffi-abi", "test result: ok. 9 passed; 0 failed\n", true);
    let empty = read("acacia-script-host", "test result: ok. 0 passed; 0 failed\n", true);
    let error = report(Ok(vec![passed.clone(), empty])).unwrap_err();
    assert!(error.contains("acacia-script-host"));
    let finding = read(
        "acacia-script-host",
        "error: Undefined Behavior: invalid access\n",
        true,
    );
    let error = report(Ok(vec![passed, finding])).unwrap_err();
    assert!(error.contains("undefined-behavior"));
}

#[test]
fn every_package_runs_its_own_library_selection() {
    let names = PACKAGES.iter().map(|package| package.name).collect::<Vec<_>>();
    assert!(names.is_sorted(), "{names:?} stays sorted");
    let args = |name: &str| {
        let package = PACKAGES.iter().find(|package| package.name == name);
        test_args(package.unwrap_or_else(|| panic!("{name} is listed")))
    };
    assert_eq!(
        args("acacia-ffi-abi")[1..],
        ["miri", "test", "-p", "acacia-ffi-abi", "--lib", "--"]
    );
    let script_host = args("acacia-script-host");
    assert_eq!(script_host[1..5], ["miri", "test", "-p", "acacia-script-host"]);
    assert!(
        script_host.ends_with(
            &SCRIPT_HOST_SUITES
                .iter()
                .map(|suite| suite.to_string())
                .collect::<Vec<_>>()
        )
    );
    assert!(SCRIPT_HOST_SUITES.iter().all(|suite| !suite.starts_with("parallel::")));
}

#[test]
fn tests_that_read_a_linker_slice_are_skipped_before_the_suite_filters() {
    let package = PACKAGES.iter().find(|package| package.name == "acacia-script-host");
    let args = test_args(package.unwrap());
    let separator = args.iter().position(|arg| arg == "--").unwrap();
    assert_eq!(
        args[separator + 1..separator + 3],
        ["--skip", "registry::tests::linked_registration::"]
    );
    assert_eq!(args[separator + 3], SCRIPT_HOST_SUITES[0]);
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
    assert!(envs.contains(&(OsStr::new("RUSTC_WRAPPER"), Some(OsStr::new("")))));
}

#[test]
fn miri_builds_without_the_dev_opt_level() {
    let command = command("cargo", Path::new("/workspace"), &test_args(&PACKAGES[0]));
    let envs = command.get_envs().collect::<Vec<_>>();
    assert!(envs.contains(&(OsStr::new("CARGO_PROFILE_DEV_OPT_LEVEL"), Some(OsStr::new("0")))));
}

#[test]
fn cargo_miri_runs_the_tests_despite_a_host_runner() {
    let (variable, value) = runner("/rust/sysroot\naarch64-apple-darwin\n").unwrap();
    assert_eq!(variable, "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER");
    let executable = Path::new(value.strip_suffix(" runner").unwrap());
    let name = format!("cargo-miri{}", std::env::consts::EXE_SUFFIX);
    assert_eq!(executable.file_name(), Some(OsStr::new(&name)));
    let bin = executable.parent().unwrap();
    assert_eq!(bin.file_name(), Some(OsStr::new("bin")));
    assert_eq!(bin.parent(), Some(Path::new("/rust/sysroot")));
}

#[test]
fn a_host_without_a_sysroot_and_tuple_is_unavailable() {
    assert!(runner("/rust/sysroot\n").is_err());
}

#[test]
fn first_line_skips_blank_leading_lines_and_handles_empty_output() {
    assert_eq!(first_line("\n  \t \nactual error\nmore\n"), "actual error");
    assert_eq!(first_line("\n  \n\t\n"), "no output");
}
