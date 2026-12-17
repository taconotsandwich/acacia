//! Where a managed engine build writes, and the lock that guards it.
//!
//! The repository's `Directory.Build.props` puts a project's `bin` and `obj`
//! under the `AcaciaDotnetOutputRoot` property. `Acacia.Engine.csproj` compiles
//! a different assembly for each [`EngineBuildSettings`] value, so each value
//! has a root of its own: `target/dotnet` belongs to the whole engine's plain
//! editor build, which tests and tools read without building, and every other
//! value is keyed under `target/dotnet/filtered`. Builds that share a root
//! share its `obj`, so each holds that root's lock while its MSBuild runs.
//! An installed engine is read-only, so its roots sit in the user cache.

use std::{
    fmt::Write as _,
    fs::OpenOptions,
    path::{Path, PathBuf},
    time::Instant,
};

use acacia_file_lock::FileLock;
use acacia_paths::{
    AcaciaPaths,
    install::{Bundle, INSTALL_IDENTITY_FILE, InstallLayout},
};
use sha2::{Digest, Sha256};

/// Hex digits of the settings' digest that name a keyed root.
const KEY_LENGTH: usize = 16;

/// Everything a build passes to MSBuild that changes what `Acacia.Engine`
/// compiles and that no standard path separates. Configuration and runtime
/// identifier are path components of `bin` and `obj`, so they are not here.
#[derive(Clone, Copy, Debug)]
pub struct EngineBuildSettings<'a> {
    /// The `;`-separated engine package defines; empty for the whole engine.
    pub package_defines: &'a str,
    /// `AcaciaEditor`: the editor-only code and references.
    pub editor: bool,
    /// `AcaciaBrowser`: the browser-wasm engine.
    pub browser: bool,
    /// `AcaciaNativeAot` with `AcaciaUsePrebuiltSourceGenerator`: the
    /// NativeAOT engine, which takes its source generator prebuilt.
    pub native_aot: bool,
}

/// The whole engine's plain editor build, the only value whose root is
/// `target/dotnet`. Tools without engine flags build there too.
pub const WHOLE_ENGINE: EngineBuildSettings<'static> = EngineBuildSettings {
    package_defines: "",
    editor: true,
    browser: false,
    native_aot: false,
};

impl EngineBuildSettings<'_> {
    /// The root this value writes under. Order, repeats and blank entries of
    /// the defines do not change it. This is the only place the rule exists.
    ///
    /// A checkout writes under its own `target/dotnet`. An installed engine
    /// is read-only, so it writes under the user cache instead, in a
    /// directory keyed by the engine source root and the install's identity
    /// stamp: bundles of one commit that differ in content never share one.
    pub fn output_root(&self, workspace: &Path) -> PathBuf {
        let install = InstallLayout::current()
            .as_ref()
            .and_then(InstallLayout::bundle)
            .cloned()
            .zip(AcaciaPaths::discover().ok());
        let cache = install.as_ref().map(|(bundle, paths)| (bundle, paths.cache_dir()));
        self.output_root_with(workspace, cache)
    }

    fn output_root_with(&self, workspace: &Path, install_cache: Option<(&Bundle, &Path)>) -> PathBuf {
        let dotnet = install_cache
            .and_then(|(bundle, cache)| installed_dotnet_root(bundle, cache, workspace))
            .unwrap_or_else(|| workspace.join("target/dotnet"));
        let defines = self.sorted_defines();
        if defines.is_empty() && self.editor && !self.browser && !self.native_aot {
            return dotnet;
        }
        let mut identity = defines.join(";");
        let _ = write!(
            identity,
            "\neditor={}\nbrowser={}\nnative_aot={}",
            self.editor, self.browser, self.native_aot
        );
        dotnet.join("filtered").join(digest_key(identity.as_bytes()))
    }

    /// The MSBuild arguments that make a build compile this value into
    /// `root`, which is [`Self::output_root`] for the same workspace.
    pub fn msbuild_arguments(&self, root: &Path) -> Vec<String> {
        let mut arguments = Vec::new();
        if !self.package_defines.is_empty() {
            arguments.push(msbuild_property_arg("AcaciaEnginePackageDefines", self.package_defines));
        }
        arguments.extend(self.flavour_arguments());
        arguments.push(msbuild_property_arg("AcaciaDotnetOutputRoot", &root.to_string_lossy()));
        arguments
    }

    /// The arguments for the flags alone, for a build with no root of its own.
    pub(crate) fn flavour_arguments(&self) -> Vec<String> {
        let mut arguments = vec![msbuild_property_arg("AcaciaEditor", &self.editor.to_string())];
        if self.browser {
            arguments.push(msbuild_property_arg("AcaciaBrowser", "true"));
        }
        if self.native_aot {
            arguments.push(msbuild_property_arg("AcaciaNativeAot", "true"));
            arguments.push(msbuild_property_arg("AcaciaUsePrebuiltSourceGenerator", "true"));
        }
        arguments
    }

    fn sorted_defines(&self) -> Vec<&str> {
        let mut defines: Vec<&str> = self
            .package_defines
            .split(';')
            .map(str::trim)
            .filter(|define| !define.is_empty())
            .collect();
        defines.sort_unstable();
        defines.dedup();
        defines
    }
}

/// The first [`KEY_LENGTH`] hex digits of the SHA-256 of `identity`.
fn digest_key(identity: &[u8]) -> String {
    let digest = Sha256::digest(identity);
    let mut key = String::with_capacity(KEY_LENGTH);
    for byte in &digest[..KEY_LENGTH / 2] {
        let _ = write!(key, "{byte:02x}");
    }
    key
}

/// The `target/dotnet` equivalent of an install: `engine-builds/<key>/dotnet`
/// under the user cache. The key hashes the engine source root's canonical path
/// and the install's identity stamp. `None` when the stamp cannot be read.
fn installed_dotnet_root(bundle: &Bundle, cache_dir: &Path, workspace: &Path) -> Option<PathBuf> {
    let stamp = std::fs::read(bundle.resources_dir().join(INSTALL_IDENTITY_FILE)).ok()?;
    let source = dunce::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let mut identity = source.to_string_lossy().into_owned().into_bytes();
    identity.push(0);
    identity.extend_from_slice(&stamp);
    Some(
        cache_dir
            .join("engine-builds")
            .join(digest_key(&identity))
            .join("dotnet"),
    )
}

/// An MSBuild global property argument, with the characters MSBuild reads as
/// syntax escaped.
pub fn msbuild_property_arg(name: &str, value: &str) -> String {
    format!("-p:{name}={}", value.replace('%', "%25").replace(';', "%3B"))
}

#[derive(Debug, thiserror::Error)]
pub enum DotnetOutputError {
    #[error("prepare the managed build output {root}: {source}")]
    IO {
        root: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),
}

/// Take the exclusive lock of an output root, waiting for its holder within
/// the caller's deadline and cancellation.
pub fn lock_engine_output_root(
    root: &Path,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<FileLock, DotnetOutputError> {
    let io = |source| DotnetOutputError::IO {
        root: root.to_path_buf(),
        source,
    };
    std::fs::create_dir_all(root).map_err(io)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".lock"))
        .map_err(io)?;
    let description = format!("wait for the managed build output {}", root.display());
    Ok(acacia_process_supervisor::lock_file(
        file,
        &description,
        deadline,
        should_cancel,
    )?)
}

#[cfg(test)]
#[path = "tests/dotnet_output/mod.rs"]
mod tests;
