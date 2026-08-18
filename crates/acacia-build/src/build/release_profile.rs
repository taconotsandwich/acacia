//! Single source of truth for the release cargo profile a game build uses.
//!
//! The engine workspace's `[profile.release]` carries the same size-tuned
//! defaults, so an unconfigured `[build.release]` changes nothing; when a
//! project overrides a knob, the override is injected into the cargo
//! invocation through cargo's `CARGO_PROFILE_RELEASE_*` environment
//! configuration, which merges over the workspace manifest. The generated
//! embedded-host workspace (see `embedded_host`) emits its own `[profile.*]`
//! tables from the same knobs so the two graphs can never drift.

use std::{ffi::OsStr, process::Command};

use acacia_project::manifest::{BuildReleaseSection, PanicStrategy};

use crate::platform::BuildProfile;

use super::{workspace_root, CliError};

/// Cargo profile environment overrides for a release build, derived from the
/// project's `[build.release]` knobs. Applied to every release cargo
/// invocation that compiles the game runtime; cargo merges them over the
/// workspace manifest's `[profile.release]`, so default knobs (which equal
/// the manifest values) leave the build byte-identical.
pub(super) fn release_profile_cargo_env(
    release: &BuildReleaseSection,
) -> Vec<(&'static str, String)> {
    vec![
        (
            "CARGO_PROFILE_RELEASE_OPT_LEVEL",
            release.opt_level.as_cargo_str().to_string(),
        ),
        (
            "CARGO_PROFILE_RELEASE_LTO",
            release.lto.as_cargo_str().to_string(),
        ),
        (
            "CARGO_PROFILE_RELEASE_STRIP",
            release.strip.as_cargo_str().to_string(),
        ),
        (
            "CARGO_PROFILE_RELEASE_PANIC",
            release.panic.as_cargo_str().to_string(),
        ),
    ]
}

pub(super) fn cargo_uses_host_default_layout(
    is_host: bool,
    profile: BuildProfile,
    release: &BuildReleaseSection,
) -> bool {
    is_host && !(profile == BuildProfile::Release && release.build_std)
}

/// The compiler flags that select immediate-abort panics. The standard
/// library used to expose this as the `panic_immediate_abort` build-std
/// feature; it is now a panic strategy, and passing the old feature makes
/// `core` refuse to compile. It still needs `build_std` because `core` has to
/// be rebuilt for the strategy to take effect.
const IMMEDIATE_ABORT_RUSTFLAGS: [&str; 2] = ["-Zunstable-options", "-Cpanic=immediate-abort"];

/// Cargo build-std flags and Rust toolchain override requested by
/// `[build.release]`. Immediate-abort panics are not among them: they travel
/// through the rustflags channel, see [`apply_release_rustflags`].
pub(super) fn release_build_std_env(release: &BuildReleaseSection) -> Vec<(&'static str, String)> {
    if !release.build_std {
        return Vec::new();
    }

    let mut env = vec![("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort".to_string())];
    if release.optimize_for_size {
        env.push((
            "CARGO_UNSTABLE_BUILD_STD_FEATURES",
            "optimize_for_size".to_string(),
        ));
    }
    if let Some(toolchain) = release.toolchain.as_ref() {
        env.push(("RUSTUP_TOOLCHAIN", toolchain.clone()));
    }
    env
}

/// The `CARGO_ENCODED_RUSTFLAGS` value a release build needs, or `None` when
/// the project asks for no rustflags of its own.
///
/// Cargo reads the encoded form in preference to `RUSTFLAGS`, so composing the
/// encoded value is the only way to be sure the flags are not silently dropped
/// in an environment that already exports it. Inherited flags are preserved
/// ahead of ours.
fn release_encoded_rustflags(
    release: &BuildReleaseSection,
    inherited_encoded: Option<&str>,
    inherited_plain: Option<&str>,
) -> Option<String> {
    if !(release.build_std && release.panic_immediate_abort) {
        return None;
    }
    let mut flags: Vec<&str> = match (inherited_encoded, inherited_plain) {
        // An exported encoded value wins even when empty: that is cargo's own
        // precedence, and reading `RUSTFLAGS` instead would add flags the
        // surrounding environment deliberately cleared.
        (Some(""), _) => Vec::new(),
        (Some(encoded), _) => encoded.split('\x1f').collect(),
        (None, Some(plain)) => plain.split_whitespace().collect(),
        (None, None) => Vec::new(),
    };
    flags.extend(IMMEDIATE_ABORT_RUSTFLAGS);
    Some(flags.join("\x1f"))
}

/// Apply the project's release rustflags to a cargo invocation.
///
/// A target-specific `CARGO_TARGET_<TRIPLE>_RUSTFLAGS` replaces the global
/// flags rather than merging with them, so when the cross toolchain wiring has
/// already set one for this target, the flags are appended there too.
pub(super) fn apply_release_rustflags(
    release: &BuildReleaseSection,
    target_triple: &str,
    command: &mut Command,
) {
    let Some(encoded) = release_encoded_rustflags(
        release,
        std::env::var("CARGO_ENCODED_RUSTFLAGS").ok().as_deref(),
        std::env::var("RUSTFLAGS").ok().as_deref(),
    ) else {
        return;
    };

    let target_key = target_rustflags_key(target_triple);
    let target_value = command
        .get_envs()
        .find(|(key, _)| *key == OsStr::new(target_key.as_str()))
        .and_then(|(_, value)| value)
        .map(|value| value.to_string_lossy().into_owned());

    command.env("CARGO_ENCODED_RUSTFLAGS", encoded);
    command.env_remove("RUSTFLAGS");
    if let Some(target_value) = target_value {
        command.env(
            &target_key,
            format!("{target_value} {}", IMMEDIATE_ABORT_RUSTFLAGS.join(" ")),
        );
    }
}

fn target_rustflags_key(target_triple: &str) -> String {
    format!(
        "CARGO_TARGET_{}_RUSTFLAGS",
        target_triple.to_uppercase().replace('-', "_")
    )
}

/// Reject release build-std configurations that cannot produce the requested
/// runtime before any cargo build is started.
pub(super) fn validate_release_build_config(release: &BuildReleaseSection) -> Result<(), CliError> {
    validate_release_build_config_with_probe(release, rustc_accepts_unstable_flags)
}

fn validate_release_build_config_with_probe<F>(
    release: &BuildReleaseSection,
    probe: F,
) -> Result<(), CliError>
where
    F: FnOnce(Option<&str>) -> std::io::Result<bool>,
{
    if (release.panic_immediate_abort || release.optimize_for_size) && !release.build_std {
        return Err(CliError::Other(
            "`panic_immediate_abort = true` and `optimize_for_size = true` both require `build_std = true`; enable `build_std` or disable the build-std size knobs"
                .to_string(),
        ));
    }
    if release.panic_immediate_abort && release.panic != PanicStrategy::Abort {
        return Err(CliError::Other(
            "`panic_immediate_abort = true` requires `panic = \"abort\"`; set the release panic strategy to abort or disable immediate-abort panics"
                .to_string(),
        ));
    }
    if !release.build_std {
        return Ok(());
    }

    match probe(release.toolchain.as_deref()) {
        Ok(true) => Ok(()),
        Ok(false) => Err(build_std_toolchain_error(release, None)),
        Err(error) => Err(build_std_toolchain_error(release, Some(&error))),
    }
}

fn rustc_accepts_unstable_flags(toolchain: Option<&str>) -> std::io::Result<bool> {
    let mut command = Command::new("rustc");
    command.arg("-Z").arg("help").current_dir(workspace_root());
    if let Some(toolchain) = toolchain {
        command.env("RUSTUP_TOOLCHAIN", toolchain);
    }
    command.output().map(|output| output.status.success())
}

fn build_std_toolchain_error(
    release: &BuildReleaseSection,
    probe_error: Option<&std::io::Error>,
) -> CliError {
    let selected_toolchain = release
        .toolchain
        .as_deref()
        .map(|toolchain| format!("configured toolchain `{toolchain}`"))
        .unwrap_or_else(|| "inherited repository toolchain".to_string());
    let probe_detail = probe_error
        .map(|error| format!(" The `rustc -Z help` probe failed to run: {error}."))
        .unwrap_or_default();
    CliError::Other(format!(
        "`build_std = true` requires the {selected_toolchain} to accept `-Z` flags.{probe_detail} Install a nightly toolchain with `rustup toolchain install nightly` and its standard-library sources with `rustup component add rust-src --toolchain nightly`, then set `toolchain = \"nightly\"` in `[build.release]` to point this build at it"
    ))
}

/// The complete `[profile.release]` table for a generated single-crate
/// workspace, rendered from the `[build.release]` knobs and the fixed
/// `codegen-units = 1`. Mirrors the engine workspace's release table.
pub(super) fn release_profile_tables_toml(release: &BuildReleaseSection) -> String {
    let mut toml = String::from("[profile.release]\n");
    toml.push_str(&format!(
        "opt-level = {}\n",
        release.opt_level.as_toml_value()
    ));
    toml.push_str(&format!("lto = {}\n", release.lto.as_toml_value()));
    toml.push_str("codegen-units = 1\n");
    toml.push_str(&format!("strip = \"{}\"\n", release.strip.as_cargo_str()));
    toml.push_str(&format!("panic = \"{}\"\n", release.panic.as_cargo_str()));
    toml
}

#[cfg(test)]
mod tests {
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
            panic: PanicStrategy::Abort,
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
}
