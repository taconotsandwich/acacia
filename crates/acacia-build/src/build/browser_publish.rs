//! The receipt of the browser-wasm publish that filled a build's MSBuild cache.
//!
//! MSBuild runs a step again when an input is newer than its output or when
//! the list of sources, references or defines changed. The receipt covers what
//! that misses: arguments and SDKs, files the build replaces under one path,
//! project files and libraries that disappear or are older than the last
//! output, and data files that disappear. The C# sources are MSBuild's.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use acacia_asset::{Sha256Digest, hash_bytes, hash_file};
use acacia_fs::{WalkOptions, walk_files};

use super::{BuildContext, BuildError};

const BROWSER_PUBLISH_RECEIPT: &str = "browser-publish.toml";
const BROWSER_PUBLISH_RECEIPT_VERSION: u32 = 0;

/// Extensions of the files in the script folder that shape a publish and that
/// MSBuild compares by modification time alone.
const PROJECT_FILE_EXTENSIONS: [&str; 6] = ["csproj", "props", "targets", "rsp", "user", "dll"];

/// Files MSBuild, NuGet and the compiler pick up from the folders above a project.
const INHERITED_FILES: [&str; 6] = [
    "Directory.Build.props",
    "Directory.Build.targets",
    "Directory.Build.rsp",
    "Directory.Packages.props",
    ".editorconfig",
    ".globalconfig",
];

/// What a browser-wasm publish is made from, apart from the C# sources.
#[derive(Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BrowserPublishReceipt {
    #[serde(deserialize_with = "receipt_version")]
    version: u32,
    dotnet_sdk: String,
    /// The digest of the paths of the data files the source generator reads.
    data_files: Sha256Digest,
    /// The arguments of the publish, which carry the entry project, the
    /// configuration, the threads switch, the package defines and the test host.
    arguments: Vec<String>,
    /// Every input whose content decides, by path.
    files: BTreeMap<String, Sha256Digest>,
}

fn receipt_version<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let version = <u32 as serde::Deserialize>::deserialize(deserializer)?;
    if version != BROWSER_PUBLISH_RECEIPT_VERSION {
        return Err(serde::de::Error::custom(format!(
            "browser publish receipt: unsupported version {version}; expected {BROWSER_PUBLISH_RECEIPT_VERSION}"
        )));
    }
    Ok(version)
}

impl BrowserPublishReceipt {
    /// Captures the inputs as they are before the publish. `inputs` are the
    /// files the build hands to it: the engine, the bridge, the packed SDK and
    /// the test API.
    pub(super) fn capture(
        ctx: &BuildContext,
        dotnet_sdk: &str,
        arguments: &[String],
        inputs: &[&Path],
    ) -> Result<Self, BuildError> {
        let mut files = BTreeMap::new();
        for path in inputs.iter().map(|path| path.to_path_buf()).chain(project_files(ctx)?) {
            files.insert(path.to_string_lossy().into_owned(), hash_file(&path)?);
        }
        let mut data_paths = Vec::new();
        for path in data_files(ctx)? {
            data_paths.extend_from_slice(path.as_os_str().as_encoded_bytes());
            data_paths.push(b'\n');
        }
        Ok(Self {
            version: BROWSER_PUBLISH_RECEIPT_VERSION,
            dotnet_sdk: dotnet_sdk.to_owned(),
            data_files: hash_bytes(&data_paths),
            arguments: arguments.to_vec(),
            files,
        })
    }

    /// Whether the last publish into `cache_dir` succeeded with these inputs.
    pub(super) fn matches_last_publish(&self, cache_dir: &Path) -> bool {
        std::fs::read_to_string(cache_dir.join(BROWSER_PUBLISH_RECEIPT))
            .ok()
            .and_then(|encoded| toml::from_str::<Self>(&encoded).ok())
            .is_some_and(|last| last == *self)
    }

    /// Records a publish that began at `started` and succeeded. A source saved
    /// while the compiler ran is older than an output that does not have it,
    /// so such a publish leaves no receipt.
    pub(super) fn record(&self, ctx: &BuildContext, started: SystemTime) -> Result<(), BuildError> {
        if source_saved_since(ctx, started)? {
            return Ok(());
        }
        let encoded =
            toml::to_string_pretty(self).map_err(crate::error::WebBuildError::SerializeBrowserPublishReceipt)?;
        let path = ctx.paths.msbuild_dir().join(BROWSER_PUBLISH_RECEIPT);
        acacia_paths::durable_fs::atomic_write(&path, encoded.as_bytes())?;
        Ok(())
    }
}

pub(super) fn remove_browser_publish_receipt(cache_dir: &Path) -> Result<(), BuildError> {
    match std::fs::remove_file(cache_dir.join(BROWSER_PUBLISH_RECEIPT)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn scripts_dir(ctx: &BuildContext) -> PathBuf {
    ctx.asset_dir.join("scripts/csharp")
}

/// The files of the script folder without what a referenced library that does
/// not use `Acacia.Sdk` builds beside its project.
fn script_files(ctx: &BuildContext) -> std::io::Result<Vec<PathBuf>> {
    walk_files(&scripts_dir(ctx), WalkOptions::default().skip_dirs(&["bin", "obj"]))
}

fn project_files(ctx: &BuildContext) -> Result<Vec<PathBuf>, BuildError> {
    let mut files = script_files(ctx)?;
    files.retain(|path| {
        PROJECT_FILE_EXTENSIONS
            .iter()
            .any(|extension| has_extension(path, extension))
            || INHERITED_FILES
                .iter()
                .any(|name| path.file_name() == Some(OsStr::new(name)))
    });
    for directory in scripts_dir(ctx).ancestors().skip(1) {
        files.extend(
            INHERITED_FILES
                .map(|name| directory.join(name))
                .into_iter()
                .filter(|path| path.is_file()),
        );
    }
    Ok(files)
}

/// The `.acaciadata` files `Acacia.Sdk` gives the source generator, and the
/// other ones that lie beside them.
fn data_files(ctx: &BuildContext) -> Result<Vec<PathBuf>, BuildError> {
    let mut files = Vec::new();
    for directory in [
        ctx.asset_dir.clone(),
        acacia_paths::project_bindings_dir(&ctx.project_dir),
        ctx.project_dir.join("settings/project"),
    ] {
        files.extend(walk_files(&directory, WalkOptions::default().missing_dir_empty())?);
    }
    files.retain(|path| has_extension(path, "acaciadata"));
    Ok(files)
}

fn source_saved_since(ctx: &BuildContext, started: SystemTime) -> Result<bool, BuildError> {
    let mut sources = script_files(ctx)?;
    sources.retain(|path| has_extension(path, "cs"));
    sources.extend(data_files(ctx)?);
    for path in sources {
        if std::fs::metadata(&path)?.modified()? >= started {
            return Ok(true);
        }
    }
    Ok(false)
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|actual| actual.eq_ignore_ascii_case(extension))
}

#[cfg(test)]
#[path = "../tests/build/browser_publish.rs"]
mod tests;
