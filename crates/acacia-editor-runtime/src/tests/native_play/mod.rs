use super::*;
use acacia_project::native_plugins::DeclaredNativePlugin;
use std::path::PathBuf;

/// The refusal an unbuilt native plugin produces is a cross-crate contract: the
/// editor shell answers it by offering to build the plugin instead of showing a
/// dead end, and it recognizes it as `PlayError::NativePluginNotBuilt`. What is
/// pinned here is the variant and the four things it must carry, because the
/// matching side (`acacia-editor-host/src/play_runtime.rs`) reads the
/// variant and the console reads the fields. No wording is involved on either
/// side, so rephrasing the message can no longer disable the recovery.
#[test]
fn an_unbuilt_plugin_is_refused_by_variant_naming_the_plugin_role_dylib_and_crate() {
    let plugin = ResolvedNativePlugin {
        declared: DeclaredNativePlugin {
            key: "ghost".to_owned(),
            package_name: "ghost".to_owned(),
            library_name: "ghost".to_owned(),
            crate_dir: PathBuf::from("/nonexistent/plugins/ghost"),
            cargo_manifest: toml::Value::Table(toml::Table::new()),
            features: Default::default(),
        },
        role: acacia_asset::RuntimeRole::Server,
        links_script_api: false,
        engine_root: acacia_paths::engine_source_root(),
        workspace_root: PathBuf::from("/nonexistent/plugins/ghost"),
        target_directory: PathBuf::from("/nonexistent/plugins/ghost/target"),
    };

    let error = load_and_wire(&mut App::new(), std::slice::from_ref(&plugin), &[])
        .expect_err("a plugin with no compiled dylib must be refused");

    match error {
        PlayError::NativePluginNotBuilt {
            plugin: refused,
            role,
            dylib,
            crate_dir,
        } => {
            assert_eq!(
                refused, plugin.declared.package_name,
                "the refusal must name the plugin package"
            );
            assert_eq!(role, plugin.role, "the refusal must name the role to build it for");
            assert_eq!(
                dylib,
                plugin.dylib_path(),
                "the refusal must name the path that was missing"
            );
            assert_eq!(
                crate_dir, plugin.declared.crate_dir,
                "the refusal must name the crate that builds it"
            );
        }
        other => panic!("an unbuilt plugin must be refused as NativePluginNotBuilt, got {other:?}"),
    }
}

/// The public header's C plugin, built for this machine as `project`'s
/// library for `c_plugin`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn build_c_plugin(project: &std::path::Path) -> PathBuf {
    let library = project.join("plugins").join(acacia_dylib::dylib_filename("c_plugin"));
    std::fs::create_dir_all(library.parent().unwrap()).unwrap();
    let dylib = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-dylib");
    let output = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-fvisibility=hidden", "-I"])
        .arg(dylib.join("include"))
        .arg(dylib.join("tests/fixtures/c-plugin/c_plugin.c"))
        .arg("-o")
        .arg(&library)
        .output()
        .expect("prebuilt plugin tests require cc");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    library
}

#[cfg(not(windows))]
fn write_project(project: &std::path::Path, entry: &str) {
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            "[project]\nname = \"prebuilt\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\n{entry}\n"
        ),
    )
    .unwrap();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_built_library_plays_under_its_key() {
    use acacia_project::native_plugins::TARGET_TRIPLE;

    let project = tempfile::tempdir().unwrap();
    build_c_plugin(project.path());
    write_project(
        project.path(),
        &format!(
            "c_plugin = {{ importers = false, library = {{ {TARGET_TRIPLE} = \"plugins/{}\" }} }}",
            acacia_dylib::dylib_filename("c_plugin")
        ),
    );
    let prebuilt = super::super::project_config::resolve_prebuilt_plugins(project.path()).unwrap();
    let mut app = App::new();

    load_and_wire(&mut app, &[], &prebuilt).unwrap();

    let exports = app
        .world
        .resource::<acacia_app::app::DylibRegistry>()
        .exports("c_plugin")
        .unwrap()
        .to_vec();
    assert!(exports.iter().any(|export| export == "c_add"), "{exports:?}");
    // Registered under its key, so a second plugin cannot take that name.
    assert!(matches!(
        app.load_dylib_plugin("c_plugin", &prebuilt[0].path),
        Err(acacia_dylib::DylibError::DuplicateName { name }) if name == "c_plugin"
    ));
}

#[cfg(not(windows))]
#[test]
fn a_library_missing_for_this_target_refuses_play_naming_the_plugin() {
    use acacia_project::native_plugins::TARGET_TRIPLE;

    let project = tempfile::tempdir().unwrap();
    write_project(
        project.path(),
        "c_plugin = { importers = false, library = { x86_64-pc-windows-msvc = \"plugins/c_plugin.dll\" } }",
    );

    let error = super::super::project_config::resolve_prebuilt_plugins(project.path())
        .expect_err("a library missing for this target must refuse Play")
        .to_string();

    assert!(error.contains("'c_plugin'"), "{error}");
    assert!(error.contains(TARGET_TRIPLE), "{error}");
}
