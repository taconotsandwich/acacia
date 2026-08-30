#[test]
fn step4_compile_runtime_uses_expected_cargo_targets() {
    for target in [
        TargetPlatform::Linux,
        TargetPlatform::Windows,
        TargetPlatform::MacOS,
    ] {
        let args = runtime_cargo_target_args(target).unwrap();
        assert_eq!(args, ["--bin", "acacia-runtime"]);
    }
    assert_eq!(
        runtime_cargo_target_args(TargetPlatform::Android).unwrap(),
        vec!["--lib"]
    );
    // iOS builds only the staticlib via `cargo rustc --crate-type staticlib`,
    // suppressing the unused cdylib whose link fails on the statically-linked
    // managed entry points (see runtime_cargo_target_args).
    assert_eq!(
        runtime_cargo_target_args(TargetPlatform::Ios).unwrap(),
        vec!["--lib", "--crate-type", "staticlib"]
    );
    assert_eq!(
        runtime_cargo_target_args(TargetPlatform::IosSimulator).unwrap(),
        vec!["--lib", "--crate-type", "staticlib"]
    );
}

#[test]
fn library_runtime_targets_use_the_wrapper_package_and_parent_features() {
    for target in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::IosSimulator,
        TargetPlatform::Web,
    ] {
        assert_eq!(runtime_cargo_package(target).unwrap(), "acacia-runtime-cdylib");
        assert_eq!(
            runtime_cargo_feature_arg(target, &["acacia-ui".to_string(), "web".to_string()])
                .unwrap(),
            Some("acacia-runtime/acacia-ui,acacia-runtime/web".to_string())
        );
    }
    assert_eq!(
        runtime_cargo_package(TargetPlatform::MacOS).unwrap(),
        "acacia-runtime"
    );
    assert_eq!(
        runtime_cargo_feature_arg(TargetPlatform::MacOS, &["acacia-ui".to_string()]).unwrap(),
        Some("acacia-ui".to_string())
    );
}

#[test]
fn step4_compile_runtime_uses_rustc_only_for_ios() {
    assert_eq!(runtime_cargo_subcommand(TargetPlatform::Ios).unwrap(), "rustc");
    assert_eq!(
        runtime_cargo_subcommand(TargetPlatform::IosSimulator).unwrap(),
        "rustc"
    );
    assert_eq!(runtime_cargo_subcommand(TargetPlatform::Android).unwrap(), "build");
    assert_eq!(runtime_cargo_subcommand(TargetPlatform::MacOS).unwrap(), "build");
    assert_eq!(runtime_cargo_subcommand(TargetPlatform::Web).unwrap(), "build");
}

#[test]
fn runtime_build_receipt_records_exact_locked_cargo_input() {
    let dir = tempfile::tempdir().unwrap();
    write_runtime_build_receipt(
        dir.path(),
        "acacia-runtime",
        "build",
        Some("acacia-core,acacia-networking,server"),
    )
        .unwrap();

    let encoded = std::fs::read_to_string(dir.path().join(RUNTIME_BUILD_RECEIPT)).unwrap();
    let receipt: RuntimeBuildReceipt = toml::from_str(&encoded).unwrap();
    assert_eq!(
        receipt,
        RuntimeBuildReceipt {
            version: RUNTIME_BUILD_RECEIPT_VERSION,
            package: "acacia-runtime".to_string(),
            subcommand: "build".to_string(),
            locked: true,
            default_features: false,
            cargo_features: Some("acacia-core,acacia-networking,server".to_string()),
        }
    );

    remove_runtime_build_receipt(dir.path()).unwrap();
    assert!(!dir.path().join(RUNTIME_BUILD_RECEIPT).exists());
}

#[test]
fn build_features_default_keeps_runtime_knobs_without_plugin_transport() {
    let features = BuildFeaturesSection::default();
    let release = vec![
        "async-loading".to_string(),
        "submit-validation".to_string(),
        "runtime-codecs".to_string(),
        "gamepad".to_string(),
        "parallel".to_string(),
        "input-maps".to_string(),
        "lockfree-handles".to_string(),
        "concurrent-registry".to_string(),
        "audio-vorbis".to_string(),
        "audio-wav".to_string(),
    ];
    assert_eq!(
        build_features_cargo_features(&features, BuildProfile::Release),
        release
    );
    let mut dev = release;
    dev.push("env-filter".to_string());
    assert_eq!(
        build_features_cargo_features(&features, BuildProfile::Dev),
        dev
    );
}

#[test]
fn async_loading_knob_controls_the_runtime_in_every_profile() {
    let enabled = BuildFeaturesSection::default();
    let disabled = BuildFeaturesSection {
        async_loading: false,
        ..BuildFeaturesSection::default()
    };
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        assert!(build_features_cargo_features(&enabled, profile)
            .iter()
            .any(|feature| feature == "async-loading"));
        assert!(!build_features_cargo_features(&disabled, profile)
            .iter()
            .any(|feature| feature == "async-loading"));
    }
}

#[test]
fn submit_validation_knob_controls_the_runtime_in_every_profile() {
    let enabled = BuildFeaturesSection::default();
    let disabled = BuildFeaturesSection {
        submit_validation: false,
        ..BuildFeaturesSection::default()
    };
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        assert!(build_features_cargo_features(&enabled, profile)
            .iter()
            .any(|feature| feature == "submit-validation"));
        assert!(!build_features_cargo_features(&disabled, profile)
            .iter()
            .any(|feature| feature == "submit-validation"));
    }
}

#[test]
fn env_filter_is_dev_only_and_never_a_release_feature() {
    // Not a [build.features] knob: no project setting re-adds it. Release
    // games boot a plain info-level subscriber (no regex matcher stack).
    let features = BuildFeaturesSection::default();
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release)
            .iter()
            .any(|f| f == "env-filter")
    );
    assert!(build_features_cargo_features(&features, BuildProfile::Dev)
        .iter()
        .any(|f| f == "env-filter"));
}

#[test]
fn runtime_codecs_knob_strips_the_feature_from_release_builds_only() {
    let features = BuildFeaturesSection {
        runtime_codecs: false,
        ..BuildFeaturesSection::default()
    };
    // Shipped release graph drops the codec feature.
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release)
            .iter()
            .any(|f| f == "runtime-codecs")
    );
    // Dev builds read loose source images, so they always keep codecs.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev)
        .iter()
        .any(|f| f == "runtime-codecs"));
}

#[test]
fn packed_content_compiles_exactly_its_selected_decoder() {
    use acacia_project::manifest::{BuildReleaseSection, PackCompression};

    let mut release = BuildReleaseSection {
        pack_compression: PackCompression::None,
        ..Default::default()
    };
    assert_eq!(
        content_compression_cargo_feature(&release, BuildProfile::Release),
        None
    );

    release.pack_compression = PackCompression::Lz4;
    assert_eq!(
        content_compression_cargo_feature(&release, BuildProfile::Release),
        Some("content-lz4")
    );

    release.pack_compression = PackCompression::Zstd;
    assert_eq!(
        content_compression_cargo_feature(&release, BuildProfile::Release),
        Some("content-zstd")
    );

    release.pack_compression = PackCompression::None;
    assert_eq!(
        content_compression_cargo_feature(&release, BuildProfile::Dev),
        Some("content-lz4")
    );
}

#[test]
fn gamepad_knob_strips_the_feature_from_release_builds_only() {
    let features = BuildFeaturesSection {
        gamepad: false,
        ..BuildFeaturesSection::default()
    };
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release)
            .iter()
            .any(|f| f == "gamepad")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev)
        .iter()
        .any(|f| f == "gamepad"));
}

#[test]
fn parallel_knob_strips_the_feature_from_release_builds_only() {
    let features = BuildFeaturesSection {
        parallel: false,
        ..BuildFeaturesSection::default()
    };
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release)
            .iter()
            .any(|f| f == "parallel")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev)
        .iter()
        .any(|f| f == "parallel"));
}

#[test]
fn input_maps_knob_strips_the_feature_from_release_builds_only() {
    let features = BuildFeaturesSection {
        input_maps: false,
        ..BuildFeaturesSection::default()
    };
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release)
            .iter()
            .any(|f| f == "input-maps")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev)
        .iter()
        .any(|f| f == "input-maps"));
}

#[test]
fn lockfree_handles_knob_strips_the_feature_from_release_builds_only() {
    let features = BuildFeaturesSection {
        lockfree_handles: false,
        ..BuildFeaturesSection::default()
    };
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release)
            .iter()
            .any(|f| f == "lockfree-handles")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev)
        .iter()
        .any(|f| f == "lockfree-handles"));
}

#[test]
fn concurrent_assets_knob_strips_the_feature_from_release_builds_only() {
    let features = BuildFeaturesSection {
        concurrent_assets: false,
        ..BuildFeaturesSection::default()
    };
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release)
            .iter()
            .any(|f| f == "concurrent-registry")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev)
        .iter()
        .any(|f| f == "concurrent-registry"));
}

#[test]
fn audio_vorbis_knob_strips_the_feature_from_release_builds_only() {
    let features = BuildFeaturesSection {
        audio_vorbis: false,
        ..BuildFeaturesSection::default()
    };
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release)
            .iter()
            .any(|f| f == "audio-vorbis")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev)
        .iter()
        .any(|f| f == "audio-vorbis"));
}

#[test]
fn audio_wav_knob_strips_the_feature_from_release_builds_only() {
    let features = BuildFeaturesSection {
        audio_wav: false,
        ..BuildFeaturesSection::default()
    };
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release)
            .iter()
            .any(|f| f == "audio-wav")
    );
    assert!(build_features_cargo_features(&features, BuildProfile::Dev)
        .iter()
        .any(|f| f == "audio-wav"));
}

#[test]
fn the_two_audio_decoder_knobs_are_independent() {
    // A synthesis-only game may still want WAV for a one-shot, or Vorbis for
    // music and nothing else. Neither knob may drag the other.
    let vorbis_only = BuildFeaturesSection {
        audio_wav: false,
        ..BuildFeaturesSection::default()
    };
    let release = build_features_cargo_features(&vorbis_only, BuildProfile::Release);
    assert!(release.iter().any(|f| f == "audio-vorbis"));
    assert!(!release.iter().any(|f| f == "audio-wav"));

    let wav_only = BuildFeaturesSection {
        audio_vorbis: false,
        ..BuildFeaturesSection::default()
    };
    let release = build_features_cargo_features(&wav_only, BuildProfile::Release);
    assert!(release.iter().any(|f| f == "audio-wav"));
    assert!(!release.iter().any(|f| f == "audio-vorbis"));
}

#[test]
fn gamepad_knob_does_not_reactivate_the_action_map_layer() {
    // `gamepad` forwards acacia-input's `gilrs` by name. Forwarding its
    // `default` instead would drag `action-maps` back in behind
    // `input_maps = false`, which is unrepresentable in the feature list.
    let features = BuildFeaturesSection {
        input_maps: false,
        gamepad: true,
        ..BuildFeaturesSection::default()
    };
    let release = build_features_cargo_features(&features, BuildProfile::Release);
    assert!(release.iter().any(|f| f == "gamepad"));
    assert!(!release.iter().any(|f| f == "input-maps"));
}

#[test]
fn hot_reload_is_not_a_global_build_feature() {
    let features = BuildFeaturesSection {
        hot_reload: false,
        ..BuildFeaturesSection::default()
    };
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release)
            .iter()
            .any(|f| f == "hot-reload")
    );
    assert!(!build_features_cargo_features(&features, BuildProfile::Dev)
        .iter()
        .any(|f| f == "hot-reload"));
    let defaults = BuildFeaturesSection::default();
    assert!(
        !build_features_cargo_features(&defaults, BuildProfile::Release)
            .iter()
            .any(|f| f == "hot-reload")
    );
}

#[test]
fn dynamic_plugin_features_follow_actual_dev_outputs() {
    assert!(dynamic_plugin_cargo_features(false, BuildProfile::Dev, true).is_empty());
    assert_eq!(
        dynamic_plugin_cargo_features(true, BuildProfile::Dev, true),
        ["native-plugin-dylib", "hot-reload"]
    );
    assert_eq!(
        dynamic_plugin_cargo_features(true, BuildProfile::Dev, false),
        ["native-plugin-dylib"]
    );
    assert_eq!(
        dynamic_plugin_cargo_features(true, BuildProfile::Release, true),
        ["native-plugin-dylib"]
    );
}

#[test]
fn tracing_level_knob_maps_only_sub_info_levels_to_features() {
    use acacia_project::manifest::TracingLevel;

    let with_level = |level: TracingLevel| BuildFeaturesSection {
        tracing_level: level,
        ..BuildFeaturesSection::default()
    };
    let tracing_features = |level: TracingLevel, profile: BuildProfile| {
        build_features_cargo_features(&with_level(level), profile)
            .into_iter()
            .filter(|f| f.starts_with("tracing-max-"))
            .collect::<Vec<_>>()
    };

    // Sub-info levels tighten the workspace release_max_level_info pin.
    assert_eq!(
        tracing_features(TracingLevel::Off, BuildProfile::Release),
        vec!["tracing-max-off".to_string()]
    );
    assert_eq!(
        tracing_features(TracingLevel::Error, BuildProfile::Release),
        vec!["tracing-max-error".to_string()]
    );
    assert_eq!(
        tracing_features(TracingLevel::Warn, BuildProfile::Release),
        vec!["tracing-max-warn".to_string()]
    );
    // Levels at or above the workspace pin are inert: no feature, so the
    // default (trace) build's compile inputs are untouched.
    for level in [TracingLevel::Info, TracingLevel::Debug, TracingLevel::Trace] {
        assert!(tracing_features(level, BuildProfile::Release).is_empty());
    }
    // Dev builds never pass a ceiling: debug_assertions builds ignore
    // release_max_level_* anyway and dev logging stays fully verbose.
    for level in [TracingLevel::Off, TracingLevel::Warn, TracingLevel::Trace] {
        assert!(tracing_features(level, BuildProfile::Dev).is_empty());
    }
}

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
fn dedicated_server_keeps_explicit_csharp_scripting() {
    let packages = acacia_engine_packages::resolve_engine_packages([
        "acacia-script-cs",
        "acacia-networking",
        "acacia-http",
    ])
    .unwrap();

    let features = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);

    assert!(features.contains(&"server".to_string()));
    assert!(features.contains(&"scripting".to_string()));
    assert!(features.contains(&"acacia-networking".to_string()));
    assert!(features.contains(&"internal-server-http".to_string()));
}

#[test]
fn server_runtime_features_keep_terrain_and_cloth_simulation() {
    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-terrain3d", "acacia-cloth"])
            .unwrap();

    let features = runtime_cargo_features_for_build(&packages, true, TargetPlatform::Linux);

    assert!(features.contains(&"internal-server-terrain".to_string()));
    assert!(features.contains(&"internal-server-cloth".to_string()));
    assert!(features.contains(&"acacia-physics3d".to_string()));
    assert!(!features.contains(&"acacia-rendering".to_string()));
    assert!(!features.contains(&"acacia-rendering3d".to_string()));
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
        let package_features = acacia_engine_packages::runtime_cargo_features_for_package(package);
        if package_features.len() != 1 {
            continue;
        }
        let native_enabled = runtime_features.contains(&package_features[0].to_string());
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
        "acacia-physics2d",
        "acacia-networking",
    ])
    .unwrap();

    assert_managed_defines_match_native_runtime_packages(&packages, true);
    let defines = managed_engine_package_defines_for_build(&packages, true);
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING"));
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
fn metadata_extraction_failure_preserves_the_last_complete_five_artifact_set() {
    let dir = tempfile::tempdir().unwrap();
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

    assert!(second.try_lock().is_err());
    drop(first);
    second.try_lock().unwrap();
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
