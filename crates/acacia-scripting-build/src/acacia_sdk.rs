use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use acacia_download::DownloadControl;
use acacia_download::archive::{self, ArchiveFormat};
use acacia_fs::{WalkOptions, walk_files};
use acacia_paths::install::InstallLayout;
use sha2::{Digest, Sha256};

use crate::{DotnetSdk, DotnetSdkControl, DotnetSdkError, WHOLE_ENGINE, lock_engine_output_root, msbuild_property_arg};

/// NuGet package ID of the Acacia MSBuild project SDK.
pub const ACACIA_SDK_PACKAGE_ID: &str = "Acacia.Sdk";

/// Environment variable overriding the local NuGet source directory carrying `Acacia.Sdk.<version>.nupkg`.
pub const ACACIA_SDK_SOURCE_ENV: &str = "ACACIA_SDK_SOURCE";

/// NuGet package file name for `Acacia.Sdk` at `version`.
pub fn acacia_sdk_nupkg_name(version: &str) -> String {
    format!("{ACACIA_SDK_PACKAGE_ID}.{version}.nupkg")
}

/// Resolve an existing local NuGet package source directory containing `Acacia.Sdk.<version>.nupkg`.
///
/// Probing order:
/// 1. `ACACIA_SDK_SOURCE` environment variable (explicit override)
/// 2. The running install's `lib/dotnet/nuget` when executing from a staged bundle
/// 3. `<workspace>/target/dotnet/nuget` when executing from a source checkout
pub fn resolve_acacia_sdk_source(workspace: Option<&Path>, version: &str) -> Option<PathBuf> {
    let nupkg = acacia_sdk_nupkg_name(version);
    resolve_acacia_sdk_source_in(
        std::env::var_os(ACACIA_SDK_SOURCE_ENV).map(PathBuf::from),
        InstallLayout::current()
            .as_ref()
            .and_then(InstallLayout::bundle)
            .map(|bundle| bundle.dotnet_dir().join("nuget")),
        workspace.map(|root| root.join("target/dotnet/nuget")),
        &nupkg,
    )
}

fn resolve_acacia_sdk_source_in(
    explicit: Option<PathBuf>,
    bundled: Option<PathBuf>,
    workspace_feed: Option<PathBuf>,
    nupkg: &str,
) -> Option<PathBuf> {
    if let Some(dir) = explicit
        && dir.join(nupkg).is_file()
    {
        return Some(dir);
    }
    if let Some(dir) = bundled {
        return dir.join(nupkg).is_file().then_some(dir);
    }
    workspace_feed.filter(|dir| dir.join(nupkg).is_file())
}

/// Ensure a local NuGet package source directory containing `Acacia.Sdk.<version>.nupkg` is ready.
///
/// Uses `ACACIA_SDK_SOURCE` or the staged bundle's own `lib/dotnet/nuget` when running from an install.
/// Otherwise packs `dotnet/Acacia/Sdk/Acacia.Sdk.csproj` from `workspace` into `target/dotnet/nuget`.
pub fn ensure_acacia_sdk_source(
    dotnet: &DotnetSdk,
    workspace: Option<&Path>,
    version: &str,
    control: &DotnetSdkControl,
) -> Result<PathBuf, DotnetSdkError> {
    control.check()?;
    let nupkg = acacia_sdk_nupkg_name(version);
    if let Some(dir) = std::env::var_os(ACACIA_SDK_SOURCE_ENV).map(PathBuf::from) {
        if dir.join(&nupkg).is_file() {
            return Ok(dir);
        }
        return Err(DotnetSdkError::InvalidInstall(format!(
            "{ACACIA_SDK_SOURCE_ENV} does not contain {nupkg}: {}",
            dir.display()
        )));
    }
    if let Some(bundle) = InstallLayout::current().as_ref().and_then(InstallLayout::bundle) {
        let dir = bundle.dotnet_sdk_source_dir();
        if dir.join(&nupkg).is_file() {
            return Ok(dir);
        }
        return Err(DotnetSdkError::InvalidInstall(format!(
            "installed bundle is missing {nupkg} under {}",
            dir.display()
        )));
    }
    let Some(root) = workspace else {
        return Err(DotnetSdkError::InvalidInstall(format!(
            "{nupkg} source is unavailable; install Acacia or set {ACACIA_SDK_SOURCE_ENV}"
        )));
    };
    pack_workspace_acacia_sdk(dotnet, root, version, control)
}

/// Pack `dotnet/Acacia/Sdk/Acacia.Sdk.csproj` from `workspace` into `<workspace>/target/dotnet/nuget`.
///
/// The feed keeps the package it has when the packed one holds the same entries.
pub fn pack_workspace_acacia_sdk(
    dotnet: &DotnetSdk,
    workspace: &Path,
    version: &str,
    control: &DotnetSdkControl,
) -> Result<PathBuf, DotnetSdkError> {
    control.check()?;
    let sdk_project = workspace.join("dotnet/Acacia/Sdk/Acacia.Sdk.csproj");
    if !sdk_project.is_file() {
        return Err(DotnetSdkError::InvalidInstall(format!(
            "Acacia.Sdk project is missing at {}",
            sdk_project.display()
        )));
    }
    let output_root = WHOLE_ENGINE.output_root(&acacia_paths::engine_output_root(workspace)?);
    let feed_dir = workspace.join("target/dotnet/nuget");
    std::fs::create_dir_all(&feed_dir)
        .map_err(|source| DotnetSdkError::io("create workspace Acacia.Sdk feed", &feed_dir, source))?;

    let _lock = lock_engine_output_root(&output_root, control.deadline, &|| control.canceled())?;
    let staging_dir = workspace.join("target/dotnet/nuget-staging");
    remove_staging(&staging_dir)?;
    std::fs::create_dir_all(&staging_dir)
        .map_err(|source| DotnetSdkError::io("create Acacia.Sdk staging directory", &staging_dir, source))?;

    let mut command = dotnet.command_in(workspace);
    command
        .arg("pack")
        .arg(&sdk_project)
        .args(["-c", "Release", "--nologo", "-v", "quiet"])
        .arg("-o")
        .arg(&staging_dir)
        .arg(msbuild_property_arg("Version", version));
    let output = acacia_process_supervisor::run_captured(&mut command, "pack Acacia.Sdk", control.deadline, &|| {
        control.canceled()
    })?;
    if !output.status.success() {
        return Err(DotnetSdkError::InvalidInstall(format!(
            "packing Acacia.Sdk failed with {}: stdout: {}; stderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stdout).trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let nupkg = acacia_sdk_nupkg_name(version);
    let packed = staging_dir.join(&nupkg);
    if !packed.is_file() {
        return Err(DotnetSdkError::InvalidInstall(format!(
            "Acacia.Sdk pack did not produce {}",
            packed.display()
        )));
    }
    let published = feed_dir.join(&nupkg);
    if !hold_the_same_entries(&packed, &published, &staging_dir, control) {
        acacia_paths::durable_fs::rename(&packed, &published)
            .map_err(|source| DotnetSdkError::io("publish the packed Acacia.Sdk", &published, source))?;
    }
    remove_staging(&staging_dir)?;
    Ok(feed_dir)
}

fn remove_staging(directory: &Path) -> Result<(), DotnetSdkError> {
    match std::fs::remove_dir_all(directory) {
        Err(source) if source.kind() != std::io::ErrorKind::NotFound => Err(DotnetSdkError::io(
            "remove Acacia.Sdk staging directory",
            directory,
            source,
        )),
        _ => Ok(()),
    }
}

/// Whether two packages hold the same files with the same content. The bytes of a package also carry the
/// time it was packed at, and the private SDK home is named by them. A package that cannot be read holds
/// nothing that is worth keeping. Both are extracted below `scratch`.
fn hold_the_same_entries(packed: &Path, published: &Path, scratch: &Path, control: &DotnetSdkControl) -> bool {
    let control = DownloadControl::new("Acacia.Sdk comparison", control.deadline, control.cancellation.clone());
    let entries = |package: &Path, name: &str| -> Option<Vec<(PathBuf, Vec<u8>)>> {
        let root = scratch.join(name);
        archive::extract(package, ArchiveFormat::Zip, &root, &control).ok()?;
        let files = walk_files(&root, WalkOptions::default()).ok()?;
        files
            .into_iter()
            .map(|file| Some((file.strip_prefix(&root).ok()?.to_path_buf(), std::fs::read(&file).ok()?)))
            .collect()
    };
    entries(packed, "packed").is_some_and(|packed| entries(published, "published") == Some(packed))
}

/// Content-addressed private `DOTNET_CLI_HOME` and `NUGET_PACKAGES` rooted under `base_cli_home`
/// so `dotnet` resolves `Acacia.Sdk` from `feed_dir` without touching the user's real `~/.nuget`.
pub(crate) fn prepare_private_sdk_home(
    base_cli_home: &Path,
    feed_dir: &Path,
    version: &str,
    host_fallback_packages: Option<&Path>,
) -> Result<(PathBuf, PathBuf), DotnetSdkError> {
    let nupkg_path = feed_dir.join(acacia_sdk_nupkg_name(version));
    let nupkg_bytes = std::fs::read(&nupkg_path)
        .map_err(|source| DotnetSdkError::io("read Acacia.Sdk package", &nupkg_path, source))?;
    let canonical_feed = dunce::canonicalize(feed_dir).unwrap_or_else(|_| feed_dir.to_path_buf());
    let fallback = host_fallback_packages
        .filter(|path| path.is_dir())
        .map(|path| dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()));

    let key = sdk_home_key(&nupkg_bytes, &canonical_feed, fallback.as_deref());
    let sdk_home = base_cli_home.join("sdk-homes").join(key);
    let nuget_config_dir = sdk_home.join(".nuget").join("NuGet");
    let nuget_packages_dir = sdk_home.join(".nuget").join("packages");
    std::fs::create_dir_all(&nuget_config_dir)
        .map_err(|source| DotnetSdkError::io("create private NuGet config directory", &nuget_config_dir, source))?;
    std::fs::create_dir_all(&nuget_packages_dir)
        .map_err(|source| DotnetSdkError::io("create private NuGet packages directory", &nuget_packages_dir, source))?;

    let config_path = nuget_config_dir.join("NuGet.Config");
    let config_xml = render_private_nuget_config(&canonical_feed, fallback.as_deref());
    if std::fs::read(&config_path).ok().as_deref() != Some(config_xml.as_bytes()) {
        crate::dotnet_sdk::write_file_atomically(&config_path, config_xml.as_bytes(), ".acacia-nuget-config")?;
    }
    Ok((sdk_home, nuget_packages_dir))
}

pub(crate) fn detect_host_nuget_packages_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("NUGET_PACKAGES").filter(|value| !value.is_empty()) {
        let path = PathBuf::from(dir);
        if path.is_dir() {
            return Some(path);
        }
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())?;
    let default_cache = PathBuf::from(home).join(".nuget").join("packages");
    default_cache.is_dir().then_some(default_cache)
}

fn sdk_home_key(nupkg_bytes: &[u8], feed_dir: &Path, fallback: Option<&Path>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(nupkg_bytes);
    hasher.update(b"\nfeed=");
    hasher.update(feed_dir.to_string_lossy().as_bytes());
    if let Some(fallback) = fallback {
        hasher.update(b"\nfallback=");
        hasher.update(fallback.to_string_lossy().as_bytes());
    }
    let digest = hasher.finalize();
    let mut key = String::with_capacity(16);
    for byte in &digest[..8] {
        let _ = write!(key, "{byte:02x}");
    }
    key
}

/// Key of the local feed in the private NuGet configuration.
const ENGINE_PACKAGE_SOURCE: &str = "Acacia";

/// Key of the public feed in the private NuGet configuration.
const PUBLIC_PACKAGE_SOURCE: &str = "nuget.org";

/// Package ids only the local feed answers: every id under the engine's prefix, which holds
/// [`ACACIA_SDK_PACKAGE_ID`], the one package the feed ships.
const ENGINE_PACKAGE_ID_PATTERN: &str = "Acacia.*";

/// The private NuGet configuration. Both sections start with `clear`, so no source or mapping of a
/// machine-wide configuration is left. NuGet restores an id from the sources of the longest pattern
/// that matches it and from no other, so an engine id is asked of the local feed alone and is never
/// sent to the public one, where anyone could publish it.
fn render_private_nuget_config(feed_dir: &Path, fallback: Option<&Path>) -> String {
    let feed = xml_escape(&feed_dir.to_string_lossy());
    let fallback_section = match fallback {
        Some(path) => {
            let escaped = xml_escape(&path.to_string_lossy());
            format!(
                "\n  <fallbackPackageFolders>\n    \
                 <add key=\"HostNuGetPackages\" value=\"{escaped}\" />\n  \
                 </fallbackPackageFolders>"
            )
        }
        None => String::new(),
    };
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<configuration>
  <packageSources>
    <clear />
    <add key="{ENGINE_PACKAGE_SOURCE}" value="{feed}" />
    <add key="{PUBLIC_PACKAGE_SOURCE}" value="https://api.nuget.org/v3/index.json" protocolVersion="3" />
  </packageSources>
  <packageSourceMapping>
    <clear />
    <packageSource key="{ENGINE_PACKAGE_SOURCE}">
      <package pattern="{ENGINE_PACKAGE_ID_PATTERN}" />
    </packageSource>
    <packageSource key="{PUBLIC_PACKAGE_SOURCE}">
      <package pattern="*" />
    </packageSource>
  </packageSourceMapping>{fallback_section}
</configuration>
"#
    )
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
#[path = "tests/acacia_sdk/mod.rs"]
mod tests;
