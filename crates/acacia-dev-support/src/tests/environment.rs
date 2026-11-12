use super::*;

#[test]
fn only_the_package_environment_of_cargo_run_is_dropped() {
    for name in [
        "CARGO_PKG_NAME",
        "CARGO_PKG_VERSION",
        "CARGO_PKG_RUST_VERSION",
        "CARGO_MANIFEST_DIR",
        "CARGO_MANIFEST_PATH",
        "CARGO_MANIFEST_LINKS",
        "CARGO",
        "OUT_DIR",
    ] {
        assert!(is_cargo_package_variable(name), "{name} must be dropped");
    }
    for name in [
        "CARGO_HOME",
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_JOBS",
        "CARGO_PKG",
        "CARGO_MANIFEST",
        "RUSTUP_TOOLCHAIN",
        "DYLD_FALLBACK_LIBRARY_PATH",
    ] {
        assert!(!is_cargo_package_variable(name), "{name} must stay");
    }
}

#[test]
fn the_second_run_drops_only_the_cargo_run_names_and_keeps_the_arguments() {
    let names = cargo_run_variables(
        ["CARGO_PKG_NAME", "PATH", "OUT_DIR", "CARGO_TARGET_DIR"]
            .into_iter()
            .map(OsString::from),
    );
    assert_eq!(
        names,
        [OsString::from("CARGO_PKG_NAME"), OsString::from("OUT_DIR")]
    );

    let command = relaunch(
        Path::new("/bin/task"),
        ["--flag", "value"].into_iter().map(OsString::from),
        &names,
    );
    assert_eq!(command.get_program(), "/bin/task");
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["--flag", "value"]);
    let envs = command.get_envs().collect::<Vec<_>>();
    assert_eq!(
        envs,
        [
            (std::ffi::OsStr::new("CARGO_PKG_NAME"), None),
            (std::ffi::OsStr::new("OUT_DIR"), None)
        ]
    );
}

#[test]
fn nothing_runs_again_without_the_cargo_run_names() {
    let names = cargo_run_variables(["PATH", "HOME"].into_iter().map(OsString::from));
    assert!(names.is_empty());
}
