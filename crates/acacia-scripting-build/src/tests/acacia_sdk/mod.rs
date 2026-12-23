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

/// A zip archive of stored entries that were all written at `dos_time`.
fn stored_zip(dos_time: u16, entries: &[(&str, &[u8])]) -> Vec<u8> {
    let crc32 = |bytes: &[u8]| {
        !bytes.iter().fold(!0_u32, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte), |crc, _| {
                (crc >> 1) ^ (0xedb8_8320 & (0_u32.wrapping_sub(crc & 1)))
            })
        })
    };
    let (mut archive, mut directory) = (Vec::new(), Vec::new());
    for (name, content) in entries {
        let mut fields = Vec::new();
        for field in [20, 0, 0, dos_time, 0x21] {
            fields.extend_from_slice(&u16::to_le_bytes(field));
        }
        for field in [crc32(content), content.len() as u32, content.len() as u32] {
            fields.extend_from_slice(&field.to_le_bytes());
        }
        fields.extend_from_slice(&(name.len() as u16).to_le_bytes());
        fields.extend_from_slice(&[0; 2]);
        directory.extend_from_slice(b"PK\x01\x02\x14\x00");
        directory.extend_from_slice(&fields);
        directory.extend_from_slice(&[0; 10]);
        directory.extend_from_slice(&(archive.len() as u32).to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
        archive.extend_from_slice(b"PK\x03\x04");
        archive.extend_from_slice(&fields);
        archive.extend_from_slice(name.as_bytes());
        archive.extend_from_slice(content);
    }
    let count = (entries.len() as u16).to_le_bytes();
    let offset = archive.len() as u32;
    archive.extend_from_slice(&directory);
    archive.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    archive.extend_from_slice(&count);
    archive.extend_from_slice(&count);
    archive.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    archive.extend_from_slice(&offset.to_le_bytes());
    archive.extend_from_slice(&[0; 2]);
    archive
}

#[test]
fn packages_are_compared_by_their_entries() {
    let packed = stored_zip(0, &[("sdk/Sdk.props", b"props"), ("tools/weaver", b"weaver")]);
    for (name, published, same) in [
        ("equal bytes", Some(packed.clone()), true),
        (
            "other entry times",
            Some(stored_zip(
                1,
                &[("sdk/Sdk.props", b"props"), ("tools/weaver", b"weaver")],
            )),
            true,
        ),
        (
            "other content",
            Some(stored_zip(
                0,
                &[("sdk/Sdk.props", b"props"), ("tools/weaver", b"reaver")],
            )),
            false,
        ),
        (
            "other name",
            Some(stored_zip(
                0,
                &[("sdk/Sdk.props", b"props"), ("tools/reaver", b"weaver")],
            )),
            false,
        ),
        (
            "fewer entries",
            Some(stored_zip(0, &[("sdk/Sdk.props", b"props")])),
            false,
        ),
        ("torn", Some(packed[..packed.len() / 2].to_vec()), false),
        ("missing", None, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let packed_path = dir.path().join("packed.nupkg");
        let published_path = dir.path().join("published.nupkg");
        std::fs::write(&packed_path, &packed).unwrap();
        if let Some(published) = published {
            std::fs::write(&published_path, published).unwrap();
        }
        let scratch = dir.path().join("scratch");
        assert_eq!(
            hold_the_same_entries(&packed_path, &published_path, &scratch, &Default::default()),
            same,
            "{name}"
        );
    }

    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.nupkg");
    assert!(!hold_the_same_entries(
        &missing,
        &missing,
        dir.path(),
        &Default::default()
    ));
}

#[cfg(unix)]
#[test]
fn packing_replaces_the_feed_package_only_when_its_entries_differ() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("dotnet/Acacia/Sdk/Acacia.Sdk.csproj");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    std::fs::create_dir(dir.path().join(".git")).unwrap();
    std::fs::write(&project, b"<Project />").unwrap();
    let sdk = test_sdk(dir.path());
    std::fs::create_dir_all(sdk.root()).unwrap();
    let script = "#!/bin/sh\nwhile [ \"$1\" != -o ]; do shift; done\n\
                  [ ! -f next.nupkg ] || cp next.nupkg \"$2/Acacia.Sdk.0.1.0.nupkg\"\n";
    let program = dir.path().join("dotnet-root/dotnet");
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let feed = dir.path().join("target/dotnet/nuget");
    let staging = dir.path().join("target/dotnet/nuget-staging");
    let published = feed.join("Acacia.Sdk.0.1.0.nupkg");
    let pack = |package: &[u8]| {
        std::fs::write(dir.path().join("next.nupkg"), package).unwrap();
        pack_workspace_acacia_sdk(&sdk, dir.path(), "0.1.0", &Default::default())
    };

    let first = stored_zip(0, &[("sdk/Sdk.props", b"first")]);
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(staging.join("left-over"), b"").unwrap();
    assert_eq!(pack(&first).unwrap(), feed);
    assert_eq!(std::fs::read(&published).unwrap(), first);
    assert!(!staging.exists());

    pack(&stored_zip(1, &[("sdk/Sdk.props", b"first")])).unwrap();
    assert_eq!(std::fs::read(&published).unwrap(), first);
    assert!(!staging.exists());

    let second = stored_zip(1, &[("sdk/Sdk.props", b"second")]);
    pack(&second).unwrap();
    assert_eq!(std::fs::read(&published).unwrap(), second);

    std::fs::remove_file(dir.path().join("next.nupkg")).unwrap();
    let error = pack_workspace_acacia_sdk(&sdk, dir.path(), "0.1.0", &Default::default()).unwrap_err();
    assert!(matches!(&error, DotnetSdkError::InvalidInstall(reason) if reason.contains("did not produce")));
    assert_eq!(std::fs::read(&published).unwrap(), second);
}
