use std::path::{Path, PathBuf};

/// Cargo records workspace-relative source paths and checks their mtimes. A
/// project switching engine checkouts must not reuse a newer artifact built
/// from a different checkout whose same-named source files were older.
pub(super) fn engine_source_cache(
    cache_root: &Path,
    engine_root: &Path,
) -> std::io::Result<PathBuf> {
    let canonical_root = engine_root.canonicalize()?;
    let identity = acacia_asset::hash_bytes(canonical_root.as_os_str().as_encoded_bytes());
    Ok(cache_root.join(identity.as_str()))
}

#[cfg(test)]
#[path = "../tests/build/runtime_cache.rs"]
mod tests;
