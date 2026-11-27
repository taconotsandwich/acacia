//! Tool pins from `.config/dev-tools.toml`. They are compiled in because the
//! Kani export and contract checks have no workspace root to read them from.

use std::sync::LazyLock;

use serde::Deserialize;

/// Where to get a missing or mismatched tool; the dev tools only check pins.
pub const INSTALL_HINT: &str = "run inside containers/fedora/run, or install the pinned version";

/// The pins the dev tools read. Only the images read the Android and JDK keys,
/// so unknown keys are allowed.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct DevTools {
    pub cargo_deny: String,
    pub cargo_hack: String,
    pub cargo_llvm_cov: String,
    pub cargo_machete: String,
    pub cargo_mutants: String,
    pub docfx: String,
    pub just: String,
    pub kani_verifier: String,
    pub mdbook: String,
    pub miri_toolchain: String,
    pub sccache: String,
}

pub static PINS: LazyLock<DevTools> = LazyLock::new(|| {
    toml::from_str(include_str!("../../../.config/dev-tools.toml"))
        .expect("parse .config/dev-tools.toml")
});
