use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

use super::cli_support::acacia_bin;

const SDK_VERSION: &str = "10.0.405";
const COMPLETE_MARKER: &str = ".acacia-dotnet-sdk-complete";

fn isolated_cli_command(acacia_home: &Path) -> Command {
    let mut command = Command::new(acacia_bin());
    command
        .env("ACACIA_HOME", acacia_home)
        .env("CARGO_NET_OFFLINE", "true")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("DOTNET_ROOT")
        .env_remove("DOTNET_HOST_PATH")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn count_complete_markers(root: &Path) -> usize {
    if !root.exists() {
        return 0;
    }
    let mut total = 0_usize;
    let entries = fs::read_dir(root).unwrap_or_else(|e| panic!("read {}: {e}", root.display()));
    for entry in entries {
        let entry = entry.unwrap_or_else(|e| panic!("read dir entry in {}: {e}", root.display()));
        let path = entry.path();
        if path.is_dir() {
            total += count_complete_markers(&path);
        } else if path.file_name().and_then(|name| name.to_str()) == Some(COMPLETE_MARKER) {
            total += 1;
        }
    }
    total
}

fn assert_sdk_cache_empty(acacia_home: &Path) {
    let dotnet_cache = acacia_home.join("cache/toolchains/dotnet");
    if dotnet_cache.exists() {
        let count = fs::read_dir(&dotnet_cache)
            .unwrap_or_else(|e| panic!("read {}: {e}", dotnet_cache.display()))
            .count();
        assert_eq!(
            count,
            0,
            "expected empty Acacia SDK cache at {}, found {count} entries",
            dotnet_cache.display()
        );
    }
    let markers = count_complete_markers(acacia_home);
    assert_eq!(
        markers,
        0,
        "expected zero published SDK installations under {}, found {markers}",
        acacia_home.display()
    );
}

#[test]
fn new_csharp_package_pins_exact_acacia_sdk_without_downloading() {
    let stage = tempfile::tempdir().expect("create staging tempdir");
    let home = stage.path().join("acacia-home");
    let packages_parent = stage.path().join("packages");
    let package = packages_parent.join("managed-csharp-package");
    fs::create_dir_all(&home).expect("create acacia-home");
    fs::create_dir_all(&packages_parent).expect("create packages parent");
    assert_sdk_cache_empty(&home);

    let output: Output = isolated_cli_command(&home)
        .args(["pkg", "new"])
        .arg(&package)
        .output()
        .expect("spawn acacia pkg new");
    assert!(
        output.status.success(),
        "acacia pkg new failed ({}):\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let global_json_path = package.join("global.json");
    let raw =
        fs::read_to_string(&global_json_path).unwrap_or_else(|e| panic!("read {}: {e}", global_json_path.display()));
    let observed: serde_json::Value =
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {}: {e}", global_json_path.display()));
    let expected = serde_json::json!({
        "sdk": {
            "version": SDK_VERSION,
            "rollForward": "disable",
            "allowPrerelease": false
        },
        "msbuild-sdks": {
            "Acacia.Sdk": acacia_engine_identity::ENGINE_VERSION
        }
    });
    assert_eq!(observed, expected, "unexpected package global.json content");
    assert_sdk_cache_empty(&home);
}

#[cfg(all(feature = "build", feature = "scripting-rs"))]
mod rust_inert {
    use std::{fs, path::Path};

    use super::{acacia_bin, assert_sdk_cache_empty, isolated_cli_command};
    use crate::support;

    fn host_target() -> &'static str {
        match std::env::consts::OS {
            "linux" => "linux",
            "macos" => "macos",
            "windows" => "windows",
            other => panic!("no reviewed build target for host `{other}`"),
        }
    }

    fn make_project_asset_free(project: &Path) {
        for dir in [project.join("assets"), project.join("imports")] {
            fs::remove_dir_all(&dir).unwrap_or_else(|e| panic!("remove {}: {e}", dir.display()));
        }
        let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&project)).unwrap();
        let text =
            fs::read_to_string(&manifest_path).unwrap_or_else(|e| panic!("read {}: {e}", manifest_path.display()));
        let mut table: toml::Table = text
            .parse()
            .unwrap_or_else(|e| panic!("parse {}: {e}", manifest_path.display()));
        assert!(
            table.remove("build").is_some(),
            "expected [build] table in {}",
            manifest_path.display()
        );
        let serialized = toml::to_string_pretty(&table).expect("serialize <name>.acaprj");
        fs::write(&manifest_path, serialized).unwrap_or_else(|e| panic!("write {}: {e}", manifest_path.display()));
    }

    #[test]
    #[ignore = "scaffolds an asset-free Rust project and runs acacia build; run by fast.cli-managed-sdk"]
    fn rust_only_project_never_requests_or_provisions_managed_sdk() {
        support::stage_import_worker_beside(Path::new(acacia_bin()));

        let stage = tempfile::tempdir().expect("create staging tempdir");
        let home = stage.path().join("acacia-home");
        let projects_parent = stage.path().join("projects");
        let project = projects_parent.join("rust-only");
        fs::create_dir_all(&home).expect("create acacia-home");
        fs::create_dir_all(&projects_parent).expect("create projects parent");
        assert_sdk_cache_empty(&home);

        let scaffold = isolated_cli_command(&home)
            .arg("new")
            .arg(&project)
            .args(["--template", "sample-nostd-minimal", "--no-git"])
            .output()
            .expect("spawn acacia new");
        assert!(
            scaffold.status.success(),
            "acacia new failed ({}):\nstdout:\n{}\nstderr:\n{}",
            scaffold.status,
            String::from_utf8_lossy(&scaffold.stdout),
            String::from_utf8_lossy(&scaffold.stderr)
        );

        make_project_asset_free(&project);

        let build = isolated_cli_command(&home)
            .args(["build", "--project"])
            .arg(&project)
            .args(["--target", host_target(), "--profile", "dev"])
            .output()
            .expect("spawn acacia build");

        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&build.stdout),
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(
            combined.contains("no assets/ directory, committed an empty target manifest")
                && combined.contains("no .csproj found")
                && combined.contains("skipping"),
            "Rust-only build did not reach managed-source absence boundary:\n{combined}"
        );
        assert!(
            !project.join("global.json").exists(),
            "Rust-only project must not create global.json"
        );
        assert_sdk_cache_empty(&home);
    }
}
