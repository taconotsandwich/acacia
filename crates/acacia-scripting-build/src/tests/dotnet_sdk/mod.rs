#[cfg(unix)]
use std::collections::BTreeMap;
#[cfg(unix)]
use std::ffi::{OsStr, OsString};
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
        assert_eq!(resolved.version, "10.0.405");
        assert!(
            resolved
                .url
                .starts_with("https://builds.dotnet.microsoft.com/dotnet/Sdk/10.0.405/")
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
    let root = directory.path().join("sdk");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join(".acacia-dotnet-sdk-complete"), install::marker_for(&resolved)).unwrap();
    for missing in [
        root.join(resolved.host.executable_name()),
        root.join("sdk").join(&resolved.version).join("dotnet.dll"),
    ] {
        let error = install::resolve_for_test(&root, directory.path(), &resolved, &Default::default()).unwrap_err();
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
fn manifest_parse_errors_preserve_typed_sources() {
    use std::error::Error;

    let host = Host::from_os_arch("linux", "x86_64").unwrap();
    let utf8_err = manifest::load_fixture(&[0xff], host.clone()).unwrap_err();
    assert!(matches!(&utf8_err, DotnetSdkError::ManifestUtf8(_)), "{utf8_err:?}");
    assert!(
        utf8_err
            .source()
            .and_then(|source| source.downcast_ref::<std::str::Utf8Error>())
            .is_some(),
        "Utf8Error source"
    );

    let toml_err = manifest::load_fixture(b"schema = [broken", host).unwrap_err();
    assert!(matches!(&toml_err, DotnetSdkError::ManifestToml(_)), "{toml_err:?}");
    assert!(
        toml_err
            .source()
            .and_then(|source| source.downcast_ref::<toml::de::Error>())
            .is_some(),
        "toml::de::Error source"
    );

    let json_err = manifest::validate_global_json_str("{broken").unwrap_err();
    assert!(matches!(&json_err, DotnetSdkError::GlobalJson(_)), "{json_err:?}");
    assert!(
        json_err
            .source()
            .and_then(|source| source.downcast_ref::<serde_json::Error>())
            .is_some(),
        "serde_json::Error source"
    );
}

#[test]
fn host_archives_from_the_same_manifest_have_distinct_cache_identities() {
    let linux = manifest::load_embedded(Host::from_os_arch("linux", "x86_64").unwrap()).unwrap();
    let windows = manifest::load_embedded(Host::from_os_arch("windows", "x86_64").unwrap()).unwrap();
    assert_eq!(linux.identity_sha256, windows.identity_sha256);
    assert_ne!(install::cache_identity(&linux), install::cache_identity(&windows));
}

#[test]
fn runtime_pack_files_fit_in_a_windows_path_below_the_users_cache() {
    // The longest account name Windows allows and the longest file of the packs a publish restores.
    let cache = r"C:\Users\a-name-of-twenty-chr\AppData\Local\acacia\toolchains\dotnet";
    let pack_file = "microsoft.aspnetcore.app.runtime.win-x64/10.0.16/runtimes/win-x64/lib/net10.0/\
                     Microsoft.Extensions.Diagnostics.HealthChecks.Abstractions.dll";
    let dir = tempfile::tempdir().unwrap();
    let feed = dir.path().join("feed");
    std::fs::create_dir(&feed).unwrap();
    std::fs::write(feed.join("Acacia.Sdk.0.1.0.nupkg"), b"sdk").unwrap();
    let windows = manifest::load_embedded(Host::from_os_arch("windows", "x86_64").unwrap()).unwrap();
    let sdk = crate::DotnetSdk::from_install(
        dir.path().join("sdk"),
        dir.path().join("sdk/dotnet.exe"),
        windows.version.clone(),
        windows.host.as_str().to_owned(),
        dir.path().join(install::cache_identity(&windows)),
    );
    let (sdk, _) = sdk.with_sdk_home(None, &feed, "0.1.0", None).unwrap();
    let packages = sdk.nuget_packages.unwrap();
    let below = packages.strip_prefix(dir.path()).unwrap().to_str().unwrap();

    let length = [cache, below, pack_file].join("/").len();
    assert!(length < 260, "{length} characters: {below}");
}

#[test]
#[cfg(unix)]
fn complete_cached_install_is_reused_without_network() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    seed_complete_install(temporary.path(), &resolved, "10.0.405");

    let sdk = install::ensure(temporary.path(), None, resolved, &Default::default()).unwrap();

    assert_eq!(sdk.version(), "10.0.405");
    assert_eq!(sdk.host(), "linux-x64");
    assert!(sdk.root().is_absolute());
    assert!(sdk.executable().is_absolute());
    assert!(sdk.executable().starts_with(sdk.root()));
}

#[test]
#[cfg(unix)]
fn find_reports_a_complete_install_without_creating_anything() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    let root = seed_complete_install(temporary.path(), &resolved, "10.0.405");
    let before = std::fs::read_dir(temporary.path().join(install::cache_identity(&resolved)))
        .unwrap()
        .count();

    assert_eq!(install::find(temporary.path(), None, &resolved).unwrap(), Some(root));
    assert_eq!(
        std::fs::read_dir(temporary.path().join(install::cache_identity(&resolved)))
            .unwrap()
            .count(),
        before
    );
}

#[test]
#[cfg(unix)]
fn find_reports_an_absent_cache_as_none_and_creates_nothing() {
    let temporary = tempfile::tempdir().unwrap();
    let cache_root = temporary.path().join("cache");

    assert_eq!(install::find(&cache_root, None, &fixture_resolved()).unwrap(), None);
    assert!(!cache_root.exists());
}

#[test]
#[cfg(unix)]
fn find_reports_a_partial_install_as_none() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    let root = seed_complete_install(temporary.path(), &resolved, "10.0.405");
    std::fs::remove_file(root.join("sdk/10.0.405/dotnet.dll")).unwrap();

    assert_eq!(install::find(temporary.path(), None, &resolved).unwrap(), None);

    std::fs::write(root.join("sdk/10.0.405/dotnet.dll"), b"fixture sdk").unwrap();
    std::fs::remove_file(root.join(".acacia-dotnet-sdk-complete")).unwrap();

    assert_eq!(install::find(temporary.path(), None, &resolved).unwrap(), None);
}

#[test]
#[cfg(unix)]
fn cache_identity_does_not_follow_owned_component_symlinks() {
    use std::os::unix::fs::symlink;

    let temporary = tempfile::tempdir().unwrap();
    let target = temporary.path().join("outside");
    std::fs::create_dir(&target).unwrap();
    let resolved = fixture_resolved();
    symlink(&target, temporary.path().join(install::cache_identity(&resolved))).unwrap();

    assert!(matches!(
        install::ensure(temporary.path(), None, fixture_resolved(), &Default::default()),
        Err(DotnetSdkError::InvalidInstall(_))
    ));
    assert_eq!(std::fs::read_dir(target).unwrap().count(), 0);
}

#[test]
#[cfg(unix)]
fn command_uses_only_the_absolute_private_sdk_identity() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    seed_complete_install(temporary.path(), &resolved, "10.0.405");
    let sdk = install::ensure(temporary.path(), None, resolved, &Default::default()).unwrap();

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
    for home in ["DOTNET_CLI_HOME", "HOME"] {
        assert_eq!(
            environment.get(OsStr::new(home)),
            Some(&Some(sdk.cli_home().as_os_str().to_os_string())),
            "{home}"
        );
    }
    assert_eq!(
        environment.get(OsStr::new("DOTNET_GENERATE_ASPNET_CERTIFICATE")),
        Some(&Some(OsString::from("false")))
    );
    let path = environment
        .get(OsStr::new("PATH"))
        .and_then(Option::as_deref)
        .expect("private PATH");
    assert_eq!(std::env::split_paths(path).next().as_deref(), Some(sdk.root()));
}

#[test]
#[cfg(unix)]
fn hostfxr_path_and_marker_are_exact_and_idempotent() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    seed_complete_install(temporary.path(), &resolved, "10.0.405");
    let sdk = install::ensure(temporary.path(), None, resolved, &Default::default()).unwrap();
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
    let root = seed_complete_install(temporary.path(), &resolved, "10.0.301");

    assert!(matches!(
        install::resolve_for_test(&root, root.parent().unwrap(), &resolved, &Default::default()),
        Err(DotnetSdkError::InvalidInstall(_))
    ));
}

#[test]
#[cfg(unix)]
fn wasm_tools_install_is_private_exact_and_idempotent() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    seed_complete_install(temporary.path(), &resolved, "10.0.405");
    let sdk = install::ensure(temporary.path(), None, resolved, &Default::default()).unwrap();

    let pristine = acacia_fs::walk_files(sdk.root(), acacia_fs::WalkOptions::default()).unwrap();

    let wasm = sdk.ensure_wasm_tools(&Default::default()).unwrap();
    assert_eq!(wasm.root(), sdk.root().with_file_name("sdk-wasm"));
    assert_eq!(wasm.executable(), wasm.root().join("dotnet"));
    assert_eq!((wasm.version(), wasm.cli_home()), (sdk.version(), sdk.cli_home()));
    let invocations = wasm.root().join("workload-invocations");
    assert_eq!(
        std::fs::read_to_string(&invocations).unwrap(),
        "workload\ninstall\nwasm-tools\n--skip-manifest-update\n"
    );
    assert_eq!(
        std::fs::read_to_string(wasm.root().join(super::workload::WASM_TOOLS_MARKER)).unwrap(),
        format!(
            "schema={}\nsdk_version=10.0.405\nworkload=wasm-tools\n",
            super::workload::WORKLOAD_MARKER_SCHEMA
        )
    );

    assert_eq!(sdk.ensure_wasm_tools(&Default::default()).unwrap(), wasm);
    assert_eq!(
        std::fs::read_to_string(invocations).unwrap(),
        "workload\ninstall\nwasm-tools\n--skip-manifest-update\n"
    );
    assert_eq!(
        acacia_fs::walk_files(sdk.root(), acacia_fs::WalkOptions::default()).unwrap(),
        pristine,
        "the workload went into the SDK itself"
    );
}

#[test]
#[cfg(unix)]
fn failed_wasm_tools_install_does_not_publish_completion() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    seed_complete_install(temporary.path(), &resolved, "10.0.405");
    let sdk = install::ensure(temporary.path(), None, resolved, &Default::default()).unwrap();
    let fail = sdk.root().join("fail-workload");
    std::fs::write(&fail, b"").unwrap();

    assert!(matches!(
        sdk.ensure_wasm_tools(&Default::default()),
        Err(DotnetSdkError::WorkloadNonZeroExit { status, .. }) if !status.success()
    ));
    let marker = sdk
        .root()
        .with_file_name("sdk-wasm")
        .join(super::workload::WASM_TOOLS_MARKER);
    assert!(!marker.exists());

    std::fs::remove_file(fail).unwrap();
    let wasm = sdk.ensure_wasm_tools(&Default::default()).unwrap();
    assert!(marker.is_file());
    assert!(
        !wasm.root().join("fail-workload").exists(),
        "the retry kept files of the failed copy"
    );
}

#[test]
#[cfg(unix)]
fn a_shipped_sdk_is_used_in_place_of_the_cache_without_a_download() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    let cache = temporary.path().join("cache");
    let shipped = temporary.path().join("engine/lib/dotnet-toolchain");
    seed_sdk(&shipped, &resolved, "10.0.405");
    let cached = seed_complete_install(&cache, &resolved, "10.0.405");
    let shipped_files = acacia_fs::walk_files(&shipped, acacia_fs::WalkOptions::default()).unwrap();

    assert_eq!(
        install::find(&cache, Some(&shipped), &resolved).unwrap(),
        Some(shipped.clone())
    );
    let sdk = install::ensure(&cache, Some(&shipped), fixture_resolved(), &Default::default()).unwrap();
    assert_eq!(sdk.root(), shipped.canonicalize().unwrap());
    let identity = cached.parent().unwrap().canonicalize().unwrap();
    assert_eq!(sdk.cli_home(), identity.join("cli-home"));

    std::fs::remove_dir_all(&cached).unwrap();
    let wasm = sdk.ensure_wasm_tools(&Default::default()).unwrap();
    assert_eq!(wasm.root(), identity.join("sdk-wasm"));
    assert!(!cached.exists(), "an install with an SDK provisioned another one");
    assert_eq!(
        acacia_fs::walk_files(&shipped, acacia_fs::WalkOptions::default()).unwrap(),
        shipped_files
    );
}

#[test]
#[cfg(unix)]
fn a_damaged_shipped_sdk_is_an_error_not_a_reason_to_use_another() {
    let temporary = tempfile::tempdir().unwrap();
    let resolved = fixture_resolved();
    let shipped = temporary.path().join("engine/lib/dotnet-toolchain");
    seed_sdk(&shipped, &resolved, "10.0.405");
    std::fs::remove_file(shipped.join("sdk/10.0.405/dotnet.dll")).unwrap();
    let cache = temporary.path().join("cache");
    seed_complete_install(&cache, &resolved, "10.0.405");

    let found = install::find(&cache, Some(&shipped), &resolved).unwrap_err();
    let ensured = install::ensure(&cache, Some(&shipped), resolved, &Default::default()).unwrap_err();
    for error in [found, ensured] {
        let DotnetSdkError::InvalidInstall(message) = error else {
            panic!("expected an invalid install, got {error}");
        };
        assert!(message.contains(&shipped.display().to_string()), "{message}");
        assert!(message.contains("install the engine again"), "{message}");
    }
}

fn fixture_manifest(url: &str, sha512: &str) -> String {
    format!(
        "schema = {schema}\nsdk_version = \"10.0.405\"\n\n[[archives]]\nhost = \"linux-x64\"\nformat = \"tar-gz\"\nurl = \"{url}\"\nsha512 = \"{sha512}\"\n",
        schema = manifest::SDK_MANIFEST_SCHEMA
    )
}

#[cfg(unix)]
fn fixture_resolved() -> ResolvedManifest {
    let bytes = fixture_manifest("http://127.0.0.1:49152/sdk.tar.gz", ZERO_SHA512);
    manifest::load_fixture(bytes.as_bytes(), Host::from_os_arch("linux", "x86_64").unwrap()).unwrap()
}

#[cfg(unix)]
fn seed_complete_install(cache_root: &Path, manifest: &ResolvedManifest, reported_version: &str) -> PathBuf {
    let root = cache_root.join(install::cache_identity(manifest)).join("sdk");
    seed_sdk(&root, manifest, reported_version);
    root
}

/// A complete stand-in SDK at `root` whose `dotnet` reports
/// `reported_version` and records every other call.
#[cfg(unix)]
fn seed_sdk(root: &Path, manifest: &ResolvedManifest, reported_version: &str) {
    std::fs::create_dir_all(root.join("sdk/10.0.405")).unwrap();
    std::fs::create_dir_all(root.join("host/fxr/10.0.10")).unwrap();
    let executable = root.join("dotnet");
    acacia_process_supervisor::write_executable(&executable, format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\nprintf '%s\\n' '{reported_version}'\nexit 0\nfi\nprintf '%s\\n' \"$@\" >> \"$DOTNET_ROOT/workload-invocations\"\nif [ -f \"$DOTNET_ROOT/fail-workload\" ]; then\nexit 42\nfi\n"
        ).as_bytes()).expect("write the executable");
    std::fs::write(root.join("sdk/10.0.405/dotnet.dll"), b"fixture sdk").unwrap();
    std::fs::write(root.join("host/fxr/10.0.10/libhostfxr.so"), b"fixture hostfxr").unwrap();
    std::fs::write(root.join(".acacia-dotnet-sdk-complete"), install::marker_for(manifest)).unwrap();
}

#[cfg(unix)]
fn stub_sdk_tar_gz(reported_version: &str, include_escape_entry: bool) -> Vec<u8> {
    fn push_tar_entry(out: &mut Vec<u8>, path: &str, mode: u64, contents: &[u8]) {
        let mut header = [0_u8; 512];
        header[..path.len()].copy_from_slice(path.as_bytes());
        header[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        header[124..136].copy_from_slice(format!("{:011o}\0", contents.len()).as_bytes());
        header[136..148].copy_from_slice(b"00000000000\0");
        header[148..156].fill(b' ');
        header[156] = b'0';
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        let sum: u64 = header.iter().map(|b| u64::from(*b)).sum();
        header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend_from_slice(&header);
        out.extend_from_slice(contents);
        let pad = contents.len().div_ceil(512) * 512 - contents.len();
        out.resize(out.len() + pad, 0);
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0_u32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & (0_u32.wrapping_sub(crc & 1)));
            }
        }
        !crc
    }

    let mut tar = Vec::new();
    let stub = format!(
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\nprintf '%s\\n' '{reported_version}'\nexit 0\nfi\nexit 0\n"
    );
    push_tar_entry(&mut tar, "dotnet", 0o755, stub.as_bytes());
    push_tar_entry(&mut tar, "sdk/10.0.405/dotnet.dll", 0o644, b"fixture sdk");
    push_tar_entry(&mut tar, "host/fxr/10.0.10/libhostfxr.so", 0o644, b"fixture hostfxr");
    if include_escape_entry {
        push_tar_entry(&mut tar, "../managed-sdk-escape", 0o644, b"escape");
    }
    tar.resize(tar.len() + 1024, 0);

    // Encode tar bytes inside an RFC 1952 gzip frame using stored DEFLATE blocks.
    let mut gz = Vec::from([0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0, 0x03]);
    let chunks = tar.chunks(u16::MAX as usize).collect::<Vec<_>>();
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = u8::from(idx + 1 == chunks.len());
        let len = chunk.len() as u16;
        gz.push(is_last);
        gz.extend_from_slice(&len.to_le_bytes());
        gz.extend_from_slice(&(!len).to_le_bytes());
        gz.extend_from_slice(chunk);
    }
    gz.extend_from_slice(&crc32(&tar).to_le_bytes());
    gz.extend_from_slice(&(tar.len() as u32).to_le_bytes());
    gz
}

#[cfg(unix)]
fn serve_single_archive(
    archive: Vec<u8>,
) -> (
    String,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/dotnet-sdk.tar.gz", listener.local_addr().unwrap());
    let requests = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let req_counter = Arc::clone(&requests);
    let stop_flag = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        while !stop_flag.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    req_counter.fetch_add(1, Ordering::AcqRel);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut req = [0_u8; 1024];
                    let _ = stream.read(&mut req);
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        archive.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(&archive);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    (url, requests, stop, handle)
}

#[cfg(unix)]
#[test]
fn loopback_provision_downloads_once_publishes_and_reuses_private_sdk_offline() {
    use sha2::{Digest, Sha512};
    use std::sync::atomic::Ordering;

    let cache_root = tempfile::tempdir().unwrap();
    let archive = stub_sdk_tar_gz("10.0.405", false);
    let digest = manifest::encode_lower_hex(&Sha512::digest(&archive));
    let (url, requests, stop, server) = serve_single_archive(archive);

    let spec = fixture_manifest(&url, &digest);
    let resolved = manifest::load_fixture(spec.as_bytes(), Host::from_os_arch("linux", "x86_64").unwrap()).unwrap();
    let first = install::ensure(cache_root.path(), None, resolved.clone(), &Default::default()).unwrap();

    assert_eq!(requests.load(Ordering::Acquire), 1);
    assert!(first.root().join(".acacia-dotnet-sdk-complete").is_file());
    assert!(first.executable().starts_with(first.root()));
    let command = first.command_in(cache_root.path());
    let dotnet_root = command
        .get_envs()
        .find(|(k, _)| *k == OsStr::new("DOTNET_ROOT"))
        .and_then(|(_, v)| v)
        .unwrap();
    assert_eq!(PathBuf::from(dotnet_root), first.root());

    stop.store(true, Ordering::Release);
    server.join().unwrap();

    let second = install::ensure(cache_root.path(), None, resolved, &Default::default()).unwrap();
    assert_eq!(second.root(), first.root());
    assert_eq!(second.executable(), first.executable());
    assert_eq!(requests.load(Ordering::Acquire), 1);
}

#[cfg(unix)]
#[test]
fn untrusted_sdk_archives_are_rejected_without_publication_escape_or_temp_files() {
    use sha2::{Digest, Sha512};

    for (label, reported, escape, bad_sha) in [
        ("checksum-mismatch", "10.0.405", false, true),
        ("parent-traversal", "10.0.405", true, false),
        ("version-mismatch", "10.0.301", false, false),
    ] {
        let workspace = tempfile::tempdir().unwrap();
        let cache_root = workspace.path().join("sdk-cache");
        let escape_target = cache_root.join("managed-sdk-escape");
        let archive = stub_sdk_tar_gz(reported, escape);
        let sha = if bad_sha {
            ZERO_SHA512.to_owned()
        } else {
            manifest::encode_lower_hex(&Sha512::digest(&archive))
        };
        let (url, _requests, stop, server) = serve_single_archive(archive);
        let spec = fixture_manifest(&url, &sha);
        let resolved = manifest::load_fixture(spec.as_bytes(), Host::from_os_arch("linux", "x86_64").unwrap()).unwrap();

        let err = install::ensure(&cache_root, None, resolved.clone(), &Default::default()).unwrap_err();
        stop.store(true, std::sync::atomic::Ordering::Release);
        server.join().unwrap();

        match label {
            "checksum-mismatch" => assert!(matches!(err, DotnetSdkError::ChecksumMismatch { .. }), "{err}"),
            "parent-traversal" => {
                assert!(
                    matches!(
                        &err,
                        DotnetSdkError::Archive(acacia_download::ArchiveError::UnconfinedEntryPath { .. })
                    ),
                    "{err:?}"
                );
                assert!(
                    std::error::Error::source(&err)
                        .and_then(|source| source.downcast_ref::<acacia_download::ArchiveError>())
                        .is_some(),
                    "ArchiveError source"
                );
            }
            "version-mismatch" => assert!(matches!(err, DotnetSdkError::InvalidInstall(_)), "{err}"),
            _ => unreachable!(),
        }
        assert!(!escape_target.exists(), "{label}: escaped file written");
        let identity_dir = cache_root.join(install::cache_identity(&resolved));
        assert!(
            !identity_dir.join("root/.acacia-dotnet-sdk-complete").exists(),
            "{label}"
        );
        for entry in std::fs::read_dir(&identity_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.ends_with(".tmp"), "{label}: stale temp artifact {name}");
        }
    }
}

#[cfg(unix)]
#[test]
fn download_network_and_content_encoding_errors_preserve_typed_sources() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    let cache_root = tempfile::tempdir().unwrap();
    let closed_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_url = format!("http://{}/dotnet-sdk.tar.gz", closed_listener.local_addr().unwrap());
    drop(closed_listener);
    let closed_spec = fixture_manifest(&closed_url, ZERO_SHA512);
    let closed_resolved =
        manifest::load_fixture(closed_spec.as_bytes(), Host::from_os_arch("linux", "x86_64").unwrap()).unwrap();
    let net_err = install::ensure(cache_root.path(), None, closed_resolved, &Default::default()).unwrap_err();
    assert!(
        matches!(&net_err, DotnetSdkError::Network { url, .. } if url == &closed_url),
        "{net_err:?}"
    );
    assert!(
        std::error::Error::source(&net_err)
            .and_then(|source| source.downcast_ref::<ureq::Error>())
            .is_some(),
        "ureq::Error source"
    );

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let encoded_url = format!("http://{}/dotnet-sdk.tar.gz", listener.local_addr().unwrap());
    let encoded_spec = fixture_manifest(&encoded_url, ZERO_SHA512);
    let encoded_resolved =
        manifest::load_fixture(encoded_spec.as_bytes(), Host::from_os_arch("linux", "x86_64").unwrap()).unwrap();
    let encoding_err = std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut req = [0_u8; 1024];
            let _ = stream.read(&mut req);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Encoding: zstd\r\n\
                  Content-Length: 6\r\nConnection: close\r\n\r\nabcdef",
            );
        });
        let err = install::ensure(cache_root.path(), None, encoded_resolved, &Default::default()).unwrap_err();
        server.join().unwrap();
        err
    });
    assert!(
        matches!(
            &encoding_err,
            DotnetSdkError::UnexpectedContentEncoding { url, encoding }
                if url == &encoded_url && encoding == "zstd"
        ),
        "{encoding_err:?}"
    );
    assert!(std::error::Error::source(&encoding_err).is_none());
}
