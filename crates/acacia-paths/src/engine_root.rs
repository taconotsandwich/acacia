//! Which engine source a tool builds games against, where builds of that
//! engine write, and which managed engine build and tools the tool uses.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::install::InstallLayout;
#[cfg(not(target_arch = "wasm32"))]
use crate::{AcaciaPathError, AcaciaPaths, extend_with_path_bytes, install::INSTALL_IDENTITY_FILE};

/// Hex digits of the digest that names an engine's output root in the cache.
#[cfg(not(target_arch = "wasm32"))]
const ENGINE_OUTPUT_KEY_LENGTH: usize = 16;

/// Names a directory of prebuilt managed engine assemblies and build tools
/// that the running tool uses instead of its own.
const ENGINE_DIR_ENV: &str = "ACACIA_ENGINE_DIR";

/// The folders of a checkout's whole-engine .NET build that hold the managed
/// engine assembly and build tools, in probe order. The player build and
/// the editor build the weaver and the source generator in `Release`, so
/// each tool's `Release` output comes before the `Debug` output a developer
/// may have built by hand.
const CHECKOUT_TOOL_DIRS: [&str; 5] = [
    "bin/Acacia.Engine/Debug/net10.0",
    "bin/Acacia.SourceGenerator/Release/netstandard2.0",
    "bin/Acacia.SourceGenerator/Debug/netstandard2.0",
    "bin/Acacia.Weaver/Release/net10.0",
    "bin/Acacia.Weaver/Debug/net10.0",
];

/// Where the running tool takes its managed engine assembly
/// (`Acacia.Engine.dll`) and managed build tools (`Acacia.SourceGenerator.dll`,
/// `Acacia.Weaver.dll`) from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManagedToolSource {
    /// The directory `ACACIA_ENGINE_DIR` names, used as it is.
    EngineDir(PathBuf),
    /// The running install's managed directory
    /// ([`crate::install::Bundle::dotnet_dir`]), used as it is: an install
    /// never builds a managed tool and never reads a checkout's.
    Install(PathBuf),
    /// Cargo output: the whole-engine .NET build of the checkout the tool was
    /// compiled from, which the caller builds before it reads it.
    Checkout,
}

impl ManagedToolSource {
    /// The source of the running tool: `ACACIA_ENGINE_DIR` when it is set and
    /// not empty, else the install the tool runs from, else its checkout.
    #[must_use]
    pub fn current() -> Self {
        Self::select(std::env::var_os(ENGINE_DIR_ENV), InstallLayout::current().as_ref())
    }

    fn select(engine_dir: Option<OsString>, layout: Option<&InstallLayout>) -> Self {
        if let Some(dir) = engine_dir.filter(|dir| !dir.is_empty()) {
            return Self::EngineDir(PathBuf::from(dir));
        }
        match layout.and_then(InstallLayout::bundle) {
            Some(bundle) => Self::Install(bundle.dotnet_dir()),
            None => Self::Checkout,
        }
    }

    /// The directories that hold the assemblies and tools, in probe order: a
    /// prebuilt source's one directory, or for a checkout the folders of its
    /// whole-engine .NET build at `whole_engine_root`, none without that root.
    /// Only a checkout reads `whole_engine_root`, so a prebuilt source needs
    /// none.
    #[must_use]
    pub fn dirs(&self, whole_engine_root: Option<&Path>) -> Vec<PathBuf> {
        match (self, whole_engine_root) {
            (Self::EngineDir(dir) | Self::Install(dir), _) => vec![dir.clone()],
            (Self::Checkout, Some(root)) => CHECKOUT_TOOL_DIRS.iter().map(|dir| root.join(dir)).collect(),
            (Self::Checkout, None) => Vec::new(),
        }
    }

    /// The first `file_name` in [`Self::dirs`] that is a file.
    #[must_use]
    pub fn find(&self, whole_engine_root: Option<&Path>, file_name: &str) -> Option<PathBuf> {
        self.dirs(whole_engine_root)
            .into_iter()
            .map(|dir| dir.join(file_name))
            .find(|path| path.is_file())
    }
}

/// The engine source the running tool builds games against: the snapshot an
/// install ships ([`crate::install::Bundle::engine_source_dir`]), or the
/// checkout cargo output was compiled from.
#[must_use]
pub fn engine_source_root() -> PathBuf {
    engine_source_root_in(InstallLayout::current().as_ref())
}

fn engine_source_root_in(layout: Option<&InstallLayout>) -> PathBuf {
    match layout.and_then(InstallLayout::bundle) {
        Some(bundle) => bundle.engine_source_dir(),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .expect("acacia-paths crate lives under <repo>/crates/acacia-paths")
            .to_path_buf(),
    }
}

/// Where builds of the engine at `source_root` write.
///
/// A Git checkout writes under its own `target`. Any other source, such as an
/// install's snapshot, is read-only, so its builds write under the user cache
/// in `engine/<key>`: the key hashes the source's canonical path and the bytes
/// of the `engine-build.json` stamp at its root, so two sources of one commit
/// that differ in content never share outputs. A source with neither `.git`
/// nor a readable stamp is an error.
#[cfg(not(target_arch = "wasm32"))]
pub fn engine_output_root(source_root: &Path) -> Result<PathBuf, AcaciaPathError> {
    engine_output_root_with(source_root, || AcaciaPaths::discover().map(|paths| paths.cache_dir))
}

#[cfg(not(target_arch = "wasm32"))]
fn engine_output_root_with(
    source_root: &Path,
    cache_dir: impl FnOnce() -> Result<PathBuf, AcaciaPathError>,
) -> Result<PathBuf, AcaciaPathError> {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    if source_root.join(".git").exists() {
        return Ok(source_root.join("target"));
    }
    let stamp_path = source_root.join(INSTALL_IDENTITY_FILE);
    let stamp = std::fs::read(&stamp_path).map_err(|source| AcaciaPathError::UnreadableEngineStamp {
        path: stamp_path,
        source,
    })?;
    let canonical = source_root
        .canonicalize()
        .map_err(|source| AcaciaPathError::CanonicalizeEngineSource {
            path: source_root.to_path_buf(),
            source,
        })?;
    let mut identity = Vec::new();
    extend_with_path_bytes(&mut identity, &canonical);
    identity.push(0);
    identity.extend_from_slice(&stamp);
    let digest = Sha256::digest(&identity);
    let mut key = String::with_capacity(ENGINE_OUTPUT_KEY_LENGTH);
    for byte in &digest[..ENGINE_OUTPUT_KEY_LENGTH / 2] {
        let _ = write!(key, "{byte:02x}");
    }
    Ok(cache_dir()?.join("engine").join(key))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/engine_root/mod.rs"]
mod tests;
