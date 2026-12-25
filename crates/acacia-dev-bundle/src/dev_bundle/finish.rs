//! Completes a real-file copy of a staged bundle, which a package, an install
//! or a slot makes, so that it runs and builds games without this checkout or
//! the cache of the user who built it.

use std::path::{Path, PathBuf};

use acacia_paths::install::Bundle;

use super::{BundleError, file_ops::copy_dir_contents, native_libs::finish_native_libs};

/// Puts into `bundle` the shared libraries its files load and, when it has a
/// managed engine, the .NET SDK that builds C# against it. On macOS this comes
/// before the signing, which covers both.
pub(crate) fn finish_bundle_copy(root: &Path, bundle: &Bundle) -> Result<(), BundleError> {
    finish_native_libs(root, bundle)?;
    ship_dotnet_sdk(bundle, || {
        let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())?;
        Ok(sdk.root().to_path_buf())
    })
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
