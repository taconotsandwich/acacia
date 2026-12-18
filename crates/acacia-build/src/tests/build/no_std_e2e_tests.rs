#[test]
#[ignore = "builds and runs a configured desktop no_std project; set ACACIA_NOSTD_PROJECT_DIR"]
fn no_std_desktop_shell_builds_and_runs_once() {
    let Some(host) = TargetPlatform::detect_native_host() else {
        eprintln!("skipping no_std desktop E2E: no native desktop host on this machine");
        return;
    };
    let project_dir = std::env::var("ACACIA_NOSTD_PROJECT_DIR")
        .expect("set ACACIA_NOSTD_PROJECT_DIR to a configured desktop no_std project");
    let project_dir =
        std::fs::canonicalize(&project_dir).unwrap_or_else(|_| PathBuf::from(&project_dir));

    cmd_build(
        &project_dir,
        BuildProfile::Release,
        host,
        RuntimeRole::Client,
    )
    .expect("desktop no_std build should succeed");
    let ctx = BuildContext::new(&project_dir, BuildProfile::Release, host, RuntimeRole::Client, None)
        .expect("resolve the no_std build output");
    let executable = ctx
        .paths.linked_executable()
        .expect("desktop builds have an executable path");
    let status = std::process::Command::new(&executable)
        .args(["--ticks", "60"])
        .status()
        .expect("run the desktop no_std executable");

    assert!(status.success(), "{} exited with {status}", executable.display());
}
