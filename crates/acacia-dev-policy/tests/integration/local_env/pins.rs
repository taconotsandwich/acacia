use std::{collections::BTreeMap, path::PathBuf};

use super::*;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn defaults() -> BTreeMap<String, String> {
    fs::read_to_string(root().join(".env"))
        .unwrap()
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (key, value) = line.split_once('=').expect("KEY=value");
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

fn cmake_list(source: &str, name: &str) -> Vec<String> {
    let prefix = format!("set({name} ");
    source
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .expect("installer's tool and host lists")
        .trim_end_matches(')')
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

struct Tool {
    version: String,
    executable: String,
}

fn bootstrap_cmake() -> Tool {
    let pins = fs::read_to_string(root().join(".config/dev-tools.toml")).unwrap();
    let version = pins
        .lines()
        .find_map(|line| {
            line.strip_prefix("cmake = \"")
                .and_then(|value| value.strip_suffix('"'))
        })
        .expect("bootstrap's CMake pin")
        .to_owned();
    let bootstrap = fs::read_to_string(root().join(".config/vendor/cmake.sh")).unwrap();
    let executable = bootstrap
        .lines()
        .find_map(|line| line.strip_prefix("executable="))
        .expect("bootstrap's executable layout")
        .to_owned();
    Tool {
        version,
        executable,
    }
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
        assert!(
            output.status.success(),
            "{host}: {tool} failed before installation"
        );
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
        let mut installed = tools
            .iter()
            .filter_map(|tool| install_call(&host, tool).map(|call| (tool.as_str(), call)))
            .collect::<BTreeMap<_, _>>();
        if suffix == "MACOS" {
            installed.insert("cmake", bootstrap_cmake());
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
                // Chrome for Testing has no Linux ARM64 archive. Its shared
                // Linux entry still names the right pin, but stays unfetched.
                let fallback;
                let call = if let Some(call) = installed.get(tool) {
                    call
                } else if host == "linux-arm64" && tool == "chrome-for-testing" {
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
                } else if key.starts_with("ACACIA_LOCAL_PKG_CONFIG_") {
                    assert_eq!(tool, "pkgconf");
                    assert_eq!(relative, call.executable, "{key}: executable drift");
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
            installed.keys().copied().collect(),
            ".env must expose every tool tools.cmake installs on {host}"
        );
        for tool in installed
            .keys()
            .copied()
            .filter(|tool| *tool != "chrome-for-testing")
        {
            assert!(
                on_path.contains(tool),
                ".env PATH must expose {tool} on {host}"
            );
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
