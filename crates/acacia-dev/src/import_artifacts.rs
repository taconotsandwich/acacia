use std::path::{Path, PathBuf};

use crate::test_artifacts::publish_executable;

#[cfg(windows)]
pub(crate) const IMPORT_FIXTURE_WORKER: &str =
    "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker.exe";
#[cfg(not(windows))]
pub(crate) const IMPORT_FIXTURE_WORKER: &str =
    "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker";

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(crate) const CORECLR_IMPORT_FIXTURE_WORKER: &str =
    "target/aarch64-apple-darwin/debug/deps/acacia-import-worker";
#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
pub(crate) const CORECLR_IMPORT_FIXTURE_WORKER: &str =
    "target/x86_64-unknown-linux-gnu/debug/deps/acacia-import-worker";
#[cfg(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc"))]
pub(crate) const CORECLR_IMPORT_FIXTURE_WORKER: &str =
    "target/x86_64-pc-windows-msvc/debug/deps/acacia-import-worker.exe";
#[cfg(not(any(
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"),
    all(target_os = "windows", target_arch = "x86_64", target_env = "msvc")
)))]
pub(crate) const CORECLR_IMPORT_FIXTURE_WORKER: &str =
    "target/unsupported-host/debug/deps/acacia-import-worker";

pub(crate) fn provision_coreclr_import_fixture(args: Vec<String>) -> Result<(), String> {
    let expected_args = [IMPORT_FIXTURE_WORKER, CORECLR_IMPORT_FIXTURE_WORKER];
    if args.iter().map(String::as_str).collect::<Vec<_>>() != expected_args {
        return Err(format!(
            "coreclr-import-fixture requires exact source and destination {:?}; received {args:?}",
            expected_args
        ));
    }
    let triple = coreclr_host_triple()?;
    let expected = PathBuf::from("target")
        .join(triple)
        .join("debug/deps")
        .join(format!(
            "acacia-import-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
    if expected != Path::new(CORECLR_IMPORT_FIXTURE_WORKER) {
        return Err(format!(
            "CoreCLR fixture destination {} does not match modeled host path {}",
            CORECLR_IMPORT_FIXTURE_WORKER,
            expected.display()
        ));
    }
    let root = super::workspace_root()?;
    publish_executable(
        "CoreCLR import fixture worker",
        &root.join(IMPORT_FIXTURE_WORKER),
        &root.join(CORECLR_IMPORT_FIXTURE_WORKER),
    )
}

fn coreclr_host_triple() -> Result<&'static str, String> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Ok("aarch64-apple-darwin")
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    {
        Ok("x86_64-unknown-linux-gnu")
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc"))]
    {
        Ok("x86_64-pc-windows-msvc")
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"),
        all(target_os = "windows", target_arch = "x86_64", target_env = "msvc")
    )))]
    {
        Err(format!(
            "CoreCLR fixture provisioning is unsupported on {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coreclr_fixture_destination_is_the_modeled_host_test_sibling() {
        let triple = coreclr_host_triple().unwrap();
        assert_eq!(
            Path::new(CORECLR_IMPORT_FIXTURE_WORKER),
            Path::new("target")
                .join(triple)
                .join("debug/deps")
                .join(format!(
                    "acacia-import-worker{}",
                    std::env::consts::EXE_SUFFIX
                ))
        );
    }

    #[test]
    fn coreclr_fixture_command_rejects_positional_arguments() {
        assert!(provision_coreclr_import_fixture(vec!["unexpected".to_owned()]).is_err());
    }
}
