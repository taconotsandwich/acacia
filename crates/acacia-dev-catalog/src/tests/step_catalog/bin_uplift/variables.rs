//! Which variables in a Cargo command's environment change the bins it
//! builds, by a rule rather than a list.

use std::collections::BTreeSet;

/// Whether a variable a command sets or removes changes the bins Cargo
/// builds, not only where it leaves them or how it reports:
/// - `CARGO_BUILD_*`, `CARGO_PROFILE_*`, `CARGO_UNSTABLE_*` and a target's
///   linker and flags are the Cargo settings every unit's fingerprint holds,
///   save the build settings that place output or schedule jobs;
/// - the compiler, its wrappers and flags, the toolchain rustup picks and
///   the homes that locate them, and incremental codegen, change every unit;
/// - `watched` are the variables the workspace's build scripts rerun for and
///   its `env!` and `option_env!` read, which Cargo also tracks, save those
///   Cargo sets itself for every crate it compiles.
///
/// Any other variable reaches the bins only at run time.
pub(super) fn changes_build(name: &str, watched: &BTreeSet<String>) -> bool {
    const SET_BY_CARGO: [&str; 9] = [
        "CARGO",
        "CARGO_MANIFEST_DIR",
        "CARGO_MANIFEST_PATH",
        "CARGO_CRATE_NAME",
        "CARGO_BIN_NAME",
        "CARGO_PRIMARY_PACKAGE",
        "CARGO_TARGET_TMPDIR",
        "CARGO_RUSTC_CURRENT_DIR",
        "OUT_DIR",
    ];
    const PLACEMENT: [&str; 8] = [
        "TARGET",
        "TARGET_DIR",
        "BUILD_DIR",
        "JOBS",
        "RUSTDOCFLAGS",
        "DEP_INFO_BASEDIR",
        "PIPELINING",
        "WARNINGS",
    ];
    const COMPILER: [&str; 11] = [
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "RUSTC",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "RUSTUP_TOOLCHAIN",
        "RUSTUP_HOME",
        "CARGO_INCREMENTAL",
        "CARGO_HOME",
        "HOME",
        "USERPROFILE",
    ];
    if SET_BY_CARGO.contains(&name)
        || name.starts_with("CARGO_PKG_")
        || name.starts_with("CARGO_BIN_EXE_")
    {
        return false;
    }
    if watched.contains(name) || COMPILER.contains(&name) {
        return true;
    }
    if let Some(key) = name.strip_prefix("CARGO_BUILD_") {
        return !PLACEMENT.contains(&key);
    }
    if let Some(key) = name.strip_prefix("CARGO_TARGET_") {
        return key.ends_with("_LINKER") || key.ends_with("_RUSTFLAGS");
    }
    name.starts_with("CARGO_PROFILE_") || name.starts_with("CARGO_UNSTABLE_")
}
