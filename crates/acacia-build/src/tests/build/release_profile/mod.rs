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
    assert!(release_profile_cargo_env(&release)
        .contains(&("CARGO_PROFILE_RELEASE_PANIC", "abort".to_string())));
}

#[test]
fn default_knobs_inject_the_manifest_equal_env_overrides() {
    let env = release_profile_cargo_env(&BuildReleaseSection::default());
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
fn build_std_emits_only_the_unstable_cargo_env() {
    let mut release = BuildReleaseSection::default();
    assert!(release_build_std_env(&release).is_empty());

    release.build_std = true;
    assert_eq!(
        release_build_std_env(&release),
        vec![("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort".to_string())]
    );

    // The panic strategy is a compiler flag, not a build-std feature, so
    // turning it on must leave this emission alone.
    release.panic_immediate_abort = true;
    assert_eq!(
        release_build_std_env(&release),
        vec![("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort".to_string())]
    );

    release.optimize_for_size = true;
    release.toolchain = Some("nightly".to_string());
    assert_eq!(
        release_build_std_env(&release),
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
        Some("-Zunstable-options\x1f-Cpanic=immediate-abort")
    );
    // Inherited flags keep their place ahead of ours.
    assert_eq!(
        release_encoded_rustflags(&release, None, Some("-C target-cpu=native")).as_deref(),
        Some("-C\x1ftarget-cpu=native\x1f-Zunstable-options\x1f-Cpanic=immediate-abort")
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
        Some("-C\x1flink-arg=-Wl,-dead_strip\x1f-Zunstable-options\x1f-Cpanic=immediate-abort")
    );
    // An exported-but-empty encoded value means "no inherited flags".
    assert_eq!(
        release_encoded_rustflags(&release, Some(""), Some("-C target-cpu=native")).as_deref(),
        Some("-Zunstable-options\x1f-Cpanic=immediate-abort")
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
fn build_std_size_knobs_require_build_std() {
    let immediate_abort = BuildReleaseSection {
        panic_immediate_abort: true,
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(&immediate_abort, |_| Ok(true))
        .unwrap_err()
        .to_string();
    assert!(error.contains("both require `build_std = true`"));

    let size_optimized = BuildReleaseSection {
        optimize_for_size: true,
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(&size_optimized, |_| Ok(true))
        .unwrap_err()
        .to_string();
    assert!(error.contains("both require `build_std = true`"));
}

#[test]
fn panic_immediate_abort_requires_abort_profile() {
    let release = BuildReleaseSection {
        build_std: true,
        panic_immediate_abort: true,
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(&release, |_| Ok(true))
        .unwrap_err()
        .to_string();
    assert!(error.contains("requires `panic = \"abort\"`"));
}

#[test]
fn build_std_rejects_a_toolchain_without_unstable_flag_support() {
    let release = BuildReleaseSection {
        build_std: true,
        toolchain: Some("stable".to_string()),
        ..BuildReleaseSection::default()
    };
    let error = validate_release_build_config_with_probe(&release, |toolchain| {
        assert_eq!(toolchain, Some("stable"));
        Ok(false)
    })
    .unwrap_err()
    .to_string();
    assert!(error.contains("accept `-Z` flags"));
    assert!(error.contains("rustup toolchain install nightly"));
    assert!(error.contains("rustup component add rust-src --toolchain nightly"));
    assert!(error.contains("toolchain = \"nightly\""));
}
