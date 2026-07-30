use std::{
    fs,
    path::{Path, PathBuf},
};

use super::super::super::super::{PLATFORM_ANDROID_NDK_BIN_ENV, PLATFORM_WEB_RUST_LLD_ENV};
use super::super::super::executable_artifacts::{
    ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact,
};
use super::super::artifact::PlatformBuildCase;
use super::wasm_bindgen_host::LOCKED_WASM_BINDGEN_VERSION;
use crate::executable_artifact::{executable_identity_token, ExecutableFileIdentity};

pub(super) struct PreparedWorkerHost {
    source_test_executable: ExecutableFileIdentity,
    hosted_test_executable: ExecutableFileIdentity,
    pub(super) import_worker: HostedExecutableArtifact,
}

impl PreparedWorkerHost {
    pub(super) fn test_executable(&self) -> &Path {
        self.hosted_test_executable.canonical_path()
    }

    pub(super) fn validate_unchanged(
        &self,
        retained_import_worker: &RequiredExecutableArtifact,
    ) -> Result<(), String> {
        self.source_test_executable
            .validate_unchanged()
            .map_err(|error| format!("validate retained platform-build test binary: {error}"))?;
        self.hosted_test_executable
            .validate_unchanged()
            .map_err(|error| format!("validate hosted platform-build test binary: {error}"))?;
        self.hosted_test_executable
            .validate_same_bytes(&self.source_test_executable)?;
        self.import_worker
            .validate_unchanged(retained_import_worker)
            .map_err(|error| format!("validate hosted platform-build import worker: {error}"))
    }
}

pub(super) fn prepare_worker_host(
    scenario_root: &Path,
    import_worker: &RequiredExecutableArtifact,
) -> Result<PreparedWorkerHost, String> {
    let host_root = scenario_root.join("platform-build-worker-host");
    fs::create_dir(&host_root)
        .map_err(|error| format!("create isolated platform-build worker host: {error}"))?;
    let source_host = std::env::current_exe()
        .map_err(|error| format!("resolve platform-build test binary: {error}"))?
        .canonicalize()
        .map_err(|error| format!("canonicalize platform-build test binary: {error}"))?;
    let source_test_executable = ExecutableFileIdentity::capture(source_host)
        .map_err(|error| format!("capture platform-build test binary identity: {error}"))?;
    let hosted_test = host_root.join(format!(
        "acacia-platform-build-worker{}",
        std::env::consts::EXE_SUFFIX
    ));
    let hosted_test_executable = source_test_executable
        .copy_into(&hosted_test)
        .map_err(|error| format!("host isolated platform-build test binary: {error}"))?;
    let hosted_import = import_worker
        .copy_into(&host_root)
        .map_err(|error| format!("host isolated platform-build import worker: {error}"))?;
    Ok(PreparedWorkerHost {
        source_test_executable,
        hosted_test_executable,
        import_worker: hosted_import,
    })
}

pub(super) fn observed_toolchain_executable_identity(
    case: PlatformBuildCase,
) -> Result<String, String> {
    let rustc = executable_from_environment("RUSTC", "Rust compiler")?;
    let cargo = executable_from_environment("CARGO", "Cargo")?;
    let path_cargo = resolve_path_executable("cargo")?;
    if path_cargo.canonical_path() != cargo.canonical_path() {
        return Err(format!(
            "platform-build PATH resolves Cargo to `{}` instead of retained `{}`",
            path_cargo.canonical_path().display(),
            cargo.canonical_path().display()
        ));
    }
    match case {
        PlatformBuildCase::WebRelease => {
            let rust_lld =
                executable_from_environment(PLATFORM_WEB_RUST_LLD_ENV, "Web Rust linker")?;
            let wasm_bindgen = executable_from_environment(
                ExecutableRole::WasmBindgen.environment_variable(),
                "wasm-bindgen",
            )?;
            let root = PathBuf::from(
                std::env::var_os(super::WORKER_ROOT_ENV)
                    .ok_or_else(|| "platform-build child has no workspace root".to_owned())?,
            );
            let expected_wasm_bindgen = root
                .join(".acacia-cache/tools/wasm-bindgen")
                .join(LOCKED_WASM_BINDGEN_VERSION)
                .join("bin")
                .join(format!("wasm-bindgen{}", std::env::consts::EXE_SUFFIX));
            if wasm_bindgen.canonical_path() != expected_wasm_bindgen {
                return Err(format!(
                    "platform-build wasm-bindgen path `{}` is not exact isolated cache path `{}`",
                    wasm_bindgen.canonical_path().display(),
                    expected_wasm_bindgen.display()
                ));
            }
            executable_identity_token(&[
                ("rustc", &rustc),
                ("cargo", &cargo),
                ("web-rust-lld", &rust_lld),
                ("wasm-bindgen", &wasm_bindgen),
            ])
        }
        PlatformBuildCase::AndroidRelease => {
            let ndk_bin = PathBuf::from(
                std::env::var_os(PLATFORM_ANDROID_NDK_BIN_ENV).ok_or_else(|| {
                    "platform-build child has no retained Android NDK bin".to_owned()
                })?,
            );
            let clang = capture_named_executable(&ndk_bin, "aarch64-linux-android26-clang")?;
            let clangxx = capture_named_executable(&ndk_bin, "aarch64-linux-android26-clang++")?;
            let clang_driver = capture_named_executable(&ndk_bin, "clang")?;
            let clangxx_driver = capture_named_executable(&ndk_bin, "clang++")?;
            let lld_linker = capture_named_executable(&ndk_bin, "ld.lld")?;
            let ar = capture_named_executable(&ndk_bin, "llvm-ar")?;
            executable_identity_token(&[
                ("rustc", &rustc),
                ("cargo", &cargo),
                ("android-target-clang-wrapper", &clang),
                ("android-target-clangxx-wrapper", &clangxx),
                ("android-clang-driver", &clang_driver),
                ("android-clangxx-driver", &clangxx_driver),
                ("android-lld-linker", &lld_linker),
                ("android-ar", &ar),
            ])
        }
    }
}

fn executable_from_environment(
    variable: &str,
    label: &str,
) -> Result<ExecutableFileIdentity, String> {
    let path = PathBuf::from(
        std::env::var_os(variable)
            .ok_or_else(|| format!("platform-build child has no {variable} for {label}"))?,
    );
    ExecutableFileIdentity::capture(path)
        .map_err(|error| format!("capture {label} identity: {error}"))
}

fn capture_named_executable(
    directory: &Path,
    name: &str,
) -> Result<ExecutableFileIdentity, String> {
    for file_name in [
        name.to_owned(),
        format!("{name}.exe"),
        format!("{name}.cmd"),
    ] {
        let path = directory.join(file_name);
        if path.is_file() {
            return ExecutableFileIdentity::capture(
                path.canonicalize()
                    .map_err(|error| format!("canonicalize platform executable: {error}"))?,
            );
        }
    }
    Err(format!(
        "platform-build tool directory `{}` has no `{name}` executable",
        directory.display()
    ))
}

fn resolve_path_executable(name: &str) -> Result<ExecutableFileIdentity, String> {
    let path = std::env::var_os("PATH")
        .ok_or_else(|| "platform-build child has no controlled PATH".to_owned())?;
    for directory in std::env::split_paths(&path) {
        for file_name in [name.to_owned(), format!("{name}.exe")] {
            let candidate = directory.join(file_name);
            if candidate.is_file() {
                return ExecutableFileIdentity::capture(
                    candidate
                        .canonicalize()
                        .map_err(|error| format!("canonicalize PATH tool: {error}"))?,
                );
            }
        }
    }
    Err(format!(
        "platform-build controlled PATH has no `{name}` executable"
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

    struct TestRoot(PathBuf);

    impl TestRoot {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "acacia-android-cmd-identity-{}-{}",
                std::process::id(),
                NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self(root.canonicalize().unwrap())
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn child_identity_capture_accepts_a_windows_ndk_command_wrapper() {
        let root = TestRoot::new();
        let wrapper = root.0.join("aarch64-linux-android26-clang.cmd");
        fs::write(&wrapper, b"@echo off\r\nclang %*\r\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let mut permissions = wrapper.metadata().unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&wrapper, permissions).unwrap();
        }

        let identity = capture_named_executable(&root.0, "aarch64-linux-android26-clang").unwrap();
        assert_eq!(identity.canonical_path(), wrapper.canonicalize().unwrap());
    }
}
