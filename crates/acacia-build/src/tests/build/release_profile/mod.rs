use super::*;
use acacia_asset::RuntimeRole;

#[test]
fn build_std_emits_only_the_unstable_cargo_env() {
    let mut release = BuildReleaseSection::default();
    assert!(release_build_std_env(&release, BuildHostKind::Std).is_empty());

    release.build_std = true;
    assert_eq!(
        release_build_std_env(&release, BuildHostKind::Std),
        vec![("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort".to_string())]
    );

    release.optimize_for_size = true;
    release.toolchain = Some("nightly".to_string());
    assert_eq!(
        release_build_std_env(&release, BuildHostKind::Std),
        vec![
            ("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort".to_string()),
            ("CARGO_UNSTABLE_BUILD_STD_FEATURES", "optimize_for_size".to_string(),),
            ("RUSTUP_TOOLCHAIN", "nightly".to_string()),
        ]
    );
}

#[test]
fn no_std_hosts_build_core_and_alloc_only() {
    let release = BuildReleaseSection {
        build_std: true,
        ..BuildReleaseSection::default()
    };
    assert_eq!(
        release_build_std_env(&release, BuildHostKind::NoStd),
        vec![("CARGO_UNSTABLE_BUILD_STD", "core,alloc".to_string())]
    );
}

#[test]
fn target_rustflags_key_matches_cargos_spelling() {
    assert_eq!(
        target_rustflags_key("x86_64-unknown-linux-gnu"),
        "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS"
    );
    assert_eq!(
        target_rustflags_key("aarch64-apple-darwin"),
        "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS"
    );
}

#[test]
fn bare_rustflags_keep_linkme_sections() {
    let target = ResolvedBuildTarget {
        platform: TargetPlatform::Bare,
        triple: "aarch64-unknown-none".to_string(),
        architecture: "aarch64".to_string(),
    };
    let target_key = target_rustflags_key(&target.triple);
    let mut command = Command::new("cargo");
    command.env(&target_key, "-C target-feature=+strict-align");
    apply_target_rustflags(&target, false, &mut command);
    let rustflags = command
        .get_envs()
        .find(|(key, _)| *key == OsStr::new(&target_key))
        .and_then(|(_, value)| value)
        .expect("bare target rustflags are set")
        .to_string_lossy();
    assert_eq!(
        rustflags,
        "-C target-feature=+strict-align -C link-arg=-znostart-stop-gc"
    );

    let non_bare_target = ResolvedBuildTarget {
        platform: TargetPlatform::Linux,
        ..target
    };
    let mut non_bare_command = Command::new("cargo");
    apply_target_rustflags(&non_bare_target, false, &mut non_bare_command);
    assert!(
        !non_bare_command
            .get_envs()
            .any(|(key, _)| key == OsStr::new(&target_key))
    );
}

#[cfg(feature = "acacia-audio")]
#[test]
fn web_worklet_appends_wasm_atomics_rustflags() {
    let target = ResolvedBuildTarget {
        platform: TargetPlatform::Web,
        triple: "wasm32-unknown-unknown".to_string(),
        architecture: "wasm32".to_string(),
    };
    let target_key = target_rustflags_key(&target.triple);
    assert_eq!(target_key, "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS");
    let baseline = "-C target-cpu=generic";

    let mut disabled_command = Command::new("cargo");
    disabled_command.env(&target_key, baseline);
    apply_target_rustflags(&target, false, &mut disabled_command);
    assert_eq!(command_env(&disabled_command, &target_key).as_deref(), Some(baseline));

    let mut enabled_command = Command::new("cargo");
    enabled_command.env(&target_key, baseline);
    enabled_command.env_remove("CARGO_ENCODED_RUSTFLAGS");
    enabled_command.env_remove("RUSTFLAGS");
    apply_target_rustflags(&target, true, &mut enabled_command);
    assert_eq!(
        command_env(&enabled_command, &target_key).as_deref(),
        Some(
            "-C target-cpu=generic -C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=2147483648 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base"
        )
    );

    let native_target = ResolvedBuildTarget {
        platform: TargetPlatform::Linux,
        triple: "x86_64-unknown-linux-gnu".to_string(),
        architecture: "x86_64".to_string(),
    };
    let native_key = target_rustflags_key(&native_target.triple);
    let mut native_command = Command::new("cargo");
    native_command.env(&native_key, baseline);
    apply_target_rustflags(&native_target, true, &mut native_command);
    assert_eq!(command_env(&native_command, &native_key).as_deref(), Some(baseline));
}

#[test]
fn worklet_c_dependencies_keep_inherited_flags_and_enable_shared_memory() {
    for (platform, enabled, expected) in [
        (TargetPlatform::Web, true, "-O2 -matomics -mbulk-memory"),
        (TargetPlatform::Web, false, "-O2"),
        (TargetPlatform::Linux, true, "-O2"),
    ] {
        let triple = if platform == TargetPlatform::Web {
            "wasm32-unknown-unknown"
        } else {
            "x86_64-unknown-linux-gnu"
        };
        let target = ResolvedBuildTarget {
            platform,
            triple: triple.to_string(),
            architecture: triple.split('-').next().unwrap().to_string(),
        };
        let mut command = Command::new("cargo");
        for variable in ["CFLAGS", "CXXFLAGS"] {
            command.env(variable, "-g0");
            command.env(format!("HOST_{variable}"), "-O1");
            command.env(
                format!("{variable}_{}", triple.replace('-', "_")),
                "-fno-strict-aliasing",
            );
            command.env(format!("{variable}_{triple}"), "-O2");
        }
        apply_target_rustflags(&target, enabled, &mut command);
        for variable in ["CFLAGS", "CXXFLAGS"] {
            assert_eq!(command_env(&command, variable).as_deref(), Some("-g0"));
            assert_eq!(
                command_env(&command, &format!("HOST_{variable}")).as_deref(),
                Some("-O1")
            );
            assert_eq!(
                command_env(&command, &format!("{variable}_{}", triple.replace('-', "_"))).as_deref(),
                Some("-fno-strict-aliasing")
            );
            assert_eq!(
                command_env(&command, &format!("{variable}_{triple}")).as_deref(),
                Some(expected)
            );
        }
    }
}

#[cfg(feature = "acacia-audio")]
#[test]
fn web_worklet_moves_global_rustflags_to_the_wasm_target() {
    let target = ResolvedBuildTarget {
        platform: TargetPlatform::Web,
        triple: "wasm32-unknown-unknown".to_string(),
        architecture: "wasm32".to_string(),
    };
    let target_key = target_rustflags_key(&target.triple);

    let mut encoded_command = Command::new("cargo");
    encoded_command.env(&target_key, "-C debuginfo=0");
    encoded_command.env("CARGO_ENCODED_RUSTFLAGS", "-C\x1ftarget-cpu=generic");
    encoded_command.env("RUSTFLAGS", "-C target-cpu=ignored");
    apply_target_rustflags(&target, true, &mut encoded_command);
    assert_eq!(
        command_env(&encoded_command, &target_key).as_deref(),
        Some(
            "-C debuginfo=0 -C target-cpu=generic -C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=2147483648 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base"
        )
    );
    assert_eq!(command_env(&encoded_command, "CARGO_ENCODED_RUSTFLAGS"), None);
    assert_eq!(command_env(&encoded_command, "RUSTFLAGS"), None);

    let mut plain_command = Command::new("cargo");
    plain_command.env_remove(&target_key);
    plain_command.env_remove("CARGO_ENCODED_RUSTFLAGS");
    plain_command.env("RUSTFLAGS", "-C target-cpu=mvp");
    apply_target_rustflags(&target, true, &mut plain_command);
    assert_eq!(
        command_env(&plain_command, &target_key).as_deref(),
        Some(
            "-C target-cpu=mvp -C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=2147483648 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base"
        )
    );
    assert_eq!(command_env(&plain_command, "RUSTFLAGS"), None);
}

fn command_env(command: &Command, key: &str) -> Option<String> {
    command
        .get_envs()
        .find(|(name, _)| *name == OsStr::new(key))
        .and_then(|(_, value)| value)
        .map(|value| value.to_string_lossy().into_owned())
}

#[test]
fn build_std_size_knobs_require_build_std() {
    let size_optimized = BuildReleaseSection {
        optimize_for_size: true,
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(&size_optimized, false, |_| Ok(true)).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::OptimizeForSizeRequiresBuildStd
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn web_worklet_requires_build_std() {
    let release = BuildReleaseSection {
        toolchain: Some("nightly".to_string()),
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(&release, true, |_| {
        panic!("invalid worklet settings must fail before probing rustc")
    })
    .unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::WebWorkletNightlyRequired {
                        toolchain: Some(toolchain),
                        probe_error: None,
                    } if toolchain == "nightly"
                )
        ),
        "unexpected error: {error:?}"
    );
    assert!(
        error.to_string().contains(
            "requires `build_std = true` and a nightly Rust toolchain with rust-src, \
             and this build uses the configured toolchain `nightly`. "
        ),
        "{error}"
    );
}

#[test]
fn web_worklet_requires_an_explicit_nightly_toolchain() {
    let missing = BuildReleaseSection {
        build_std: true,
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(&missing, true, |_| {
        panic!("a missing worklet toolchain must fail before probing rustc")
    })
    .unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::WebWorkletNightlyRequired { toolchain: None, probe_error: None }
                )
        ),
        "unexpected error: {error:?}"
    );
    assert!(
        error.to_string().contains(
            "requires `build_std = true` and a nightly Rust toolchain with rust-src, \
             and this build uses the inherited repository toolchain. "
        ),
        "{error}"
    );

    let stable = BuildReleaseSection {
        build_std: true,
        toolchain: Some("stable".to_string()),
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(&stable, true, |toolchain| {
        assert_eq!(toolchain, Some("stable"));
        Ok(false)
    })
    .unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::WebWorkletNightlyRequired {
                        toolchain: Some(toolchain),
                        probe_error: None,
                    } if toolchain == "stable"
                )
        ),
        "unexpected error: {error:?}"
    );
    assert!(
        error.to_string().contains(
            "requires `build_std = true` and a nightly Rust toolchain with rust-src, \
             and this build uses the configured toolchain `stable`. "
        ),
        "{error}"
    );
}

#[test]
fn web_worklet_accepts_an_explicit_nightly_toolchain() {
    let release = BuildReleaseSection {
        build_std: true,
        toolchain: Some("nightly".to_string()),
        ..BuildReleaseSection::default()
    };
    validate_release_build_config_with_probe(&release, true, |toolchain| {
        assert_eq!(toolchain, Some("nightly"));
        Ok(true)
    })
    .expect("nightly build-std satisfies the worklet requirements");
}

#[test]
fn build_std_rejects_a_toolchain_without_unstable_flag_support() {
    let release = BuildReleaseSection {
        build_std: true,
        toolchain: Some("stable".to_string()),
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(&release, false, |toolchain| {
        assert_eq!(toolchain, Some("stable"));
        Ok(false)
    })
    .unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::BuildStdRequiresUnstableRustc {
                        toolchain,
                        probe_error: None,
                    } if toolchain.as_deref() == Some("stable")
                )
        ),
        "unexpected error: {error:?}"
    );
}
mod control;

#[test]
fn no_std_panic_strategy_is_owned_by_the_project_profile() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = 'panic-profile'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    acacia_project::cargo_workspace::write_default(project.path(), &[]).unwrap();
    let context = BuildContext::new(
        project.path(),
        BuildProfile::Release,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let error = validate_project_panic(&context, BuildHostKind::NoStd, "bare").unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::NoStdPanicMustAbort {
                        host_profile,
                        cargo_profile: "release",
                    } if host_profile == "bare"
                )
        ),
        "unexpected error: {error:?}"
    );
    let mut cargo = acacia_project::cargo_workspace::load(project.path()).unwrap();
    cargo["profile"]["release"]["panic"] = "abort".into();
    std::fs::write(project.path().join("Cargo.toml"), toml::to_string(&cargo).unwrap()).unwrap();
    validate_project_panic(&context, BuildHostKind::NoStd, "bare").unwrap();
}
