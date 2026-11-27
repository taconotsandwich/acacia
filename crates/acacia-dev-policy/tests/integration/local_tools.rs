//! `.config/vendor/tools.cmake` fetches pinned tools into local/ from fixture
//! archives through a `file://` mirror.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        let script = fixture.path("workspace/.config/vendor/tools.cmake");
        fs::create_dir_all(script.parent().unwrap()).unwrap();
        for name in ["tools.cmake", "local-tool.cmake", "pkgconf.cmake"] {
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../.config/vendor")
                    .join(name),
                script.parent().unwrap().join(name),
            )
            .unwrap();
        }
        fs::create_dir(fixture.path("mirror")).unwrap();
        fixture.archive(
            "dotnet-sdk-1.0.0-linux-x64.tar.gz",
            &["dotnet", "sdk/1.0.0/dotnet.dll"],
        );
        fixture.archive(
            "dotnet-sdk-1.0.0-win-x64.zip",
            &["dotnet.exe", "sdk/1.0.0/dotnet.dll"],
        );
        fixture.archive("chrome-linux64.zip", &["chrome-linux64/chrome"]);
        fixture.archive("chrome-win64.zip", &["chrome-win64/chrome.exe"]);
        fixture.archive(
            "node-v1.0.0-linux-x64.tar.gz",
            &["node-v1.0.0-linux-x64/bin/node"],
        );
        fixture.archive("node-v1.0.0-win-x64.zip", &["node-v1.0.0-win-x64/node.exe"]);
        fs::write(fixture.path("mirror/jq-linux-amd64"), "jq").unwrap();
        fs::write(fixture.path("mirror/jq-windows-amd64.exe"), "jq").unwrap();

        let sha256 = |name| fixture.digest("sha256", name);
        let pins = format!(
            "chrome-for-testing = \"1.0.0\"\n\
             chrome-for-testing-linux64-sha256 = \"{}\"\n\
             chrome-for-testing-win64-sha256 = \"{}\"\n\
             jq = \"1.0.0\"\n\
             jq-linux-amd64-sha256 = \"{}\"\n\
             jq-windows-amd64-sha256 = \"{}\"\n\
             node = \"1.0.0\"\n\
             node-linux-x64-sha256 = \"{}\"\n\
             node-win-x64-sha256 = \"{}\"\n\
             pkgconf = \"1.0.0\"\n\
             pkgconf-source-sha256 = \"{}\"\n",
            sha256("chrome-linux64.zip"),
            sha256("chrome-win64.zip"),
            sha256("jq-linux-amd64"),
            sha256("jq-windows-amd64.exe"),
            sha256("node-v1.0.0-linux-x64.tar.gz"),
            sha256("node-v1.0.0-win-x64.zip"),
            sha256("jq-linux-amd64"),
        );
        fs::write(fixture.path("workspace/.config/dev-tools.toml"), pins).unwrap();
        let mut sdk = "schema = 1\nsdk_version = \"1.0.0\"\n".to_owned();
        for (host, archive) in [
            ("linux-x64", "dotnet-sdk-1.0.0-linux-x64.tar.gz"),
            ("win-x64", "dotnet-sdk-1.0.0-win-x64.zip"),
        ] {
            sdk += &format!(
                "\n[[archives]]\nhost = \"{host}\"\nurl = \"https://example.invalid/{archive}\"\nsha512 = \"{}\"\n",
                fixture.digest("sha512", archive)
            );
        }
        let sdk_pins = fixture.path("workspace/crates/acacia-scripting-build/dotnet-sdk.toml");
        fs::create_dir_all(sdk_pins.parent().unwrap()).unwrap();
        fs::write(sdk_pins, sdk).unwrap();
        fixture
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    /// Packs `files` under their top-level entries into `mirror/<name>`.
    fn archive(&self, name: &str, files: &[&str]) {
        let source = self.path("pack").join(name);
        let mut entries = BTreeSet::new();
        for file in files {
            let path = source.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, *file).unwrap();
            entries.insert(file.split('/').next().unwrap());
        }
        let mut command = Command::new("cmake");
        command.args(["-E", "tar"]);
        if name.ends_with(".zip") {
            command
                .args(["cf"])
                .arg(self.path("mirror").join(name))
                .arg("--format=zip");
        } else {
            command.args(["czf"]).arg(self.path("mirror").join(name));
        }
        let output = command.args(entries).current_dir(&source).output().unwrap();
        assert_success(&output);
    }

    fn digest(&self, algorithm: &str, name: &str) -> String {
        let output = Command::new("cmake")
            .args(["-E", &format!("{algorithm}sum")])
            .arg(self.path("mirror").join(name))
            .output()
            .unwrap();
        assert_success(&output);
        String::from_utf8(output.stdout)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_owned()
    }

    fn run(&self, host: &str, args: &[&str]) -> Output {
        let mirror = self.path("mirror").to_string_lossy().replace('\\', "/");
        let mirror = match mirror.starts_with('/') {
            true => format!("file://{mirror}"),
            false => format!("file:///{mirror}"),
        };
        Command::new("cmake")
            .arg(format!("-DACACIA_LOCAL_HOST={host}"))
            .arg(format!("-DACACIA_LOCAL_MIRROR={mirror}"))
            .args(args)
            .arg("-P")
            .arg(self.path("workspace/.config/vendor/tools.cmake"))
            .env("ACACIA_LOCAL_ROOT", self.path("local"))
            .output()
            .unwrap()
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_success(output: &Output) {
    assert!(output.status.success(), "{}", stderr(output));
}

#[test]
fn fetches_each_tool_into_its_version_folder_with_a_receipt() {
    for (host, files, receipt) in [
        (
            "linux-x64",
            [
                "dotnet/1.0.0/dotnet",
                "chrome-for-testing/1.0.0/chrome",
                "node/1.0.0/bin/node",
                "jq/1.0.0/jq",
            ],
            "jq 1.0.0\nlinux-amd64\nSHA256=",
        ),
        (
            "win-x64",
            [
                "dotnet/1.0.0/dotnet.exe",
                "chrome-for-testing/1.0.0/chrome.exe",
                "node/1.0.0/node.exe",
                "jq/1.0.0/jq.exe",
            ],
            "jq 1.0.0\nwindows-amd64\nSHA256=",
        ),
    ] {
        let fixture = Fixture::new();
        assert_success(&fixture.run(host, &[]));
        for file in files {
            assert!(fixture.path("local").join(file).is_file(), "{host}: {file}");
        }
        assert!(
            fixture
                .path("local/dotnet/1.0.0/sdk/1.0.0/dotnet.dll")
                .is_file()
        );
        assert!(
            fs::read_to_string(fixture.path("local/jq/1.0.0/.acacia-local"))
                .unwrap()
                .starts_with(receipt)
        );
        assert_eq!(
            fs::read_dir(fixture.path("local/.staging"))
                .unwrap()
                .count(),
            0
        );
        assert_success(&fixture.run(host, &["-DACACIA_LOCAL_CHECK_ONLY=ON"]));
    }
}

#[cfg(unix)]
#[test]
fn a_bare_binary_becomes_executable() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new();
    assert_success(&fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=jq"]));
    let mode = fs::metadata(fixture.path("local/jq/1.0.0/jq"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111);
}

#[test]
fn check_only_names_the_missing_tool_and_creates_nothing() {
    let fixture = Fixture::new();
    let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_CHECK_ONLY=ON"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = stderr(&output)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        stderr.contains("dotnet 1.0.0: missing or stale in"),
        "{stderr}"
    );
    assert!(stderr.contains("run `just vendor tools`"), "{stderr}");
    assert!(!fixture.path("local").exists());
}

#[test]
fn a_changed_archive_is_refused_and_leaves_nothing_behind() {
    let fixture = Fixture::new();
    fs::write(fixture.path("mirror/jq-linux-amd64"), "changed").unwrap();
    let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=jq"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("jq-linux-amd64 has SHA256"),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.path("local/jq").exists());
    assert!(!fixture.path("local/.staging/jq").exists());
}

#[test]
fn a_tool_folder_without_a_receipt_is_never_replaced() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.path("local/node/1.0.0")).unwrap();
    fs::write(fixture.path("local/node/1.0.0/mine"), "kept").unwrap();
    let output = fixture.run("linux-x64", &["-DACACIA_LOCAL_TOOLS=node"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("Refusing to replace unmanaged tool directory"),
        "{}",
        stderr(&output)
    );
    assert_eq!(
        fs::read_to_string(fixture.path("local/node/1.0.0/mine")).unwrap(),
        "kept"
    );
}

#[test]
fn linux_arm64_has_no_chrome_build_to_fetch() {
    let fixture = Fixture::new();
    let output = fixture.run("linux-arm64", &["-DACACIA_LOCAL_TOOLS=chrome-for-testing"]);
    assert_success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("Skip chrome-for-testing"));
    assert!(!fixture.path("local/chrome-for-testing").exists());
}

#[test]
fn pkgconf_is_a_noop_on_linux_and_windows_in_both_modes() {
    let fixture = Fixture::new();
    for host in ["linux-x64", "win-x64"] {
        for check in [
            "-DACACIA_LOCAL_CHECK_ONLY=OFF",
            "-DACACIA_LOCAL_CHECK_ONLY=ON",
        ] {
            assert_success(&fixture.run(host, &["-DACACIA_LOCAL_TOOLS=pkgconf", check]));
            assert!(!fixture.path("local/pkgconf").exists());
        }
    }
}

#[test]
fn pkgconf_check_only_reports_the_missing_source_build_without_writing() {
    let fixture = Fixture::new();
    let output = fixture.run(
        "osx-arm64",
        &[
            "-DACACIA_LOCAL_TOOLS=pkgconf",
            "-DACACIA_LOCAL_CHECK_ONLY=ON",
        ],
    );
    assert!(!output.status.success());
    assert!(stderr(&output).contains("pkgconf 1.0.0: missing or stale"));
    assert!(!fixture.path("local").exists());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn cmake_bootstrap_keeps_the_host_command_without_creating_local_tools() {
    let temp = tempfile::tempdir().unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/vendor/cmake.sh");
    let output = super::line_endings::bash_command()
        .arg(script.to_string_lossy().replace('\\', "/"))
        .arg(temp.path())
        .env("ACACIA_LOCAL_ROOT", temp.path().join("local"))
        .output()
        .unwrap();
    assert_success(&output);
    assert_eq!(output.stdout, b"cmake\n");
    assert!(!temp.path().join("local").exists());
}
