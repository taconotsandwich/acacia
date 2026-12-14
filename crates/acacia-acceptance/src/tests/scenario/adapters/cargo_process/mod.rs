use std::{ffi::OsString, fs};

use super::test_support::*;
use super::*;
use crate::{CapabilityPreflightOutcome, CapabilityProbeLease, ScenarioCapability, host_probe::runner_capability};
#[test]
fn actions_own_exact_cargo_arguments() {
    let fixture = TestRoot::new();
    let decision = capability_free_decision();
    let mut resources = ScenarioAdapterResources::default();
    let adapter = install(&fixture, &decision, &mut resources);
    let cases = [
        (
            CargoProcessAction::ResolveReviewedLock,
            &["metadata", "--format-version=1", "--offline"][..],
        ),
        (
            CargoProcessAction::Metadata,
            &["metadata", "--format-version=1", "--offline", "--frozen"][..],
        ),
        (
            CargoProcessAction::Build,
            &["build", "--quiet", "--offline", "--frozen"][..],
        ),
        (
            CargoProcessAction::RunReviewedProbe,
            &["run", "--quiet", "--offline", "--frozen"][..],
        ),
    ];
    for (action, expected_prefix) in cases {
        let command = adapter.prepare(action).unwrap();
        let mut expected = expected_prefix.iter().map(OsString::from).collect::<Vec<_>>();
        expected.push(OsString::from("--manifest-path"));
        expected.push(fixture.workspace_root.join("Cargo.toml").into_os_string());
        assert_eq!(command_args(&command), expected);
    }
    assert!(resources.close_all().failures.is_empty());
}

#[test]
fn command_uses_explicit_retained_caches_and_scenario_owned_environment() {
    let fixture = TestRoot::new();
    let decision = capability_free_decision();
    let mut resources = ScenarioAdapterResources::default();
    let adapter = install(&fixture, &decision, &mut resources);

    let command = adapter.prepare(CargoProcessAction::Build).unwrap();
    let expected_cargo_home = fixture.scenario_root.join(SCENARIO_CARGO_HOME_NAME);
    let expected_target_parent = fixture.cargo_target_root.join(retained_cache::TARGET_DIRECTORY_NAME);

    assert_eq!(command.get_program(), fixture.cargo);
    assert_eq!(command.get_current_dir(), Some(fixture.workspace_root.as_path()));
    assert_eq!(command_env(&command, "CARGO"), Some(fixture.cargo.as_os_str()));
    assert_eq!(
        command_env(&command, "CARGO_HOME"),
        Some(expected_cargo_home.as_os_str())
    );
    assert_ne!(
        command_env(&command, "CARGO_HOME"),
        Some(fixture.cargo_home.as_os_str())
    );
    assert_eq!(
        fs::read_link(expected_cargo_home.join("registry")).unwrap(),
        fixture.cargo_home.join("registry")
    );
    assert_eq!(
        fs::read_link(expected_cargo_home.join("git")).unwrap(),
        fixture.cargo_home.join("git")
    );
    assert_eq!(
        command_env(&command, "CARGO_BUILD_JOBS"),
        std::env::var_os("CARGO_BUILD_JOBS").as_deref()
    );
    assert_eq!(command_env(&command, "CARGO_PROFILE_DEV_DEBUG"), Some(OsStr::new("0")));
    assert_eq!(command_env(&command, "RUSTC"), Some(fixture.rustc.as_os_str()));
    assert_eq!(
        command_env(&command, "PKG_CONFIG"),
        Some(fixture.pkg_config.as_os_str())
    );
    let path = command_env(&command, "PATH").unwrap();
    assert!(std::env::split_paths(path).any(|entry| entry == fixture.pkg_config.parent().unwrap()));
    assert_eq!(command_env(&command, "NASM"), Some(fixture.nasm.as_os_str()));
    assert!(!std::env::split_paths(path).any(|entry| entry == fixture.nasm.parent().unwrap()));
    assert_eq!(command_env(&command, "CMAKE"), Some(fixture.cmake.as_os_str()));
    assert!(!std::env::split_paths(path).any(|entry| entry == fixture.cmake.parent().unwrap()));
    let target_dir = PathBuf::from(command_env(&command, "CARGO_TARGET_DIR").unwrap());
    assert_eq!(target_dir.parent(), Some(expected_target_parent.as_path()));
    assert!(target_dir.is_dir());
    assert!(!target_dir.starts_with(&fixture.scenario_root));
    assert_eq!(adapter.installation().adapter(), ScenarioAdapter::CargoProcess);
    assert_eq!(adapter.installation().filesystem_root(), fixture.workspace_root);
    assert!(adapter.validate_executables().is_ok());

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(!target_dir.exists());
    assert!(resources.all_closed());
    assert!(adapter.validate_executables().unwrap_err().contains("closed"));
    assert!(
        adapter
            .prepare(CargoProcessAction::Metadata)
            .unwrap_err()
            .contains("closed")
    );
}

#[test]
fn command_falls_back_to_a_scenario_target_without_runner_cache() {
    let fixture = TestRoot::new();
    let decision = capability_free_decision();
    let mut resources = ScenarioAdapterResources::default();
    let adapter = CargoProcessAdapter::install_retained(
        ClockControl::None,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        &mut resources,
        fixture.cargo_home.clone(),
        None,
        None,
        fixture.cargo.clone(),
        fixture.rustc.clone(),
        fixture.pkg_config.clone(),
        None,
    )
    .unwrap();

    let command = adapter.prepare(CargoProcessAction::Metadata).unwrap();
    let expected_target = fixture.scenario_root.join(SCENARIO_TARGET_DIRECTORY_NAME);
    assert_eq!(
        command_env(&command, "CARGO_TARGET_DIR"),
        Some(expected_target.as_os_str())
    );
    assert_eq!(command_env(&command, "CARGO_PROFILE_DEV_DEBUG"), None);
    assert_eq!(command_env(&command, "NASM"), None);
    assert_eq!(command_env(&command, "CMAKE"), None);

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
}

#[test]
fn retained_inputs_and_fixture_configuration_are_revalidated() {
    let fixture = TestRoot::new();
    let decision = capability_free_decision();
    let mut resources = ScenarioAdapterResources::default();
    let adapter = install(&fixture, &decision, &mut resources);

    fs::write(&fixture.rustc, b"mutated retained rustc").unwrap();

    let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
    assert!(error.contains("retained Rust compiler"), "{error}");
    let failed_close = resources.close_all();
    assert_eq!(failed_close.failures.len(), 1);
    assert!(!resources.all_closed());

    fs::write(&fixture.rustc, b"retained rustc").unwrap();
    fs::write(&fixture.pkg_config, b"mutated retained pkg-config").unwrap();
    let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
    assert!(error.contains("retained pkg-config command"), "{error}");
    let failed_close = resources.close_all();
    assert_eq!(failed_close.failures.len(), 1);
    fs::write(&fixture.pkg_config, b"retained pkg-config").unwrap();

    fs::write(&fixture.nasm, b"mutated retained nasm").unwrap();
    let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
    assert!(error.contains("retained nasm command"), "{error}");
    let failed_close = resources.close_all();
    assert_eq!(failed_close.failures.len(), 1);
    fs::write(&fixture.nasm, b"retained nasm").unwrap();

    fs::write(&fixture.cmake, b"mutated retained cmake").unwrap();
    let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
    assert!(error.contains("retained cmake command"), "{error}");
    let failed_close = resources.close_all();
    assert_eq!(failed_close.failures.len(), 1);
    fs::write(&fixture.cmake, b"retained cmake").unwrap();

    let scenario_cargo_home = fixture.scenario_root.join(SCENARIO_CARGO_HOME_NAME);

    fs::write(scenario_cargo_home.join("config.toml"), b"[net]").unwrap();
    let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
    assert!(error.contains("ambient Cargo configuration"), "{error}");
    let failed_close = resources.close_all();
    assert_eq!(failed_close.failures.len(), 1);
    fs::remove_file(scenario_cargo_home.join("config.toml")).unwrap();

    for file_name in ["credentials", "credentials.toml"] {
        let credentials = scenario_cargo_home.join(file_name);
        fs::write(&credentials, b"[registry]\ntoken = \"secret\"\n").unwrap();
        let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
        assert!(error.contains("ambient Cargo credentials"), "{error}");
        let failed_close = resources.close_all();
        assert_eq!(failed_close.failures.len(), 1);
        fs::remove_file(credentials).unwrap();
    }

    let fixture_config = fixture.scenario_root.join(".cargo");
    fs::create_dir(&fixture_config).unwrap();
    fs::write(fixture_config.join("config.toml"), b"[source]").unwrap();
    let error = adapter.prepare(CargoProcessAction::Metadata).unwrap_err();
    assert!(error.contains("fixture ancestor"), "{error}");
    fs::remove_dir_all(&fixture_config).unwrap();

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
}

#[test]
fn installation_rejects_uncontrolled_inputs_and_unowned_workspace() {
    let fixture = TestRoot::new();
    let decision = capability_free_decision();
    let mut resources = ScenarioAdapterResources::default();
    let lease = CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
        Some(crate::ProcessContainmentGuarantee::CompleteDescendantTree)
    });
    let decision_with_lease = CapabilityExecutionDecision::for_test(
        decision.execution_id().clone(),
        vec![CapabilityPreflightOutcome::Available {
            requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
            probe: lease,
        }],
    );
    let unexpected_lease = validate_sealed_process_installation(
        RESOURCE_NAME,
        ClockControl::None,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision_with_lease,
    )
    .unwrap_err();
    assert!(unexpected_lease.contains("exactly zero capability leases"));

    let unexpected_tool = retained_toolchain::RetainedRustToolchain::capture_expected(
        fixture.cargo.clone(),
        fixture.rustc.clone(),
        "1",
        &"0".repeat(64),
        "1",
        &"0".repeat(64),
    )
    .unwrap_err();
    assert!(
        unexpected_tool.contains("does not match its build-time identity"),
        "{unexpected_tool}"
    );

    let scenario_cargo_home = fixture.scenario_root.join(SCENARIO_CARGO_HOME_NAME);
    fs::create_dir_all(&scenario_cargo_home).unwrap();
    fs::write(scenario_cargo_home.join("config"), b"[build]").unwrap();
    let configured_home = CargoProcessAdapter::install_retained(
        ClockControl::None,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        &mut resources,
        fixture.cargo_home.clone(),
        Some(fixture.cargo_target_root.clone()),
        Some("0".to_owned()),
        fixture.cargo.clone(),
        fixture.rustc.clone(),
        fixture.pkg_config.clone(),
        None,
    )
    .unwrap_err();
    assert!(
        configured_home.contains("ambient Cargo configuration"),
        "{configured_home}"
    );
    fs::remove_file(scenario_cargo_home.join("config")).unwrap();

    assert_credential_files_rejected(&fixture, &decision, &mut resources);

    let wall_clock = CargoProcessAdapter::install_retained(
        ClockControl::Wall,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        &mut resources,
        fixture.cargo_home.clone(),
        Some(fixture.cargo_target_root.clone()),
        Some("0".to_owned()),
        fixture.cargo.clone(),
        fixture.rustc.clone(),
        fixture.pkg_config.clone(),
        None,
    )
    .unwrap_err();
    assert!(wall_clock.contains("no clock consumer"), "{wall_clock}");

    let outside = fixture.root.join("outside");
    fs::create_dir(&outside).unwrap();
    let unowned = CargoProcessAdapter::install_retained(
        ClockControl::None,
        RandomnessControl::None,
        &outside,
        &fixture.scenario_root,
        &decision,
        &mut resources,
        fixture.cargo_home.clone(),
        Some(fixture.cargo_target_root.clone()),
        Some("0".to_owned()),
        fixture.cargo.clone(),
        fixture.rustc.clone(),
        fixture.pkg_config.clone(),
        None,
    )
    .unwrap_err();
    assert!(unowned.contains("does not own workspace root"), "{unowned}");
    assert!(resources.all_closed());
}

#[cfg(unix)]
#[test]
fn retained_cargo_inputs_reached_through_a_symlinked_ancestor_are_canonicalized() {
    let fixture = TestRoot::new();
    let alias = fixture.root.join("alias");
    std::os::unix::fs::symlink(&fixture.root, &alias).unwrap();
    let decision = capability_free_decision();
    let mut resources = ScenarioAdapterResources::default();

    let adapter = CargoProcessAdapter::install_retained(
        ClockControl::None,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        &mut resources,
        alias.join("cargo-home"),
        Some(alias.join("cargo-target")),
        Some("0".to_owned()),
        fixture.cargo.clone(),
        fixture.rustc.clone(),
        fixture.pkg_config.clone(),
        Some(&fixture.host_path),
    )
    .unwrap();

    let command = adapter.prepare(CargoProcessAction::Build).unwrap();
    let expected_cargo_home = fixture.scenario_root.join(SCENARIO_CARGO_HOME_NAME);
    assert_eq!(
        command_env(&command, "CARGO_HOME"),
        Some(expected_cargo_home.as_os_str())
    );
    assert_eq!(
        fs::read_link(expected_cargo_home.join("registry")).unwrap(),
        fixture.cargo_home.join("registry")
    );
    assert_eq!(
        fs::read_link(expected_cargo_home.join("git")).unwrap(),
        fixture.cargo_home.join("git")
    );
    let target_dir = PathBuf::from(command_env(&command, "CARGO_TARGET_DIR").unwrap());
    assert_eq!(
        target_dir.parent(),
        Some(
            fixture
                .cargo_target_root
                .join(retained_cache::TARGET_DIRECTORY_NAME)
                .as_path()
        )
    );
    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(!target_dir.exists());
}

#[cfg(unix)]
#[test]
fn retained_cargo_inputs_that_are_themselves_symlinks_are_stored_canonical() {
    let fixture = TestRoot::new();
    let linked_home = fixture.root.join("linked-cargo-home");
    let linked_target = fixture.root.join("linked-cargo-target");
    std::os::unix::fs::symlink(&fixture.cargo_home, &linked_home).unwrap();
    std::os::unix::fs::symlink(&fixture.cargo_target_root, &linked_target).unwrap();
    let decision = capability_free_decision();
    let mut resources = ScenarioAdapterResources::default();

    let adapter = CargoProcessAdapter::install_retained(
        ClockControl::None,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        &mut resources,
        linked_home,
        Some(linked_target),
        Some("0".to_owned()),
        fixture.cargo.clone(),
        fixture.rustc.clone(),
        fixture.pkg_config.clone(),
        Some(&fixture.host_path),
    )
    .unwrap();

    let command = adapter.prepare(CargoProcessAction::Build).unwrap();
    let expected_cargo_home = fixture.scenario_root.join(SCENARIO_CARGO_HOME_NAME);
    assert_eq!(
        command_env(&command, "CARGO_HOME"),
        Some(expected_cargo_home.as_os_str())
    );
    assert_eq!(
        fs::read_link(expected_cargo_home.join("registry")).unwrap(),
        fixture.cargo_home.join("registry")
    );
    assert_eq!(
        fs::read_link(expected_cargo_home.join("git")).unwrap(),
        fixture.cargo_home.join("git")
    );
    let target_dir = PathBuf::from(command_env(&command, "CARGO_TARGET_DIR").unwrap());
    assert_eq!(
        target_dir.parent(),
        Some(
            fixture
                .cargo_target_root
                .join(retained_cache::TARGET_DIRECTORY_NAME)
                .as_path()
        )
    );
    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(!target_dir.exists());
}

#[test]
fn retained_cargo_home_with_user_config_and_credentials_is_isolated_to_scenario_home() {
    let fixture = TestRoot::new();
    for file_name in ["config", "config.toml", "credentials", "credentials.toml"] {
        fs::write(fixture.cargo_home.join(file_name), b"[build]\njobs = 99\n").unwrap();
    }
    let decision = capability_free_decision();
    let mut resources = ScenarioAdapterResources::default();
    let adapter = install(&fixture, &decision, &mut resources);

    let command = adapter.prepare(CargoProcessAction::Build).unwrap();
    let scenario_cargo_home = fixture.scenario_root.join(SCENARIO_CARGO_HOME_NAME);
    assert_eq!(
        command_env(&command, "CARGO_HOME"),
        Some(scenario_cargo_home.as_os_str())
    );
    assert_eq!(
        command_env(&command, "HOME"),
        Some(
            fixture
                .scenario_root
                .join(".acacia-acceptance-platform-home")
                .as_os_str()
        )
    );
    for file_name in ["config", "config.toml", "credentials", "credentials.toml"] {
        assert!(!scenario_cargo_home.join(file_name).exists());
    }
    assert_eq!(
        fs::read(scenario_cargo_home.join("registry/cache/sentinel")).unwrap(),
        b"cached-crate"
    );
    assert_eq!(
        fs::read(scenario_cargo_home.join("git/db/sentinel")).unwrap(),
        b"cached-repo"
    );

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
}

#[cfg(unix)]
#[test]
fn directory_hierarchy_lookup_rejects_ambient_config_in_canonical_cwd_ancestors() {
    let fixture = TestRoot::new();
    let real_parent = fixture.root.join("real-user-parent");
    let real_project = real_parent.join("project");
    fs::create_dir_all(real_parent.join(".cargo")).unwrap();
    fs::create_dir_all(&real_project).unwrap();
    fs::write(real_parent.join(".cargo/config.toml"), b"[build]\njobs = 99\n").unwrap();
    let linked_project = fixture.scenario_root.join("linked-project");
    std::os::unix::fs::symlink(&real_project, &linked_project).unwrap();
    let scenario_cargo_home = fixture.scenario_root.join(SCENARIO_CARGO_HOME_NAME);
    fs::create_dir_all(&scenario_cargo_home).unwrap();

    let mut command = Command::new(&fixture.cargo);
    let error = prepare_command_environment_with_cargo_home(&mut command, &linked_project, &scenario_cargo_home, None)
        .unwrap_err();
    assert!(error.contains("fixture ancestor"), "{error}");
    assert!(error.contains(".cargo/config.toml"), "{error}");
}

#[test]
fn build_retains_cargo_target_root_on_disk() {
    let retained = RETAINED_CARGO_TARGET_ROOT.expect("build script must retain Cargo target root on disk");
    let path = std::path::Path::new(retained);
    assert!(
        path.is_dir(),
        "retained target root `{}` does not exist",
        path.display()
    );
    assert!(
        !path.starts_with(std::env::temp_dir()),
        "retained target root `{}` must not be under temp dir",
        path.display()
    );
}

#[test]
fn retained_cargo_target_isolates_and_cleans_up_per_scenario() {
    let fixture = TestRoot::new();
    let scenario_two_root = fixture.root.join("scenario-two");
    let workspace_two = scenario_two_root.join("workspace");
    fs::create_dir_all(&workspace_two).unwrap();
    fs::write(
        workspace_two.join("Cargo.toml"),
        b"[package]\nname = \"reviewed-probe-two\"\nversion = \"0.0.0\"\n",
    )
    .unwrap();
    let decision = capability_free_decision();
    let mut resources_one = ScenarioAdapterResources::default();
    let mut resources_two = ScenarioAdapterResources::default();

    let adapter_one = install(&fixture, &decision, &mut resources_one);
    let adapter_two = CargoProcessAdapter::install_retained(
        ClockControl::None,
        RandomnessControl::None,
        &workspace_two,
        &scenario_two_root,
        &decision,
        &mut resources_two,
        fixture.cargo_home.clone(),
        Some(fixture.cargo_target_root.clone()),
        Some("0".to_owned()),
        fixture.cargo.clone(),
        fixture.rustc.clone(),
        fixture.pkg_config.clone(),
        Some(&fixture.host_path),
    )
    .unwrap();

    let command_one = adapter_one.prepare(CargoProcessAction::Build).unwrap();
    let command_two = adapter_two.prepare(CargoProcessAction::Build).unwrap();
    let target_one = PathBuf::from(command_env(&command_one, "CARGO_TARGET_DIR").unwrap());
    let target_two = PathBuf::from(command_env(&command_two, "CARGO_TARGET_DIR").unwrap());
    let expected_parent = fixture.cargo_target_root.join(retained_cache::TARGET_DIRECTORY_NAME);

    assert_ne!(target_one, target_two);
    assert_eq!(target_one.parent(), Some(expected_parent.as_path()));
    assert_eq!(target_two.parent(), Some(expected_parent.as_path()));
    assert!(target_one.is_dir());
    assert!(target_two.is_dir());

    assert!(resources_one.close_all().failures.is_empty());
    assert!(!target_one.exists());
    assert!(target_two.is_dir());
    assert!(resources_two.close_all().failures.is_empty());
    assert!(!target_two.exists());
}

#[test]
fn local_build_environment_is_retained_without_leaking_ambient_cargo_configuration() {
    let fixture = TestRoot::new();
    let custom_pkg_config = fixture
        .root
        .join(format!("custom-pkg-config{}", std::env::consts::EXE_SUFFIX));
    fs::write(&custom_pkg_config, b"custom pkg-config").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mut permissions = custom_pkg_config.metadata().unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&custom_pkg_config, permissions).unwrap();
    }
    let custom_pkg_config = custom_pkg_config.canonicalize().unwrap();
    let path_value = std::env::join_paths([fixture.pkg_config.parent().unwrap()]).unwrap();
    let retained_vars: &[(&str, &OsStr)] = &[
        ("PATH", path_value.as_os_str()),
        ("PKG_CONFIG", custom_pkg_config.as_os_str()),
        ("PKG_CONFIG_PATH", OsStr::new("/local/sysroot/lib64/pkgconfig")),
        ("PKG_CONFIG_LIBDIR", OsStr::new("/local/sysroot/lib/pkgconfig")),
        ("PKG_CONFIG_SYSROOT_DIR", OsStr::new("/local/sysroot")),
        ("LD_LIBRARY_PATH", OsStr::new("/local/mesa/lib64:/local/llvm/lib")),
        ("LIBRARY_PATH", OsStr::new("/local/mesa/lib64")),
        ("C_INCLUDE_PATH", OsStr::new("/local/sysroot/include")),
        ("CPLUS_INCLUDE_PATH", OsStr::new("/local/sysroot/include/c++")),
        ("LIBCLANG_PATH", OsStr::new("/local/llvm/lib")),
        ("CLANG_RESOURCE_DIR", OsStr::new("/local/llvm/lib/clang/23")),
        (
            "BINDGEN_EXTRA_CLANG_ARGS",
            OsStr::new("'-resource-dir=/local/llvm/lib/clang/23'"),
        ),
        ("CMAKE_PREFIX_PATH", OsStr::new("/local/llvm:/local/sysroot/usr")),
        ("LLVM_ROOT", OsStr::new("/local/llvm")),
        ("LLVM_CONFIG", OsStr::new("/local/llvm/bin/llvm-config")),
        ("CC", OsStr::new("/usr/bin/clang")),
        ("CXX", OsStr::new("/usr/bin/clang++")),
        ("AR", OsStr::new("/usr/bin/llvm-ar")),
        ("LD", OsStr::new("/usr/bin/ld.lld")),
        ("CFLAGS", OsStr::new("-O2")),
        ("CXXFLAGS", OsStr::new("-O2")),
        ("LDFLAGS", OsStr::new("-Wl,--as-needed")),
        ("MAKEFLAGS", OsStr::new("-j8 --jobserver-auth=fifo:/ambient/jobserver")),
        ("CARGO_HOME", OsStr::new("/ambient/cargo-home")),
        ("CARGO_TARGET_DIR", OsStr::new("/ambient/cargo-target")),
        ("CARGO_NET_OFFLINE", OsStr::new("false")),
        ("CARGO_REGISTRIES_CRATES_IO_TOKEN", OsStr::new("leaked-token")),
        ("CARGO_PROFILE_RELEASE_LTO", OsStr::new("fat")),
        ("RUSTFLAGS", OsStr::new("--ambient-rustflag")),
        ("CARGO_ENCODED_RUSTFLAGS", OsStr::new("--ambient-encoded")),
        ("RUSTC_WRAPPER", OsStr::new("/ambient/sccache")),
        ("RUSTC_WORKSPACE_WRAPPER", OsStr::new("/ambient/workspace-sccache")),
    ];
    let lookup = |name: &str| {
        retained_vars
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_os_string())
    };
    let pkg_config = RetainedPkgConfig::capture_from(&lookup).unwrap();
    let build_env = RetainedBuildEnvironment::capture_from(&lookup);

    let decision = capability_free_decision();
    let mut resources = ScenarioAdapterResources::default();
    let adapter = CargoProcessAdapter::install_retained_with_captured_build_env(
        ClockControl::None,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        &mut resources,
        fixture.cargo_home.clone(),
        Some(fixture.cargo_target_root.clone()),
        Some("0".to_owned()),
        fixture.cargo.clone(),
        fixture.rustc.clone(),
        pkg_config,
        build_env,
        Some(&fixture.host_path),
    )
    .unwrap();

    let command = adapter.prepare(CargoProcessAction::Build).unwrap();
    assert_eq!(command_env(&command, "PKG_CONFIG"), Some(custom_pkg_config.as_os_str()));
    let local_native = [
        "LD_LIBRARY_PATH",
        "C_INCLUDE_PATH",
        "LIBCLANG_PATH",
        "BINDGEN_EXTRA_CLANG_ARGS",
    ];
    for (name, value) in &retained_vars[2..23] {
        let passes = name.starts_with("PKG_CONFIG_") || local_native.contains(name);
        assert_eq!(
            command_env(&command, name),
            passes.then_some(*value),
            "native build variable {name}: only pkg-config and the local environment's own pass"
        );
    }
    assert_eq!(
        command_env(&command, "CARGO_HOME"),
        Some(fixture.scenario_root.join(SCENARIO_CARGO_HOME_NAME).as_os_str())
    );
    assert_ne!(
        command_env(&command, "CARGO_TARGET_DIR"),
        Some(OsStr::new("/ambient/cargo-target"))
    );
    assert_eq!(command_env(&command, "CARGO_NET_OFFLINE"), None);
    assert_eq!(command_env(&command, "CARGO_REGISTRIES_CRATES_IO_TOKEN"), None);
    assert_eq!(command_env(&command, "CARGO_PROFILE_RELEASE_LTO"), None);
    assert_eq!(command_env(&command, "RUSTFLAGS"), Some(OsStr::new("")));
    assert_eq!(command_env(&command, "CARGO_ENCODED_RUSTFLAGS"), Some(OsStr::new("")));
    assert_eq!(command_env(&command, "RUSTC_WRAPPER"), Some(OsStr::new("")));
    assert_eq!(command_env(&command, "RUSTC_WORKSPACE_WRAPPER"), Some(OsStr::new("")));

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
}

#[test]
fn retained_pkg_config_forwards_target_wrapper_without_adding_wrapper_dir_to_child_path() {
    let fixture = TestRoot::new();
    let create_stub_in = |directory: &Path, name: &str, body: &[u8]| {
        fs::create_dir_all(directory).unwrap();
        let path = directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        fs::write(&path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let mut permissions = path.metadata().unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&path, permissions).unwrap();
        }
        path.canonicalize().unwrap()
    };

    let target = env!("ACACIA_ACCEPTANCE_HOST_TARGET");
    let target_underscored = target.replace('-', "_");
    let wrapper_dir = fixture.root.join("cargo-wrapper");
    let plain_dir = fixture.root.join("plain-pkg-config");
    let target_hyphen_cmd = create_stub_in(&wrapper_dir, "pkg-config-target-hyphen", b"target hyphen");
    let target_underscore_cmd = create_stub_in(&wrapper_dir, "pkg-config", b"target underscore");
    let host_cmd = create_stub_in(&wrapper_dir, "pkg-config-host", b"host");
    let plain_cmd = create_stub_in(&plain_dir, "pkg-config", b"plain");
    let path_value = std::env::join_paths([fixture.pkg_config.parent().unwrap()]).unwrap();

    let pkg_config_hyphen_var = format!("PKG_CONFIG_{target}");
    let pkg_config_underscore_var = format!("PKG_CONFIG_{target_underscored}");
    let pkg_config_path_hyphen_var = format!("PKG_CONFIG_PATH_{target}");
    let pkg_config_path_underscore_var = format!("PKG_CONFIG_PATH_{target_underscored}");
    let pkg_config_libdir_underscore_var = format!("PKG_CONFIG_LIBDIR_{target_underscored}");
    let pkg_config_sysroot_underscore_var = format!("PKG_CONFIG_SYSROOT_DIR_{target_underscored}");

    let capture = |vars: &[(&str, &OsStr)]| {
        RetainedPkgConfig::capture_from(&|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_os_string())
        })
        .unwrap()
    };

    let install_with = |pkg_config: RetainedPkgConfig, resources: &mut ScenarioAdapterResources| {
        CargoProcessAdapter::install_retained_with_captured_build_env(
            ClockControl::None,
            RandomnessControl::None,
            &fixture.workspace_root,
            &fixture.scenario_root,
            &capability_free_decision(),
            resources,
            fixture.cargo_home.clone(),
            Some(fixture.cargo_target_root.clone()),
            Some("0".to_owned()),
            fixture.cargo.clone(),
            fixture.rustc.clone(),
            pkg_config,
            RetainedBuildEnvironment::default(),
            Some(&fixture.host_path),
        )
        .unwrap()
    };

    let wrapper_dir_canonical = wrapper_dir.canonicalize().unwrap();
    let host_pkg_config_dir = fixture.pkg_config.parent().unwrap();

    // Target-specific wrapper from `.cargo/config.toml` (`PKG_CONFIG_<target_u>`)
    // reaches the child via that variable while PATH gets host `pkg-config`.
    let with_target_underscore = [
        ("PATH", path_value.as_os_str()),
        (pkg_config_hyphen_var.as_str(), OsStr::new("")),
        (pkg_config_underscore_var.as_str(), target_underscore_cmd.as_os_str()),
        ("HOST_PKG_CONFIG", host_cmd.as_os_str()),
        (
            pkg_config_path_hyphen_var.as_str(),
            OsStr::new("/target-hyphen/pkgconfig"),
        ),
        (
            pkg_config_path_underscore_var.as_str(),
            OsStr::new("/target-underscore/pkgconfig"),
        ),
        ("HOST_PKG_CONFIG_PATH", OsStr::new("/host/pkgconfig")),
        ("PKG_CONFIG_PATH", OsStr::new("/plain/pkgconfig")),
        (
            pkg_config_libdir_underscore_var.as_str(),
            OsStr::new("/target-underscore/libdir"),
        ),
        (
            pkg_config_sysroot_underscore_var.as_str(),
            OsStr::new("/target-underscore/sysroot"),
        ),
    ];
    let mut resources = ScenarioAdapterResources::default();
    let adapter = install_with(capture(&with_target_underscore), &mut resources);
    let command = adapter.prepare(CargoProcessAction::Build).unwrap();
    let child_path = command_env(&command, "PATH").unwrap();
    let path_entries: Vec<PathBuf> = std::env::split_paths(child_path).collect();
    assert!(path_entries.iter().any(|entry| entry == host_pkg_config_dir));
    assert!(!path_entries.iter().any(|entry| entry == &wrapper_dir_canonical));
    assert_eq!(
        command_env(&command, "PKG_CONFIG"),
        Some(fixture.pkg_config.as_os_str())
    );
    assert_eq!(
        command_env(&command, &pkg_config_underscore_var),
        Some(target_underscore_cmd.as_os_str())
    );
    assert_eq!(command_env(&command, &pkg_config_hyphen_var), None);
    assert_eq!(command_env(&command, "HOST_PKG_CONFIG"), None);
    assert_eq!(
        command_env(&command, "PKG_CONFIG_PATH"),
        Some(OsStr::new("/target-hyphen/pkgconfig"))
    );
    assert_eq!(
        command_env(&command, "PKG_CONFIG_LIBDIR"),
        Some(OsStr::new("/target-underscore/libdir"))
    );
    assert_eq!(
        command_env(&command, "PKG_CONFIG_SYSROOT_DIR"),
        Some(OsStr::new("/target-underscore/sysroot"))
    );

    // Configured `PKG_CONFIG` supplies the host pkg-config on PATH while a
    // target wrapper still goes only via its targeted variable.
    let mut plain_resources = ScenarioAdapterResources::default();
    let with_plain_and_hyphen = [
        ("PATH", path_value.as_os_str()),
        (pkg_config_hyphen_var.as_str(), target_hyphen_cmd.as_os_str()),
        (pkg_config_underscore_var.as_str(), target_underscore_cmd.as_os_str()),
        ("HOST_PKG_CONFIG", host_cmd.as_os_str()),
        ("PKG_CONFIG", plain_cmd.as_os_str()),
    ];
    let plain_adapter = install_with(capture(&with_plain_and_hyphen), &mut plain_resources);
    let plain_command = plain_adapter.prepare(CargoProcessAction::Build).unwrap();
    let plain_child_path: Vec<PathBuf> = std::env::split_paths(command_env(&plain_command, "PATH").unwrap()).collect();
    assert!(
        plain_child_path
            .iter()
            .any(|entry| entry == plain_cmd.parent().unwrap())
    );
    assert!(!plain_child_path.iter().any(|entry| entry == &wrapper_dir_canonical));
    assert_eq!(command_env(&plain_command, "PKG_CONFIG"), Some(plain_cmd.as_os_str()));
    assert_eq!(
        command_env(&plain_command, &pkg_config_hyphen_var),
        Some(target_hyphen_cmd.as_os_str())
    );
    assert!(plain_resources.close_all().failures.is_empty());

    // `HOST_PKG_CONFIG` is forwarded when target-specific variants are unset.
    let mut host_resources = ScenarioAdapterResources::default();
    let with_host = [
        ("PATH", path_value.as_os_str()),
        ("HOST_PKG_CONFIG", host_cmd.as_os_str()),
    ];
    let host_adapter = install_with(capture(&with_host), &mut host_resources);
    let host_command = host_adapter.prepare(CargoProcessAction::Build).unwrap();
    let host_child_path: Vec<PathBuf> = std::env::split_paths(command_env(&host_command, "PATH").unwrap()).collect();
    assert!(!host_child_path.iter().any(|entry| entry == &wrapper_dir_canonical));
    assert_eq!(
        command_env(&host_command, "HOST_PKG_CONFIG"),
        Some(host_cmd.as_os_str())
    );
    assert!(host_resources.close_all().failures.is_empty());

    // Retained-command validation catches tampering with the target wrapper.
    fs::write(&target_underscore_cmd, b"mutated target underscore").unwrap();
    let error = adapter.validate_executables().unwrap_err();
    assert!(error.contains("retained pkg-config command"), "{error}");
    let close = resources.close_all();
    assert_eq!(close.failures.len(), 1);
}

fn run_subprocess_test(
    test_name: &str,
    marker_env: &str,
    env_vars: &[(&str, &OsStr)],
    current_dir: Option<&std::path::Path>,
) {
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", test_name, "--nocapture"]).env(marker_env, "1");
    if let Some(dir) = current_dir {
        command.current_dir(dir);
    }
    for (key, value) in env_vars {
        command.env(key, value);
    }
    let output = command.output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "subprocess `{test_name}` failed: status={}, stdout={stdout}, stderr={stderr}",
        output.status
    );
}

#[test]
fn retained_build_environment_capture_reads_process_native_variables() {
    const SUBPROCESS_ENV: &str = "ACACIA_TEST_RETAINED_BUILD_ENV_CAPTURE";
    const TEST_NAME: &str =
        "scenario::adapters::cargo_process::tests::retained_build_environment_capture_reads_process_native_variables";
    if std::env::var_os(SUBPROCESS_ENV).is_some() {
        let captured = RetainedBuildEnvironment::capture();
        let mut command = std::process::Command::new("placeholder");
        captured.configure(&mut command);
        assert_eq!(
            command_env(&command, "LD_LIBRARY_PATH"),
            Some(OsStr::new("/retained/lib"))
        );
        assert_eq!(
            command_env(&command, "C_INCLUDE_PATH"),
            Some(OsStr::new("/retained/include"))
        );
        assert_eq!(
            command_env(&command, "LIBCLANG_PATH"),
            Some(OsStr::new("/retained/libclang"))
        );
        assert_eq!(
            command_env(&command, "BINDGEN_EXTRA_CLANG_ARGS"),
            Some(OsStr::new("'-resource-dir=/retained/clang'"))
        );
        return;
    }

    run_subprocess_test(
        TEST_NAME,
        SUBPROCESS_ENV,
        &[
            ("LD_LIBRARY_PATH", OsStr::new("/retained/lib")),
            ("C_INCLUDE_PATH", OsStr::new("/retained/include")),
            ("LIBCLANG_PATH", OsStr::new("/retained/libclang")),
            (
                "BINDGEN_EXTRA_CLANG_ARGS",
                OsStr::new("'-resource-dir=/retained/clang'"),
            ),
        ],
        None,
    );
}

#[test]
fn retained_pkg_config_resolves_bare_and_relative_paths() {
    const SUBPROCESS_ENV: &str = "ACACIA_TEST_RETAINED_PKG_CONFIG_RELATIVE";
    const TEST_NAME: &str =
        "scenario::adapters::cargo_process::tests::retained_pkg_config_resolves_bare_and_relative_paths";
    let exe_name = format!("pkg-config{}", std::env::consts::EXE_SUFFIX);
    if std::env::var_os(SUBPROCESS_ENV).is_some() {
        let pkg_config = RetainedPkgConfig::capture().unwrap();
        let cwd = std::env::current_dir().unwrap();
        let expected = cwd.join("pkg-tools").join(&exe_name).canonicalize().unwrap();
        assert_eq!(pkg_config.command_path(), expected.as_path());
        return;
    }

    let fixture = TestRoot::new();
    let pkg_tools = fixture.pkg_config.parent().unwrap();
    let path_value = std::env::join_paths([pkg_tools]).unwrap();
    let bare_lookup = |name: &str| match name {
        "PATH" => Some(path_value.clone()),
        "PKG_CONFIG" => Some(OsString::from(&exe_name)),
        _ => None,
    };
    let bare_resolved = RetainedPkgConfig::capture_from(&bare_lookup).unwrap();
    assert_eq!(bare_resolved.command_path(), fixture.pkg_config.as_path());

    let target = env!("ACACIA_ACCEPTANCE_HOST_TARGET");
    let pkg_config_hyphen_var = format!("PKG_CONFIG_{target}");
    let pkg_config_underscore_var = format!("PKG_CONFIG_{}", target.replace('-', "_"));
    let empty_bin = fixture.root.join("empty-bin");
    fs::create_dir_all(&empty_bin).unwrap();
    let relative_configured = format!("pkg-tools/{exe_name}");
    run_subprocess_test(
        TEST_NAME,
        SUBPROCESS_ENV,
        &[
            ("PATH", empty_bin.as_os_str()),
            ("PKG_CONFIG", OsStr::new(&relative_configured)),
            (pkg_config_hyphen_var.as_str(), OsStr::new("")),
            (pkg_config_underscore_var.as_str(), OsStr::new("")),
            ("HOST_PKG_CONFIG", OsStr::new("")),
        ],
        Some(&fixture.root),
    );
}
