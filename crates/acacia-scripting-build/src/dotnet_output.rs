//! Where a managed engine build writes, and the lock that guards it.
//!
//! The repository's `Directory.Build.props` puts a project's `bin` and `obj`
//! under the `AcaciaDotnetOutputRoot` property. `Acacia.Engine.csproj` compiles
//! a different assembly for each [`EngineBuildSettings`] value, so each value
//! has a root of its own: `target/dotnet` belongs to the whole engine's plain
//! editor build, which tests and tools read without building, and every other
//! value is keyed under `target/dotnet/filtered`. Builds that share a root
//! share its `obj`, so each holds that root's lock while its MSBuild runs.

use std::{
    fmt::Write as _,
    fs::OpenOptions,
    path::{Path, PathBuf},
    time::Instant,
};

use acacia_file_lock::FileLock;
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
    pub fn output_root(&self, workspace: &Path) -> PathBuf {
        let dotnet = workspace.join("target/dotnet");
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
        let digest = Sha256::digest(identity.as_bytes());
        let mut key = String::with_capacity(KEY_LENGTH);
        for byte in &digest[..KEY_LENGTH / 2] {
            let _ = write!(key, "{byte:02x}");
        }
        dotnet.join("filtered").join(key)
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

/// An MSBuild global property argument, with the characters MSBuild reads as
/// syntax escaped.
pub fn msbuild_property_arg(name: &str, value: &str) -> String {
    format!("-p:{name}={}", value.replace('%', "%25").replace(';', "%3B"))
}

#[derive(Debug, thiserror::Error)]
pub enum DotnetOutputError {
    #[error("prepare the managed build output {root}: {source}")]
    Io {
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
    let io = |source| DotnetOutputError::Io {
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
