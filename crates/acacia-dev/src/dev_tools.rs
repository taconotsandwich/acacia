//! Tool pins from `.config/dev-tools.toml`. They are compiled in because the
//! Kani export and contract checks have no workspace root to read them from.

use std::sync::LazyLock;

use serde::Deserialize;

/// Where to get a missing or mismatched tool; acacia-dev only checks pins.
pub(crate) const INSTALL_HINT: &str =
    "run inside containers/fedora/run, or install the pinned version";

/// The pins acacia-dev reads. Only the images read the Android and JDK keys,
/// so unknown keys are allowed.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct DevTools {
    pub(crate) cargo_deny: String,
    pub(crate) cargo_hack: String,
    pub(crate) cargo_llvm_cov: String,
    pub(crate) cargo_machete: String,
    pub(crate) cargo_mutants: String,
    pub(crate) docfx: String,
    pub(crate) just: String,
    pub(crate) kani_verifier: String,
    pub(crate) mdbook: String,
    pub(crate) miri_toolchain: String,
}

pub(crate) static PINS: LazyLock<DevTools> = LazyLock::new(|| {
    toml::from_str(include_str!("../../../.config/dev-tools.toml"))
        .expect("parse .config/dev-tools.toml")
});
