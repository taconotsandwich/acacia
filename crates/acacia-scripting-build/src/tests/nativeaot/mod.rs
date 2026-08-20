
use super::*;

#[test]
fn detect_rid_is_not_unknown() {
    let rid = detect_rid();
    assert_ne!(rid, "unknown", "RID should be detected on this platform");
}

#[test]
fn native_lib_name_from_csproj() {
    let path = Path::new("Acacia.Engine.csproj");
    assert!(native_lib_name_candidates(path, "osx-arm64")
        .contains(&"libAcacia.Engine.dylib".to_string()));
    assert!(
        native_lib_name_candidates(path, "linux-x64").contains(&"libAcacia.Engine.so".to_string())
    );
}

#[test]
fn native_lib_extension_keys_on_target_not_host() {
    // The Android cross-compile (bionic) emits an ELF `.so` even from a
    // macOS or Windows host.
    assert_eq!(native_lib_extension("linux-bionic-arm64"), "so");
    assert_eq!(native_lib_extension("linux-x64"), "so");
    assert_eq!(native_lib_extension("osx-arm64"), "dylib");
    // iOS publishes a static archive (NativeLib=Static), not a dylib.
    assert_eq!(native_lib_extension("ios-arm64"), "a");
    assert_eq!(native_lib_extension("win-x64"), "dll");
}

#[test]
fn native_lib_name_for_ios_is_static_archive() {
    let path = Path::new("GameAssembly.csproj");
    for rid in ["ios-arm64", "iossimulator-arm64"] {
        let names = native_lib_name_candidates(path, rid);
        assert!(
            names.contains(&"GameAssembly.a".to_string()),
            "expected GameAssembly.a for {rid}, got {names:?}"
        );
    }
    assert_eq!(native_lib_extension("iossimulator-arm64"), "a");
}

#[test]
fn builder_project_not_found() {
    let builder = NativeAotBuilder::new("/nonexistent/project.csproj");
    let result = builder.build();
    assert!(matches!(
        result.unwrap_err(),
        NativeAotError::ProjectNotFound(_)
    ));
}

#[test]
fn builder_configuration() {
    let builder = NativeAotBuilder::new("test.csproj")
        .configuration("Debug")
        .runtime_identifier("osx-arm64")
        .output_dir("/tmp/out");
    assert_eq!(builder.configuration, "Debug");
    assert_eq!(builder.runtime_identifier, "osx-arm64");
}

#[test]
fn build_incremental_skips_when_not_stale() {
    let tmp = tempfile::tempdir().unwrap();
    let project_dir = tmp.path();

    let manifest = CSharpManifest::new(project_dir);
    manifest.save().unwrap();

    let expected_output = project_dir.join("out");
    let builder = NativeAotBuilder::new(project_dir).output_dir(&expected_output);

    let result = builder.build_incremental().unwrap();
    assert_eq!(result, expected_output);
}

#[test]
fn nativeaot_path_prepends_preserve_the_private_command_path() {
    let private = PathBuf::from("private-dotnet-root");
    let ndk = PathBuf::from("android-ndk-bin");
    let mut command = Command::new("unused");
    command.env("PATH", std::env::join_paths([&private]).unwrap());

    prepend_env_path(&mut command, "PATH", std::slice::from_ref(&ndk));

    let configured = command
        .get_envs()
        .find(|(name, _)| *name == OsStr::new("PATH"))
        .and_then(|(_, value)| value)
        .expect("PATH remains explicitly configured");
    assert_eq!(
        std::env::split_paths(configured).collect::<Vec<_>>(),
        [ndk, private]
    );
}
