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

use super::{workspace_root, BuildContext, CliError};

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
    if ctx.profile == BuildProfile::Release {
        for (key, value) in release_profile_cargo_env(&config, ctx.host_kind()) {
            command.env(key, value);
        }
    }
    if ctx.profile == BuildProfile::Release || ctx.uses_audio_worklet() {
        for (key, value) in release_build_std_env(&config, ctx.host_kind()) {
            command.env(key, value);
        }
        apply_release_rustflags(
            &config,
            &ctx.resolved_target,
            ctx.uses_audio_worklet(),
            command,
        );
    }
}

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
// Immediate-abort runtimes cannot unwind. Target defaults can otherwise retain
// unwind tables even though every panic aborts and the standard library is rebuilt.
const IMMEDIATE_ABORT_RUSTFLAGS: [&str; 3] = [
    "-Zunstable-options",
    "-Cpanic=immediate-abort",
    "-Cforce-unwind-tables=no",
];
/// The target rustflags an AudioWorklet build for the Web adds: atomics and
/// one imported, shared memory that the page and the worklet both use.
pub const WEB_WORKLET_RUSTFLAG: &str = "-C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=2147483648 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base";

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
/// Cargo prioritizes global encoded or plain rustflags over target-specific
/// rustflags rather than merging them. A worklet build moves the winning
/// globals into the WASM target value before adding atomics, keeping the flags
/// target-only without discarding inherited configuration.
pub(super) fn apply_release_rustflags(
    release: &BuildReleaseSection,
    target: &ResolvedBuildTarget,
    audio_web_worklet: bool,
    command: &mut Command,
) {
    let inherited_encoded = resolved_command_env(command, "CARGO_ENCODED_RUSTFLAGS");
    let inherited_plain = resolved_command_env(command, "RUSTFLAGS");
    let encoded = release_encoded_rustflags(
        release,
        inherited_encoded.as_deref(),
        inherited_plain.as_deref(),
    );
    let web_worklet_target = audio_web_worklet && target.platform == TargetPlatform::Web;

    if web_worklet_target {
        apply_worklet_cflags(&target.triple, command);
        command.env_remove("CARGO_ENCODED_RUSTFLAGS");
        command.env_remove("RUSTFLAGS");
    } else if let Some(encoded) = encoded.as_deref() {
        command.env("CARGO_ENCODED_RUSTFLAGS", encoded);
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
        appended_flags.push(WEB_WORKLET_RUSTFLAG.to_string());
    }
    if encoded.is_some() && (target_value.is_some() || !appended_flags.is_empty()) {
        appended_flags.extend(IMMEDIATE_ABORT_RUSTFLAGS.map(|flag| flag.to_string()));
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
    validate_release_build_config_with_probe(
        release,
        audio_web_worklet,
        host_kind,
        host_profile_name,
        |toolchain| rustc_accepts_unstable_flags(context, toolchain),
    )
}

fn validate_release_build_config_with_probe<F>(
    release: &BuildReleaseSection,
    audio_web_worklet: bool,
    host_kind: BuildHostKind,
    host_profile_name: &str,
    probe: F,
) -> Result<(), CliError>
where
    F: FnOnce(Option<&str>) -> Result<bool, CliError>,
{
    if host_kind.is_no_std() && release.panic == Some(PanicStrategy::Unwind) {
        return Err(CliError::Other(format!(
            "host profile '{host_profile_name}' is no-std and requires [build.release] panic = \"abort\" (or leaving panic unset); no_std hosts cannot unwind"
        )));
    }
    if audio_web_worklet && (!release.build_std || release.toolchain.is_none()) {
        return Err(web_worklet_build_config_error(None));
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
