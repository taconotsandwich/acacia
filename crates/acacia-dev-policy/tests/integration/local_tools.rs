//! `.config/vendor/tools.cmake` fetches pinned tools into local/ from fixture
//! archives through a `file://` mirror.

mod android_gradle_plugin;
mod android_sdk_root;
mod bootstrap;
mod clang;
mod gradle;
mod libclang;
mod nasm;
mod qemu;
mod temurin;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// An LLVM release under its top folder, beside `bin/clang` and
/// `lib/libclang.so`, links to the versioned driver and library. libclang
/// installs the library and clang the driver, each with the builtin headers.
const LLVM_FILES: [&str; 8] = [
    "bin/clang-1",
    "bin/clang-format",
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
            "clang.cmake",
            "nasm.cmake",
            "ninja.cmake",
            "qemu.cmake",
            "android-sdk-root.cmake",
            "temurin.cmake",
            "gradle.cmake",
            "android-gradle-plugin.cmake",
            "android-maven.gradle",
        ] {
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../.config/vendor")
                    .join(name),
                script.parent().unwrap().join(name),
            )
            .unwrap();
        }
        // Source builds size themselves with the host profile, which needs git.
        let profile = fixture.path("workspace/.config/just/host-profile");
        fs::create_dir_all(profile.parent().unwrap()).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/host-profile"),
            profile,
        )
        .unwrap();
        let workspace = fixture.path("workspace");
        assert_success(
            &Command::new("git")
                .args(["init", "-q"])
                .arg(workspace)
                .output()
                .unwrap(),
        );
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
            let library = format!("{top}/lib/libclang.so");
            let driver = format!("{top}/bin/clang");
            let cxx_driver = format!("{top}/bin/clang++");
            fixture.pack(
                &format!("{top}.tar.xz"),
                &files
                    .iter()
                    .map(|file| (file.as_str(), file.as_str()))
                    .collect::<Vec<_>>(),
                &[
                    (library.as_str(), "libclang.so.1.0.0"),
                    (driver.as_str(), "clang-1"),
                    (cxx_driver.as_str(), "clang"),
                ],
            );
        }
        fixture.pack("nasm-1.0.0.tar.xz", &nasm::SOURCE, &[]);
        fixture.pack("qemu-1.0.0.tar.xz", &qemu::SOURCE, &[]);
        fixture.pack("dtc-1.0.0.tar.xz", &qemu::DTC, &[]);
        fixture.pack("ninja-linux.zip", &[("ninja", qemu::NINJA)], &[]);
        fixture.pack("ninja-linux-aarch64.zip", &[("ninja", qemu::NINJA)], &[]);
        fs::write(fixture.path("mirror/wheel-1.0.0-py3-none-any.whl"), "wheel").unwrap();
        android_sdk_root::pack_ndk(&fixture, "android-ndk-r1-linux.zip", "1.0.0");
        android_sdk_root::pack_platform(&fixture, "platform-1.2_r01.zip", "1.2");
        android_sdk_root::pack_build_tools(&fixture, "build-tools_r1_linux.zip", "1.0.0");
        temurin::pack(&fixture, temurin::ARCHIVE, "1.0.0+1");
        gradle::pack(&fixture, "gradle-1.0.0");
        fs::write(fixture.path("mirror/jq-linux-amd64"), "jq").unwrap();
        fs::write(fixture.path("mirror/jq-windows-amd64.exe"), "jq").unwrap();

        let sha256 = |name| fixture.digest("sha256", name);
        let mut pins = format!(
            "android-build-tools = \"1.0.0\"\n\
             android-build-tools-linux-sha256 = \"{}\"\n\
             android-build-tools-linux-zip = \"build-tools_r1_linux.zip\"\n\
             android-ndk = \"1.0.0\"\n\
             android-ndk-linux-sha256 = \"{}\"\n\
             android-ndk-linux-zip = \"android-ndk-r1-linux.zip\"\n\
             android-platform = \"android-1.2\"\n\
             android-platform-sha256 = \"{}\"\n\
             android-platform-zip = \"platform-1.2_r01.zip\"\n\
             chrome-for-testing = \"1.0.0\"\n\
             chrome-for-testing-linux64-sha256 = \"{}\"\n\
             chrome-for-testing-win64-sha256 = \"{}\"\n\
             jdk = \"1.0.0+1\"\n\
             jdk-linux-x64-sha256 = \"{}\"\n\
             jq = \"1.0.0\"\n\
             jq-linux-amd64-sha256 = \"{}\"\n\
             jq-windows-amd64-sha256 = \"{}\"\n\
             libclang = \"1.0.0\"\n\
             libclang-linux-arm64-sha256 = \"{}\"\n\
             libclang-linux-x64-sha256 = \"{}\"\n\
             mold = \"1.0.0\"\n\
             mold-linux-x64-sha256 = \"{}\"\n\
             nasm = \"1.0.0\"\n\
             nasm-source-sha256 = \"{}\"\n\
             ninja = \"1.0.0\"\n\
             ninja-linux-arm64-sha256 = \"{}\"\n\
             ninja-linux-x64-sha256 = \"{}\"\n\
             node = \"1.0.0\"\n\
             node-linux-x64-sha256 = \"{}\"\n\
             node-win-x64-sha256 = \"{}\"\n\
             pkgconf = \"1.0.0\"\n\
             pkgconf-source-sha256 = \"{}\"\n\
             qemu = \"1.0.0\"\n\
             qemu-source-sha256 = \"{}\"\n\
             valgrind = \"1.0.0\"\n\
             valgrind-source-sha256 = \"{}\"\n\
             dtc = \"1.0.0\"\n\
             dtc-source-sha256 = \"{}\"\n\
             wheel = \"1.0.0\"\n\
             wheel-py3-none-any-sha256 = \"{}\"\n",
            sha256("build-tools_r1_linux.zip"),
            sha256("android-ndk-r1-linux.zip"),
            sha256("platform-1.2_r01.zip"),
            sha256("chrome-linux64.zip"),
            sha256("chrome-win64.zip"),
            sha256(temurin::ARCHIVE),
            sha256("jq-linux-amd64"),
            sha256("jq-windows-amd64.exe"),
            sha256("LLVM-1.0.0-Linux-ARM64.tar.xz"),
            sha256("LLVM-1.0.0-Linux-X64.tar.xz"),
            sha256("mold-1.0.0-x86_64-linux.tar.gz"),
            sha256("nasm-1.0.0.tar.xz"),
            sha256("ninja-linux-aarch64.zip"),
            sha256("ninja-linux.zip"),
            sha256("node-v1.0.0-linux-x64.tar.gz"),
            sha256("node-v1.0.0-win-x64.zip"),
            sha256("jq-linux-amd64"),
            sha256("qemu-1.0.0.tar.xz"),
            sha256("valgrind-1.0.0.tar.bz2"),
            sha256("dtc-1.0.0.tar.xz"),
            sha256("wheel-1.0.0-py3-none-any.whl"),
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
        gradle::pin(&fixture);
        android_gradle_plugin::pin(&fixture);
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
            fs::write(&path, contents).unwrap();
            #[cfg(unix)]
            if contents.starts_with("#!") {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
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

    /// The receipt a check of `tool` on `host` compares, read from its trace.
    fn receipt(&self, host: &str, tool: &str) -> String {
        let selected = format!("-DACACIA_LOCAL_TOOLS={tool}");
        let trace = self.run(
            host,
            &[
                &selected,
                "-DACACIA_LOCAL_CHECK_ONLY=ON",
                "--trace-expand",
                "--trace-format=json-v1",
            ],
        );
        stderr(&trace)
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .find_map(|row| {
                (row["cmd"] == "acacia_local_ready" && row["args"][0] == tool)
                    .then(|| row["args"][2].as_str().unwrap().to_owned())
            })
            .unwrap_or_else(|| panic!("{host}: no {tool} receipt check"))
    }
}

/// The SHA-256 of the file at `path`.
fn sha256(path: &Path) -> String {
    let output = Command::new("cmake")
        .args(["-E", "sha256sum"])
        .arg(path)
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

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The output's stderr with CMake's wrapping of long messages undone: each
/// run of whitespace as one space.
fn message(output: &Output) -> String {
    stderr(output).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn assert_success(output: &Output) {
    assert!(output.status.success(), "{}", stderr(output));
}

/// Every path under `dir`, relative to it, with links listed as such.
fn tree(dir: &Path) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_symlink() {
                paths.insert(format!("{relative} -> {}", fs::read_link(&path).unwrap().display()));
            } else if path.is_dir() {
                pending.push(path);
            } else {
                paths.insert(relative);
            }
        }
    }
    paths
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
                "clang/1.0.0/bin/clang",
                "clang/1.0.0/bin/clang++",
                "nasm/1.0.0/bin/nasm",
                "ninja/1.0.0/ninja",
                "qemu/1.0.0/bin/qemu-system-aarch64",
                "android-sdk-root/android-1.2_build-tools-1.0.0_ndk-1.0.0/ndk/1.0.0/source.properties",
                "android-sdk-root/android-1.2_build-tools-1.0.0_ndk-1.0.0/platforms/android-1.2/package.xml",
                "android-sdk-root/android-1.2_build-tools-1.0.0_ndk-1.0.0/build-tools/1.0.0/package.xml",
                "temurin/1.0.0+1/bin/java",
                "gradle/1.0.0/wrapper/dists/gradle-1.0.0-bin/eh0ikz0om8wp1w98f7rr6g8ro/gradle-1.0.0/bin/gradle",
                "gradle/1.0.0/init.d/android-maven.gradle",
                "android-gradle-plugin/1.0.0/com/android/tools/build/gradle/1.0.0/gradle-1.0.0.jar",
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
        // FFmpeg builds from source on Linux; its own tests cover that build.
        let tools = match host {
            "linux-x64" => {
                "-DACACIA_LOCAL_TOOLS=dotnet;chrome-for-testing;node;jq;mold;valgrind;libclang;clang;\
                nasm;ninja;qemu;android-sdk-root;temurin;gradle;android-gradle-plugin"
            }
            _ => "-DACACIA_LOCAL_TOOLS=dotnet;chrome-for-testing;node;jq",
        };
        assert_success(&fixture.run(host, &[tools]));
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
        assert_success(&fixture.run(host, &[tools, "-DACACIA_LOCAL_CHECK_ONLY=ON"]));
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
    let stderr = message(&output);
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
fn pkgconf_is_a_noop_on_linux_and_windows_and_ffmpeg_on_windows_in_both_modes() {
    let fixture = Fixture::new();
    for (host, tool) in [("linux-x64", "pkgconf"), ("win-x64", "pkgconf"), ("win-x64", "ffmpeg")] {
        for check in ["-DACACIA_LOCAL_CHECK_ONLY=OFF", "-DACACIA_LOCAL_CHECK_ONLY=ON"] {
            assert_success(&fixture.run(host, &[&format!("-DACACIA_LOCAL_TOOLS={tool}"), check]));
            assert!(!fixture.path("local").join(tool).exists());
        }
    }
}

#[test]
fn source_tool_checks_report_missing_installs_without_writing() {
    let fixture = Fixture::new();
    for (host, tool) in [
        ("osx-arm64", "pkgconf"),
        ("osx-arm64", "ffmpeg"),
        ("linux-x64", "ffmpeg"),
        ("linux-x64", "valgrind"),
        ("linux-x64", "nasm"),
        ("linux-x64", "ninja"),
        ("linux-x64", "qemu"),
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
            for tool in ["valgrind", "libclang", "clang", "nasm", "ninja", "qemu"] {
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
    let receipt = fixture.receipt("osx-arm64", "ffmpeg");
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
