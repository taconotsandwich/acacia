use super::*;

#[test]
#[cfg_attr(
    coverage,
    ignore = "the bare no_std target has no profiler runtime for coverage instrumentation"
)]
fn actual_engine_identity_build_uses_the_calling_checkout_stamp_without_git() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|path| {
            path.join("crates/acacia-engine-identity/Cargo.toml")
                .is_file()
        })
        .unwrap();
    let expected = capture::from_source_with(root, Command::output).unwrap();
    let original_lock = fs::read(root.join("Cargo.lock")).unwrap();
    let original_stamp = fs::read(root.join(ENGINE_IDENTITY_FILE)).ok();
    // Reuse the Cargo target after the previous source copy has been removed.
    for round in 0..2 {
        let snapshot = snapshot(root);
        assert!(!snapshot.source.join(".git").exists());
        assert_eq!(capture::from_source(&snapshot.source).unwrap(), expected);
        if root.join("vendor/xatlas/.acacia-source").is_file() {
            // The receipt is regenerated text; native compiler inputs must
            // retain their bytes regardless of the host's line endings.
            let receipt = |base: &Path| {
                fs::read_to_string(base.join("vendor/xatlas/.acacia-source"))
                    .unwrap()
                    .lines()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            };
            assert_eq!(receipt(root), receipt(&snapshot.source));
            for relative in [
                "LICENSE",
                "source/xatlas/xatlas.h",
                "source/xatlas/xatlas.cpp",
            ] {
                assert_eq!(
                    fs::read(root.join("vendor/xatlas").join(relative)).unwrap(),
                    fs::read(snapshot.source.join("vendor/xatlas").join(relative)).unwrap(),
                    "prepared native input must be copied exactly: {relative}"
                );
            }
            assert!(!snapshot.source.join("vendor/.repos").exists());
        }

        let target = "aarch64-unknown-none";
        let mut command = Command::new("cargo");
        command
            .args([
                "hack",
                "check",
                "-p",
                "acacia-engine-identity",
                "--lib",
                "--no-dev-deps",
                "--no-default-features",
                "--offline",
                "--target",
                target,
            ])
            .env("CARGO_BUILD_JOBS", "2")
            .env(ENGINE_IDENTITY_ENV, "invalid inherited identity");
        snapshot.configure_check(&mut command);
        let output = command.output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        if round == 1 {
            // The second snapshot writes its stamp anew. The identity reaches
            // the build script through the environment, which is unchanged,
            // so neither the script nor the crate runs again.
            let rebuilt = stderr.lines().map(str::trim_start).any(|line| {
                line.starts_with("Compiling acacia-engine-identity ")
                    || line.starts_with("Checking acacia-engine-identity ")
            });
            assert!(
                !rebuilt,
                "the second snapshot rebuilt the identity crate: {stderr}"
            );
        }

        let outputs = fs::read_dir(
            snapshot
                .target
                .join("build")
                .join(target)
                .join("debug/build"),
        )
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("acacia-engine-identity-")
        })
        .filter_map(|entry| fs::read_to_string(entry.path().join("output")).ok())
        .collect::<Vec<_>>();
        assert!(
            outputs.iter().any(|output| {
                output.contains(&format!(
                    "cargo:rustc-env=ACACIA_ENGINE_VERSION={}\n",
                    expected.version()
                )) && output.contains(&format!(
                    "cargo:rustc-env=ACACIA_ENGINE_COMMIT={}\n",
                    expected.commit()
                )) && output.contains(&format!(
                    "cargo:rustc-env=ACACIA_ENGINE_DIRTY={}\n",
                    expected.is_dirty()
                ))
            }),
            "no build-script output carries the caller identity {expected}: {outputs:?}"
        );
        let disposable = snapshot.source.clone();
        snapshot.finish(true).unwrap();
        assert!(!disposable.exists());
        assert_eq!(fs::read(root.join("Cargo.lock")).unwrap(), original_lock);
        assert_eq!(
            fs::read(root.join(ENGINE_IDENTITY_FILE)).ok(),
            original_stamp
        );
    }

    for kind in [io::ErrorKind::TimedOut, io::ErrorKind::Interrupted] {
        let error = SourceSnapshot::prepare(root, |command| {
            if command.get_args().any(|arg| arg == "rev-parse") {
                assert_eq!(command.get_program(), "git");
                assert!(
                    command
                        .get_envs()
                        .any(|(key, value)| key == "GIT_DIR" && value.is_none())
                );
                return Err(io::Error::new(
                    kind,
                    "identity capture stopped by supervisor",
                ));
            }
            command.output()
        })
        .err()
        .unwrap();
        assert!(
            error.contains("identity capture stopped by supervisor"),
            "{error}"
        );
    }
}
