#[test]
fn step4_compile_runtime_uses_expected_cargo_targets() {
    for target in [
        TargetPlatform::Linux,
        TargetPlatform::SteamOS,
        TargetPlatform::Fedora,
        TargetPlatform::Ubuntu,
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
    assert_eq!(
        runtime_cargo_target_args(TargetPlatform::Web).unwrap(),
        vec!["--lib"]
    );
    assert!(matches!(
        runtime_cargo_target_args(TargetPlatform::Bare),
        Err(CliError::BareHostPending)
    ));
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
    std::fs::write(
        dir.path().join("acacia.toml"),
        "[project]\nname = \"receipt\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    ).unwrap();
    let ctx = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::detect_host()).unwrap();
    write_runtime_build_receipt(
        &ctx,
        "acacia-runtime",
        "build",
        Some("acacia-core,acacia-networking,server"),
    )
        .unwrap();

    let encoded = std::fs::read_to_string(ctx.build_dir.join(RUNTIME_BUILD_RECEIPT)).unwrap();
    let receipt: RuntimeBuildReceipt = toml::from_str(&encoded).unwrap();
    assert_eq!(
        receipt,
        RuntimeBuildReceipt {
            engine_identity: ctx.engine_identity.clone(),
            version: RUNTIME_BUILD_RECEIPT_VERSION,
            package: "acacia-runtime".to_string(),
            subcommand: "build".to_string(),
            locked: true,
            default_features: false,
            cargo_features: Some("acacia-core,acacia-networking,server".to_string()),
        }
    );

    remove_runtime_build_receipt(&ctx.build_dir).unwrap();
    assert!(!ctx.build_dir.join(RUNTIME_BUILD_RECEIPT).exists());
}

#[test]
fn runtime_build_receipt_refuses_an_unsupported_version() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        "[project]\nname = \"receipt\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let ctx =
        BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::detect_host()).unwrap();
    write_runtime_build_receipt(&ctx, "acacia-runtime", "build", None).unwrap();
    let encoded = std::fs::read_to_string(ctx.build_dir.join(RUNTIME_BUILD_RECEIPT)).unwrap();
    let mut receipt: toml::Table = toml::from_str(&encoded).unwrap();
    let unsupported = RUNTIME_BUILD_RECEIPT_VERSION + 1;
    receipt.insert("version".to_string(), i64::from(unsupported).into());

    let error = toml::from_str::<RuntimeBuildReceipt>(&receipt.to_string()).unwrap_err();
    let expected = format!(
        "runtime build receipt: unsupported version {unsupported}; expected {RUNTIME_BUILD_RECEIPT_VERSION}"
    );
    assert!(error.to_string().contains(&expected), "{error}");
}

#[test]
fn desktop_tools_link_the_wgpu_alternative_and_players_do_not() {
    for target in [
        TargetPlatform::MacOS,
        TargetPlatform::Linux,
        TargetPlatform::Windows,
    ] {
        assert_eq!(
            graphics_backend_cargo_feature(target, ProjectKind::Tool),
            Some("wgpu-alternative")
        );
        assert_eq!(
            graphics_backend_cargo_feature(target, ProjectKind::Runtime),
            None
        );
    }
    assert_eq!(
        graphics_backend_cargo_feature(TargetPlatform::Web, ProjectKind::Runtime),
        None
    );
}

#[test]
fn build_features_default_keeps_runtime_knobs_without_plugin_transport() {
    let features = BuildFeaturesSection::default();
    let release = vec![
        "platform-accessibility".to_string(),
        "linux-x11".to_string(),
        "linux-wayland".to_string(),
        "linux-decorations".to_string(),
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
        "audio-flac".to_string(),
        "audio-mp3".to_string(),
        "audio-opus".to_string(),
        "audio-qoa".to_string(),
        "audio-convolution".to_string(),
        "audio-analysis".to_string(),
    ];
    assert_eq!(
        build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS),
        release
    );
    let mut dev = release;
    dev.push("env-filter".to_string());
    dev.push("profiler".to_string());
    dev.push("remote-inspection".to_string());
    assert_eq!(
        build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS),
        dev
    );
}

#[test]
fn platform_accessibility_can_be_disabled_in_every_profile() {
    let features = BuildFeaturesSection {
        platform_accessibility: false,
        ..BuildFeaturesSection::default()
    };
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        assert!(!build_features_cargo_features(&features, profile, TargetPlatform::MacOS)
            .iter()
            .any(|feature| feature == "platform-accessibility"));
    }
}

#[test]
fn async_loading_knob_controls_the_runtime_in_every_profile() {
    let enabled = BuildFeaturesSection::default();
    let disabled = BuildFeaturesSection {
        async_loading: false,
        ..BuildFeaturesSection::default()
    };
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        assert!(build_features_cargo_features(&enabled, profile, TargetPlatform::MacOS)
            .iter()
            .any(|feature| feature == "async-loading"));
        assert!(!build_features_cargo_features(&disabled, profile, TargetPlatform::MacOS)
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
        assert!(build_features_cargo_features(&enabled, profile, TargetPlatform::MacOS)
            .iter()
            .any(|feature| feature == "submit-validation"));
        assert!(!build_features_cargo_features(&disabled, profile, TargetPlatform::MacOS)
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
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "env-filter")
    );
    assert!(build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
        .iter()
        .any(|f| f == "env-filter"));
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "remote-inspection")
    );
    assert!(build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
        .iter()
        .any(|f| f == "remote-inspection"));
}

#[test]
fn profiler_is_dev_only_and_never_a_release_feature() {
    let features = BuildFeaturesSection::default();
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "profiler")
    );
    assert!(
        build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "profiler")
    );
}

#[test]
fn runtime_codecs_knob_strips_the_feature_from_release_builds_only() {
    let features = BuildFeaturesSection {
        runtime_codecs: false,
        ..BuildFeaturesSection::default()
    };
    // Shipped release graph drops the codec feature.
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "runtime-codecs")
    );
    // Dev builds read loose source images, so they always keep codecs.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
        .iter()
        .any(|f| f == "runtime-codecs"));
}

#[test]
fn gamepad_knob_strips_the_feature_from_release_builds_only() {
    let features = BuildFeaturesSection {
        gamepad: false,
        ..BuildFeaturesSection::default()
    };
    assert!(
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "gamepad")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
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
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "parallel")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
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
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "input-maps")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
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
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "lockfree-handles")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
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
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "concurrent-registry")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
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
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "audio-vorbis")
    );
    // Dev builds stay full-surface so a dev game behaves like a plain cargo
    // build of the runtime.
    assert!(build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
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
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "audio-wav")
    );
    assert!(build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
        .iter()
        .any(|f| f == "audio-wav"));
}

#[test]
fn audio_codecs_and_convolution_can_be_removed_from_release_builds() {
    let features = BuildFeaturesSection {
        audio_flac: false, audio_mp3: false, audio_opus: false, audio_qoa: false, audio_convolution: false, audio_analysis: false,
        ..Default::default()
    };
    let release = build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS);
    let dev = build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS);
    let defaults = build_features_cargo_features(&BuildFeaturesSection::default(), BuildProfile::Release, TargetPlatform::MacOS);
    for feature in ["audio-flac", "audio-mp3", "audio-opus", "audio-qoa", "audio-convolution", "audio-analysis"] {
        assert!(!release.iter().any(|f| f == feature));
        assert!(dev.iter().any(|f| f == feature));
        assert!(defaults.iter().any(|f| f == feature));
    }
}

#[test]
fn audio_hrtf_is_an_explicit_opt_in_for_all_profiles() {
    let enabled = BuildFeaturesSection { audio_hrtf: true, ..Default::default() };
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        assert!(build_features_cargo_features(&enabled, profile, TargetPlatform::MacOS).iter().any(|feature| feature == "audio-hrtf"));
        assert!(!build_features_cargo_features(&BuildFeaturesSection::default(), profile, TargetPlatform::MacOS).iter().any(|feature| feature == "audio-hrtf"));
    }
}

#[test]
fn physics3d_parallel_is_an_explicit_opt_in_for_all_profiles() {
    let enabled = BuildFeaturesSection {
        physics3d_parallel: true,
        ..Default::default()
    };
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        assert!(
            build_features_cargo_features(&enabled, profile, TargetPlatform::MacOS)
                .iter()
                .any(|feature| feature == "physics3d-parallel")
        );
        assert!(
            !build_features_cargo_features(
                &BuildFeaturesSection::default(),
                profile,
                TargetPlatform::MacOS
            )
            .iter()
            .any(|feature| feature == "physics3d-parallel")
        );
    }
}

#[test]
fn the_two_audio_decoder_knobs_are_independent() {
    // A synthesis-only game may still want WAV for a one-shot, or Vorbis for
    // music and nothing else. Neither knob may drag the other.
    let vorbis_only = BuildFeaturesSection {
        audio_wav: false,
        ..BuildFeaturesSection::default()
    };
    let release = build_features_cargo_features(&vorbis_only, BuildProfile::Release, TargetPlatform::MacOS);
    assert!(release.iter().any(|f| f == "audio-vorbis"));
    assert!(!release.iter().any(|f| f == "audio-wav"));

    let wav_only = BuildFeaturesSection {
        audio_vorbis: false,
        ..BuildFeaturesSection::default()
    };
    let release = build_features_cargo_features(&wav_only, BuildProfile::Release, TargetPlatform::MacOS);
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
    let release = build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS);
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
        !build_features_cargo_features(&features, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "hot-reload")
    );
    assert!(!build_features_cargo_features(&features, BuildProfile::Dev, TargetPlatform::MacOS)
        .iter()
        .any(|f| f == "hot-reload"));
    let defaults = BuildFeaturesSection::default();
    assert!(
        !build_features_cargo_features(&defaults, BuildProfile::Release, TargetPlatform::MacOS)
            .iter()
            .any(|f| f == "hot-reload")
    );
}

#[test]
fn dylib_plugin_mode_follows_shipped_libraries_profile_and_reload() {
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        for hot_reload in [false, true] {
            let mode = DylibPluginMode::new(false, profile, hot_reload);
            assert_eq!(mode, DylibPluginMode::NoLibraries, "{profile:?} {hot_reload}");
            assert!(mode.cargo_features().is_empty());
        }
    }
    let dev_reload = DylibPluginMode::new(true, BuildProfile::Dev, true);
    assert_eq!(dev_reload, DylibPluginMode::Reload);
    assert_eq!(dev_reload.cargo_features(), ["native-plugin-dylib", "hot-reload"]);
    for (profile, hot_reload) in [
        (BuildProfile::Dev, false),
        (BuildProfile::Release, false),
        (BuildProfile::Release, true),
    ] {
        let mode = DylibPluginMode::new(true, profile, hot_reload);
        assert_eq!(mode, DylibPluginMode::Load, "{profile:?} {hot_reload}");
        assert_eq!(mode.cargo_features(), ["native-plugin-dylib"]);
    }
}

#[test]
fn tracing_level_knob_maps_only_sub_info_levels_to_features() {
    use acacia_project::manifest::TracingLevel;

    let with_level = |level: TracingLevel| BuildFeaturesSection {
        tracing_level: level,
        ..BuildFeaturesSection::default()
    };
    let tracing_features = |level: TracingLevel, profile: BuildProfile| {
        build_features_cargo_features(&with_level(level), profile, TargetPlatform::MacOS)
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

#[cfg(feature = "scripting")]
#[test]
fn dev_csharp_build_uses_coreclr_and_builds_source_generator() {
    let Some(host) = TargetPlatform::detect_native_host() else {
        return;
    };
    let host_package = match host {
        TargetPlatform::Windows => "acacia-platform-windows",
        TargetPlatform::MacOS => "acacia-platform-macos",
        TargetPlatform::Linux => "acacia-platform-linux",
        TargetPlatform::SteamOS => "acacia-platform-steamos",
        TargetPlatform::Fedora => "acacia-platform-fedora",
        TargetPlatform::Ubuntu => "acacia-platform-ubuntu",
        _ => return,
    };
    let project = tempfile::tempdir().unwrap();
    let project_dir = project.path().join("coreclr-dev");
    acacia_project::scaffold::create_project_with_packages(
        &project_dir,
        "coreclr-dev",
        acacia_project::scaffold::PackageScaffoldOptions {
            engine_packages: vec![
                "acacia-script-cs".to_string(),
                "acacia-platform-build".to_string(),
                host_package.to_string(),
            ],
            skip_git_init: true,
            ..acacia_project::scaffold::PackageScaffoldOptions::default()
        },
    )
    .unwrap();

    let ctx = BuildContext::new(&project_dir, BuildProfile::Dev, host).unwrap();
    let output = step_compile_csharp(&ctx).unwrap();

    assert_eq!(output.host_mode, Some(ManagedHostMode::CoreClr));
    let entry = output.coreclr_entry_assembly.expect("CoreCLR entry assembly");
    assert!(output.scripts_dir.join(format!("{entry}.dll")).is_file());
    assert!(
        output
            .scripts_dir
            .join(format!("{entry}.runtimeconfig.json"))
            .is_file()
    );
    assert!(
        workspace_root()
            .join("target/dotnet/bin/Acacia.SourceGenerator/Release/netstandard2.0/Acacia.SourceGenerator.dll")
            .is_file()
    );
}

#[test]
fn ensure_weaver_dll_honors_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        "[project]\nname = \"weaver-cancel\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut ctx = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::detect_host()).unwrap();
    ctx.process_cancellation = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)));
    let err = super::managed_weaver::ensure_weaver_dll(&ctx).unwrap_err();
    assert!(matches!(
        err,
        CliError::Process(ref proc_err) if proc_err.kind == acacia_process_supervisor::ProcessRunErrorKind::Canceled
    ));
}
