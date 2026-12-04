//! `.config/vendor/cmake.sh` names the CMake a recipe runs and bootstraps it.

use super::*;

/// Each platform the CMake bootstrap fetches, the `uname -s` and `uname -m` of
/// a host it serves, and its executable inside the archive.
const BOOTSTRAPPED: [((&str, &str), &str, &str); 3] = [
    (("Darwin", "arm64"), "macos-universal", "CMake.app/Contents/bin/cmake"),
    (("Linux", "x86_64"), "linux-x86_64", "bin/cmake"),
    (("Linux", "aarch64"), "linux-aarch64", "bin/cmake"),
];

/// `.config/vendor/cmake.sh` run for a fixture checkout as `uname` reports a
/// host, with local/ in the fixture.
struct Bootstrap {
    dir: tempfile::TempDir,
}

impl Bootstrap {
    /// A checkout with no pins, so a host that bootstraps fails before fetching.
    fn new() -> Self {
        let bootstrap = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(bootstrap.path("checkout")).unwrap();
        fs::write(
            bootstrap.path("uname.sh"),
            r#"uname() {
    case "$1" in
    -s) printf '%s\n' "$UNAME_S" ;;
    -m) printf '%s\n' "$UNAME_M" ;;
    esac
}
"#,
        )
        .unwrap();
        bootstrap
    }

    /// A checkout pinning CMake 4.0.0 for every bootstrapped platform.
    fn pinned() -> Self {
        let bootstrap = Self::new();
        let mut pins = "cmake = \"4.0.0\"\n".to_owned();
        for (_, platform, _) in BOOTSTRAPPED {
            pins += &format!("cmake-{platform}-sha256 = \"{}\"\n", Self::hash(platform));
        }
        let path = bootstrap.path("checkout/.config/dev-tools.toml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, pins).unwrap();
        bootstrap
    }

    fn hash(platform: &str) -> String {
        let digit = match platform {
            "macos-universal" => "a",
            "linux-x86_64" => "b",
            "linux-aarch64" => "c",
            other => panic!("no CMake pin for {other}"),
        };
        digit.repeat(64)
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn slashed(&self, relative: &str) -> String {
        self.path(relative).to_string_lossy().replace('\\', "/")
    }

    fn command(&self, (os, arch): (&str, &str), args: &[&str]) -> Command {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/vendor/cmake.sh");
        let mut command = crate::line_endings::bash_command();
        command
            .arg(script.to_string_lossy().replace('\\', "/"))
            .arg(self.slashed("checkout"))
            .args(args)
            .env("BASH_ENV", self.slashed("uname.sh"))
            .env("UNAME_S", os)
            .env("UNAME_M", arch)
            .env("ACACIA_LOCAL_ROOT", self.slashed("local"))
            .env_remove("ACACIA_CHECK_UNIT");
        command
    }

    fn run(&self, host: (&str, &str), args: &[&str]) -> Output {
        self.command(host, args).output().unwrap()
    }
}

#[test]
fn cmake_bootstrap_keeps_the_image_command_on_ci_units_in_both_modes() {
    let bootstrap = Bootstrap::new();
    for host in [
        ("Darwin", "arm64"),
        ("Linux", "x86_64"),
        ("Linux", "aarch64"),
        ("MINGW64_NT-10.0", "x86_64"),
    ] {
        for args in [&[][..], &["--check"]] {
            let output = bootstrap
                .command(host, args)
                .env("ACACIA_CHECK_UNIT", "1")
                .output()
                .unwrap();
            assert_success(&output);
            assert_eq!(output.stdout, b"cmake\n", "{host:?} {args:?}");
            assert!(!bootstrap.path("local").exists());
        }
    }
}

#[test]
fn cmake_bootstrap_keeps_the_host_command_on_windows_and_other_architectures() {
    let bootstrap = Bootstrap::new();
    for host in [
        ("MINGW64_NT-10.0", "x86_64"),
        ("MSYS_NT-10.0", "x86_64"),
        ("Linux", "riscv64"),
    ] {
        for args in [&[][..], &["--check"]] {
            let output = bootstrap.run(host, args);
            assert_success(&output);
            assert_eq!(output.stdout, b"cmake\n", "{host:?} {args:?}");
            assert!(!bootstrap.path("local").exists());
        }
    }
}

#[test]
fn cmake_check_names_the_missing_linux_pin_and_creates_nothing() {
    let bootstrap = Bootstrap::pinned();
    for arch in ["x86_64", "aarch64"] {
        let output = bootstrap.run(("Linux", arch), &["--check"]);
        assert_eq!(output.status.code(), Some(1), "{arch}");
        let stderr = stderr(&output);
        let missing = format!("cmake 4.0.0: missing or stale in {}", bootstrap.slashed("local"));
        assert!(stderr.contains(&missing), "{stderr}");
        assert!(stderr.contains("run `just vendor tools`"), "{stderr}");
        assert!(!bootstrap.path("local").exists());
    }
}

#[cfg(unix)]
#[test]
fn a_receipted_cmake_is_the_command_only_on_its_own_platform() {
    use std::os::unix::fs::PermissionsExt;
    for (host, platform, executable) in BOOTSTRAPPED {
        let bootstrap = Bootstrap::pinned();
        let prefix = bootstrap.path("local/cmake/4.0.0");
        let program = prefix.join(executable);
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, "#!/bin/sh\n[ \"$1\" = --version ]\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            prefix.join(".acacia-local"),
            format!("cmake 4.0.0\n{platform}\nSHA256={}\n", Bootstrap::hash(platform)),
        )
        .unwrap();
        for args in [&["--check"][..], &[]] {
            let output = bootstrap.run(host, args);
            assert_success(&output);
            assert_eq!(
                String::from_utf8(output.stdout).unwrap(),
                format!("{}\n", bootstrap.slashed(&format!("local/cmake/4.0.0/{executable}"))),
                "{platform} {args:?}"
            );
        }
        for (other, ..) in BOOTSTRAPPED.into_iter().filter(|(other, ..)| *other != host) {
            let output = bootstrap.run(other, &["--check"]);
            assert_eq!(output.status.code(), Some(1), "{platform} on {other:?}");
            assert!(stderr(&output).contains("cmake 4.0.0: missing or stale"));
        }
        fs::write(&program, "#!/bin/sh\nexit 1\n").unwrap();
        let broken = bootstrap.run(host, &["--check"]);
        assert_eq!(broken.status.code(), Some(1), "{platform}");
        assert!(stderr(&broken).contains("cmake 4.0.0: missing or stale"));
    }
}
