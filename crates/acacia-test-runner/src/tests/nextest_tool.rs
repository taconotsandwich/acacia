use super::*;

#[test]
fn host_archives_select_the_platform_digest_and_release_url() {
    const PINS: &str = r#"
cargo-nextest-macos-universal-sha256 = "1111111111111111111111111111111111111111111111111111111111111111"
cargo-nextest-linux-x64-sha256 = "2222222222222222222222222222222222222222222222222222222222222222"
cargo-nextest-linux-arm64-sha256 = "3333333333333333333333333333333333333333333333333333333333333333"
cargo-nextest-windows-x64-sha256 = "4444444444444444444444444444444444444444444444444444444444444444"
cargo-nextest-windows-arm64-sha256 = "5555555555555555555555555555555555555555555555555555555555555555"
"#;
    let version = pinned_version();
    for (os, arch, digit, target) in [
        ("macos", "aarch64", "1", "universal-apple-darwin"),
        ("macos", "x86_64", "1", "universal-apple-darwin"),
        ("linux", "x86_64", "2", "x86_64-unknown-linux-musl"),
        ("linux", "aarch64", "3", "aarch64-unknown-linux-musl"),
        ("windows", "x86_64", "4", "x86_64-pc-windows-msvc"),
        ("windows", "aarch64", "5", "aarch64-pc-windows-msvc"),
    ] {
        assert_eq!(HostArchive::from_pins(os, arch, PINS).unwrap().sha256, digit.repeat(64));
        let host = HostArchive::for_host(os, arch).unwrap();
        assert_eq!(
            host.url,
            format!(
                "https://github.com/nextest-rs/nextest/releases/download/\
                 cargo-nextest-{version}/cargo-nextest-{version}-{target}.tar.gz"
            )
        );
    }
}

#[test]
fn missing_host_pin_names_the_override() {
    let error = resolve_with(
        ResolutionInputs::default(),
        HostArchive::for_host("freebsd", "x86_64"),
        &InstallControl::default(),
    )
    .unwrap_err();
    assert!(matches!(
        &error,
        NextestToolError::UnsupportedHost { os, arch } if os == "freebsd" && arch == "x86_64"
    ));
    assert!(error.to_string().contains(NEXTEST_PATH_ENV));
}

#[test]
fn missing_cache_directory_reports_unavailable() {
    let error = resolve_with(
        ResolutionInputs::default(),
        HostArchive::for_host("linux", "x86_64"),
        &InstallControl::default(),
    )
    .unwrap_err();
    assert!(matches!(error, NextestToolError::CacheDirectoryUnavailable));
    assert!(std::error::Error::source(&error).is_none());
    assert!(error.to_string().contains(NEXTEST_PATH_ENV));
}

/// A game's Cargo tests build engine crates and may open a device.
#[cfg(feature = "build")]
#[test]
fn a_nextest_run_links_and_caches_as_the_engine_does() {
    let nextest = PinnedNextest {
        executable: PathBuf::from("cargo-nextest"),
        version: pinned_version().to_owned(),
    };
    let run = crate::nextest::exec::nextest_subcommand(
        &nextest,
        "run",
        Path::new("/game/Cargo.toml"),
        Path::new("/game"),
        "game",
    );
    let mut engine = Command::new("cargo-nextest");
    acacia_engine_identity::toolchain::link_system_libraries(&mut engine);
    acacia_paths::pipeline_cache::share_directory(&mut engine);

    let arguments: Vec<_> = run.get_args().collect();
    let linking: Vec<_> = engine.get_args().collect();
    assert!(arguments.ends_with(&linking), "{arguments:?}");
    let environment: Vec<_> = run.get_envs().collect();
    for variable in engine.get_envs() {
        assert!(
            environment.contains(&variable),
            "{variable:?} is not in {environment:?}"
        );
    }
}

#[cfg(unix)]
mod unix {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Barrier;
    use std::time::Duration;

    use super::*;

    const ARCHIVE: &[u8] = include_bytes!("fixtures/cargo-nextest.tar.gz");
    const DIGEST: &str = "1d61c10ab14e4e019c95ac430583d4b051889b94957a66ff3290f0d3a35632de";
    const WRONG_DIGEST: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    fn fixture(listener: &TcpListener, sha256: &'static str) -> HostArchive {
        HostArchive {
            url: format!("http://{}/cargo-nextest.tar.gz", listener.local_addr().unwrap()),
            sha256,
            allow_loopback_http: true,
            cache_key: "fixture",
        }
    }

    fn serve_archive(listener: TcpListener) {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut request = BufReader::new(&mut stream);
        let mut line = String::new();
        assert!(request.read_line(&mut line).unwrap() > 0);
        assert_eq!(line, "GET /cargo-nextest.tar.gz HTTP/1.1\r\n");
        loop {
            line.clear();
            assert!(request.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            ARCHIVE.len()
        )
        .unwrap();
        stream.write_all(ARCHIVE).unwrap();
    }

    fn resolve_fixture(
        paths: &AcaciaPaths,
        host: HostArchive,
        offline: bool,
    ) -> Result<PinnedNextest, NextestToolError> {
        resolve_with(
            ResolutionInputs {
                cache_paths: Some(paths),
                offline,
                ..Default::default()
            },
            Ok(host),
            &InstallControl {
                deadline: Some(Instant::now() + Duration::from_secs(10)),
                canceled: None,
            },
        )
    }

    #[test]
    fn digest_mismatch_does_not_publish_any_binary() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AcaciaPaths::from_root(temp.path());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = fixture(&listener, WRONG_DIGEST);
        let binary = host.binary_path(&paths, pinned_version());
        let error = std::thread::scope(|scope| {
            let server = scope.spawn(move || serve_archive(listener));
            let error = resolve_fixture(&paths, host, false).unwrap_err();
            server.join().unwrap();
            error
        });
        assert!(
            matches!(
                &error,
                NextestToolError::InstallDownload {
                    binary: path,
                    source: acacia_download::DownloadError::ChecksumMismatch {
                        algorithm: "SHA-256",
                        expected,
                        actual,
                    },
                } if path == &binary && expected == WRONG_DIGEST && actual == DIGEST
            ),
            "{error:?}"
        );
        assert!(std::error::Error::source(&error).is_some());
        assert!(!binary.exists());
        let files: Vec<_> = std::fs::read_dir(binary.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(files, [OsString::from("install.lock")]);
    }

    #[test]
    fn concurrent_install_publishes_one_binary_and_reuses_it_offline() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AcaciaPaths::from_root(temp.path());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let [first, second, offline] = std::array::from_fn(|_| fixture(&listener, DIGEST));
        let binary = first.binary_path(&paths, pinned_version());
        let directory = binary.parent().unwrap();
        let abandoned = directory.join(".nextest-install-abandoned");
        std::fs::create_dir_all(&abandoned).unwrap();
        std::fs::write(directory.join("fixture-version"), format!("{}\n", pinned_version())).unwrap();
        std::fs::write(abandoned.join("incomplete"), b"partial").unwrap();
        let start = Barrier::new(2);
        std::thread::scope(|scope| {
            let server = scope.spawn(move || serve_archive(listener));
            let worker = scope.spawn(|| {
                start.wait();
                resolve_fixture(&paths, first, false).unwrap()
            });
            start.wait();
            let other = resolve_fixture(&paths, second, false).unwrap();
            assert_eq!(worker.join().unwrap(), other);
            assert_eq!(other.executable(), binary.canonicalize().unwrap());
            assert_eq!(other.version(), pinned_version());
            server.join().unwrap();
        });
        assert_eq!(
            resolve_fixture(&paths, offline, true).unwrap().executable(),
            binary.canonicalize().unwrap()
        );
        assert!(!abandoned.exists());
    }

    #[test]
    fn install_runs_the_binary_while_other_threads_start_processes() {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.args([
            "--exact",
            "nextest::tool::tests::unix::install_child",
            "--ignored",
            "--nocapture",
        ]);
        let output = acacia_process_supervisor::run_captured(
            &mut command,
            "install child",
            Some(Instant::now() + Duration::from_secs(120)),
            &|| false,
            &[],
        )
        .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// Runs in a process of its own: a sibling test that forks outside the spawn
    /// gate would otherwise hold the staged binary open and make the run fail.
    #[test]
    #[ignore = "private subprocess entry; invoked by install_runs_the_binary_while_other_threads_start_processes"]
    fn install_child() {
        let stop = std::sync::atomic::AtomicBool::new(false);
        let outcome = std::thread::scope(|scope| {
            let bystanders: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        while !stop.load(std::sync::atomic::Ordering::Acquire) {
                            let mut command = std::process::Command::new("/usr/bin/true");
                            let (mut child, _containment) =
                                acacia_process_supervisor::ProcessContainment::spawn(&mut command).unwrap();
                            child.wait().unwrap();
                        }
                    })
                })
                .collect();
            let outcome = (0..100).try_for_each(|_| {
                let temp = tempfile::tempdir().unwrap();
                let paths = AcaciaPaths::from_root(temp.path());
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let host = fixture(&listener, DIGEST);
                let directory = host
                    .binary_path(&paths, pinned_version())
                    .parent()
                    .unwrap()
                    .to_path_buf();
                std::fs::create_dir_all(&directory).unwrap();
                std::fs::write(directory.join("fixture-version"), format!("{}\n", pinned_version())).unwrap();
                std::thread::scope(|scope| {
                    let server = scope.spawn(move || serve_archive(listener));
                    let resolved = resolve_fixture(&paths, host, false);
                    server.join().unwrap();
                    resolved.map(drop)
                })
            });
            stop.store(true, std::sync::atomic::Ordering::Release);
            for bystander in bystanders {
                bystander.join().unwrap();
            }
            outcome
        });
        outcome.unwrap();
    }

    #[test]
    fn offline_cache_miss_reports_the_override_without_contacting_the_source() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AcaciaPaths::from_root(temp.path());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = fixture(&listener, DIGEST);
        let binary = host.binary_path(&paths, pinned_version());
        let error = resolve_fixture(&paths, host, true).unwrap_err();
        assert!(
            matches!(&error, NextestToolError::OfflineDownloadsDisabled { binary: path } if path == &binary),
            "{error:?}"
        );
        assert!(std::error::Error::source(&error).is_none());
        assert!(error.to_string().contains(NEXTEST_PATH_ENV));
        listener.set_nonblocking(true).unwrap();
        assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    }

    #[test]
    fn install_io_failure_preserves_io_source() {
        let temp = tempfile::tempdir().unwrap();
        let blocking_file = temp.path().join("not-a-dir");
        std::fs::write(&blocking_file, b"file").unwrap();
        let paths = AcaciaPaths::from_root(&blocking_file);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = fixture(&listener, DIGEST);
        let binary = host.binary_path(&paths, pinned_version());
        let error = resolve_fixture(&paths, host, false).unwrap_err();
        assert!(
            matches!(&error, NextestToolError::InstallIO { binary: path, .. } if path == &binary),
            "{error:?}"
        );
        assert!(std::error::Error::source(&error).is_some());
    }

    #[test]
    fn resolver_enforces_exact_versions_and_override_precedence() {
        let temp = tempfile::tempdir().unwrap();
        let version = pinned_version();
        let wrong_version = format!("{version}-fixture");
        let good = temp.path().join("good-nextest");
        let wrong = temp.path().join("wrong-nextest");
        for (path, reported) in [(&good, version), (&wrong, wrong_version.as_str())] {
            acacia_process_supervisor::write_executable(
                path,
                format!("#!/bin/sh\necho 'cargo-nextest {reported}'\n").as_bytes(),
            )
            .expect("write the executable");
        }

        let run = |inputs| resolve_with(inputs, HostArchive::current(), &InstallControl::default());
        let resolved = run(ResolutionInputs {
            explicit_override: Some(&good),
            env_override: Some(wrong.as_os_str().to_owned()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(resolved.version(), version);
        let resolved = run(ResolutionInputs {
            env_override: Some(good.as_os_str().to_owned()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(resolved.executable(), good.canonicalize().unwrap());
        let error = run(ResolutionInputs {
            explicit_override: Some(&wrong),
            cargo_bin: Some(&good),
            ..Default::default()
        })
        .unwrap_err();
        assert!(matches!(error, NextestToolError::Misconfigured(ref reason) if reason.contains(&wrong_version)));
        let resolved = run(ResolutionInputs {
            sibling: Some(&wrong),
            cargo_bin: Some(&good),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(resolved.executable(), good.canonicalize().unwrap());
    }

    #[test]
    fn non_executable_override_reports_version_probe_and_candidates_fall_through() {
        let temp = tempfile::tempdir().unwrap();
        let version = pinned_version();
        let good = temp.path().join("good-nextest");
        let non_executable = temp.path().join("not-executable");
        acacia_process_supervisor::write_executable(
            &good,
            format!("#!/bin/sh\necho 'cargo-nextest {version}'\n").as_bytes(),
        )
        .expect("write the executable");
        std::fs::write(&non_executable, b"#!/bin/sh\necho 'cargo-nextest'\n").unwrap();

        let run = |inputs| resolve_with(inputs, HostArchive::current(), &InstallControl::default());
        let error = run(ResolutionInputs {
            explicit_override: Some(&non_executable),
            cargo_bin: Some(&good),
            ..Default::default()
        })
        .unwrap_err();
        let canonical = non_executable.canonicalize().unwrap();
        assert!(
            matches!(
                &error,
                NextestToolError::VersionProbe { binary, source }
                    if binary == &canonical
                        && source.kind == acacia_process_supervisor::ProcessRunErrorKind::Spawn
            ),
            "{error:?}"
        );
        let source = std::error::Error::source(&error).expect("ProcessRunError source");
        assert!(
            source
                .downcast_ref::<acacia_process_supervisor::ProcessRunError>()
                .is_some(),
            "{source:?}"
        );

        let resolved = run(ResolutionInputs {
            sibling: Some(&non_executable),
            cargo_bin: Some(&good),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(resolved.executable(), good.canonicalize().unwrap());
    }
}
