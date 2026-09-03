use super::*;

fn plugin() -> EmbeddedNativePlugin {
    EmbeddedNativePlugin {
        key: "ticker".to_string(),
        package_name: "ticker-package".to_string(),
        library_name: "ticker_runtime".to_string(),
        crate_dir: PathBuf::from("/tmp/ticker"),
        carries_rust_scripts: true,
        server_feature: true,
    }
}

#[test]
fn embedded_host_layout_tracks_the_build_std_target_requirement() {
    let host_target_dir = Path::new("/project/build/runtime-host/target");
    let target_triple = "aarch64-apple-darwin";
    let release = BuildReleaseSection::default();
    let uses_host_default_layout =
        cargo_uses_host_default_layout(true, BuildProfile::Release, &release);
    let layout = embedded_host_cargo_layout(
        host_target_dir,
        target_triple,
        "release",
        uses_host_default_layout,
    );

    assert!(uses_host_default_layout);
    assert_eq!(layout.cargo_artifact_dir, host_target_dir.join("release"));
    assert_eq!(layout.target_args, None);

    let release = BuildReleaseSection {
        build_std: true,
        ..BuildReleaseSection::default()
    };
    let uses_host_default_layout =
        cargo_uses_host_default_layout(true, BuildProfile::Release, &release);
    let layout = embedded_host_cargo_layout(
        host_target_dir,
        target_triple,
        "release",
        uses_host_default_layout,
    );

    assert!(!uses_host_default_layout);
    assert_eq!(
        layout.cargo_artifact_dir,
        host_target_dir.join(target_triple).join("release")
    );
    assert_eq!(layout.target_args, Some(["--target", target_triple]));
}

#[test]
fn windowed_main_calls_run_native() {
    let rs = render_host_main_rs(&plugin(), &["acacia-window".to_string()], false);
    assert!(rs.contains("extern crate ticker_runtime;"));
    assert!(rs.contains("run_native()"));
    assert!(!rs.contains("run_headless_once()"));
    assert!(!rs.contains("_ACACIA_EMBEDDED_PLUGIN_ANCHORS"));
}

#[test]
fn headless_main_calls_run_headless_once() {
    let rs = render_host_main_rs(&plugin(), &["acacia-core".to_string()], false);
    assert!(rs.contains("run_headless_once()"));
    assert!(!rs.contains("run_native()"));
}

#[test]
fn server_main_runs_the_dedicated_server_loop() {
    let rs = render_host_main_rs(&plugin(), &["server".to_string()], true);
    assert!(rs.contains("run_server()"));
    assert!(!rs.contains("run_headless_once()"));
    assert!(!rs.contains("run_native()"));
}

#[test]
fn cargo_toml_pins_plugin_and_runtime_paths() {
    let toml = render_host_cargo_toml(
        Path::new("/engine/crates/acacia-runtime"),
        &plugin(),
        &["acacia-core".to_string(), "scripting-rs".to_string()],
        &BuildReleaseSection::default(),
        BuildHostKind::Std,
        false,
    );
    assert!(toml.contains("name = \"acacia-runtime\""));
    assert!(toml.contains("path = \"/engine/crates/acacia-runtime\""));
    assert!(toml.contains("ticker-package = { path = \"/tmp/ticker\" }"));
    assert!(!toml.contains("acacia-script-rs ="));
    assert!(toml.contains("\"scripting-rs\""));
    assert!(toml.contains("[profile.release]"));
    assert!(!toml.contains("[profile.dist]"));
}

/// The host graph's profile tables are the `release_profile` emission for
/// the same knobs — verbatim, for default and overridden configs alike —
/// so the generated workspace can never drift from the main graph.
#[test]
fn host_profiles_are_the_shared_emission_for_the_same_config() {
    use acacia_project::manifest::{Lto, OptLevel, StripMode};

    let overridden = BuildReleaseSection {
        opt_level: OptLevel::O3,
        lto: Lto::Thin,
        strip: StripMode::None,
        ..BuildReleaseSection::default()
    };
    for release in [BuildReleaseSection::default(), overridden] {
        let toml = render_host_cargo_toml(
            Path::new("/engine/crates/acacia-runtime"),
            &plugin(),
            &["acacia-core".to_string()],
            &release,
            BuildHostKind::Std,
            false,
        );
        assert!(
            toml.ends_with(&release_profile_tables_toml(&release)),
            "host manifest must end with the shared profile emission:\n{toml}"
        );
    }
}

/// For default knobs, the generated host `[profile.release]` (including
/// the hot-path package pins) is value-identical to the engine workspace's
/// own `[profile.release]`, so the embedded graph and an ordinary workspace
/// build resolve the same profile.
#[test]
fn default_host_profiles_match_the_engine_workspace_release_profile() {
    let host = render_host_cargo_toml(
        Path::new("/engine/crates/acacia-runtime"),
        &plugin(),
        &["acacia-core".to_string()],
        &BuildReleaseSection::default(),
        BuildHostKind::Std,
        false,
    );
    let host: toml::Value = toml::from_str(&host).expect("generated manifest parses");
    let workspace_raw = std::fs::read_to_string(workspace_root().join("Cargo.toml"))
        .expect("engine workspace Cargo.toml is readable");
    let workspace: toml::Value =
        toml::from_str(&workspace_raw).expect("engine workspace Cargo.toml parses");
    let release_table = |manifest: &toml::Value| {
        manifest
            .get("profile")
            .and_then(|profile| profile.get("release"))
            .cloned()
            .expect("[profile.release] present")
    };
    assert_eq!(release_table(&host), release_table(&workspace));
}

#[test]
fn server_plugin_dependency_is_exact() {
    let toml = render_host_cargo_toml(
        Path::new("/engine/crates/acacia-runtime"),
        &plugin(),
        &["server".to_string()],
        &BuildReleaseSection::default(),
        BuildHostKind::Std,
        true,
    );
    assert!(toml.contains(
        "ticker-package = { path = \"/tmp/ticker\", default-features = false, features = [\"server\"] }"
    ));
}

/// The rendered host no longer roots any plugin symbol, so it no longer varies
/// with the plugin's script payload: a script-bearing plugin and a plain one
/// render byte-identical `main.rs`, and neither declares a plugin ABI entry
/// point (the `extern "C"` block the anchors needed is gone with them).
#[test]
fn script_and_plain_plugins_render_the_same_host_main() {
    let features = ["acacia-core".to_string()];
    let with_scripts = render_host_main_rs(&plugin(), &features, false);
    let mut plain = plugin();
    plain.carries_rust_scripts = false;
    let without_scripts = render_host_main_rs(&plain, &features, false);

    assert_eq!(with_scripts, without_scripts);
    assert!(with_scripts.contains("extern crate ticker_runtime;"));
    assert!(!with_scripts.contains("_ACACIA_EMBEDDED_PLUGIN_ANCHORS"));
    assert!(!with_scripts.contains("extern \"C\""));
}
