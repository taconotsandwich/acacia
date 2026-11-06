use std::env;

/// `cargo run` hands a binary its own package environment, `CARGO` and
/// `OUT_DIR`, and every child cargo would inherit them. Build scripts that
/// watch those names, such as ring's and acacia-acceptance's, would then
/// rerun and rebuild their dependents. Call this first in `main`, before any
/// thread starts.
pub fn drop_cargo_run_environment() {
    for (name, _) in env::vars_os() {
        if name.to_str().is_some_and(is_cargo_package_variable) {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { env::remove_var(name) };
        }
    }
}

/// Without `CARGO`, child builds run `cargo` from PATH, and the rustup proxy
/// there resolves the same toolchain from the inherited `RUSTUP_TOOLCHAIN`.
fn is_cargo_package_variable(name: &str) -> bool {
    name.starts_with("CARGO_PKG_")
        || matches!(
            name,
            "CARGO"
                | "OUT_DIR"
                | "CARGO_MANIFEST_DIR"
                | "CARGO_MANIFEST_PATH"
                | "CARGO_MANIFEST_LINKS"
        )
}

#[cfg(test)]
#[path = "tests/environment.rs"]
mod tests;
