use acacia_asset::RuntimeRole;

use crate::manifest::ProjectManifest;
use crate::native_plugins::{
    NativePluginError, declared_native_plugins, resolve_host_native_plugins, resolve_native_plugins_for_target,
};

#[cfg(unix)]
#[path = "cargo_graph/cancellation.rs"]
mod cancellation;

/// The workspace dependency on the facade stub with its script API on.
const SCRIPT_API_DEPENDENCY: &str =
    "script-api = { package = \"acacia\", path = \"scripts\", features = [\"script\"] }";

/// A workspace of the plugin crate `gameplay`, declared with `dependencies`;
/// a stub of the facade, `acacia`, whose `script` feature pulls a stub of
/// `acacia-script-rs`; and the workspace dependency `script-api`, which names
/// the facade with that feature.
fn workspace(dependencies: &str) -> tempfile::TempDir {
    workspace_on("acacia", dependencies)
}

/// [`workspace`] with the stub `script-api` names called `script_api`: the
/// facade stub, or with `acacia-script-rs` the script crate itself.
fn workspace_on(script_api: &str, dependencies: &str) -> tempfile::TempDir {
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
    let (dependency, script_feature) = if script_api == "acacia" {
        std::fs::create_dir_all(directory.path().join("script-rs/src")).unwrap();
        std::fs::write(directory.path().join("script-rs/src/lib.rs"), "").unwrap();
        std::fs::write(
            directory.path().join("script-rs/Cargo.toml"),
            "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        (
            SCRIPT_API_DEPENDENCY.to_owned(),
            "[dependencies]\nacacia-script-rs = { path = \"../script-rs\", optional = true }\n\
             [features]\nscript = [\"dep:acacia-script-rs\"]\n",
        )
    } else {
        (
            format!("script-api = {{ package = \"{script_api}\", path = \"scripts\" }}"),
            "",
        )
    };
    std::fs::write(
        directory.path().join("Cargo.toml"),
        format!(
            "[workspace]\nmembers = [\"plugin\", \"scripts\"]\nresolver = \"2\"\n\n\
             [workspace.dependencies]\n{dependency}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        directory.path().join("scripts/Cargo.toml"),
        format!("[package]\nname = \"{script_api}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n{script_feature}"),
    )
    .unwrap();
    std::fs::write(
        directory.path().join("plugin/Cargo.toml"),
        format!("[package]\nname = \"gameplay\"\nversion = \"0.0.0\"\nedition = \"2021\"\n{dependencies}"),
    )
    .unwrap();
    directory
}

fn classify(directory: &tempfile::TempDir, target: &str, role: RuntimeRole) -> Result<bool, NativePluginError> {
    let manifest = ProjectManifest::from_toml(
        "[project]\nname = \"graph-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\ngame = { path = \"plugin\", importers = false }\n",
    ).unwrap();
    let plugins = resolve_native_plugins_for_target(directory.path(), &manifest, target, role, None, &|| false)?;
    assert_eq!(
        plugins[0].workspace_root.canonicalize().unwrap(),
        directory.path().canonicalize().unwrap()
    );
    assert_eq!(plugins[0].workspace_root.file_name(), directory.path().file_name());
    Ok(plugins[0].links_script_api)
}

#[cfg(unix)]
#[test]
fn non_utf8_cargo_manifests_are_rejected_without_running_cargo() {
    use std::os::unix::ffi::OsStringExt;

    let crate_dir = std::path::PathBuf::from(std::ffi::OsString::from_vec(b"workspace-\xff/plugin".to_vec()));
    let plugin = crate::native_plugins::DeclaredNativePlugin {
        key: "game".to_owned(),
        package_name: "gameplay".to_owned(),
        library_name: "gameplay".to_owned(),
        crate_dir,
        cargo_manifest: toml::Value::Table(Default::default()),
        features: Default::default(),
    };
    let error = super::resolve(
        std::path::Path::new("."),
        &plugin,
        "x86_64-unknown-linux-gnu",
        RuntimeRole::Client,
        None,
        &|| false,
    )
    .unwrap_err();
    assert!(matches!(error, NativePluginError::ScriptDependencies { message, .. }
        if message.contains("Cargo manifest path is not UTF-8")));
}

/// Resolve the plugin at `path`, asking Cargo for its metadata through a command
/// the test configures: the process environment is never read, so each test
/// states which of Cargo's target directory variables its Cargo sees.
fn resolve_gameplay(
    directory: &tempfile::TempDir,
    path: &str,
    configure: impl FnOnce(&mut std::process::Command),
) -> crate::native_plugins::ResolvedNativePlugin {
    let manifest = ProjectManifest::from_toml(&format!(
        "[project]\nname = \"graph-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n\
         [native_plugins]\ngame = {{ path = \"{path}\", importers = false }}\n"
    ))
    .unwrap();
    let declared = declared_native_plugins(directory.path(), &manifest, |_| true)
        .unwrap()
        .remove(0);
    let mut command = super::metadata_command(directory.path(), &declared).unwrap();
    command
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR");
    configure(&mut command);
    let graph = super::resolve_with(
        directory.path(),
        &declared,
        "x86_64-unknown-linux-gnu",
        RuntimeRole::Client,
        None,
        &|| false,
        || Ok(command),
    )
    .unwrap();
    crate::native_plugins::ResolvedNativePlugin {
        declared,
        workspace_root: graph.workspace_root.into_std_path_buf(),
        target_directory: graph.target_directory.into_std_path_buf(),
        role: RuntimeRole::Client,
        links_script_api: graph.scripts,
        engine_root: graph.engine_root,
    }
}

fn debug_dylib(target_directory: &std::path::Path) -> std::path::PathBuf {
    target_directory
        .join("debug")
        .join(acacia_dylib::dylib_filename("gameplay"))
}

#[test]
fn a_workspace_member_plugin_builds_into_the_workspace_target_directory() {
    let directory = workspace("");
    let root = directory.path().canonicalize().unwrap();
    let plugin = resolve_gameplay(&directory, "plugin", |_| {});
    assert_eq!(plugin.target_directory, root.join("target"));
    assert_eq!(plugin.dylib_path(), debug_dylib(&root.join("target")));
}

#[test]
fn a_standalone_plugin_builds_into_its_own_target_directory() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(directory.path().join("src")).unwrap();
    std::fs::write(directory.path().join("src/lib.rs"), "").unwrap();
    std::fs::write(
        directory.path().join("Cargo.toml"),
        "[workspace]\n\n[package]\nname = \"gameplay\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let root = directory.path().canonicalize().unwrap();
    let plugin = resolve_gameplay(&directory, ".", |_| {});
    assert_eq!(plugin.target_directory, root.join("target"));
    assert_eq!(plugin.dylib_path(), debug_dylib(&root.join("target")));
}

#[test]
fn a_configured_target_directory_holds_the_plugin_dylib() {
    let directory = workspace("");
    std::fs::create_dir_all(directory.path().join(".cargo")).unwrap();
    std::fs::write(
        directory.path().join(".cargo/config.toml"),
        "[build]\ntarget-dir = \"out/artifacts\"\n",
    )
    .unwrap();
    let root = directory.path().canonicalize().unwrap();
    let plugin = resolve_gameplay(&directory, "plugin", |_| {});
    assert_eq!(plugin.target_directory, root.join("out/artifacts"));
    assert_eq!(plugin.dylib_path(), debug_dylib(&root.join("out/artifacts")));
}

#[test]
fn the_target_directory_variable_overrides_the_configured_one() {
    let directory = workspace("");
    std::fs::create_dir_all(directory.path().join(".cargo")).unwrap();
    std::fs::write(
        directory.path().join(".cargo/config.toml"),
        "[build]\ntarget-dir = \"out/artifacts\"\n",
    )
    .unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let plugin = resolve_gameplay(&directory, "plugin", |command| {
        command.env("CARGO_TARGET_DIR", elsewhere.path());
    });
    let expected = elsewhere.path().canonicalize().unwrap();
    assert_eq!(plugin.target_directory.canonicalize().unwrap(), expected);
    assert_eq!(
        plugin.dylib_path().parent().unwrap().parent().unwrap(),
        plugin.target_directory
    );
}

/// Cargo writes the library where `dylib_path` says, for each way of moving the
/// target directory.
#[test]
fn the_resolved_dylib_path_is_where_cargo_builds_the_library() {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    for layout in ["workspace", "config", "variable"] {
        let directory = workspace("[lib]\ncrate-type = [\"cdylib\"]\n");
        let variable = tempfile::tempdir().unwrap();
        if layout == "config" {
            std::fs::create_dir_all(directory.path().join(".cargo")).unwrap();
            std::fs::write(
                directory.path().join(".cargo/config.toml"),
                "[build]\ntarget-dir = \"設定 output\"\n",
            )
            .unwrap();
        }
        let configure = |command: &mut std::process::Command| {
            command.env_remove("CARGO_TARGET_DIR");
            if layout == "variable" {
                command.env("CARGO_TARGET_DIR", variable.path());
            }
        };
        let plugin = resolve_gameplay(&directory, "plugin", configure);
        let mut build = std::process::Command::new(&cargo);
        build
            .args(["build", "--offline"])
            .current_dir(directory.path().join("plugin"));
        configure(&mut build);
        let output = build.output().unwrap();
        assert!(
            output.status.success(),
            "{layout}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            plugin.dylib_path().is_file(),
            "{layout}: {}",
            plugin.dylib_path().display()
        );
    }
}

#[test]
fn workspace_inherited_alias_resolves_to_the_script_package() {
    let directory = workspace("[dependencies]\nscript-api.workspace = true\n");
    assert!(classify(&directory, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap());
}

#[test]
fn the_facade_links_the_script_api_only_with_its_script_feature() {
    let without = workspace("[dependencies]\nacacia = { path = \"../scripts\" }\n");
    assert!(!classify(&without, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap());
    let with = workspace("[dependencies]\nacacia = { path = \"../scripts\", features = [\"script\"] }\n");
    assert!(classify(&with, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap());
}

/// Cargo turns the facade's `script` on for the whole graph when any crate in
/// it does; the plugin links the script API only when it is the one.
#[test]
fn only_the_plugin_turning_on_the_facade_script_feature_links_the_script_api() {
    let through_helper =
        workspace("[dependencies]\nacacia = { path = \"../scripts\" }\nhelper = { path = \"../helper\" }\n");
    std::fs::create_dir_all(through_helper.path().join("helper/src")).unwrap();
    std::fs::write(through_helper.path().join("helper/src/lib.rs"), "").unwrap();
    std::fs::write(
        through_helper.path().join("helper/Cargo.toml"),
        "[package]\nname = \"helper\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
         [dependencies]\nacacia = { path = \"../scripts\", features = [\"script\"] }\n",
    )
    .unwrap();
    assert!(!classify(&through_helper, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap());

    let through_own_feature = workspace(
        "[dependencies]\ngame-api = { package = \"acacia\", path = \"../scripts\", optional = true }\n\
         [features]\ndefault = [\"scripts\"]\nscripts = [\"dep:game-api\", \"game-api?/script\"]\n",
    );
    assert!(classify(&through_own_feature, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap());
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
        format!("[workspace]\nmembers = [\"host\", \"scripts\"]\nresolver = \"2\"\n[workspace.dependencies]\n{SCRIPT_API_DEPENDENCY}\n"),
    ).unwrap();
    assert!(classify(&directory, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap());
}

#[test]
fn declared_plugin_features_control_inspection_and_play_dependencies() {
    let directory = workspace(
        "[dependencies]\nscript-api = { workspace = true, optional = true }\n[features]\ndefault = [\"scripts\"]\nscripts = [\"dep:script-api\"]\n",
    );
    for (defaults, features, expected_scripts) in [(true, "", true), (false, "", false), (false, "\"scripts\"", true)] {
        let manifest = ProjectManifest::from_toml(&format!("[project]\nname = \"graph-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\ngame = {{ path = \"plugin\", importers = false, default-features = {defaults}, features = [{features}] }}\n")).unwrap();
        let plugins = resolve_native_plugins_for_target(
            directory.path(),
            &manifest,
            "x86_64-unknown-linux-gnu",
            RuntimeRole::Client,
            None,
            &|| false,
        )
        .unwrap();
        assert_eq!(plugins[0].links_script_api, expected_scripts);
        let dependencies = crate::native_plugins::image_manifest::script_dependencies(
            &plugins,
            RuntimeRole::Client,
            crate::native_plugins::play_image::ProjectTestImage::None,
        )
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
    let directory = workspace("[target.'cfg(target_os = \"macos\")'.dependencies]\nscript-api.workspace = true\n");
    assert!(classify(&directory, "aarch64-apple-darwin", RuntimeRole::Client).unwrap());
    assert!(!classify(&directory, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap());
}

#[test]
fn development_and_build_dependencies_do_not_register_scripts() {
    for kind in ["dev-dependencies", "build-dependencies"] {
        let directory = workspace(&format!("[{kind}]\nscript-api.workspace = true\n"));
        assert!(
            !classify(&directory, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap(),
            "{kind}"
        );
    }
}

#[test]
fn optional_script_dependency_follows_the_server_features() {
    let directory = workspace(
        "[dependencies]\nscript-api = { workspace = true, optional = true }\n[features]\nserver = [\"dep:script-api\"]\n",
    );
    assert!(!classify(&directory, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap());
    assert!(classify(&directory, "x86_64-unknown-linux-gnu", RuntimeRole::Server).unwrap());
}

#[test]
fn host_resolution_reads_the_script_dependency_of_the_role_it_is_asked_for() {
    let directory = workspace(
        "[dependencies]\nscript-api = { workspace = true, optional = true }\n\
         [features]\nserver = [\"dep:script-api\"]\n",
    );
    let manifest = ProjectManifest::from_toml(
        "[project]\nname = \"graph-test\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = []\n\
         [native_plugins]\ngame = { path = \"plugin\", importers = false }\n",
    )
    .unwrap();
    let links_scripts = |role| {
        resolve_host_native_plugins(directory.path(), &manifest, role, None, &|| false).unwrap()[0].links_script_api
    };

    assert!(!links_scripts(RuntimeRole::Client));
    assert!(links_scripts(RuntimeRole::Server));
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
        format!("[workspace]\nmembers = [\"plugin\", \"scripts\", \"consumer\"]\nresolver = \"2\"\n\n[workspace.dependencies]\n{SCRIPT_API_DEPENDENCY}\n"),
    ).unwrap();
    assert!(!classify(&directory, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap());
    assert!(classify(&directory, "x86_64-unknown-linux-gnu", RuntimeRole::Server).unwrap());
}

#[test]
fn broken_dependency_resolution_is_reported_instead_of_classified() {
    let directory = workspace("[dependencies]\nscript-api = { package = \"acacia\", path = \"../missing\" }\n");
    assert!(matches!(
        classify(&directory, "x86_64-unknown-linux-gnu", RuntimeRole::Client),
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
        RuntimeRole::Client,
        None,
        &|| false,
    )
    .unwrap();
    let plugin = &plugins[0];
    assert!(!plugin.links_script_api);
    assert!(!plugin.needs_script_host(false));
    assert!(plugin.declared.declares_test_feature());
    assert!(plugin.needs_script_host(true));

    let mut command = std::process::Command::new("cargo");
    command
        .args(["tree", "--package", "gameplay", "--features", "acacia-tests"])
        .current_dir(directory.path());
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "resolve selected authored tests",
        Some(std::time::Instant::now() + std::time::Duration::from_secs(10)),
        &|| false,
    )
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("acacia v0.0.0"));
    assert!(!classify(&directory, "x86_64-unknown-linux-gnu", RuntimeRole::Client).unwrap());
}

#[test]
fn a_tool_plugin_on_the_script_crate_links_the_script_api() {
    let directory = workspace_on("acacia-script-rs", "[dependencies]\nscript-api.workspace = true\n");
    let manifest = ProjectManifest::from_toml(
        "[project]\nname = \"graph-tool\"\nkind = \"tool\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\n\
         enabled = []\n[native_plugins]\ngame = { path = \"plugin\", importers = false }\n",
    )
    .unwrap();
    let plugins = resolve_native_plugins_for_target(
        directory.path(),
        &manifest,
        "x86_64-unknown-linux-gnu",
        RuntimeRole::Client,
        None,
        &|| false,
    )
    .unwrap();
    assert!(plugins[0].links_script_api);
}
