#[test]
fn server_runtime_uses_shared_host_target_only_for_matching_architecture() {
    let os_host = TargetPlatform::detect_host();
    assert!(runtime_uses_host_target(os_host, false));
    assert_eq!(
        runtime_uses_host_target(os_host, true),
        TargetPlatform::detect_native_host() == Some(os_host)
    );
}

#[test]
fn server_runtime_features_replace_presentation_with_simulation_data() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-lighting2d",
        "acacia-tilemap",
        "acacia-ui",
        "acacia-timeline",
        "acacia-physics2d",
        "acacia-networking",
    ])
    .unwrap();

    let features = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);

    assert!(features.contains(&"server".to_string()));
    assert!(features.contains(&"acacia-core".to_string()));
    assert!(features.contains(&"internal-server-tilemap".to_string()));
    assert!(features.contains(&"acacia-physics2d".to_string()));
    assert!(features.contains(&"acacia-animation3d".to_string()));
    assert!(features.contains(&"acacia-networking".to_string()));
    for excluded in [
        "acacia-input",
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-lighting2d",
        "acacia-ui",
        "acacia-audio",
        "acacia-window",
        "acacia-timeline",
    ] {
        assert!(
            !features.contains(&excluded.to_string()),
            "server runtime features should not include {excluded}: {features:?}"
        );
    }
}

#[test]
fn http_package_keeps_native_server_code_out_of_client_builds() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-http"]).unwrap();

    let client = runtime_cargo_features_for_build(&packages, false, TargetPlatform::Linux);
    let server = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);

    assert!(client.contains(&"acacia-http".to_string()));
    assert!(!client.contains(&"internal-server-http".to_string()));
    assert!(server.contains(&"internal-server-http".to_string()));
}

#[test]
fn dedicated_server_keeps_selected_scripting_hosts() {
    for (rust, managed) in [(true, false), (false, true), (true, true)] {
        let mut selected = vec!["acacia-networking", "acacia-http"];
        if rust {
            selected.push("acacia-script-rs");
        }
        if managed {
            selected.push("acacia-script-cs");
        }
        let packages = acacia_engine_packages::resolve_engine_packages(selected).unwrap();
        let features = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);
        assert!(features.contains(&"server".to_string()));
        assert_eq!(features.contains(&"scripting-rs".to_string()), rust);
        assert_eq!(features.contains(&"scripting".to_string()), managed);
        assert!(features.contains(&"acacia-networking".to_string()));
        assert!(features.contains(&"internal-server-http".to_string()));
    }
}

#[test]
fn server_runtime_features_keep_terrain_and_cloth_simulation() {
    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-terrain2d", "acacia-terrain3d", "acacia-cloth", "acacia-physics2d"])
            .unwrap();

    let features = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);

    assert!(features.contains(&"internal-server-terrain3d".to_string()));
    assert!(features.contains(&"internal-server-terrain2d".to_string()));
    assert!(features.contains(&"acacia-physics2d".to_string()));
    assert!(features.contains(&"internal-server-cloth".to_string()));
    assert!(features.contains(&"acacia-physics3d".to_string()));
    assert!(!features.contains(&"acacia-rendering".to_string()));
    assert!(!features.contains(&"acacia-rendering3d".to_string()));
    assert!(!features.contains(&"acacia-rendering2d".to_string()));
    assert!(!features.contains(&"acacia-terrain2d".to_string()));
    assert!(!features.contains(&"acacia-terrain3d".to_string()));
    assert!(!features.contains(&"acacia-cloth".to_string()));
}

#[test]
fn desktop_runtime_features_keep_client_packages() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-rendering2d",
        "acacia-ui",
        "acacia-audio",
    ])
    .unwrap();

    let features = runtime_cargo_features_for_build(&packages, false, TargetPlatform::Linux);

    assert!(!features.contains(&"server".to_string()));
    assert!(features.contains(&"acacia-rendering".to_string()));
    assert!(features.contains(&"acacia-window".to_string()));
    assert!(features.contains(&"acacia-rendering2d".to_string()));
    assert!(features.contains(&"acacia-ui".to_string()));
    assert!(features.contains(&"acacia-audio".to_string()));
}

fn assert_managed_defines_match_native_runtime_packages(
    packages: &acacia_engine_packages::ResolvedEnginePackages,
    headless: bool,
) {
    let runtime_features =
        runtime_cargo_features_for_build(packages, headless, TargetPlatform::Linux);
    let managed_defines = managed_engine_package_defines_for_build(packages, headless);
    let managed_defines = managed_defines
        .split(';')
        .collect::<std::collections::HashSet<_>>();

    assert!(managed_defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED"));
    for package in packages.enabled() {
        let client_features = acacia_engine_packages::runtime_cargo_features_for_package(package);
        if client_features.is_empty() {
            continue;
        }
        let package_features = if headless {
            acacia_engine_packages::server_runtime_cargo_features_for_package(package)
        } else {
            client_features
        };
        let native_enabled = !package_features.is_empty()
            && package_features
                .iter()
                .all(|feature| runtime_features.contains(&feature.to_string()));
        let managed_define = acacia_engine_packages::managed_engine_package_define(package);
        assert_eq!(
            managed_defines.contains(managed_define.as_str()),
            native_enabled,
            "managed define parity mismatch for {package}: features={runtime_features:?}, defines={managed_defines:?}"
        );
    }
}

#[test]
fn headless_managed_defines_match_native_runtime_package_filter() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-ui",
        "acacia-audio",
        "acacia-animation2d",
        "acacia-tilemap",
        "acacia-physics2d",
        "acacia-networking",
        "acacia-http",
    ])
    .unwrap();

    assert_managed_defines_match_native_runtime_packages(&packages, true);
    let defines = managed_engine_package_defines_for_build(&packages, true);
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION2D"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
    assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO"));
}

#[test]
fn desktop_managed_defines_match_native_runtime_package_filter() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-ui",
        "acacia-audio",
        "acacia-physics2d",
        "acacia-networking",
    ])
    .unwrap();

    assert_managed_defines_match_native_runtime_packages(&packages, false);
    let defines = managed_engine_package_defines_for_build(&packages, false);
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
}

#[test]
fn step4_compile_runtime_artifact_path() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let runtime_base = ctx.build_dir.join("runtime");
    let expected_artifact = runtime_base.join("x86_64-unknown-linux-gnu").join("debug");
    assert_eq!(
        expected_artifact,
        runtime_base.join(ctx.rust_target()).join("debug"),
    );

    let ctx = BuildContext::new(dir.path(), BuildProfile::Release, TargetPlatform::MacOS).unwrap();
    let runtime_base = ctx.build_dir.join("runtime");
    let expected_artifact = runtime_base.join("aarch64-apple-darwin").join("release");
    assert_eq!(
        expected_artifact,
        runtime_base.join(ctx.rust_target()).join("release"),
    );
}

#[test]
fn metadata_extraction_failure_preserves_the_last_complete_artifact_set() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        "[project]\nname = \"metadata\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    ).unwrap();
    let context =
        BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::detect_host()).unwrap();
    let rust_output = dir.path().join("rust");
    let binary_output = dir.path().join("binary");
    std::fs::create_dir_all(&rust_output).unwrap();
    std::fs::create_dir_all(&binary_output).unwrap();
    let artifacts = [
        rust_output.join("script_fields.rs"),
        binary_output.join("field_map.bin"),
        binary_output.join("behavior_manifest.json"),
        binary_output.join("data_manifest.json"),
        binary_output.join("descriptor_manifest.json"),
        binary_output.join("behavior_task_manifest.json"),
    ];
    for (index, artifact) in artifacts.iter().enumerate() {
        std::fs::write(artifact, format!("old-{index}")).unwrap();
    }
    let before = artifacts
        .iter()
        .map(std::fs::read)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();

    let weaver = dir.path().join("Acacia.Weaver.dll");
    let assembly_list = dir.path().join("assemblies.txt");
    std::fs::write(&weaver, b"placeholder").unwrap();
    std::fs::write(
        &assembly_list,
        dir.path().join("missing.dll").display().to_string(),
    )
    .unwrap();

    assert!(managed_metadata::emit_script_metadata(
        &context,
        &weaver,
        &[assembly_list],
        &rust_output,
        &binary_output,
    )
    .is_err());
    let after = artifacts
        .iter()
        .map(std::fs::read)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(after, before);
}

#[test]
fn host_runtime_snapshots_isolate_client_and_server_artifacts() {
    let dir = tempfile::tempdir().unwrap();
    let cargo_artifacts = dir.path().join("target/debug");
    let client_snapshot = dir.path().join("client/runtime");
    let server_snapshot = dir.path().join("server/runtime");
    std::fs::create_dir_all(&cargo_artifacts).unwrap();

    let shared_runtime = cargo_artifacts.join("acacia-runtime");
    std::fs::write(&shared_runtime, b"client-runtime").unwrap();
    let client =
        snapshot_host_runtime_artifact(TargetPlatform::Linux, &cargo_artifacts, &client_snapshot)
            .unwrap();

    std::fs::write(&shared_runtime, b"server-runtime").unwrap();
    let server =
        snapshot_host_runtime_artifact(TargetPlatform::Linux, &cargo_artifacts, &server_snapshot)
            .unwrap();

    assert_eq!(std::fs::read(client).unwrap(), b"client-runtime");
    assert_eq!(std::fs::read(server).unwrap(), b"server-runtime");
}

#[test]
fn host_runtime_build_lock_covers_the_shared_profile_artifact() {
    let dir = tempfile::tempdir().unwrap();
    let first = acquire_host_runtime_build_lock(dir.path(), "debug").unwrap();
    let second = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.path().join(".acacia-runtime-debug.lock"))
        .unwrap();

    let Err(TryLockError::WouldBlock(second)) = FileLock::try_lock(second) else {
        panic!("the first build must hold the lock");
    };
    drop(first);
    FileLock::try_lock(second).unwrap();
}

#[test]
fn headless_runtime_features_drop_client_only_packages() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-rendering2d",
        "acacia-ui",
        "acacia-audio",
        "acacia-physics2d",
        "acacia-networking",
    ])
    .unwrap();

    let features = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);

    assert!(features.contains(&"server".to_string()));
    assert!(features.contains(&"acacia-core".to_string()));
    assert!(features.contains(&"acacia-physics2d".to_string()));
    assert!(features.contains(&"acacia-networking".to_string()));
    for excluded in [
        "acacia-input",
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-ui",
        "acacia-audio",
        "acacia-window",
    ] {
        assert!(
            !features.contains(&excluded.to_string()),
            "headless runtime features should not include {excluded}: {features:?}"
        );
    }
}
