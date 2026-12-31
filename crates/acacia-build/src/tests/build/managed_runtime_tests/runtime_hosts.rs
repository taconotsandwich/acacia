#[test]
fn server_runtime_uses_shared_host_target_only_for_matching_architecture() {
    let os_host = TargetPlatform::detect_host();
    assert!(runtime_uses_host_target(os_host, RuntimeRole::Client));
    assert_eq!(
        runtime_uses_host_target(os_host, RuntimeRole::Server),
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

    let features = runtime_cargo_features_for_build(&packages, RuntimeRole::Server);

    assert!(features.iter().any(|i| i == "server"));
    assert!(features.iter().any(|i| i == "acacia-core"));
    assert!(features.iter().any(|i| i == "internal-server-tilemap"));
    assert!(features.iter().any(|i| i == "acacia-physics2d"));
    assert!(features.iter().any(|i| i == "acacia-animation3d"));
    assert!(features.iter().any(|i| i == "acacia-networking"));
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
            !features.iter().any(|i| i == excluded),
            "server runtime features should not include {excluded}: {features:?}"
        );
    }
}

#[test]
fn http_package_keeps_native_server_code_out_of_client_builds() {
    let client_packages = acacia_engine_packages::resolve_engine_packages(["acacia-http"]).unwrap();
    let client = runtime_cargo_features_for_build(&client_packages, RuntimeRole::Client);
    let client_on_server = runtime_cargo_features_for_build(&client_packages, RuntimeRole::Server);
    assert!(!client.iter().any(|i| i == "acacia-http" || i == "acacia-http-server"));
    assert!(!client_on_server.iter().any(|i| i == "acacia-http" || i == "acacia-http-server"));

    let server_packages = acacia_engine_packages::resolve_engine_packages(["acacia-http-server"]).unwrap();
    let server_on_client = runtime_cargo_features_for_build(&server_packages, RuntimeRole::Client);
    let server = runtime_cargo_features_for_build(&server_packages, RuntimeRole::Server);
    assert!(!server_on_client.iter().any(|i| i == "acacia-http-server"));
    assert!(server.iter().any(|i| i == "acacia-http-server"));

    let client_defines = player_defines(&client_packages, RuntimeRole::Client);
    assert!(client_defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP"));
    assert!(!client_defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER"));

    let split_client_defines = player_defines(&server_packages, RuntimeRole::Client);
    assert!(split_client_defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP"));
    assert!(!split_client_defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER"));

    let split_server_defines = player_defines(&server_packages, RuntimeRole::Server);
    assert!(split_server_defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP"));
    assert!(split_server_defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER"));
}

#[test]
fn dedicated_server_keeps_selected_scripting_hosts() {
    for (rust, managed) in [(true, false), (false, true), (true, true)] {
        let mut selected = vec!["acacia-networking", "acacia-http-server"];
        if rust {
            selected.push("acacia-script-rs");
        }
        if managed {
            selected.push("acacia-script-cs");
        }
        let packages = acacia_engine_packages::resolve_engine_packages(selected).unwrap();
        let features = runtime_cargo_features_for_build(&packages, RuntimeRole::Server);
        assert!(features.iter().any(|i| i == "server"));
        assert_eq!(features.iter().any(|i| i == "scripting-rs"), rust);
        assert_eq!(features.iter().any(|i| i == "scripting"), managed);
        assert!(features.iter().any(|i| i == "acacia-networking"));
        assert!(features.iter().any(|i| i == "acacia-http-server"));
    }
}

#[test]
fn server_runtime_features_keep_terrain_and_cloth_simulation() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-terrain2d",
        "acacia-terrain3d",
        "acacia-cloth",
        "acacia-physics2d",
    ])
    .unwrap();

    let features = runtime_cargo_features_for_build(&packages, RuntimeRole::Server);

    assert!(features.iter().any(|i| i == "internal-server-terrain3d"));
    assert!(features.iter().any(|i| i == "internal-server-terrain2d"));
    assert!(features.iter().any(|i| i == "acacia-physics2d"));
    assert!(features.iter().any(|i| i == "internal-server-cloth"));
    assert!(features.iter().any(|i| i == "acacia-physics3d"));
    assert!(!features.iter().any(|i| i == "acacia-rendering"));
    assert!(!features.iter().any(|i| i == "acacia-rendering3d"));
    assert!(!features.iter().any(|i| i == "acacia-rendering2d"));
    assert!(!features.iter().any(|i| i == "acacia-terrain2d"));
    assert!(!features.iter().any(|i| i == "acacia-terrain3d"));
    assert!(!features.iter().any(|i| i == "acacia-cloth"));
}

#[test]
fn desktop_runtime_features_keep_client_packages() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-rendering2d",
        "acacia-ui",
        "acacia-audio",
    ])
    .unwrap();

    let features = runtime_cargo_features_for_build(&packages, RuntimeRole::Client);

    assert!(!features.iter().any(|i| i == "server"));
    assert!(features.iter().any(|i| i == "acacia-rendering"));
    assert!(features.iter().any(|i| i == "acacia-window"));
    assert!(features.iter().any(|i| i == "acacia-rendering2d"));
    assert!(features.iter().any(|i| i == "acacia-ui"));
    assert!(features.iter().any(|i| i == "acacia-audio"));
}

/// The C# defines a player build of `packages` compiles with for `role`.
fn player_defines(packages: &acacia_engine_packages::ResolvedEnginePackages, role: RuntimeRole) -> String {
    managed_build_defines(
        Some(&acacia_engine_packages::engine_packages_for_role(packages, role.is_server())),
        role.is_server(),
    )
}

fn assert_managed_defines_match_native_runtime_packages(
    packages: &acacia_engine_packages::ResolvedEnginePackages,
    role: RuntimeRole,
) {
    let runtime_features = runtime_cargo_features_for_build(packages, role);
    let managed_defines = player_defines(packages, role);
    let managed_defines = managed_defines
        .split(';')
        .collect::<std::collections::HashSet<_>>();

    assert!(managed_defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED"));
    assert_eq!(managed_defines.contains("ACACIA_SERVER"), role.is_server());
    for package in packages.enabled() {
        let client_features = acacia_engine_packages::runtime_cargo_features_for_package(package);
        let server_features = acacia_engine_packages::server_runtime_cargo_features_for_package(package);
        if client_features.is_empty() && server_features.is_empty() {
            continue;
        }
        let package_features = if role.is_server() {
            server_features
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
        "acacia-http-server",
    ])
    .unwrap();

    assert_managed_defines_match_native_runtime_packages(&packages, RuntimeRole::Server);
    let defines = player_defines(&packages, RuntimeRole::Server);
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER"));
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

    assert_managed_defines_match_native_runtime_packages(&packages, RuntimeRole::Client);
    let defines = player_defines(&packages, RuntimeRole::Client);
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
}

#[test]
fn step4_compile_runtime_artifact_path() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("test.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let runtime_base = ctx.paths.product_dir().join("runtime");
    let expected_artifact = runtime_base.join("x86_64-unknown-linux-gnu").join("debug");
    assert_eq!(
        expected_artifact,
        runtime_base.join(ctx.rust_target()).join("debug"),
    );

    let ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Release,
        TargetPlatform::MacOS,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let runtime_base = ctx.paths.product_dir().join("runtime");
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
        dir.path().join("metadata.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    ).unwrap();
    let context = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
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
        binary_output.join("zone_schema_manifest.json"),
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

    assert!(
        managed_metadata::emit_script_metadata(
            &context,
            &weaver,
            &assembly_list,
            &rust_output,
            &binary_output,
        )
        .is_err()
    );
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
fn headless_runtime_features_drop_client_only_packages() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-rendering2d",
        "acacia-ui",
        "acacia-audio",
        "acacia-physics2d",
        "acacia-networking",
    ])
    .unwrap();

    let features = runtime_cargo_features_for_build(&packages, RuntimeRole::Server);

    assert!(features.iter().any(|i| i == "server"));
    assert!(features.iter().any(|i| i == "acacia-core"));
    assert!(features.iter().any(|i| i == "acacia-physics2d"));
    assert!(features.iter().any(|i| i == "acacia-networking"));
    for excluded in [
        "acacia-input",
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-ui",
        "acacia-audio",
        "acacia-window",
    ] {
        assert!(
            !features.iter().any(|i| i == excluded),
            "headless runtime features should not include {excluded}: {features:?}"
        );
    }
}

#[test]
fn native_dialogs_feature_is_desktop_client_window_only() {
    let with_window = acacia_engine_packages::resolve_engine_packages(["acacia-window"]).unwrap();
    let without_window = acacia_engine_packages::resolve_engine_packages(["acacia-networking"]).unwrap();

    for desktop in [
        TargetPlatform::Windows,
        TargetPlatform::Linux,
        TargetPlatform::SteamOS,
        TargetPlatform::Fedora,
        TargetPlatform::Ubuntu,
        TargetPlatform::MacOS,
    ] {
        assert_eq!(
            native_dialogs_cargo_feature(desktop, RuntimeRole::Client, &with_window),
            Some("native-dialogs")
        );
        assert_eq!(
            native_dialogs_cargo_feature(desktop, RuntimeRole::Server, &with_window),
            None
        );
        assert_eq!(
            native_dialogs_cargo_feature(desktop, RuntimeRole::Client, &without_window),
            None
        );
    }

    for non_desktop in [
        TargetPlatform::Web,
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::IosSimulator,
        TargetPlatform::Bare,
    ] {
        assert_eq!(
            native_dialogs_cargo_feature(non_desktop, RuntimeRole::Client, &with_window),
            None
        );
    }
}
