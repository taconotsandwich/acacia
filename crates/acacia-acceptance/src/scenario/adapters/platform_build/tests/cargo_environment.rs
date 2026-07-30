use super::*;

#[test]
fn child_configuration_uses_a_scenario_owned_cargo_home() {
    let fixture = TestRoot::new("cargo-home");
    let root = fixture.path();
    let (decision, _) = decision(PlatformTarget::WebWasm32, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    let mut command = Command::new("worker");
    adapter.configure_child(&mut command).unwrap();
    let environment = command_environment(&command);
    let cargo_home = PathBuf::from(
        environment
            .get(OsStr::new("CARGO_HOME"))
            .and_then(Option::as_ref)
            .unwrap(),
    );
    assert_eq!(
        cargo_home,
        fixture.root.join(".acacia-acceptance-platform-cargo-home")
    );
    assert!(!cargo_home.starts_with(root));
}

#[test]
fn child_configuration_rejects_config_in_scenario_cargo_home() {
    let fixture = TestRoot::new("cargo-home-config");
    let root = fixture.path();
    let cargo_home = fixture.root.join(".acacia-acceptance-platform-cargo-home");
    fs::create_dir(&cargo_home).unwrap();
    fs::write(cargo_home.join("config.toml"), b"[build]\nrustflags=[]\n").unwrap();
    let (decision, _) = decision(PlatformTarget::WebWasm32, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();

    let error = adapter
        .configure_child(&mut Command::new("worker"))
        .unwrap_err();
    assert!(error.contains("scenario-owned Cargo home contains ambient Cargo configuration"));
}

#[test]
fn child_configuration_rejects_config_in_actual_worker_cwd_ancestry() {
    let fixture = TestRoot::new("cwd-config");
    let root = fixture.path();
    fs::create_dir(root.join(".cargo")).unwrap();
    fs::write(root.join(".cargo/config.toml"), b"[build]\nrustflags=[]\n").unwrap();
    let (decision, _) = decision(PlatformTarget::WebWasm32, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();

    let error = adapter
        .configure_child(&mut Command::new("worker"))
        .unwrap_err();
    assert!(error.contains("fixture ancestor contains ambient Cargo configuration"));
    assert!(error.contains(".cargo/config.toml"));
}

#[cfg(unix)]
#[test]
fn child_configuration_rejects_a_dangling_cargo_config_symlink() {
    use std::os::unix::fs::symlink;

    let fixture = TestRoot::new("dangling-cargo-config");
    let root = fixture.path();
    fs::create_dir(root.join(".cargo")).unwrap();
    symlink(
        root.join("missing-config-target"),
        root.join(".cargo/config.toml"),
    )
    .unwrap();
    let (decision, _) = decision(PlatformTarget::WebWasm32, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();

    let error = adapter
        .configure_child(&mut Command::new("worker"))
        .unwrap_err();
    assert!(error.contains("fixture ancestor contains ambient Cargo configuration"));
}
