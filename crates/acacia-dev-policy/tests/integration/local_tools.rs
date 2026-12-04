//! `.config/vendor/tools.cmake` fetches pinned tools into local/ from fixture
//! archives through a `file://` mirror.

mod libclang;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// An LLVM release under its top folder, beside `lib/libclang.so`, a link to
/// the versioned library. Only the library and its builtin headers install.
const LLVM_FILES: [&str; 7] = [
    "bin/clang",
    "lib/libclang.so.1.0.0",
    "lib/libclang-cpp.so.1",
    "lib/libLLVMCore.a",
    "lib/clang/1/include/stddef.h",
    "lib/clang/1/include-fixed/limits.h",
    "lib/clang/1/lib/x86_64-unknown-linux-gnu/libclang_rt.asan.so",
];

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
        for name in [
            "tools.cmake",
            "local-tool.cmake",
            "pkgconf.cmake",
            "ffmpeg.cmake",
            "valgrind.cmake",
            "libclang.cmake",
        ] {
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../.config/vendor")
                    .join(name),
                script.parent().unwrap().join(name),
            )
            .unwrap();
        }
        fs::create_dir(fixture.path("mirror")).unwrap();
        fixture.archive("dotnet-sdk-1.0.0-linux-x64.tar.gz", &["dotnet", "sdk/1.0.0/dotnet.dll"]);
        fixture.archive("dotnet-sdk-1.0.0-win-x64.zip", &["dotnet.exe", "sdk/1.0.0/dotnet.dll"]);
        fixture.archive("chrome-linux64.zip", &["chrome-linux64/chrome"]);
        fixture.archive("chrome-win64.zip", &["chrome-win64/chrome.exe"]);
        fixture.archive("node-v1.0.0-linux-x64.tar.gz", &["node-v1.0.0-linux-x64/bin/node"]);
        fixture.archive("node-v1.0.0-win-x64.zip", &["node-v1.0.0-win-x64/node.exe"]);
        fixture.archive(
            "valgrind-1.0.0.tar.bz2",
            &[
                "valgrind-1.0.0/include/valgrind.h",
                "valgrind-1.0.0/callgrind/callgrind.h",
                "valgrind-1.0.0/configure",
            ],
        );
        fixture.archive(
            "mold-1.0.0-x86_64-linux.tar.gz",
            &["mold-1.0.0-x86_64-linux/bin/ld.mold"],
        );
        for platform in ["Linux-X64", "Linux-ARM64"] {
            let top = format!("LLVM-1.0.0-{platform}");
            let files = LLVM_FILES.map(|file| format!("{top}/{file}"));
            let link = format!("{top}/lib/libclang.so");
            fixture.pack(
                &format!("{top}.tar.xz"),
                &files
                    .iter()
                    .map(|file| (file.as_str(), file.as_str()))
                    .collect::<Vec<_>>(),
                &[(link.as_str(), "libclang.so.1.0.0")],
            );
        }
        fs::write(fixture.path("mirror/jq-linux-amd64"), "jq").unwrap();
        fs::write(fixture.path("mirror/jq-windows-amd64.exe"), "jq").unwrap();

        let sha256 = |name| fixture.digest("sha256", name);
        let mut pins = format!(
            "chrome-for-testing = \"1.0.0\"\n\
             chrome-for-testing-linux64-sha256 = \"{}\"\n\
             chrome-for-testing-win64-sha256 = \"{}\"\n\
             jq = \"1.0.0\"\n\
             jq-linux-amd64-sha256 = \"{}\"\n\
             jq-windows-amd64-sha256 = \"{}\"\n\
             libclang = \"1.0.0\"\n\
             libclang-linux-arm64-sha256 = \"{}\"\n\
             libclang-linux-x64-sha256 = \"{}\"\n\
             mold = \"1.0.0\"\n\
             mold-linux-x64-sha256 = \"{}\"\n\
             node = \"1.0.0\"\n\
             node-linux-x64-sha256 = \"{}\"\n\
             node-win-x64-sha256 = \"{}\"\n\
             pkgconf = \"1.0.0\"\n\
             pkgconf-source-sha256 = \"{}\"\n\
             valgrind = \"1.0.0\"\n\
             valgrind-source-sha256 = \"{}\"\n",
            sha256("chrome-linux64.zip"),
            sha256("chrome-win64.zip"),
            sha256("jq-linux-amd64"),
            sha256("jq-windows-amd64.exe"),
            sha256("LLVM-1.0.0-Linux-ARM64.tar.xz"),
            sha256("LLVM-1.0.0-Linux-X64.tar.xz"),
            sha256("mold-1.0.0-x86_64-linux.tar.gz"),
            sha256("node-v1.0.0-linux-x64.tar.gz"),
            sha256("node-v1.0.0-win-x64.zip"),
            sha256("jq-linux-amd64"),
            sha256("valgrind-1.0.0.tar.bz2"),
        );
        pins += "cmake = \"1.0.0\"\n";
        for tool in ["ffmpeg", "opus", "libvpx", "svt-av1", "libaom"] {
            pins += &format!("{tool} = \"1.0.0\"\n{tool}-source-sha256 = \"{}\"\n", "0".repeat(64));
        }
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

    /// Packs `files` under their top-level entries into `mirror/<name>`, each
    /// holding its own path.
    fn archive(&self, name: &str, files: &[&str]) {
        let files = files.iter().map(|file| (*file, *file)).collect::<Vec<_>>();
        self.pack(name, &files, &[]);
    }

    /// Packs `(path, contents)` files and `(path, target)` links into
    /// `mirror/<name>`. A link is a symbolic link on Unix and a copy of its
    /// target's contents elsewhere.
    fn pack(&self, name: &str, files: &[(&str, &str)], links: &[(&str, &str)]) {
        let source = self.path("pack").join(name);
        let mut entries = BTreeSet::new();
        for (file, contents) in files {
            let path = source.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
            entries.insert(file.split('/').next().unwrap());
        }
        for (link, target) in links {
            let path = source.join(link);
            #[cfg(unix)]
            std::os::unix::fs::symlink(target, &path).unwrap();
            #[cfg(not(unix))]
            fs::copy(path.parent().unwrap().join(target), &path).unwrap();
            entries.insert(link.split('/').next().unwrap());
        }
        let mut command = Command::new("cmake");
        command.args(["-E", "tar"]);
        if name.ends_with(".zip") {
            command
                .args(["cf"])
                .arg(self.path("mirror").join(name))
                .arg("--format=zip");
        } else if name.ends_with(".tar.bz2") {
            command.args(["cjf"]).arg(self.path("mirror").join(name));
        } else if name.ends_with(".tar.xz") {
            command.args(["cJf"]).arg(self.path("mirror").join(name));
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
            &[
                "dotnet/1.0.0/dotnet",
                "chrome-for-testing/1.0.0/chrome",
                "node/1.0.0/bin/node",
                "mold/1.0.0/bin/ld.mold",
                "jq/1.0.0/jq",
                "libclang/1.0.0/lib/libclang.so",
            ] as &[&str],
            "jq 1.0.0\nlinux-amd64\nSHA256=",
        ),
        (
            "win-x64",
            &[
                "dotnet/1.0.0/dotnet.exe",
                "chrome-for-testing/1.0.0/chrome.exe",
                "node/1.0.0/node.exe",
                "jq/1.0.0/jq.exe",
            ] as &[&str],
            "jq 1.0.0\nwindows-amd64\nSHA256=",
        ),
    ] {
        let fixture = Fixture::new();
        assert_success(&fixture.run(host, &[]));
        for file in files {
            assert!(fixture.path("local").join(file).is_file(), "{host}: {file}");
        }
        if host == "linux-x64" {
            let prefix = fixture.path("local/valgrind/1.0.0");
            for (name, directory) in [("valgrind.h", "include"), ("callgrind.h", "callgrind")] {
                assert_eq!(
                    fs::read_to_string(prefix.join("include/valgrind").join(name)).unwrap(),
                    format!("valgrind-1.0.0/{directory}/{name}")
                );
            }
            assert_eq!(fs::read_dir(prefix.join("include/valgrind")).unwrap().count(), 2);
            assert_eq!(fs::read_dir(&prefix).unwrap().count(), 2);
            assert_eq!(
                fs::read_to_string(prefix.join(".acacia-local")).unwrap(),
                format!(
                    "valgrind 1.0.0\nlinux-x64\nSHA256={}\n",
                    fixture.digest("sha256", "valgrind-1.0.0.tar.bz2")
                )
            );
        }
        assert!(fixture.path("local/dotnet/1.0.0/sdk/1.0.0/dotnet.dll").is_file());
        assert!(
            fs::read_to_string(fixture.path("local/jq/1.0.0/.acacia-local"))
                .unwrap()
                .starts_with(receipt)
        );
        assert_eq!(fs::read_dir(fixture.path("local/.staging")).unwrap().count(), 0);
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
    let stderr = stderr(&output).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(stderr.contains("dotnet 1.0.0: missing or stale in"), "{stderr}");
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
fn macos_source_tools_are_noops_on_linux_and_windows_in_both_modes() {
    let fixture = Fixture::new();
    for host in ["linux-x64", "win-x64"] {
        for check in ["-DACACIA_LOCAL_CHECK_ONLY=OFF", "-DACACIA_LOCAL_CHECK_ONLY=ON"] {
            for tool in ["pkgconf", "ffmpeg"] {
                assert_success(&fixture.run(host, &[&format!("-DACACIA_LOCAL_TOOLS={tool}"), check]));
                assert!(!fixture.path("local").join(tool).exists());
            }
        }
    }
}

#[test]
fn source_tool_checks_report_missing_installs_without_writing() {
    let fixture = Fixture::new();
    for (host, tool) in [
        ("osx-arm64", "pkgconf"),
        ("osx-arm64", "ffmpeg"),
        ("linux-x64", "valgrind"),
    ] {
        let output = fixture.run(
            host,
            &[&format!("-DACACIA_LOCAL_TOOLS={tool}"), "-DACACIA_LOCAL_CHECK_ONLY=ON"],
        );
        assert!(!output.status.success());
        assert!(stderr(&output).contains(&format!("{tool} 1.0.0: missing or stale")));
        assert!(!fixture.path("local").exists());
    }
}

#[test]
fn linux_build_inputs_are_noops_on_macos_and_windows_in_both_modes() {
    let fixture = Fixture::new();
    for host in ["osx-arm64", "win-x64"] {
        for check in ["-DACACIA_LOCAL_CHECK_ONLY=OFF", "-DACACIA_LOCAL_CHECK_ONLY=ON"] {
            for tool in ["valgrind", "libclang"] {
                let output = fixture.run(host, &[&format!("-DACACIA_LOCAL_TOOLS={tool}"), check]);
                assert_success(&output);
                assert!(
                    String::from_utf8_lossy(&output.stdout).contains(&format!("Skip {tool}: Linux only")),
                    "{host}: {tool}"
                );
                assert!(!fixture.path("local").join(tool).exists());
                assert!(!fixture.path("local/.staging").exists());
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn a_matching_ffmpeg_receipt_still_requires_a_runnable_program() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    let args = ["-DACACIA_LOCAL_TOOLS=ffmpeg", "-DACACIA_LOCAL_CHECK_ONLY=ON"];
    let trace = fixture.run(
        "osx-arm64",
        &[args[0], args[1], "--trace-expand", "--trace-format=json-v1"],
    );
    let receipt = stderr(&trace)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find_map(|row| {
            (row["cmd"] == "acacia_local_ready" && row["args"][0] == "ffmpeg")
                .then(|| row["args"][2].as_str().unwrap().to_owned())
        })
        .expect("FFmpeg receipt check");
    let prefix = fixture.path("local/ffmpeg/1.0.0");
    fs::create_dir_all(prefix.join("bin")).unwrap();
    fs::write(prefix.join(".acacia-local"), receipt).unwrap();
    let program = prefix.join("bin/ffmpeg");
    fs::write(&program, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    assert_success(&fixture.run("osx-arm64", &args));
    fs::write(&program, "#!/bin/sh\nexit 1\n").unwrap();
    let broken = fixture.run("osx-arm64", &args);
    assert!(!broken.status.success());
    assert!(stderr(&broken).contains("ffmpeg 1.0.0: missing or stale"));
}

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
        let mut command = super::line_endings::bash_command();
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
