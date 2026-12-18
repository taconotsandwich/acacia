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
        Err(BuildError::BareHostUnsupported)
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
    let ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    write_runtime_build_receipt(
        &ctx,
        "acacia-runtime",
        "build",
        Some("acacia-core,acacia-networking,server"),
    )
        .unwrap();

    let encoded = std::fs::read_to_string(ctx.paths.product_dir().join(RUNTIME_BUILD_RECEIPT)).unwrap();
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

    remove_runtime_build_receipt(ctx.paths.product_dir()).unwrap();
    assert!(!ctx.paths.product_dir().join(RUNTIME_BUILD_RECEIPT).exists());
}

#[test]
fn runtime_build_receipt_refuses_an_unsupported_version() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        "[project]\nname = \"receipt\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    write_runtime_build_receipt(&ctx, "acacia-runtime", "build", None).unwrap();
    let encoded = std::fs::read_to_string(ctx.paths.product_dir().join(RUNTIME_BUILD_RECEIPT)).unwrap();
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
fn dev_and_release_select_the_same_runtime_capabilities() {
    let defaults = BuildFeaturesSection::default();
    let trimmed = BuildFeaturesSection {
        runtime_codecs: false,
        gamepad: false,
        parallel: false,
        input_maps: false,
        lockfree_handles: false,
        concurrent_assets: false,
        audio_vorbis: false,
        audio_wav: false,
        audio_flac: false,
        audio_mp3: false,
        audio_opus: false,
        audio_qoa: false,
        audio_convolution: false,
        audio_analysis: false,
        audio_hrtf: true,
        audio_jack: true,
        ..BuildFeaturesSection::default()
    };

    let mut default_features = defaults.runtime_cargo_features();
    default_features.push("gamepad");
    for (settings, expected) in [
        (defaults, default_features),
        (
            trimmed,
            vec![
                "platform-accessibility",
                "linux-x11",
                "linux-wayland",
                "linux-decorations",
                "async-loading",
                "submit-validation",
                "audio-hrtf",
                "audio-jack",
            ],
        ),
    ] {
        assert_eq!(
            build_features_cargo_features(&settings, BuildProfile::Release, TargetPlatform::Linux),
            expected
        );
        let mut dev = expected;
        dev.extend(["env-filter", "profiler", "remote-inspection"]);
        assert_eq!(
            build_features_cargo_features(&settings, BuildProfile::Dev, TargetPlatform::Linux),
            dev
        );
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
fn gamepad_knob_does_not_reactivate_the_action_map_layer() {
    // `gamepad` forwards acacia-input's `gilrs` by name. Forwarding its
    // `default` instead would drag `action-maps` back in behind
    // `input_maps = false`, which is unrepresentable in the feature list.
    let features = BuildFeaturesSection {
        input_maps: false,
        gamepad: true,
        ..BuildFeaturesSection::default()
    };
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        let cargo_features = build_features_cargo_features(&features, profile, TargetPlatform::MacOS);
        assert!(cargo_features.iter().any(|f| f == "gamepad"));
        assert!(!cargo_features.iter().any(|f| f == "input-maps"));
    }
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

    let ctx = BuildContext::new(&project_dir, BuildProfile::Dev, host, RuntimeRole::Client, None).unwrap();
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
        acacia_paths::engine_source_root()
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
    let mut ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    ctx.managed_tool_source = acacia_paths::ManagedToolSource::Checkout;
    ctx.process_cancellation = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)));
    let err = super::managed_weaver::ensure_weaver_dll(&ctx).unwrap_err();
    assert!(matches!(
        err,
        BuildError::Process(ref proc_err) if proc_err.kind == acacia_process_supervisor::ProcessRunErrorKind::Canceled
    ));
}

/// A build whose managed tools come from `source`, with a checkout weaver in
/// its own engine output root and every `dotnet` run canceled.
fn weaver_context(project: &Path, source: acacia_paths::ManagedToolSource) -> (BuildContext, PathBuf) {
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"weaver-source\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut ctx = BuildContext::new(
        project,
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    ctx.engine_output_root = project.join("engine-output");
    let checkout_weaver = acacia_scripting_build::WHOLE_ENGINE
        .output_root(&ctx.engine_output_root)
        .join("bin/Acacia.Weaver/Release/net10.0/Acacia.Weaver.dll");
    std::fs::create_dir_all(checkout_weaver.parent().unwrap()).unwrap();
    std::fs::write(&checkout_weaver, b"checkout weaver").unwrap();
    ctx.managed_tool_source = source;
    ctx.process_cancellation = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)));
    (ctx, checkout_weaver)
}

#[test]
fn a_prebuilt_weaver_is_used_as_it_is_and_never_built() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("tree/lib/dotnet");
    let explicit = dir.path().join("engine-dir");
    for prebuilt in [&installed, &explicit] {
        std::fs::create_dir_all(prebuilt).unwrap();
        std::fs::write(prebuilt.join("Acacia.Weaver.dll"), b"prebuilt weaver").unwrap();
    }
    for (source, prebuilt) in [
        (acacia_paths::ManagedToolSource::Install(installed.clone()), &installed),
        (acacia_paths::ManagedToolSource::EngineDir(explicit.clone()), &explicit),
    ] {
        let (ctx, _) = weaver_context(dir.path(), source);
        super::managed_weaver::ensure_weaver_dll(&ctx).expect("a prebuilt weaver source runs no dotnet build");
        assert_eq!(
            super::managed::resolve_weaver_dll(&ctx).unwrap(),
            prebuilt.join("Acacia.Weaver.dll")
        );
    }
}

#[test]
fn an_install_without_a_weaver_never_reads_the_checkouts() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("tree/lib/dotnet");
    std::fs::create_dir_all(&installed).unwrap();
    let (ctx, _) = weaver_context(dir.path(), acacia_paths::ManagedToolSource::Install(installed));

    let Err(BuildError::ManagedBuild(error)) = super::managed::resolve_weaver_dll(&ctx) else {
        panic!("an install without a weaver resolved one");
    };
    assert!(
        matches!(*error, crate::error::ManagedBuildError::WeaverRequired),
        "{error}"
    );
}

#[test]
fn a_checkout_weaves_with_its_whole_engine_build() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, checkout_weaver) = weaver_context(dir.path(), acacia_paths::ManagedToolSource::Checkout);

    assert_eq!(super::managed::resolve_weaver_dll(&ctx).unwrap(), checkout_weaver);
}
