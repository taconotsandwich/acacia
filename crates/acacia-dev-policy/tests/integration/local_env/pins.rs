use super::*;

/// The words of the `set(<name> ...)` call that starts a line of `source`,
/// over as many lines as it takes.
fn cmake_list(source: &str, name: &str) -> Vec<String> {
    let prefix = format!("set({name} ");
    let start = source
        .match_indices(&prefix)
        .map(|(index, _)| index)
        .find(|index| *index == 0 || source[..*index].ends_with('\n'))
        .expect("installer's tool and host lists")
        + prefix.len();
    let end = start + source[start..].find(')').expect("a closed list");
    source[start..end].split_whitespace().map(str::to_owned).collect()
}

/// Tools fetched for Linux x64 but not Linux ARM64, whose shared Linux .env
/// entries still name the right pins there.
const NOT_ON_LINUX_ARM64: [&str; 5] = [
    "chrome-for-testing",
    "android-sdk-root",
    "temurin",
    "gradle",
    "android-gradle-plugin",
];

/// Tools .env names by a purpose of their own rather than on the path.
const OFF_PATH: [&str; 7] = [
    "chrome-for-testing",
    "valgrind",
    "libclang",
    "android-sdk-root",
    "temurin",
    "gradle",
    "android-gradle-plugin",
];

struct Tool {
    version: String,
    executable: String,
}

/// Trace the CMake bootstrap's own check as `host` runs it, without fetching
/// anything. This reads its pin and executable layout from the script rather
/// than copying either into the test; `None` means the host keeps its cmake.
fn bootstrap_cmake(host: &str) -> Option<Tool> {
    let (os, arch) = match host {
        "osx-arm64" => ("Darwin", "arm64"),
        "osx-x64" => ("Darwin", "x86_64"),
        "linux-arm64" => ("Linux", "aarch64"),
        "linux-x64" => ("Linux", "x86_64"),
        "win-arm64" => ("MINGW64_NT-10.0", "aarch64"),
        "win-x64" => ("MINGW64_NT-10.0", "x86_64"),
        other => panic!("no uname for {other}"),
    };
    let temp = tempfile::tempdir().unwrap();
    let startup = temp.path().join("uname.sh");
    fs::write(
        &startup,
        r#"uname() {
    case "$1" in
    -s) printf '%s\n' "$UNAME_S" ;;
    -m) printf '%s\n' "$UNAME_M" ;;
    esac
}
"#,
    )
    .unwrap();
    let output = crate::line_endings::bash_command()
        .arg("-x")
        .arg(slashed(&root().join(".config/vendor/cmake.sh")))
        .arg(slashed(&root()))
        .arg("--check")
        .env("BASH_ENV", slashed(&startup))
        .env("PS4", "+ ")
        .env("UNAME_S", os)
        .env("UNAME_M", arch)
        .env("ACACIA_LOCAL_ROOT", slashed(&temp.path().join("unfetched")))
        .env_remove("ACACIA_CHECK_UNIT")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!temp.path().join("unfetched").exists());
    if output.status.success() {
        assert_eq!(output.stdout, b"cmake\n", "{host}");
        return None;
    }
    let trace = String::from_utf8(output.stderr).unwrap();
    let assigned = |name: &str| {
        let prefix = format!("+ {name}=");
        trace
            .lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .unwrap_or_else(|| panic!("{host}: bootstrap assigns no {name}: {trace}"))
            .to_owned()
    };
    let version = assigned("version");
    assert!(
        trace.contains(&format!("cmake {version}: missing or stale in ")),
        "{host}: {trace}"
    );
    Some(Tool {
        version,
        executable: assigned("executable"),
    })
}

/// Expand the real receipt check without downloading or installing anything.
/// This reads the installer's pins and executable layout rather than copying
/// either authority into the test.
fn install_call(host: &str, tool: &str) -> Option<Tool> {
    let local = tempfile::tempdir().unwrap();
    let output = Command::new("cmake")
        .args(["--trace-expand", "--trace-format=json-v1"])
        .arg(format!("-DACACIA_LOCAL_HOST={host}"))
        .arg(format!("-DACACIA_LOCAL_TOOLS={tool}"))
        .args(["-DACACIA_LOCAL_CHECK_ONLY=ON", "-P"])
        .arg(root().join(".config/vendor/tools.cmake"))
        .env("ACACIA_LOCAL_ROOT", local.path().join("unfetched"))
        .output()
        .unwrap();
    assert!(!local.path().join("unfetched").exists());
    let calls = String::from_utf8(output.stderr)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|row| row["cmd"] == "acacia_local_ready")
        .collect::<Vec<_>>();
    if calls.is_empty() {
        assert!(output.status.success(), "{host}: {tool} failed before installation");
        return None;
    }
    assert_eq!(calls.len(), 1, "{host}: {tool}");
    let args = calls[0]["args"].as_array().unwrap();
    assert_eq!(args[0], tool);
    Some(Tool {
        version: args[1].as_str().unwrap().to_owned(),
        executable: args[3].as_str().unwrap().to_owned(),
    })
}

/// Tools that other local builds run and no recipe puts on the path.
const BUILD_ONLY_TOOLS: [&str; 1] = ["ninja"];

#[test]
fn local_paths_match_every_installed_tools_pin_and_executable_folder() {
    let defaults = defaults();
    let source = fs::read_to_string(root().join(".config/vendor/tools.cmake")).unwrap();
    let tools = cmake_list(&source, "ACACIA_LOCAL_ALL");
    for host in cmake_list(&source, "hosts") {
        let suffix = match host.split('-').next().unwrap() {
            "osx" => "MACOS",
            "linux" => "LINUX",
            "win" => "WINDOWS",
            other => panic!("no .env host for {other}"),
        };
        for purpose in ["PATH", "DOTNET_ROOT", "CHROME_FOR_TESTING_PATH"] {
            let key = format!("ACACIA_LOCAL_{purpose}_{suffix}");
            assert!(defaults.contains_key(&key), ".env is missing {key}");
        }
        if suffix == "MACOS" {
            for purpose in ["PKG_CONFIG", "PKG_CONFIG_PATH"] {
                let key = format!("ACACIA_LOCAL_{purpose}_{suffix}");
                assert!(defaults.contains_key(&key), ".env is missing {key}");
            }
        }
        if suffix == "LINUX" {
            for purpose in LINUX_PURPOSES {
                let key = format!("ACACIA_LOCAL_{purpose}_{suffix}");
                assert!(defaults.contains_key(&key), ".env is missing {key}");
            }
        }
        let mut installed = tools
            .iter()
            .filter_map(|tool| install_call(&host, tool).map(|call| (tool.as_str(), call)))
            .collect::<BTreeMap<_, _>>();
        if let Some(cmake) = bootstrap_cmake(&host) {
            installed.insert("cmake", cmake);
        }
        let mut declared = std::collections::BTreeSet::new();
        let mut on_path = std::collections::BTreeSet::new();
        for (key, value) in &defaults {
            if !key.starts_with("ACACIA_LOCAL_") || !key.ends_with(&format!("_{suffix}")) {
                continue;
            }
            for entry in value.split(':') {
                assert!(!entry.starts_with('/'), "{key}: {entry}");
                let mut parts = entry.splitn(3, '/');
                let tool = parts.next().unwrap();
                let version = parts.next().expect("tool/version/");
                let relative = parts.next().expect("tool/version/");
                let fallback;
                let call = if let Some(call) = installed.get(tool) {
                    call
                } else if host == "linux-arm64" && NOT_ON_LINUX_ARM64.contains(&tool) {
                    fallback = install_call("linux-x64", tool).unwrap();
                    &fallback
                } else {
                    panic!("{key}: {tool} is not installed on {host}");
                };
                assert_eq!(version, call.version, "{key}: pin drift");
                if key.starts_with("ACACIA_LOCAL_PATH_") {
                    let folder = call.executable.rsplit_once('/').map_or("", |(dir, _)| dir);
                    assert_eq!(relative, folder, "{key}: executable folder drift");
                    on_path.insert(tool);
                } else if key.starts_with("ACACIA_LOCAL_DOTNET_ROOT_") {
                    assert_eq!(tool, "dotnet");
                    assert!(relative.is_empty(), "{key}");
                } else if key.starts_with("ACACIA_LOCAL_CHROME_FOR_TESTING_PATH_") {
                    assert_eq!(tool, "chrome-for-testing");
                    assert_eq!(relative, call.executable, "{key}: executable drift");
                } else if key.starts_with("ACACIA_LOCAL_PKG_CONFIG_PATH_") {
                    assert_eq!(tool, "ffmpeg");
                    assert_eq!(relative, "lib/pkgconfig");
                } else if key.starts_with("ACACIA_LOCAL_LD_LIBRARY_PATH_") {
                    // Dev and test binaries load the pinned shared libraries
                    // from the one folder the install keeps them in.
                    assert_eq!(tool, "ffmpeg");
                    assert_eq!(relative, "lib");
                } else if key.starts_with("ACACIA_LOCAL_PKG_CONFIG_") {
                    assert_eq!(tool, "pkgconf");
                    assert_eq!(relative, call.executable, "{key}: executable drift");
                } else if key.starts_with("ACACIA_LOCAL_C_INCLUDE_PATH_") {
                    assert_eq!(tool, "valgrind");
                    assert_eq!(relative, "include");
                    assert_eq!(call.executable, "include/valgrind/callgrind.h");
                } else if key.starts_with("ACACIA_LOCAL_LIBCLANG_PATH_") {
                    // bindgen reads one folder, the one holding the library.
                    assert!(!value.contains(':'), "{key} names one folder");
                    assert_eq!(tool, "libclang");
                    assert_eq!(
                        format!("{relative}/libclang.so"),
                        call.executable,
                        "{key}: library drift"
                    );
                } else if key.starts_with("ACACIA_LOCAL_CLANG_RESOURCE_DIR_") {
                    // The folder libclang reads its builtin headers from.
                    assert!(!value.contains(':'), "{key} names one folder");
                    assert_eq!(tool, "libclang");
                    let major = version.split('.').next().unwrap();
                    assert_eq!(relative, format!("lib/clang/{major}"), "{key}: resource folder drift");
                } else if key.starts_with("ACACIA_LOCAL_ANDROID_HOME_") {
                    // The SDK root the Android build finds its NDK and platform in.
                    assert!(!value.contains(':'), "{key} names one folder");
                    assert_eq!(tool, "android-sdk-root");
                    assert!(relative.is_empty(), "{key}");
                    let ndk = call
                        .executable
                        .strip_prefix("ndk/")
                        .and_then(|rest| rest.split_once('/'));
                    assert!(
                        ndk.is_some_and(|(ndk, _)| version.ends_with(&format!("_ndk-{ndk}"))),
                        "{key}: NDK folder drift"
                    );
                } else if key.starts_with("ACACIA_LOCAL_JAVA_HOME_") {
                    // The JDK Gradle runs on, named by its home folder.
                    assert!(!value.contains(':'), "{key} names one folder");
                    assert_eq!(tool, "temurin");
                    assert!(relative.is_empty(), "{key}");
                    assert_eq!(call.executable, "bin/java", "{key}: JDK layout drift");
                } else if key.starts_with("ACACIA_LOCAL_GRADLE_USER_HOME_") {
                    // The home the Android wrapper finds its distribution in.
                    assert!(!value.contains(':'), "{key} names one folder");
                    assert_eq!(tool, "gradle");
                    assert!(relative.is_empty(), "{key}");
                    assert!(
                        call.executable.starts_with("wrapper/dists/")
                            && call.executable.ends_with(&format!("/gradle-{version}/bin/gradle")),
                        "{key}: wrapper layout drift"
                    );
                } else if key.starts_with("ACACIA_LOCAL_ANDROID_MAVEN_REPOSITORY_") {
                    // The Maven repository the Gradle home's init script resolves from.
                    assert!(!value.contains(':'), "{key} names one folder");
                    assert_eq!(tool, "android-gradle-plugin");
                    assert!(relative.is_empty(), "{key}");
                    let plugin = format!("com/android/tools/build/gradle/{version}/gradle-{version}.jar");
                    assert_eq!(call.executable, plugin, "{key}: repository layout drift");
                } else {
                    panic!("unknown local tool variable: {key}");
                }
                if installed.contains_key(tool) {
                    declared.insert(tool);
                }
            }
        }
        assert_eq!(
            declared,
            installed
                .keys()
                .copied()
                .filter(|tool| !BUILD_ONLY_TOOLS.contains(tool))
                .collect(),
            ".env must expose every tool tools.cmake installs on {host}"
        );
        for tool in installed
            .keys()
            .copied()
            .filter(|tool| !OFF_PATH.contains(tool) && !BUILD_ONLY_TOOLS.contains(tool))
        {
            assert!(on_path.contains(tool), ".env PATH must expose {tool} on {host}");
        }
    }
}

#[test]
fn secrets_example_declares_only_empty_repo_keys_outside_defaults() {
    let root = root();
    let tracked = Command::new("git")
        .args(["ls-files", "--error-unmatch", ".env.secrets.example"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(tracked.status.success());
    let defaults = defaults();
    let example = fs::read_to_string(root.join(".env.secrets.example")).unwrap();
    let mut keys = std::collections::BTreeSet::new();
    for line in example.lines().filter(|line| !line.starts_with('#')) {
        let (key, value) = line.split_once('=').expect("comment or KEY=");
        assert!(!key.is_empty());
        assert!(value.is_empty(), "{key} must never hold a value");
        assert!(keys.insert(key), "{key} is repeated");
        assert!(!defaults.contains_key(key), "{key} belongs only in secrets");
        let used = Command::new("git")
            .args([
                "grep",
                "-q",
                "-F",
                key,
                "--",
                "crates",
                ".config",
                "justfile",
                "containers",
            ])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(used.success(), "{key} has no reader in the repo");
    }
    assert!(!keys.is_empty());
}
