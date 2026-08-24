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

use acacia_project::manifest::{BuildHostKind, BuildReleaseSection, PanicStrategy};

use crate::platform::{BuildProfile, ResolvedBuildTarget, TargetPlatform};

use super::{workspace_root, CliError};

/// Cargo profile environment overrides for a release build, derived from the
/// project's `[build.release]` knobs. Applied to every release cargo
/// invocation that compiles the game runtime; cargo merges them over the
/// workspace manifest's `[profile.release]`, so default knobs (which equal
/// the manifest values) leave the build byte-identical.
pub(super) fn release_profile_cargo_env(
    release: &BuildReleaseSection,
    host_kind: BuildHostKind,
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
            effective_panic_strategy(release, host_kind)
                .as_cargo_str()
                .to_string(),
        ),
    ]
}

fn effective_panic_strategy(
    release: &BuildReleaseSection,
    host_kind: BuildHostKind,
) -> PanicStrategy {
    if host_kind.is_no_std() {
        PanicStrategy::Abort
    } else {
        release.panic_strategy()
    }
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
pub(super) fn release_build_std_env(
    release: &BuildReleaseSection,
    host_kind: BuildHostKind,
) -> Vec<(&'static str, String)> {
    if !release.build_std {
        return Vec::new();
    }

    let build_std_crates = if host_kind.is_no_std() {
        "core,alloc"
    } else {
        "std,panic_abort"
    };
    let mut env = vec![("CARGO_UNSTABLE_BUILD_STD", build_std_crates.to_string())];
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
    target: &ResolvedBuildTarget,
    command: &mut Command,
) {
    let encoded = release_encoded_rustflags(
        release,
        std::env::var("CARGO_ENCODED_RUSTFLAGS").ok().as_deref(),
        std::env::var("RUSTFLAGS").ok().as_deref(),
    );

    if let Some(encoded) = encoded.as_deref() {
        command.env("CARGO_ENCODED_RUSTFLAGS", encoded);
        command.env_remove("RUSTFLAGS");
    }

    let target_key = target_rustflags_key(&target.triple);
    let configured_target_value = command
        .get_envs()
        .find(|(key, _)| *key == OsStr::new(target_key.as_str()))
        .map(|(_, value)| value.map(|value| value.to_string_lossy().into_owned()));
    let target_value = match configured_target_value {
        Some(value) => value,
        None => std::env::var(&target_key).ok(),
    };
    let mut appended_flags = Vec::new();
    if target.platform == TargetPlatform::Bare {
        appended_flags.push("-C link-arg=-znostart-stop-gc");
    }
    if encoded.is_some() && (target_value.is_some() || !appended_flags.is_empty()) {
        appended_flags.extend(IMMEDIATE_ABORT_RUSTFLAGS);
    }
    if !appended_flags.is_empty() {
        let appended_flags = appended_flags.join(" ");
        let value = target_value.map_or(appended_flags.clone(), |target_value| {
            format!("{target_value} {appended_flags}")
        });
        command.env(&target_key, value);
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
pub(super) fn validate_release_build_config(
    release: &BuildReleaseSection,
    host_kind: BuildHostKind,
    host_profile_name: &str,
) -> Result<(), CliError> {
    validate_release_build_config_with_probe(
        release,
        host_kind,
        host_profile_name,
        rustc_accepts_unstable_flags,
    )
}

fn validate_release_build_config_with_probe<F>(
    release: &BuildReleaseSection,
    host_kind: BuildHostKind,
    host_profile_name: &str,
    probe: F,
) -> Result<(), CliError>
where
    F: FnOnce(Option<&str>) -> std::io::Result<bool>,
{
    if host_kind.is_no_std() && release.panic == Some(PanicStrategy::Unwind) {
        return Err(CliError::Other(format!(
            "host profile '{host_profile_name}' is no-std and requires [build.release] panic = \"abort\" (or leaving panic unset); no_std hosts cannot unwind"
        )));
    }
    if (release.panic_immediate_abort || release.optimize_for_size) && !release.build_std {
        return Err(CliError::Other(
            "`panic_immediate_abort = true` and `optimize_for_size = true` both require `build_std = true`; enable `build_std` or disable the build-std size knobs"
                .to_string(),
        ));
    }
    if release.panic_immediate_abort
        && effective_panic_strategy(release, host_kind) != PanicStrategy::Abort
    {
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
    host_profile_tables_toml(release, BuildHostKind::Std)
}

pub(super) fn host_profile_tables_toml(
    release: &BuildReleaseSection,
    host_kind: BuildHostKind,
) -> String {
    let mut toml = String::from("[profile.release]\n");
    toml.push_str(&format!(
        "opt-level = {}\n",
        release.opt_level.as_toml_value()
    ));
    toml.push_str(&format!("lto = {}\n", release.lto.as_toml_value()));
    toml.push_str("codegen-units = 1\n");
    toml.push_str(&format!("strip = \"{}\"\n", release.strip.as_cargo_str()));
    toml.push_str(&format!(
        "panic = \"{}\"\n",
        effective_panic_strategy(release, host_kind).as_cargo_str()
    ));
    if host_kind.is_no_std() {
        toml.push_str("\n[profile.dev]\npanic = \"abort\"\n");
    }
    toml
}

#[cfg(test)]
#[path = "../tests/build/release_profile/mod.rs"]
mod tests;
