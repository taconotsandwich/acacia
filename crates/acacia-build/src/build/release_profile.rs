//! Single source of truth for the release cargo profile a game build uses.
//!
//! The engine workspace's `[profile.release]` carries the same size-tuned
//! defaults, so an unconfigured `[build.release]` changes nothing; when a
//! project overrides a knob, the override is injected into the cargo
//! invocation through cargo's `CARGO_PROFILE_RELEASE_*` environment
//! configuration, which merges over the workspace manifest. The generated
//! embedded-host workspace (see `embedded_host`) emits its own `[profile.*]`
//! tables from the same knobs so the two graphs can never drift.

use std::process::Command;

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

/// Cargo build-std flags and Rust toolchain override requested by
/// `[build.release]`.
pub(super) fn release_build_std_env(release: &BuildReleaseSection) -> Vec<(&'static str, String)> {
    if !release.build_std {
        return Vec::new();
    }

    let mut env = vec![("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort".to_string())];
    let mut features = Vec::new();
    if release.panic_immediate_abort {
        features.push("panic_immediate_abort");
    }
    if release.optimize_for_size {
        features.push("optimize_for_size");
    }
    if !features.is_empty() {
        env.push(("CARGO_UNSTABLE_BUILD_STD_FEATURES", features.join(",")));
    }
    if let Some(toolchain) = release.toolchain.as_ref() {
        env.push(("RUSTUP_TOOLCHAIN", toolchain.clone()));
    }
    env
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

        release.panic_immediate_abort = true;
        release.optimize_for_size = true;
        release.toolchain = Some("nightly".to_string());
        assert_eq!(
            release_build_std_env(&release),
            vec![
                ("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort".to_string()),
                (
                    "CARGO_UNSTABLE_BUILD_STD_FEATURES",
                    "panic_immediate_abort,optimize_for_size".to_string(),
                ),
                ("RUSTUP_TOOLCHAIN", "nightly".to_string()),
            ]
        );
        assert!(!release_profile_tables_toml(&release).contains("build-std"));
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
