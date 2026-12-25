//! Completes a real-file copy of a staged bundle, which a package, an install
//! or a slot makes, so that it runs and builds games without this checkout or
//! the cache of the user who built it.

use std::path::{Path, PathBuf};

use acacia_dev_support::ToolRequirementError;
use acacia_paths::install::Bundle;

use super::{
    BundleError,
    file_ops::{copy_dir_contents, copy_file_to_dir},
    native_libs::finish_native_libs,
};

/// Whether engine crates have code for nasm on this host, which a bundle
/// builds games for: only x86-64 Linux of the hosts a bundle runs on.
const ASSEMBLES_WITH_NASM: bool = cfg!(all(target_os = "linux", target_arch = "x86_64"));

/// Puts into `bundle` the shared libraries its files load, nasm where a game
/// build needs it and, when it has a managed engine, the .NET SDK that builds
/// C# against it. On macOS this comes before the signing, which covers all.
pub(crate) fn finish_bundle_copy(root: &Path, bundle: &Bundle) -> Result<(), BundleError> {
    finish_native_libs(root, bundle)?;
    if ASSEMBLES_WITH_NASM {
        ship_nasm(bundle, acacia_fs::find_executable("nasm"))?;
    }
    ship_dotnet_sdk(bundle, || {
        let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())?;
        Ok(sdk.root().to_path_buf())
    })
}

/// Copies `nasm`, the one the engine itself was built with, and its license to
/// where the bundle's tools look for it. The license lies where the pinned
/// local tool and Linux distributions keep it, in `share/licenses` beside the
/// program's `bin`.
fn ship_nasm(bundle: &Bundle, nasm: Option<PathBuf>) -> Result<(), BundleError> {
    let nasm = nasm.ok_or_else(|| ToolRequirementError::Missing { tool: "nasm".into() })?;
    let nasm = nasm.canonicalize().map_err(|source| BundleError::IO {
        action: "resolve",
        path: nasm,
        source,
    })?;
    let license = nasm.with_file_name("..").join("share/licenses/nasm/LICENSE");
    copy_file_to_dir(&nasm, &bundle.nasm_dir())?;
    copy_file_to_dir(&license, &bundle.nasm_dir())
}

/// Copies the SDK at the root `sdk` answers, with its license and third-party
/// notices, to where the bundle's tools look for it.
fn ship_dotnet_sdk(bundle: &Bundle, sdk: impl FnOnce() -> Result<PathBuf, BundleError>) -> Result<(), BundleError> {
    if !bundle.dotnet_dir().is_dir() {
        return Ok(());
    }
    copy_dir_contents(&sdk()?, &bundle.dotnet_toolchain_dir())
}

#[cfg(test)]
#[path = "../tests/dev_bundle/finish/mod.rs"]
mod tests;
