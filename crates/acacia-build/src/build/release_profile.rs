//! Standard-library build settings for game builds.

use std::{ffi::OsStr, process::Command};

use acacia_project::manifest::{BuildHostKind, BuildReleaseSection};

use crate::platform::{BuildProfile, ResolvedBuildTarget, TargetPlatform};

use super::{BuildContext, CliError, workspace_root};

pub(super) fn runtime_build_config(ctx: &BuildContext) -> BuildReleaseSection {
    let mut config = if ctx.profile == BuildProfile::Release {
        ctx.manifest.build.release.clone()
    } else {
        BuildReleaseSection::default()
    };
    if ctx.uses_audio_worklet() {
        config.build_std = true;
        config.toolchain = Some(
            ctx.manifest
                .build
                .release
                .toolchain
                .clone()
                .unwrap_or_else(|| "nightly".to_string()),
        );
    }
    config
}

pub(super) fn apply_runtime_build_config(ctx: &BuildContext, command: &mut Command) {
    let config = runtime_build_config(ctx);
    if ctx.profile == BuildProfile::Release || ctx.uses_audio_worklet() {
        for (key, value) in release_build_std_env(&config, ctx.host_kind()) {
            command.env(key, value);
        }
        apply_target_rustflags(&ctx.resolved_target, ctx.uses_audio_worklet(), command);
    }
}

pub(super) fn cargo_uses_host_default_layout(
    is_host: bool,
    profile: BuildProfile,
    release: &BuildReleaseSection,
) -> bool {
    is_host && !(profile == BuildProfile::Release && release.build_std)
}

/// Cargo build-std flags and toolchain selection from `[build.release]`.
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

/// Apply platform flags to a cargo invocation without changing profiles.
///
/// Cargo prioritizes global encoded or plain rustflags over target-specific
/// rustflags rather than merging them. A worklet build moves the winning
/// globals into the WASM target value before adding atomics, keeping the flags
/// target-only without discarding inherited configuration.
pub(super) fn apply_target_rustflags(
    target: &ResolvedBuildTarget,
    audio_web_worklet: bool,
    command: &mut Command,
) {
    let inherited_encoded = resolved_command_env(command, "CARGO_ENCODED_RUSTFLAGS");
    let inherited_plain = resolved_command_env(command, "RUSTFLAGS");
    let web_worklet_target = audio_web_worklet && target.platform == TargetPlatform::Web;

    if web_worklet_target {
        apply_worklet_cflags(&target.triple, command);
        command.env_remove("CARGO_ENCODED_RUSTFLAGS");
        command.env_remove("RUSTFLAGS");
    }

    let target_key = target_rustflags_key(&target.triple);
    let target_value = resolved_command_env(command, &target_key);
    let mut appended_flags = Vec::new();
    if target.platform == TargetPlatform::Bare {
        appended_flags.push("-C link-arg=-znostart-stop-gc".to_string());
    }
    if web_worklet_target {
        let inherited_global = match inherited_encoded.as_deref() {
            Some(flags) => Some(flags.replace('\x1f', " ")),
            None => inherited_plain,
        };
        if let Some(flags) = inherited_global.filter(|flags| !flags.is_empty()) {
            appended_flags.push(flags);
        }
        #[cfg(feature = "acacia-audio")]
        appended_flags.push(acacia_audio::WEB_WORKLET_RUSTFLAG.to_string());
    }
    if !appended_flags.is_empty() {
        let appended_flags = appended_flags.join(" ");
        let value = target_value.map_or(appended_flags.clone(), |target_value| {
            format!("{target_value} {appended_flags}")
        });
        command.env(&target_key, value);
    }
}

fn apply_worklet_cflags(target_triple: &str, command: &mut Command) {
    // C dependencies share the worklet's linear memory too. cc merges global
    // and target flags, so append only to its highest-priority target key.
    for variable in ["CFLAGS", "CXXFLAGS"] {
        let key = format!("{variable}_{target_triple}");
        let mut flags = resolved_command_env(command, &key).unwrap_or_default();
        if !flags.is_empty() {
            flags.push(' ');
        }
        flags.push_str("-matomics -mbulk-memory");
        command.env(key, flags);
    }
}

fn target_rustflags_key(target_triple: &str) -> String {
    format!(
        "CARGO_TARGET_{}_RUSTFLAGS",
        target_triple.to_uppercase().replace('-', "_")
    )
}

pub(super) fn resolved_command_env(command: &Command, key: &str) -> Option<String> {
    match command
        .get_envs()
        .find(|(name, _)| *name == OsStr::new(key))
    {
        Some((_, value)) => value.map(|value| value.to_string_lossy().into_owned()),
        None => std::env::var(key).ok(),
    }
}

/// Reject release build-std configurations that cannot produce the requested
/// runtime before any cargo build is started.
pub(super) fn validate_release_build_config(
    context: &super::BuildContext,
    release: &BuildReleaseSection,
    audio_web_worklet: bool,
    host_kind: BuildHostKind,
    host_profile_name: &str,
) -> Result<(), CliError> {
    validate_project_panic(context, host_kind, host_profile_name)?;
    validate_release_build_config_with_probe(release, audio_web_worklet, |toolchain| {
        rustc_accepts_unstable_flags(context, toolchain)
    })
}

fn validate_project_panic(
    context: &BuildContext,
    host_kind: BuildHostKind,
    host_profile_name: &str,
) -> Result<(), CliError> {
    if !host_kind.is_no_std() {
        return Ok(());
    }
    let profile = context.runtime_cargo_profile();
    let panic =
        acacia_project::cargo_workspace::profile_value(&context.project_dir, profile, "panic")
            .map_err(CliError::Other)?;
    if panic.as_ref().and_then(toml::Value::as_str) != Some("abort") {
        return Err(CliError::Other(format!(
            "host profile '{host_profile_name}' requires panic = \"abort\" in [profile.{profile}] of the project's Cargo.toml"
        )));
    }
    Ok(())
}

fn validate_release_build_config_with_probe<F>(
    release: &BuildReleaseSection,
    audio_web_worklet: bool,
    probe: F,
) -> Result<(), CliError>
where
    F: FnOnce(Option<&str>) -> Result<bool, CliError>,
{
    if audio_web_worklet && (!release.build_std || release.toolchain.is_none()) {
        return Err(web_worklet_build_config_error(None));
    }
    if release.optimize_for_size && !release.build_std {
        return Err(CliError::Other(
            "`optimize_for_size = true` requires `build_std = true`; enable `build_std` or disable standard-library size optimization"
                .to_string(),
        ));
    }
    if !release.build_std {
        return Ok(());
    }

    match probe(release.toolchain.as_deref()) {
        Err(error @ CliError::Process(_)) => Err(error),
        Ok(true) => Ok(()),
        Ok(false) if audio_web_worklet => Err(web_worklet_build_config_error(None)),
        Err(error) if audio_web_worklet => Err(web_worklet_build_config_error(Some(&error))),
        Ok(false) => Err(build_std_toolchain_error(release, None)),
        Err(error) => Err(build_std_toolchain_error(release, Some(&error))),
    }
}

fn web_worklet_build_config_error(probe_error: Option<&CliError>) -> CliError {
    let probe_detail = probe_error
        .map(|error| format!(" The `rustc -Z help` probe failed to run: {error}."))
        .unwrap_or_default();
    CliError::Other(format!(
        "`audio_web_worklet = true` requires a nightly Rust toolchain with rust-src. Web audio selects `build_std = true` automatically and defaults to `toolchain = \"nightly\"`; a `[build.release]` toolchain override must also support unstable flags. Install the toolchain and its sources with `rustup toolchain install nightly --component rust-src`.{probe_detail}"
    ))
}

fn rustc_accepts_unstable_flags(
    context: &super::BuildContext,
    toolchain: Option<&str>,
) -> Result<bool, CliError> {
    let mut command = Command::new("rustc");
    command.arg("-Z").arg("help").current_dir(workspace_root());
    if let Some(toolchain) = toolchain {
        command.env("RUSTUP_TOOLCHAIN", toolchain);
    }
    context
        .run_command(&mut command, "inspect release Rust toolchain")
        .map(|output| output.status.success())
}

fn build_std_toolchain_error(
    release: &BuildReleaseSection,
    probe_error: Option<&CliError>,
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

#[cfg(test)]
#[path = "../tests/build/release_profile/mod.rs"]
mod tests;
