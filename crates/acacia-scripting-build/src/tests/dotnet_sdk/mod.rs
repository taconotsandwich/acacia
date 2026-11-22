#[cfg(unix)]
use std::collections::BTreeMap;
#[cfg(unix)]
use std::ffi::{OsStr, OsString};
use std::io::Write;
#[cfg(unix)]
use std::path::{Path, PathBuf};

use super::DotnetSdkError;
use super::install;
#[cfg(unix)]
use super::manifest::ResolvedManifest;
use super::manifest::{self, Host};

const ZERO_SHA512: &str = "00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000";

#[cfg(unix)]
mod cancellation;
#[cfg(unix)]
mod download_control;

#[test]
fn embedded_manifest_covers_every_supported_host_with_official_urls() {
    for (os, arch, expected) in [
        ("linux", "aarch64", "linux-arm64"),
        ("linux", "x86_64", "linux-x64"),
        ("macos", "aarch64", "osx-arm64"),
        ("macos", "x86_64", "osx-x64"),
        ("windows", "aarch64", "win-arm64"),
        ("windows", "x86_64", "win-x64"),
    ] {
        let host = Host::from_os_arch(os, arch).unwrap();
        let resolved = manifest::load_embedded(host).unwrap();
        assert_eq!(resolved.host.as_str(), expected);
        assert_eq!(resolved.version, "10.0.403");
        assert!(
            resolved
                .url
                .starts_with("https://builds.dotnet.microsoft.com/dotnet/Sdk/10.0.403/")
        );
        assert_eq!(resolved.sha512.len(), 128);
        assert!(!resolved.allow_loopback_http);
    }
}

#[test]
fn host_detection_rejects_unpublished_operating_systems_and_architectures() {
    assert!(matches!(
        Host::from_os_arch("freebsd", "x86_64"),
        Err(DotnetSdkError::UnsupportedHost { .. })
    ));
    assert!(matches!(
        Host::from_os_arch("linux", "riscv64"),
        Err(DotnetSdkError::UnsupportedHost { .. })
    ));
}

#[test]
fn completion_marker_does_not_replace_required_sdk_files() {
    let directory = tempfile::tempdir().unwrap();
    let resolved = manifest::load_embedded(Host::detect().unwrap()).unwrap();
    let root = directory.path().join("root");
    let cli_home = directory.path().join("cli-home");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&cli_home).unwrap();
    std::fs::write(
        root.join(".acacia-dotnet-sdk-complete"),
        install::marker_for(&resolved),
    )
    .unwrap();
    for missing in [
        root.join(resolved.host.executable_name()),
        root.join("sdk").join(&resolved.version).join("dotnet.dll"),
    ] {
        let error = install::resolve_for_test(&root, &cli_home, &resolved, &Default::default())
            .unwrap_err();
        let DotnetSdkError::InvalidInstall(message) = error else {
            panic!("expected a missing SDK file, got {error}");
        };
        assert_eq!(message, format!("archive omitted {}", missing.display()));
        std::fs::create_dir_all(missing.parent().unwrap()).unwrap();
        std::fs::write(missing, b"not an executable SDK").unwrap();
    }
}

#[test]
fn acceptance_manifest_requires_literal_loopback_and_canonical_sha512() {
    let host = Host::from_os_arch("linux", "x86_64").unwrap();
    let remote = fixture_manifest("https://example.com/sdk.tar.gz", ZERO_SHA512);
    assert!(matches!(
        manifest::load_fixture(remote.as_bytes(), host.clone()),
        Err(DotnetSdkError::Manifest(_))
    ));

    let userinfo = fixture_manifest("http://attacker@127.0.0.1:49152/sdk.tar.gz", ZERO_SHA512);
    assert!(matches!(
        manifest::load_fixture(userinfo.as_bytes(), host.clone()),
        Err(DotnetSdkError::Manifest(_))
    ));

    let uppercase = fixture_manifest("http://127.0.0.1:49152/sdk.tar.gz", &"A".repeat(128));
    assert!(matches!(
        manifest::load_fixture(uppercase.as_bytes(), host),
        Err(DotnetSdkError::Manifest(_))
    ));
}

#[test]
fn archive_paths_cannot_escape_the_temporary_install() {
    assert!(super::archive::unsafe_path("sdk/10.0.403/dotnet.dll").is_ok());
    assert!(super::archive::unsafe_path("./sdk/10.0.403/dotnet.dll").is_ok());
    assert!(super::archive::unsafe_path(".").is_ok());
    for path in ["../dotnet", "/tmp/dotnet", "sdk/../dotnet.dll"] {
        assert!(
            super::archive::unsafe_path(path).is_err(),
            "accepted {path}"
        );
    }
}

#[test]
fn tar_gz_extraction_materializes_only_confined_regular_files() {
    let temporary = tempfile::tempdir().unwrap();
    let archive_path = temporary.path().join("sdk.tar.gz");
    let output = temporary.path().join("tar-output");
    std::fs::create_dir(&output).unwrap();
    let encoder = flate2::write::GzEncoder::new(
        std::fs::File::create(&archive_path).unwrap(),
        flate2::Compression::default(),
    );
    let mut builder = tar::Builder::new(encoder);
    append_tar_file(&mut builder, "dotnet", b"dotnet");
    append_tar_file(&mut builder, "sdk/10.0.403/dotnet.dll", b"sdk");
    let encoder = builder.into_inner().unwrap();
    encoder.finish().unwrap();

    super::archive::extract(
        &archive_path,
        super::manifest::ArchiveFormat::TarGz,
        &output,
        &Default::default(),
    )
    .unwrap();

    assert_eq!(std::fs::read(output.join("dotnet")).unwrap(), b"dotnet");
    assert_eq!(
        std::fs::read(output.join("sdk/10.0.403/dotnet.dll")).unwrap(),
        b"sdk"
    );
}

#[test]
fn zip_extraction_materializes_only_confined_regular_files() {
    let temporary = tempfile::tempdir().unwrap();
    let archive_path = temporary.path().join("sdk.zip");
    let output = temporary.path().join("zip-output");
    std::fs::create_dir(&output).unwrap();
    let mut writer = zip::ZipWriter::new(std::fs::File::create(&archive_path).unwrap());
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    writer.start_file("dotnet.exe", options).unwrap();
    writer.write_all(b"dotnet").unwrap();
    writer
        .start_file("sdk/10.0.403/dotnet.dll", options)
        .unwrap();
    writer.write_all(b"sdk").unwrap();
    writer.finish().unwrap();

    super::archive::extract(
        &archive_path,
        super::manifest::ArchiveFormat::Zip,
        &output,
        &Default::default(),
    )
    .unwrap();

    assert_eq!(std::fs::read(output.join("dotnet.exe")).unwrap(), b"dotnet");
    assert_eq!(
        std::fs::read(output.join("sdk/10.0.403/dotnet.dll")).unwrap(),
        b"sdk"
    );
}

#[test]
fn archive_identity_uses_sha512() {
    assert_eq!(
        super::download::sha512(b"abc"),
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    );
}

#[test]
fn host_archives_from_the_same_manifest_have_distinct_cache_identities() {
    let linux = manifest::load_embedded(Host::from_os_arch("linux", "x86_64").unwrap()).unwrap();
    let windows =
        manifest::load_embedded(Host::from_os_arch("windows", "x86_64").unwrap()).unwrap();
    assert_eq!(linux.identity_sha256, windows.identity_sha256);
    assert_ne!(
        install::cache_identity(&linux),
        install::cache_identity(&windows)
    );
}

#[test]
#[cfg(unix)]
fn complete_cached_install_is_reused_without_network() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    let _ = seed_complete_install(temporary.path(), &resolved, "10.0.403");

    let sdk = install::ensure(temporary.path(), resolved, &Default::default()).unwrap();

    assert_eq!(sdk.version(), "10.0.403");
    assert_eq!(sdk.host(), "linux-x64");
    assert!(sdk.root().is_absolute());
    assert!(sdk.executable().is_absolute());
    assert!(sdk.executable().starts_with(sdk.root()));
}

#[test]
#[cfg(unix)]
fn cache_identity_does_not_follow_owned_component_symlinks() {
    use std::os::unix::fs::symlink;

    let temporary = tempfile::tempdir().unwrap();
    let target = temporary.path().join("outside");
    std::fs::create_dir(&target).unwrap();
    let resolved = fixture_resolved();
    symlink(
        &target,
        temporary.path().join(install::cache_identity(&resolved)),
    )
    .unwrap();

    assert!(matches!(
        install::ensure(temporary.path(), fixture_resolved(), &Default::default()),
        Err(DotnetSdkError::InvalidInstall(_))
    ));
    assert_eq!(std::fs::read_dir(target).unwrap().count(), 0);
}

#[test]
#[cfg(unix)]
fn command_uses_only_the_absolute_private_sdk_identity() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    let _ = seed_complete_install(temporary.path(), &resolved, "10.0.403");
    let sdk = install::ensure(temporary.path(), resolved, &Default::default()).unwrap();

    let command = sdk.command_in(temporary.path());
    assert_eq!(command.get_program(), sdk.executable());
    assert_eq!(command.get_current_dir(), Some(temporary.path()));
    let environment = command
        .get_envs()
        .map(|(key, value)| (key.to_os_string(), value.map(OsStr::to_os_string)))
        .collect::<BTreeMap<OsString, Option<OsString>>>();
    assert_eq!(
        environment.get(OsStr::new("DOTNET_ROOT")),
        Some(&Some(sdk.root().as_os_str().to_os_string()))
    );
    assert_eq!(
        environment.get(OsStr::new("DOTNET_HOST_PATH")),
        Some(&Some(sdk.executable().as_os_str().to_os_string()))
    );
    assert_eq!(
        environment.get(OsStr::new("DOTNET_MULTILEVEL_LOOKUP")),
        Some(&Some(OsString::from("0")))
    );
    let path = environment
        .get(OsStr::new("PATH"))
        .and_then(Option::as_deref)
        .expect("private PATH");
    assert_eq!(
        std::env::split_paths(path).next().as_deref(),
        Some(sdk.root())
    );
}

#[test]
#[cfg(unix)]
fn hostfxr_path_and_marker_are_exact_and_idempotent() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    let _ = seed_complete_install(temporary.path(), &resolved, "10.0.403");
    let sdk = install::ensure(temporary.path(), resolved, &Default::default()).unwrap();
    let output = temporary.path().join("player");
    std::fs::create_dir(&output).unwrap();
    let runtime_config = output.join("GameAssembly.runtimeconfig.json");
    assert!(matches!(
        sdk.write_hostfxr_marker(&runtime_config),
        Err(DotnetSdkError::InvalidInstall(_))
    ));
    std::fs::write(&runtime_config, b"{}").unwrap();

    let hostfxr = sdk.hostfxr_path().unwrap();
    let marker = sdk.write_hostfxr_marker(&runtime_config).unwrap();
    assert_eq!(sdk.write_hostfxr_marker(&runtime_config).unwrap(), marker);
    assert_eq!(
        std::fs::read_to_string(marker).unwrap(),
        format!("{}\n", hostfxr.display())
    );

    let marker = output.join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE);
    std::fs::write(&marker, b"stale hostfxr\n").unwrap();
    sdk.write_hostfxr_marker(&runtime_config).unwrap();
    assert_eq!(
        std::fs::read_to_string(marker).unwrap(),
        format!("{}\n", hostfxr.display())
    );
}

#[test]
#[cfg(unix)]
fn reported_sdk_version_must_match_the_exact_pin() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    let (root, cli_home) = seed_complete_install(temporary.path(), &resolved, "10.0.301");

    assert!(matches!(
        install::resolve_for_test(&root, &cli_home, &resolved, &Default::default()),
        Err(DotnetSdkError::InvalidInstall(_))
    ));
}

#[test]
#[cfg(unix)]
fn wasm_tools_install_is_private_exact_and_idempotent() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    let _ = seed_complete_install(temporary.path(), &resolved, "10.0.403");
    let sdk = install::ensure(temporary.path(), resolved, &Default::default()).unwrap();

    sdk.ensure_wasm_tools(&Default::default()).unwrap();
    let invocations = sdk.root().join("workload-invocations");
    assert_eq!(
        std::fs::read_to_string(&invocations).unwrap(),
        "workload\ninstall\nwasm-tools\n--skip-manifest-update\n"
    );
    assert_eq!(
        std::fs::read_to_string(sdk.root().join(super::workload::WASM_TOOLS_MARKER)).unwrap(),
        "schema=1\nsdk_version=10.0.403\nworkload=wasm-tools\n"
    );

    sdk.ensure_wasm_tools(&Default::default()).unwrap();
    assert_eq!(
        std::fs::read_to_string(invocations).unwrap(),
        "workload\ninstall\nwasm-tools\n--skip-manifest-update\n"
    );
}

#[test]
#[cfg(unix)]
fn failed_wasm_tools_install_does_not_publish_completion() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    let _ = seed_complete_install(temporary.path(), &resolved, "10.0.403");
    let sdk = install::ensure(temporary.path(), resolved, &Default::default()).unwrap();
    std::fs::write(sdk.root().join("fail-workload"), b"").unwrap();

    assert!(matches!(
        sdk.ensure_wasm_tools(&Default::default()),
        Err(DotnetSdkError::WorkloadFailed { .. })
    ));
    assert!(!sdk.root().join(super::workload::WASM_TOOLS_MARKER).exists());
}

fn fixture_manifest(url: &str, sha512: &str) -> String {
    format!(
        "schema = 1\nsdk_version = \"10.0.403\"\n\n[[archives]]\nhost = \"linux-x64\"\nformat = \"tar-gz\"\nurl = \"{url}\"\nsha512 = \"{sha512}\"\n"
    )
}

fn append_tar_file(
    builder: &mut tar::Builder<flate2::write::GzEncoder<std::fs::File>>,
    path: &str,
    bytes: &[u8],
) {
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o755);
    header.set_size(bytes.len() as u64);
    header.set_cksum();
    builder.append_data(&mut header, path, bytes).unwrap();
}

#[cfg(unix)]
fn fixture_resolved() -> ResolvedManifest {
    let bytes = fixture_manifest("http://127.0.0.1:49152/sdk.tar.gz", ZERO_SHA512);
    manifest::load_fixture(
        bytes.as_bytes(),
        Host::from_os_arch("linux", "x86_64").unwrap(),
    )
    .unwrap()
}

#[cfg(unix)]
fn seed_complete_install(
    cache_root: &Path,
    manifest: &ResolvedManifest,
    reported_version: &str,
) -> (PathBuf, PathBuf) {
    let identity = cache_root.join(install::cache_identity(manifest));
    let root = identity.join("root");
    let cli_home = identity.join("cli-home");
    std::fs::create_dir_all(root.join("sdk/10.0.403")).unwrap();
    std::fs::create_dir_all(root.join("host/fxr/10.0.10")).unwrap();
    std::fs::create_dir_all(&cli_home).unwrap();
    let executable = root.join("dotnet");
    crate::test_executable::write_executable(
        &executable,
        &format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\nprintf '%s\\n' '{reported_version}'\nexit 0\nfi\nprintf '%s\\n' \"$@\" >> \"$DOTNET_ROOT/workload-invocations\"\nif [ -f \"$DOTNET_ROOT/fail-workload\" ]; then\nexit 42\nfi\n"
        ),
    );
    std::fs::write(root.join("sdk/10.0.403/dotnet.dll"), b"fixture sdk").unwrap();
    std::fs::write(
        root.join("host/fxr/10.0.10/libhostfxr.so"),
        b"fixture hostfxr",
    )
    .unwrap();
    std::fs::write(
        root.join(".acacia-dotnet-sdk-complete"),
        install::marker_for(manifest),
    )
    .unwrap();
    (root, cli_home)
}
