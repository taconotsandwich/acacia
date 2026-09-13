use std::path::{Path, PathBuf};

use acacia_engine_packages::ResolvedEnginePackages;
use acacia_project::scaffold::{resolve_entry_csproj, EntryProjectError};

use super::{BuildContext, CliError};

/// The optional engine package that compiles the CoreCLR/NativeAOT C# scripting
/// host into the runtime. Enabled (the scaffold default) it loads the game
/// assembly and ships a managed payload; disabled it strips the host and the
/// bundle ships pure Rust with no managed payload.
const SCRIPTING_HOST_PACKAGE: &str = "acacia-script-cs";

/// Outcome of reconciling the `acacia-script-cs` package against the presence of
/// C# script sources, decided before any expensive build step so no build can
/// silently ship (or silently drop) managed code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScriptingValidation {
    /// Package enabled + C# sources present (ordinary managed compile), or
    /// package disabled + no C# sources (pure-Rust, host-stripped build). Both
    /// are the untouched status quo; there is nothing to report.
    Proceed,
    /// Package enabled + no C# sources. The build proceeds exactly as before
    /// (the compile step skips), but the scripting host is dead weight in the
    /// binary, so surface a one-time hint that the package can be disabled.
    HintHostStrippable,
}

/// Decide how to treat the (scripting-package-enabled x C#-sources-present)
/// matrix. Pure logic over the resolved engine packages -- the same
/// manifest-derived source of truth the runtime feature list is built from -- and
/// a `csproj_present` flag discovered with the compile step's own scanner.
///
/// The single hard failure is *package disabled + sources present*: a package-off
/// build has no managed host, so the C# project would be compiled into nothing
/// and silently ignored. `scripts_dir` names the offending location in the error.
pub(super) fn validate_scripting_package(
    packages: &ResolvedEnginePackages,
    csproj_present: bool,
    scripts_dir: &Path,
) -> Result<ScriptingValidation, CliError> {
    let package_enabled = packages.contains(SCRIPTING_HOST_PACKAGE);
    match (package_enabled, csproj_present) {
        (true, true) | (false, false) => Ok(ScriptingValidation::Proceed),
        (true, false) => Ok(ScriptingValidation::HintHostStrippable),
        (false, true) => Err(CliError::Other(format!(
            "the '{SCRIPTING_HOST_PACKAGE}' engine package is disabled, but C# script sources were \
             found under {dir}.\nA package-off build compiles a scripting-stripped runtime with no \
             managed host, so the C# project would be ignored and never loaded.\nFix one of:\n  \
             - re-enable scripting: add '{SCRIPTING_HOST_PACKAGE}' to [engine.packages] enabled in \
             acacia.toml, or\n  - go pure-Rust: remove the C# project sources under {dir}",
            dir = scripts_dir.display(),
        ))),
    }
}

/// Directory the C# compile step scans for the entry `.csproj`.
fn scripts_dir(ctx: &BuildContext) -> PathBuf {
    ctx.asset_dir.join("scripts/csharp")
}

/// Whether the project ships C# script sources, using the *same* discovery the
/// compile step uses (`resolve_entry_csproj`) rather than a second scanner. Only
/// `NoCsproj` counts as "absent"; an ambiguous/entry-not-found result still means
/// sources are present (the compile step surfaces that specific error later when
/// the package is enabled).
fn csproj_present(ctx: &BuildContext) -> bool {
    match resolve_entry_csproj(
        &scripts_dir(ctx),
        ctx.manifest.scripting.entry_assembly.as_deref(),
    ) {
        Err(EntryProjectError::NoCsproj(_)) => false,
        Ok(_) | Err(_) => true,
    }
}

/// Early build-time gate over the package/source matrix. Fails fast (before any
/// expensive step) when the combination is dishonest, and emits a one-time hint
/// when an enabled scripting host has no C# sources to justify it.
pub(super) fn validate_scripting_package_for_build(ctx: &BuildContext) -> Result<(), CliError> {
    match validate_scripting_package(&ctx.engine_packages, csproj_present(ctx), &scripts_dir(ctx))?
    {
        ScriptingValidation::Proceed => {}
        ScriptingValidation::HintHostStrippable => {
            eprintln!(
                "  info: no C# script sources found, but the '{SCRIPTING_HOST_PACKAGE}' scripting \
                 host is enabled. Disable the '{SCRIPTING_HOST_PACKAGE}' package in \
                 [engine.packages] to strip the scripting host from the binary."
            );
        }
    }
    Ok(())
}
