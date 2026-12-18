use super::*;

fn sdk(path: &Path) {
    for file in SDK_FILES {
        let file = path.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "fixture").unwrap();
    }
}

#[test]
fn explicit_sdk_errors_are_not_hidden_by_a_valid_cached_sdk() {
    let temp = tempfile::tempdir().unwrap();
    let explicit = temp.path().join("requested");
    let cached = temp.path().join("cached");
    sdk(&cached);
    let error = sdk_directory(Some(&explicit), &cached).unwrap_err();
    assert!(
        matches!(
            error,
            ToolchainError::MissingAsioSdk { ref path, ref missing }
                if *path == explicit && missing.contains(&"common/asio.h")
        ),
        "{error}"
    );
    assert_eq!(sdk_directory(None, &cached).unwrap(), cached.canonicalize().unwrap());
    sdk(&explicit);
    assert_eq!(
        sdk_directory(Some(&explicit), &cached).unwrap(),
        explicit.canonicalize().unwrap()
    );
    std::fs::remove_file(explicit.join("host/pc/asiolist.cpp")).unwrap();
    let error = sdk_directory(Some(&explicit), &cached).unwrap_err();
    assert!(
        matches!(
            error,
            ToolchainError::MissingAsioSdk { ref path, ref missing }
                if *path == explicit && missing == &["host/pc/asiolist.cpp"]
        ),
        "{error}"
    );
}

#[test]
fn clang_resolution_preserves_an_explicit_choice_and_rejects_missing_libraries() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");
    let installed = temp.path().join("LLVM/lib");
    std::fs::create_dir_all(&installed).unwrap();
    let library = installed.join("libclang.so.20");
    std::fs::write(&library, "fixture").unwrap();
    let error = libclang_directory(Some(&missing), std::slice::from_ref(&installed)).unwrap_err();
    assert!(
        matches!(error, ToolchainError::InvalidLibclangPath { ref path } if *path == missing),
        "{error}"
    );
    assert_eq!(
        libclang_directory(None, &[missing, installed.clone()]).unwrap(),
        installed.canonicalize().unwrap()
    );
    assert_eq!(
        libclang_directory(Some(&library), &[]).unwrap(),
        installed.canonicalize().unwrap()
    );
    std::fs::remove_file(library).unwrap();
    std::fs::write(installed.join("libclang-cpp.so.20"), "unrelated").unwrap();
    std::fs::write(installed.join("libclang-cpp.so"), "unrelated").unwrap();
    assert!(libclang_directory(Some(&installed), &[]).is_err());
    std::fs::write(installed.join("libclang-20.so"), "fixture").unwrap();
    assert_eq!(
        libclang_directory(Some(&installed), &[]).unwrap(),
        installed.canonicalize().unwrap()
    );
}

#[test]
fn mingw_header_discovery_uses_the_compiler_search_list_and_preserves_paths_with_spaces() {
    let temp = tempfile::tempdir().unwrap();
    let headers = temp.path().join("Windows headers");
    std::fs::create_dir(&headers).unwrap();
    std::fs::write(headers.join("windows.h"), "fixture").unwrap();
    let search = format!(
        "compiler diagnostic\n#include <...> search starts here:\n /nonexistent\n {}\nEnd of search list.\n",
        headers.display()
    );
    let selected = windows_headers(&search).unwrap();
    assert_eq!(selected, headers.canonicalize().unwrap());
    assert!(windows_headers(&format!("{}\nEnd of search list.\n", headers.display())).is_none());
    let args = include_args("-DFROM_PROJECT=1", &selected).unwrap();
    assert!(args.starts_with("-DFROM_PROJECT=1 -isystem \""));
    assert!(args.ends_with("Windows headers\""));
}

#[test]
fn libclang_uses_its_companion_clang_instead_of_an_unrelated_path_installation() {
    let temp = tempfile::tempdir().unwrap();
    let library = temp.path().join("LLVM/lib");
    let binary = temp.path().join("LLVM/bin");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::create_dir_all(&binary).unwrap();
    let executable = binary.join(if cfg!(windows) { "clang.exe" } else { "clang" });
    std::fs::write(&executable, "fixture").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert_eq!(
        clang_executable(None, &library).unwrap(),
        executable.canonicalize().unwrap()
    );
    assert!(clang_executable(Some(&binary.join("missing")), &library).is_err());
    assert_eq!(
        clang_executable(Some(&executable), &library).unwrap(),
        executable.canonicalize().unwrap()
    );
}

#[test]
fn app_commands_resolve_asio_tools_only_for_enabled_windows_client_hosts() {
    use crate::native_plugins::play_image::{
        ProjectImageBuild, ProjectImageBuildOptions, ProjectTestImage, ScriptImageMode,
    };
    const CHILD: &str = "ACACIA_ASIO_COMMAND_FIXTURE";
    if let Ok(scenario) = std::env::var(CHILD) {
        for enabled in [false, true] {
            for role in [acacia_asset::RuntimeRole::Client, acacia_asset::RuntimeRole::Server] {
                for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
                    for target in [Some("x86_64-pc-windows-msvc"), Some("aarch64-apple-darwin"), None] {
                        let directory = tempfile::tempdir().unwrap();
                        std::fs::write(directory.path().join("acacia.toml"), format!(
                            "[project]\nname = \"asio-host\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-audio\"]\n[build.features]\naudio_asio = {enabled}\n"
                        )).unwrap();
                        crate::cargo_workspace::write_default(directory.path(), &[]).unwrap();
                        let build = ProjectImageBuild::generate(
                            directory.path(),
                            &[],
                            ProjectImageBuildOptions {
                                target,
                                release: false,
                                role,
                                mode,
                                tests: ProjectTestImage::None,
                            },
                            None,
                            &|| false,
                        )
                        .unwrap();
                        let required = enabled
                            && !role.is_server()
                            && mode == ScriptImageMode::Play
                            && target.map_or(cfg!(target_os = "windows"), |target| target.contains("-windows-"));
                        let command = build.command();
                        if required && scenario != "valid" {
                            use crate::native_plugins::play_image::PlayImageBuildError;
                            let error = command.unwrap_err();
                            if scenario == "sdk" {
                                assert!(
                                    matches!(
                                        error,
                                        PlayImageBuildError::AsioToolchain(ToolchainError::MissingAsioSdk { .. })
                                    ),
                                    "{error}"
                                );
                            } else {
                                assert!(
                                    matches!(
                                        error,
                                        PlayImageBuildError::AsioToolchain(ToolchainError::InvalidLibclangPath { .. })
                                    ),
                                    "{error}"
                                );
                            }
                            continue;
                        }
                        let command = command.unwrap();
                        for key in ["CPAL_ASIO_DIR", "LIBCLANG_PATH", "CLANG_PATH"] {
                            let value = command
                                .get_envs()
                                .find(|(name, _)| *name == key)
                                .and_then(|(_, value)| value);
                            if required {
                                assert_eq!(
                                    Path::new(value.unwrap()),
                                    Path::new(&std::env::var_os(key).unwrap()).canonicalize().unwrap()
                                );
                            } else {
                                assert!(value.is_none());
                            }
                        }
                    }
                }
            }
        }
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let sdk_root = directory.path().join("ASIO SDK");
    sdk(&sdk_root);
    let llvm = directory.path().join("LLVM");
    std::fs::create_dir_all(&llvm).unwrap();
    std::fs::write(llvm.join("libclang.dll"), "fixture").unwrap();
    let clang = llvm.join(if cfg!(windows) { "clang.exe" } else { "clang" });
    std::fs::write(&clang, "fixture").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&clang, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    for scenario in ["valid", "sdk", "clang"] {
        let output = acacia_process_supervisor::run_captured(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    std::thread::current().name().unwrap(),
                    "--test-threads=1",
                    "--nocapture",
                ])
                .env(CHILD, scenario)
                .env(
                    "CPAL_ASIO_DIR",
                    if scenario == "sdk" {
                        directory.path().join("missing SDK")
                    } else {
                        sdk_root.clone()
                    },
                )
                .env(
                    "LIBCLANG_PATH",
                    if scenario == "clang" {
                        directory.path().join("missing LLVM")
                    } else {
                        llvm.clone()
                    },
                )
                .env("CLANG_PATH", &clang),
            "qualify App ASIO toolchain discovery",
            Some(std::time::Instant::now() + std::time::Duration::from_secs(60)),
            &|| false,
        )
        .unwrap();
        assert!(
            output.status.success(),
            "{scenario}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    }
}
