use super::*;
use acacia_project::manifest::{Lto, OptLevel, PanicStrategy, StripMode};

#[test]
fn default_knobs_render_the_size_tuned_shipping_profile() {
    let toml = release_profile_tables_toml(&BuildReleaseSection::default());
    assert!(toml.starts_with("[profile.release]\n"));
    assert!(toml.contains("opt-level = \"s\"\n"));
    assert!(toml.contains("lto = \"fat\"\n"));
    assert!(toml.contains("codegen-units = 1\n"));
    assert!(toml.contains("strip = \"symbols\"\n"));
    assert!(toml.contains("panic = \"unwind\"\n"));
    assert!(!toml.contains("[profile.release.package."));
    // No stray dist table can ever come back out of this emitter.
    assert!(!toml.contains("dist"));
}

#[test]
fn overridden_knobs_render_cargo_syntax() {
    let release = BuildReleaseSection {
        opt_level: OptLevel::O3,
        lto: Lto::ThinLocal,
        strip: StripMode::None,
        panic: Some(PanicStrategy::Abort),
        ..BuildReleaseSection::default()
    };
    let toml = release_profile_tables_toml(&release);
    assert!(toml.contains("opt-level = 3\n"));
    assert!(toml.contains("lto = false\n"));
    assert!(toml.contains("strip = \"none\"\n"));
    assert!(toml.contains("panic = \"abort\"\n"));
    assert!(
        release_profile_cargo_env(&release, BuildHostKind::Std)
            .contains(&("CARGO_PROFILE_RELEASE_PANIC", "abort".to_string()))
    );
}

#[test]
fn default_knobs_inject_the_manifest_equal_env_overrides() {
    let env = release_profile_cargo_env(&BuildReleaseSection::default(), BuildHostKind::Std);
    assert_eq!(
        env,
        vec![
            ("CARGO_PROFILE_RELEASE_OPT_LEVEL", "s".to_string()),
            ("CARGO_PROFILE_RELEASE_LTO", "fat".to_string()),
            ("CARGO_PROFILE_RELEASE_STRIP", "symbols".to_string()),
            ("CARGO_PROFILE_RELEASE_PANIC", "unwind".to_string()),
        ]
    );
}

#[test]
fn no_std_hosts_force_abort_in_env_and_tables() {
    let release = BuildReleaseSection::default();
    assert!(
        release_profile_cargo_env(&release, BuildHostKind::NoStd)
            .contains(&("CARGO_PROFILE_RELEASE_PANIC", "abort".to_string()))
    );
    assert!(host_profile_tables_toml(&release, BuildHostKind::NoStd)
        .contains("[profile.release]\nopt-level = \"s\"\nlto = \"fat\"\ncodegen-units = 1\nstrip = \"symbols\"\npanic = \"abort\"\n"));
}

#[test]
fn build_std_emits_only_the_unstable_cargo_env() {
    let mut release = BuildReleaseSection::default();
    assert!(release_build_std_env(&release, BuildHostKind::Std).is_empty());

    release.build_std = true;
    assert_eq!(
        release_build_std_env(&release, BuildHostKind::Std),
        vec![("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort".to_string())]
    );

    // The panic strategy is a compiler flag, not a build-std feature, so
    // turning it on must leave this emission alone.
    release.panic_immediate_abort = true;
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
            (
                "CARGO_UNSTABLE_BUILD_STD_FEATURES",
                "optimize_for_size".to_string(),
            ),
            ("RUSTUP_TOOLCHAIN", "nightly".to_string()),
        ]
    );
    assert!(!release_profile_tables_toml(&release).contains("build-std"));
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
fn immediate_abort_panics_travel_as_encoded_rustflags() {
    fn bare(release: &BuildReleaseSection) -> Option<String> {
        release_encoded_rustflags(release, None, None)
    }

    assert_eq!(bare(&BuildReleaseSection::default()), None);
    // The strategy needs a rebuilt core, so the flag is pointless alone.
    let immediate_abort_only = BuildReleaseSection {
        panic_immediate_abort: true,
        ..BuildReleaseSection::default()
    };
    assert_eq!(bare(&immediate_abort_only), None);
    let build_std_only = BuildReleaseSection {
        build_std: true,
        ..BuildReleaseSection::default()
    };
    assert_eq!(bare(&build_std_only), None);

    let release = BuildReleaseSection {
        build_std: true,
        panic_immediate_abort: true,
        ..BuildReleaseSection::default()
    };
    assert_eq!(
        release_encoded_rustflags(&release, None, None).as_deref(),
        Some("-Zunstable-options\x1f-Cpanic=immediate-abort\x1f-Cforce-unwind-tables=no")
    );
    // Inherited flags keep their place ahead of ours.
    assert_eq!(
        release_encoded_rustflags(&release, None, Some("-C target-cpu=native")).as_deref(),
        Some(
            "-C\x1ftarget-cpu=native\x1f-Zunstable-options\x1f-Cpanic=immediate-abort\x1f-Cforce-unwind-tables=no"
        )
    );
    // An encoded flag carrying a space survives the round trip, and the
    // encoded form wins over `RUSTFLAGS` exactly as cargo resolves it.
    assert_eq!(
        release_encoded_rustflags(
            &release,
            Some("-C\x1flink-arg=-Wl,-dead_strip"),
            Some("-C target-cpu=native")
        )
        .as_deref(),
        Some(
            "-C\x1flink-arg=-Wl,-dead_strip\x1f-Zunstable-options\x1f-Cpanic=immediate-abort\x1f-Cforce-unwind-tables=no"
        )
    );
    // An exported-but-empty encoded value means "no inherited flags".
    assert_eq!(
        release_encoded_rustflags(&release, Some(""), Some("-C target-cpu=native")).as_deref(),
        Some("-Zunstable-options\x1f-Cpanic=immediate-abort\x1f-Cforce-unwind-tables=no")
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
    apply_release_rustflags(
        &BuildReleaseSection::default(),
        &target,
        false,
        &mut command,
    );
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
    apply_release_rustflags(
        &BuildReleaseSection::default(),
        &non_bare_target,
        false,
        &mut non_bare_command,
    );
    assert!(
        !non_bare_command
            .get_envs()
            .any(|(key, _)| key == OsStr::new(&target_key))
    );
}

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
    apply_release_rustflags(
        &BuildReleaseSection::default(),
        &target,
        false,
        &mut disabled_command,
    );
    assert_eq!(
        command_env(&disabled_command, &target_key).as_deref(),
        Some(baseline)
    );

    let mut enabled_command = Command::new("cargo");
    enabled_command.env(&target_key, baseline);
    enabled_command.env_remove("CARGO_ENCODED_RUSTFLAGS");
    enabled_command.env_remove("RUSTFLAGS");
    apply_release_rustflags(
        &BuildReleaseSection::default(),
        &target,
        true,
        &mut enabled_command,
    );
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
    apply_release_rustflags(
        &BuildReleaseSection::default(),
        &native_target,
        true,
        &mut native_command,
    );
    assert_eq!(
        command_env(&native_command, &native_key).as_deref(),
        Some(baseline)
    );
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
        apply_release_rustflags(
            &BuildReleaseSection::default(),
            &target,
            enabled,
            &mut command,
        );
        for variable in ["CFLAGS", "CXXFLAGS"] {
            assert_eq!(command_env(&command, variable).as_deref(), Some("-g0"));
            assert_eq!(
                command_env(&command, &format!("HOST_{variable}")).as_deref(),
                Some("-O1")
            );
            assert_eq!(
                command_env(
                    &command,
                    &format!("{variable}_{}", triple.replace('-', "_"))
                )
                .as_deref(),
                Some("-fno-strict-aliasing")
            );
            assert_eq!(
                command_env(&command, &format!("{variable}_{triple}")).as_deref(),
                Some(expected)
            );
        }
    }
}

#[test]
fn web_worklet_target_rustflags_keep_immediate_abort() {
    let release = BuildReleaseSection {
        build_std: true,
        panic_immediate_abort: true,
        ..BuildReleaseSection::default()
    };
    let target = ResolvedBuildTarget {
        platform: TargetPlatform::Web,
        triple: "wasm32-unknown-unknown".to_string(),
        architecture: "wasm32".to_string(),
    };
    let target_key = target_rustflags_key(&target.triple);
    let mut command = Command::new("cargo");
    command.env_remove(&target_key);
    command.env_remove("CARGO_ENCODED_RUSTFLAGS");
    command.env_remove("RUSTFLAGS");

    apply_release_rustflags(&release, &target, true, &mut command);

    assert_eq!(
        command_env(&command, &target_key).as_deref(),
        Some(
            "-C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=2147483648 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base -Zunstable-options -Cpanic=immediate-abort -Cforce-unwind-tables=no"
        )
    );
}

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
    apply_release_rustflags(
        &BuildReleaseSection::default(),
        &target,
        true,
        &mut encoded_command,
    );
    assert_eq!(
        command_env(&encoded_command, &target_key).as_deref(),
        Some(
            "-C debuginfo=0 -C target-cpu=generic -C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=2147483648 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base"
        )
    );
    assert_eq!(
        command_env(&encoded_command, "CARGO_ENCODED_RUSTFLAGS"),
        None
    );
    assert_eq!(command_env(&encoded_command, "RUSTFLAGS"), None);

    let mut plain_command = Command::new("cargo");
    plain_command.env_remove(&target_key);
    plain_command.env_remove("CARGO_ENCODED_RUSTFLAGS");
    plain_command.env("RUSTFLAGS", "-C target-cpu=mvp");
    apply_release_rustflags(
        &BuildReleaseSection::default(),
        &target,
        true,
        &mut plain_command,
    );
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
fn no_std_tables_pin_the_dev_profile_to_abort() {
    let toml = host_profile_tables_toml(&BuildReleaseSection::default(), BuildHostKind::NoStd);
    assert!(toml.contains("[profile.dev]\npanic = \"abort\"\n"));
    assert!(
        !release_profile_tables_toml(&BuildReleaseSection::default()).contains("[profile.dev]")
    );
}

#[test]
fn build_std_size_knobs_require_build_std() {
    let immediate_abort = BuildReleaseSection {
        panic_immediate_abort: true,
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(
        &immediate_abort,
        false,
        BuildHostKind::Std,
        "std",
        |_| Ok(true),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("both require `build_std = true`"));

    let size_optimized = BuildReleaseSection {
        optimize_for_size: true,
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(
        &size_optimized,
        false,
        BuildHostKind::Std,
        "std",
        |_| Ok(true),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("both require `build_std = true`"));
}

#[test]
fn web_worklet_requires_build_std() {
    let release = BuildReleaseSection {
        toolchain: Some("nightly".to_string()),
        ..BuildReleaseSection::default()
    };
    let error =
        validate_release_build_config_with_probe(&release, true, BuildHostKind::Std, "std", |_| {
            panic!("invalid worklet settings must fail before probing rustc")
        })
        .unwrap_err()
        .to_string();
    assert_web_worklet_requirements(&error);
}

#[test]
fn web_worklet_requires_an_explicit_nightly_toolchain() {
    let missing = BuildReleaseSection {
        build_std: true,
        ..BuildReleaseSection::default()
    };
    let error =
        validate_release_build_config_with_probe(&missing, true, BuildHostKind::Std, "std", |_| {
            panic!("a missing worklet toolchain must fail before probing rustc")
        })
        .unwrap_err()
        .to_string();
    assert_web_worklet_requirements(&error);

    let stable = BuildReleaseSection {
        build_std: true,
        toolchain: Some("stable".to_string()),
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(
        &stable,
        true,
        BuildHostKind::Std,
        "std",
        |toolchain| {
            assert_eq!(toolchain, Some("stable"));
            Ok(false)
        },
    )
    .unwrap_err()
    .to_string();
    assert_web_worklet_requirements(&error);
}

#[test]
fn web_worklet_accepts_an_explicit_nightly_toolchain() {
    let release = BuildReleaseSection {
        build_std: true,
        toolchain: Some("nightly".to_string()),
        ..BuildReleaseSection::default()
    };
    validate_release_build_config_with_probe(
        &release,
        true,
        BuildHostKind::Std,
        "std",
        |toolchain| {
            assert_eq!(toolchain, Some("nightly"));
            Ok(true)
        },
    )
    .expect("nightly build-std satisfies the worklet requirements");
}

fn assert_web_worklet_requirements(error: &str) {
    assert!(error.contains("`audio_web_worklet = true`"));
    assert!(error.contains("`build_std = true`"));
    assert!(error.contains("`toolchain = \"nightly\"`"));
    assert!(error.contains("`[build.release]`"));
}

#[test]
fn panic_immediate_abort_requires_abort_profile() {
    let release = BuildReleaseSection {
        build_std: true,
        panic_immediate_abort: true,
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(
        &release,
        false,
        BuildHostKind::Std,
        "std",
        |_| Ok(true),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("requires `panic = \"abort\"`"));
}

#[test]
fn no_std_hosts_reject_an_explicit_unwind_panic() {
    let release = BuildReleaseSection {
        panic: Some(PanicStrategy::Unwind),
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(
        &release,
        false,
        BuildHostKind::NoStd,
        "handheld",
        |_| Ok(true),
    )
    .unwrap_err()
    .to_string();
    assert_eq!(
        error,
        "host profile 'handheld' is no-std and requires [build.release] panic = \"abort\" (or leaving panic unset); no_std hosts cannot unwind"
    );
}

#[test]
fn immediate_abort_is_satisfied_by_the_no_std_forced_abort() {
    let release = BuildReleaseSection {
        build_std: true,
        panic_immediate_abort: true,
        ..BuildReleaseSection::default()
    };
    validate_release_build_config_with_probe(
        &release,
        false,
        BuildHostKind::NoStd,
        "handheld",
        |_| Ok(true),
    )
    .expect("the forced abort strategy satisfies immediate abort");
}

#[test]
fn build_std_rejects_a_toolchain_without_unstable_flag_support() {
    let release = BuildReleaseSection {
        build_std: true,
        toolchain: Some("stable".to_string()),
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(
        &release,
        false,
        BuildHostKind::Std,
        "std",
        |toolchain| {
            assert_eq!(toolchain, Some("stable"));
            Ok(false)
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("accept `-Z` flags"));
    assert!(error.contains("rustup toolchain install nightly"));
    assert!(error.contains("rustup component add rust-src --toolchain nightly"));
    assert!(error.contains("toolchain = \"nightly\""));
}
mod control;
