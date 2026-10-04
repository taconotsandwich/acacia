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
    let error = sdk_directory(Some(&explicit), &cached)
        .unwrap_err()
        .to_string();
    assert!(error.contains("CPAL_ASIO_DIR"));
    assert!(error.contains("common/asio.h"));
    assert_eq!(
        sdk_directory(None, &cached).unwrap(),
        cached.canonicalize().unwrap()
    );
    sdk(&explicit);
    assert_eq!(
        sdk_directory(Some(&explicit), &cached).unwrap(),
        explicit.canonicalize().unwrap()
    );
    std::fs::remove_file(explicit.join("host/pc/asiolist.cpp")).unwrap();
    assert!(
        sdk_directory(Some(&explicit), &cached)
            .unwrap_err()
            .to_string()
            .contains("host/pc/asiolist.cpp")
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
    assert!(
        libclang_directory(Some(&missing), std::slice::from_ref(&installed))
            .unwrap_err()
            .to_string()
            .contains("LIBCLANG_PATH")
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
fn audio_backends_are_opt_in_and_survive_runtime_feature_forwarding() {
    use crate::build::runtime::{build_features_cargo_features, runtime_cargo_feature_arg};
    use crate::platform::BuildProfile;
    use acacia_project::manifest::BuildFeaturesSection;
    for (name, enabled, targets) in [
        (
            "audio-asio",
            BuildFeaturesSection {
                audio_asio: true,
                ..Default::default()
            },
            &[TargetPlatform::Windows][..],
        ),
        (
            "audio-jack",
            BuildFeaturesSection {
                audio_jack: true,
                ..Default::default()
            },
            &[
                TargetPlatform::Linux,
                TargetPlatform::SteamOS,
                TargetPlatform::Fedora,
                TargetPlatform::Ubuntu,
                TargetPlatform::MacOS,
                TargetPlatform::Windows,
            ][..],
        ),
        (
            "audio-pipewire",
            BuildFeaturesSection {
                audio_pipewire: true,
                ..Default::default()
            },
            &[
                TargetPlatform::Linux,
                TargetPlatform::SteamOS,
                TargetPlatform::Fedora,
                TargetPlatform::Ubuntu,
            ][..],
        ),
        (
            "audio-pulseaudio",
            BuildFeaturesSection {
                audio_pulseaudio: true,
                ..Default::default()
            },
            &[
                TargetPlatform::Linux,
                TargetPlatform::SteamOS,
                TargetPlatform::Fedora,
                TargetPlatform::Ubuntu,
            ][..],
        ),
    ] {
        for profile in [BuildProfile::Dev, BuildProfile::Release] {
            for target in targets {
                let default = build_features_cargo_features(
                    &BuildFeaturesSection::default(),
                    profile,
                    *target,
                );
                assert!(!default.iter().any(|feature| feature == name));
                let features = build_features_cargo_features(&enabled, profile, *target);
                assert!(features.iter().any(|feature| feature == name));
                let forwarded = runtime_cargo_feature_arg(*target, &features)
                    .unwrap()
                    .unwrap();
                assert!(forwarded.split(',').any(|feature| feature == name));
            }
        }
    }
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
