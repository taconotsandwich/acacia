//! Which engine source a tool builds games against, and where builds of that
//! engine write.

use std::path::{Path, PathBuf};

use crate::install::InstallLayout;
#[cfg(not(target_arch = "wasm32"))]
use crate::{AcaciaPathError, AcaciaPaths, extend_with_path_bytes, install::INSTALL_IDENTITY_FILE};

/// Hex digits of the digest that names an engine's output root in the cache.
#[cfg(not(target_arch = "wasm32"))]
const ENGINE_OUTPUT_KEY_LENGTH: usize = 16;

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
