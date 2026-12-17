//! The checkout the generator's tests were compiled from, which they always
//! run against. The library tests, the binary's tests and the integration
//! tests all include this file; everything else takes the API root as an
//! argument.

use std::path::{Path, PathBuf};

pub(crate) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("acacia-bindgen must live under crates/")
        .to_path_buf()
}
