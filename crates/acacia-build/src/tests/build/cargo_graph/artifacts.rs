use super::*;
use crate::build::native_plugins::{
    acquire_native_plugin_build_lock, native_plugin_dylib_output_path,
};
use std::ffi::OsString;
use std::path::PathBuf;

#[test]
fn cargo_plugin_artifacts_follow_workspace_config_and_environment() {
    let host = TargetPlatform::detect_host();
    let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| OsString::from("rustc"));
    let version = Command::new(compiler).arg("-vV").output().unwrap();
    assert!(version.status.success());
    let version = String::from_utf8(version.stdout).unwrap();
    let triple = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .unwrap();
    for layout in ["workspace", "config", "absolute-env", "relative-env"] {
        let directory = tempfile::tempdir().unwrap();
        let context = build_context(directory.path());
        let workspace = directory.path().join("遊戲 workspace");
        let plugin = workspace.join("plugin");
        let cargo_home = directory.path().join("cargo-home");
        std::fs::create_dir_all(plugin.join("src")).unwrap();
        std::fs::create_dir_all(plugin.join(".cargo")).unwrap();
        std::fs::create_dir_all(&cargo_home).unwrap();
        std::fs::write(
            workspace.join("Cargo.toml"),
            "[workspace]\nmembers = [\"plugin\"]\nresolver = \"2\"\n",
        )
        .unwrap();
        std::fs::write(
            plugin.join("Cargo.toml"),
            "[package]\nname = \"artifact-probe\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[lib]\ncrate-type = [\"cdylib\"]\n",
        )
        .unwrap();
        std::fs::write(plugin.join("src/lib.rs"), "pub fn probe() -> u8 { 7 }\n").unwrap();
        if layout != "workspace" {
            std::fs::write(
                plugin.join(".cargo/config.toml"),
                "[build]\ntarget-dir = \"設定 output\"\n",
            )
            .unwrap();
        }
        let environment_target = match layout {
            "absolute-env" => Some(directory.path().join("絕對 output")),
            "relative-env" => Some(PathBuf::from("相對 output")),
            _ => None,
        };
        let expected = match layout {
            "workspace" => workspace.join("target"),
            "config" => plugin.join("設定 output"),
            "absolute-env" => directory.path().join("絕對 output"),
            "relative-env" => plugin.join("相對 output"),
            _ => unreachable!(),
        };
        let configure = |command: &mut Command| {
            command
                .env("CARGO_HOME", &cargo_home)
                .env_remove("CARGO_TARGET_DIR")
                .env_remove("CARGO_BUILD_TARGET_DIR");
            if let Some(target) = &environment_target {
                command.env("CARGO_TARGET_DIR", target);
            }
        };
        let manifest =
            toml::from_str(&std::fs::read_to_string(plugin.join("Cargo.toml")).unwrap()).unwrap();
        let plugin = cargo_path(&plugin).unwrap();
        let mut metadata_command = plugin_metadata_command(
            &super::super::super::workspace_root(),
            plugin,
            &manifest,
            &Default::default(),
            triple,
            false,
        )
        .unwrap();
        configure(&mut metadata_command);
        let target_directory = plugin_target_directory_from_command(
            &context,
            plugin,
            "artifact-probe",
            &mut metadata_command,
        )
        .unwrap();
        let _lock = acquire_native_plugin_build_lock(
            target_directory.as_std_path(),
            triple,
            "debug",
            None,
            &|| false,
        )
        .unwrap();
        assert_eq!(
            target_directory.canonicalize().unwrap(),
            expected.canonicalize().unwrap(),
            "layout {layout}"
        );
        assert!(
            expected
                .join(format!(".acacia-native-plugin-{triple}-debug.lock"))
                .is_file()
        );
        let mut build = cargo_command(&super::super::super::workspace_root()).unwrap();
        build
            .args(["build", "--offline", "--target", triple])
            .current_dir(plugin);
        configure(&mut build);
        let result = build.output().unwrap();
        assert!(
            result.status.success(),
            "layout {layout}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let artifact = native_plugin_dylib_output_path(
            &target_directory,
            "artifact-probe",
            host,
            triple,
            "debug",
        )
        .unwrap();
        assert!(artifact.is_file(), "layout {layout}: {artifact}");
        assert!(!plugin.join("target").exists(), "layout {layout}");
    }
}
