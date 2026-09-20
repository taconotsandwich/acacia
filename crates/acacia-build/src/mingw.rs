use std::path::PathBuf;

use crate::BuildError;

/// Resolve the same MinGW toolchain for cross-linking and runtime DLL staging.
/// The executable lookup handles PATHEXT on Windows.
pub(crate) fn resolve_mingw_tool(name: &str) -> Result<PathBuf, BuildError> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    for extra in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        dirs.push(PathBuf::from(extra));
    }
    acacia_fs::find_executable_in(name, dirs).ok_or_else(|| {
        BuildError::Other(format!(
            "Windows cross-build requires the MinGW-w64 toolchain: `{name}` was not found on PATH or in the common Homebrew bin directories. Install it with `brew install mingw-w64`."
        ))
    })
}
