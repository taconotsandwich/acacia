use super::*;
use std::ffi::OsStr;

fn test_sdk(base: &Path) -> DotnetSdk {
    DotnetSdk::from_install(
        base.join("dotnet-root"),
        base.join("dotnet-root/dotnet"),
        "10.0.403".to_owned(),
        "osx-arm64".to_owned(),
        base.join("cli-home"),
    )
}

#[test]
fn nupkg_name_matches_package_id_and_version() {
    assert_eq!(acacia_sdk_nupkg_name("0.1.0"), "Acacia.Sdk.0.1.0.nupkg");
    assert_eq!(acacia_sdk_nupkg_name("1.2.3-rc.1"), "Acacia.Sdk.1.2.3-rc.1.nupkg");
}

#[test]
fn resolve_prefers_explicit_then_bundled_then_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let explicit = dir.path().join("explicit");
    let bundled = dir.path().join("bundled");
    let workspace = dir.path().join("workspace");
    let nupkg = "Acacia.Sdk.0.1.0.nupkg";
    for candidate in [&explicit, &bundled, &workspace] {
        std::fs::create_dir_all(candidate).unwrap();
    }

    assert_eq!(
        resolve_acacia_sdk_source_in(
            Some(explicit.clone()),
            Some(bundled.clone()),
            Some(workspace.clone()),
            nupkg,
        ),
        None
    );

    std::fs::write(workspace.join(nupkg), b"ws").unwrap();
    assert_eq!(
        resolve_acacia_sdk_source_in(Some(explicit.clone()), None, Some(workspace.clone()), nupkg),
        Some(workspace.clone())
    );
    // An installed bundle must not silently fall back to workspace output.
    assert_eq!(
        resolve_acacia_sdk_source_in(None, Some(bundled.clone()), Some(workspace.clone()), nupkg),
        None
    );

    std::fs::write(bundled.join(nupkg), b"bundle").unwrap();
    assert_eq!(
        resolve_acacia_sdk_source_in(None, Some(bundled.clone()), Some(workspace.clone()), nupkg),
        Some(bundled.clone())
    );

    std::fs::write(explicit.join(nupkg), b"explicit").unwrap();
    assert_eq!(
        resolve_acacia_sdk_source_in(Some(explicit.clone()), Some(bundled.clone()), Some(workspace), nupkg,),
        Some(explicit)
    );
}

#[test]
fn private_sdk_home_writes_escaped_nuget_config_and_rekeys_on_nupkg_change() {
    let dir = tempfile::tempdir().unwrap();
    let feed = dir.path().join("feed & local");
    let fallback = dir.path().join("host-cache");
    std::fs::create_dir_all(&feed).unwrap();
    std::fs::create_dir_all(&fallback).unwrap();
    let nupkg = feed.join("Acacia.Sdk.0.1.0.nupkg");
    std::fs::write(&nupkg, b"sdk-v1").unwrap();

    let base_sdk = test_sdk(dir.path());
    let first = base_sdk
        .with_acacia_sdk_source_and_fallback(&feed, "0.1.0", Some(&fallback))
        .unwrap();
    let config_path = first.cli_home().join(".nuget/NuGet/NuGet.Config");
    let config = std::fs::read_to_string(&config_path).unwrap();
    let expected_feed = xml_escape(&dunce::canonicalize(&feed).unwrap().to_string_lossy());
    let expected_fallback = xml_escape(&dunce::canonicalize(&fallback).unwrap().to_string_lossy());
    assert!(config.contains(&format!("key=\"Acacia\" value=\"{expected_feed}\"")));
    assert!(config.contains(&format!("key=\"HostNuGetPackages\" value=\"{expected_fallback}\"")));

    let command = first.command_in(dir.path());
    let envs = command.get_envs().collect::<Vec<_>>();
    assert!(envs.contains(&(OsStr::new("DOTNET_CLI_HOME"), Some(first.cli_home().as_os_str()))));
    assert!(envs.contains(&(
        OsStr::new("NUGET_PACKAGES"),
        Some(first.cli_home().join(".nuget/packages").as_os_str()),
    )));

    // Same nupkg reuses the exact same immutable private home.
    let same = base_sdk
        .with_acacia_sdk_source_and_fallback(&feed, "0.1.0", Some(&fallback))
        .unwrap();
    assert_eq!(same.cli_home(), first.cli_home());

    // Updating the nupkg bytes produces a distinct private home so stale extracted SDKs never linger.
    std::fs::write(&nupkg, b"sdk-v2").unwrap();
    let second = base_sdk
        .with_acacia_sdk_source_and_fallback(&feed, "0.1.0", Some(&fallback))
        .unwrap();
    assert_ne!(second.cli_home(), first.cli_home());
}

#[test]
fn pack_workspace_acacia_sdk_preserves_output_lock_error_source() {
    use std::error::Error;

    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("dotnet/Acacia/Sdk/Acacia.Sdk.csproj");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    std::fs::create_dir(dir.path().join(".git")).unwrap();
    std::fs::write(&project, b"<Project />").unwrap();
    let lock_blocker = WHOLE_ENGINE.output_root(&dir.path().join("target")).join(".lock");
    std::fs::create_dir_all(&lock_blocker).unwrap();

    let sdk = test_sdk(dir.path());
    let error = pack_workspace_acacia_sdk(&sdk, dir.path(), "0.1.0", &Default::default()).unwrap_err();
    assert!(
        matches!(&error, DotnetSdkError::OutputLock(crate::DotnetOutputError::IO { .. })),
        "{error:?}"
    );
    let output_err = error
        .source()
        .and_then(|source| source.downcast_ref::<crate::DotnetOutputError>())
        .expect("DotnetOutputError source");
    assert!(output_err.source().is_some(), "io::Error source");
}

#[test]
fn packing_a_source_that_is_neither_a_checkout_nor_stamped_names_its_missing_stamp() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("dotnet/Acacia/Sdk/Acacia.Sdk.csproj");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    std::fs::write(&project, b"<Project />").unwrap();

    let sdk = test_sdk(dir.path());
    let error = pack_workspace_acacia_sdk(&sdk, dir.path(), "0.1.0", &Default::default()).unwrap_err();
    assert!(
        matches!(
            &error,
            DotnetSdkError::Paths(acacia_paths::AcaciaPathError::UnreadableEngineStamp { path, .. })
                if *path == dir.path().join(acacia_paths::install::INSTALL_IDENTITY_FILE)
        ),
        "{error:?}"
    );
    assert!(!dir.path().join("target").exists());
}
