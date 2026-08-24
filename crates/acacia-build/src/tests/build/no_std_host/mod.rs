use super::*;
use acacia_engine_packages::resolve_engine_packages;

fn plugin() -> EmbeddedNativePlugin {
    EmbeddedNativePlugin {
        key: "scripts".to_string(),
        package_name: "game-scripts".to_string(),
        library_name: "game_scripts".to_string(),
        crate_dir: PathBuf::from("/project/game-scripts"),
        carries_rust_scripts: true,
        server_feature: false,
    }
}

fn desktop_spec(plugin: Option<EmbeddedNativePlugin>) -> NoStdHostSpec {
    NoStdHostSpec {
        shape: NoStdHostShape::DesktopShell,
        plugin,
        acacia_boot_dir: PathBuf::from("/engine/crates/acacia-boot"),
        triple: "aarch64-apple-darwin".to_string(),
        release: BuildReleaseSection::default(),
        heap_bytes: 8 * 1024 * 1024,
        features: vec!["desktop".to_string(), "tracing-max-off".to_string()],
    }
}

#[test]
fn desktop_shell_cargo_toml_links_boot_and_plugin_without_the_std_runtime() {
    let manifest = render::cargo_toml(&desktop_spec(Some(plugin())));

    assert!(manifest.contains("name = \"acacia-runtime-host\""));
    assert!(manifest.contains("name = \"acacia-runtime\""));
    assert!(manifest.contains(
        "acacia-boot = { path = \"/engine/crates/acacia-boot\", default-features = false, features = [\"desktop\", \"tracing-max-off\"] }"
    ));
    assert!(manifest
        .contains("game-scripts = { path = \"/project/game-scripts\", default-features = false }"));
    assert!(!manifest.contains("acacia-runtime ="));
    assert!(!manifest.contains("build ="));
}

#[test]
fn desktop_shell_main_is_no_std_no_main_and_calls_the_plugin_directly() {
    let main = render::main_rs(Some(&plugin()));

    assert!(main.starts_with("#![no_std]\n#![no_main]\n"));
    assert!(main.contains("extern crate game_scripts;"));
    assert!(main.contains("game_scripts::_acacia_scripts()"));
    assert!(main.contains("acacia_boot::shell_libc::run(argc, argv)"));
}

#[test]
fn host_without_scripts_returns_a_null_manifest() {
    let main = render::main_rs(None);

    assert!(!main.contains("extern crate game_scripts;"));
    assert!(main.contains("core::ptr::null()"));
}

#[test]
fn no_std_features_reject_std_only_packages() {
    let packages = resolve_engine_packages(["acacia-script-cs"]).unwrap();
    let error = no_std_host_cargo_features(&packages, NoStdHostShape::DesktopShell, "handheld")
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "host profile 'handheld' is no-std and cannot link engine package 'acacia-script-cs'; no_std hosts ship nodes, settings and Rust scripts only"
    );
}

#[test]
fn no_std_features_map_script_rs_and_shape() {
    let packages = resolve_engine_packages(["acacia-script-rs"]).unwrap();

    assert_eq!(
        no_std_host_cargo_features(&packages, NoStdHostShape::DesktopShell, "handheld").unwrap(),
        ["desktop", "tracing-max-off"]
    );
    assert_eq!(
        no_std_host_cargo_features(&packages, NoStdHostShape::BareStaticlib, "handheld").unwrap(),
        ["bare", "tracing-max-off"]
    );
}

#[test]
fn generated_no_std_crate_has_no_build_script() {
    let temp = tempfile::tempdir().unwrap();
    let host_dir = temp.path().join("runtime-host");
    std::fs::create_dir_all(&host_dir).unwrap();
    std::fs::write(host_dir.join("build.rs"), "fn main() {}\n").unwrap();

    generate_no_std_host_crate(&desktop_spec(None), &host_dir).unwrap();

    assert!(host_dir.join("Cargo.toml").is_file());
    assert!(host_dir.join("src/main.rs").is_file());
    assert!(!host_dir.join("build.rs").exists());
}
