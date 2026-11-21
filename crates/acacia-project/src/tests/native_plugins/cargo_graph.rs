use crate::manifest::ProjectManifest;
use crate::native_plugins::{NativePluginError, resolve_native_plugins_for_target};

#[cfg(unix)]
#[path = "cargo_graph/cancellation.rs"]
mod cancellation;

fn workspace(dependencies: &str) -> tempfile::TempDir {
    let directory = tempfile::Builder::new()
        .prefix(if cfg!(unix) {
            "遊戲\\workspace "
        } else {
            "遊戲 workspace "
        })
        .tempdir()
        .unwrap();
    for package in ["plugin", "scripts"] {
        std::fs::create_dir_all(directory.path().join(package).join("src")).unwrap();
        std::fs::write(directory.path().join(package).join("src/lib.rs"), "").unwrap();
    }
    std::fs::write(
        directory.path().join("Cargo.toml"),
        "[workspace]\nmembers = [\"plugin\", \"scripts\"]\nresolver = \"2\"\n\n[workspace.dependencies]\nscript-api = { package = \"acacia-script-rs\", path = \"scripts\" }\n",
    ).unwrap();
    std::fs::write(
        directory.path().join("scripts/Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        directory.path().join("plugin/Cargo.toml"),
        format!("[package]\nname = \"gameplay\"\nversion = \"0.0.0\"\nedition = \"2021\"\n{dependencies}"),
    ).unwrap();
    directory
}

fn classify(
    directory: &tempfile::TempDir,
    target: &str,
    server: bool,
) -> Result<bool, NativePluginError> {
    let manifest = ProjectManifest::from_toml(
        "[project]\nname = \"graph-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\ngame = { path = \"plugin\", importers = false }\n",
    ).unwrap();
    let plugins = resolve_native_plugins_for_target(
        directory.path(),
        &manifest,
        target,
        server,
        None,
        &|| false,
    )?;
    assert_eq!(
        plugins[0].workspace_root.canonicalize().unwrap(),
        directory.path().canonicalize().unwrap()
    );
    assert_eq!(
        plugins[0].workspace_root.file_name(),
        directory.path().file_name()
    );
    Ok(plugins[0].links_script_api)
}

#[cfg(unix)]
#[test]
fn non_utf8_cargo_manifests_are_rejected_without_running_cargo() {
    use std::os::unix::ffi::OsStringExt;

    let crate_dir = std::path::PathBuf::from(std::ffi::OsString::from_vec(
        b"workspace-\xff/plugin".to_vec(),
    ));
    let plugin = crate::native_plugins::ResolvedNativePlugin {
        key: "game".to_owned(),
        package_name: "gameplay".to_owned(),
        library_name: "gameplay".to_owned(),
        workspace_root: crate_dir.clone(),
        crate_dir,
        cargo_manifest: toml::Value::Table(Default::default()),
        links_script_api: false,
        features: Default::default(),
    };
    let error = super::resolve(
        std::path::Path::new("."),
        &plugin,
        "x86_64-unknown-linux-gnu",
        false,
        None,
        &|| false,
    )
    .unwrap_err();
    assert!(
        matches!(error, NativePluginError::ScriptDependencies { message, .. }
        if message.contains("Cargo manifest path is not UTF-8"))
    );
}

#[test]
fn workspace_inherited_alias_resolves_to_the_script_package() {
    let directory = workspace("[dependencies]\nscript-api.workspace = true\n");
    assert!(classify(&directory, "x86_64-unknown-linux-gnu", false).unwrap());
}

#[test]
fn canonical_plugin_paths_keep_implicitly_reached_workspace_members() {
    let directory = workspace("[dependencies]\nscript-api.workspace = true\n");
    std::fs::create_dir_all(directory.path().join("host/src")).unwrap();
    std::fs::write(directory.path().join("host/src/lib.rs"), "").unwrap();
    std::fs::write(
        directory.path().join("host/Cargo.toml"),
        "[package]\nname = \"host\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[dependencies]\ngameplay = { path = \"../plugin\" }\n",
    ).unwrap();
    std::fs::write(
        directory.path().join("Cargo.toml"),
        "[workspace]\nmembers = [\"host\", \"scripts\"]\nresolver = \"2\"\n[workspace.dependencies]\nscript-api = { package = \"acacia-script-rs\", path = \"scripts\" }\n",
    ).unwrap();
    assert!(classify(&directory, "x86_64-unknown-linux-gnu", false).unwrap());
}

#[test]
fn declared_plugin_features_control_inspection_and_play_dependencies() {
    let directory = workspace(
        "[dependencies]\nscript-api = { workspace = true, optional = true }\n[features]\ndefault = [\"scripts\"]\nscripts = [\"dep:script-api\"]\n",
    );
    for (defaults, features, expected_scripts) in [
        (true, "", true),
        (false, "", false),
        (false, "\"scripts\"", true),
    ] {
        let manifest = ProjectManifest::from_toml(&format!("[project]\nname = \"graph-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\ngame = {{ path = \"plugin\", importers = false, default-features = {defaults}, features = [{features}] }}\n")).unwrap();
        let plugins = resolve_native_plugins_for_target(
            directory.path(),
            &manifest,
            "x86_64-unknown-linux-gnu",
            false,
            None,
            &|| false,
        )
        .unwrap();
        assert_eq!(plugins[0].links_script_api, expected_scripts);
        let dependencies =
            crate::native_plugins::image_manifest::script_dependencies(&plugins, false, false)
                .unwrap();
        let dependency = &dependencies["project_script_0"];
        assert_eq!(
            dependency
                .get("default-features")
                .and_then(toml::Value::as_bool)
                .unwrap_or(true),
            defaults
        );
        assert_eq!(
            dependency
                .get("features")
                .and_then(toml::Value::as_array)
                .is_some_and(|features| features.contains(&"scripts".into())),
            !features.is_empty()
        );
    }
}

#[test]
fn renamed_script_dependency_respects_the_selected_platform() {
    let directory = workspace(
        "[target.'cfg(target_os = \"macos\")'.dependencies]\nscript-api.workspace = true\n",
    );
    assert!(classify(&directory, "aarch64-apple-darwin", false).unwrap());
    assert!(!classify(&directory, "x86_64-unknown-linux-gnu", false).unwrap());
}

#[test]
fn development_and_build_dependencies_do_not_register_scripts() {
    for kind in ["dev-dependencies", "build-dependencies"] {
        let directory = workspace(&format!("[{kind}]\nscript-api.workspace = true\n"));
        assert!(
            !classify(&directory, "x86_64-unknown-linux-gnu", false).unwrap(),
            "{kind}"
        );
    }
}

#[test]
fn optional_script_dependency_follows_the_server_features() {
    let directory = workspace(
        "[dependencies]\nscript-api = { workspace = true, optional = true }\n[features]\nserver = [\"dep:script-api\"]\n",
    );
    assert!(!classify(&directory, "x86_64-unknown-linux-gnu", false).unwrap());
    assert!(classify(&directory, "x86_64-unknown-linux-gnu", true).unwrap());
}

#[test]
fn unrelated_workspace_member_does_not_enable_optional_scripts() {
    let directory = workspace(
        "[dependencies]\nscript-api = { workspace = true, optional = true }\n[features]\nserver = [\"dep:script-api\"]\n",
    );
    std::fs::create_dir_all(directory.path().join("consumer/src")).unwrap();
    std::fs::write(directory.path().join("consumer/src/lib.rs"), "").unwrap();
    std::fs::write(
        directory.path().join("consumer/Cargo.toml"),
        "[package]\nname = \"consumer\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[dependencies]\ngameplay = { path = \"../plugin\", features = [\"server\"] }\n",
    ).unwrap();
    std::fs::write(
        directory.path().join("Cargo.toml"),
        "[workspace]\nmembers = [\"plugin\", \"scripts\", \"consumer\"]\nresolver = \"2\"\n\n[workspace.dependencies]\nscript-api = { package = \"acacia-script-rs\", path = \"scripts\" }\n",
    ).unwrap();
    assert!(!classify(&directory, "x86_64-unknown-linux-gnu", false).unwrap());
    assert!(classify(&directory, "x86_64-unknown-linux-gnu", true).unwrap());
}

#[test]
fn broken_dependency_resolution_is_reported_instead_of_classified() {
    let directory = workspace(
        "[dependencies]\nscript-api = { package = \"acacia-script-rs\", path = \"../missing\" }\n",
    );
    assert!(matches!(
        classify(&directory, "x86_64-unknown-linux-gnu", false),
        Err(NativePluginError::ScriptDependencies { .. })
    ));
}

#[test]
fn optional_test_api_is_selected_without_changing_shipping_classification() {
    let directory = workspace(
        "[dependencies]\nscript-api = { workspace = true, optional = true }\n[features]\nacacia-tests = [\"dep:script-api\"]\n",
    );
    let manifest = ProjectManifest::from_toml(
        "[project]\nname = \"test-only\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\ngame = { path = \"plugin\", importers = false }\n",
    ).unwrap();
    let plugins = resolve_native_plugins_for_target(
        directory.path(),
        &manifest,
        "x86_64-unknown-linux-gnu",
        false,
        None,
        &|| false,
    )
    .unwrap();
    let plugin = &plugins[0];
    assert!(!plugin.links_script_api);
    assert!(!plugin.needs_script_host(false));
    assert!(plugin.declares_test_feature());
    assert!(plugin.needs_script_host(true));

    let mut command = std::process::Command::new("cargo");
    command
        .args([
            "tree",
            "--package",
            "gameplay",
            "--features",
            "acacia-tests",
        ])
        .current_dir(directory.path());
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "resolve selected authored tests",
        Some(std::time::Instant::now() + std::time::Duration::from_secs(10)),
        &|| false,
    )
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("acacia-script-rs"));
    assert!(!classify(&directory, "x86_64-unknown-linux-gnu", false).unwrap());
}
