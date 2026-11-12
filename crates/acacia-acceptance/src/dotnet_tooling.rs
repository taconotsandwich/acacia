//! Locating the dotnet tooling the acceptance gate runs against.
//!
//! `acacia-script-cs` refuses to guess a runtime root on purpose: its
//! `discover_hostfxr` looks only beside an application's runtime config, and a
//! test pins that there is no implicit system fallback. The gate still has to
//! work on a machine whose only dotnet is an SDK on `PATH`, so it derives the
//! root from `dotnet --list-sdks` and hands that root to the hosting layer
//! explicitly.
//!
//! The muxer's own directory is not the root on every layout — Homebrew ships
//! `bin/dotnet` with the runtime under `libexec` — so the listing is the only
//! reliable source.

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_script_cs::hosting::hostfxr::{HostfxrError, discover_hostfxr_in};

/// Hostfxr belonging to an SDK the host `dotnet` reports, without consulting
/// the ambient `DOTNET_ROOT`.
pub(crate) fn discover_tooling_hostfxr() -> Result<PathBuf, HostfxrError> {
    let dotnet = resolve_dotnet()?;
    let listing = list_sdks(&dotnet)?;
    let mut roots = Vec::new();
    for root in listing.lines().filter_map(parse_sdk_root) {
        if roots.contains(&root) {
            continue;
        }
        if let Ok(hostfxr) = discover_hostfxr_in(&root) {
            return Ok(hostfxr);
        }
        roots.push(root);
    }
    Err(HostfxrError::NotFound(format!(
        "no hostfxr was found under any dotnet root reported by {} --list-sdks",
        dotnet.display()
    )))
}

/// The `dotnet` muxer the gate runs, preferring an explicitly configured one.
fn resolve_dotnet() -> Result<PathBuf, HostfxrError> {
    if let Some(configured) = env::var_os("DOTNET_HOST_PATH") {
        return Ok(PathBuf::from(configured));
    }
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .map(|directory| directory.join("dotnet"))
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| HostfxrError::NotFound("no dotnet executable is present on PATH".to_owned()))
}

fn list_sdks(dotnet: &Path) -> Result<String, HostfxrError> {
    let output = Command::new(dotnet)
        .arg("--list-sdks")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_NOLOGO", "1")
        .output()
        .map_err(|error| {
            HostfxrError::NotFound(format!("run {} --list-sdks: {error}", dotnet.display()))
        })?;
    if !output.status.success() {
        return Err(HostfxrError::NotFound(format!(
            "{} --list-sdks exited with {}",
            dotnet.display(),
            output.status
        )));
    }
    String::from_utf8(output.stdout).map_err(|error| {
        HostfxrError::NotFound(format!(
            "{} --list-sdks is not UTF-8: {error}",
            dotnet.display()
        ))
    })
}

/// `--list-sdks` prints `<version> [<sdk base>]`, and the root owns that base.
fn parse_sdk_root(line: &str) -> Option<PathBuf> {
    let (_, bracketed) = line.trim_end().split_once(' ')?;
    let base = bracketed.strip_prefix('[')?.strip_suffix(']')?;
    Path::new(base).parent().map(Path::to_path_buf)
}
