use super::*;
use crate::{
    build::context::TestBuildHost,
    platform::{BuildProfile, TargetPlatform},
};
use acacia_asset::RuntimeRole;
use std::path::Path;

fn context(project: &Path, testing: bool) -> BuildContext {
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"web-bridge\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut ctx = BuildContext::new(
        project,
        BuildProfile::Dev,
        TargetPlatform::Web,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    if testing {
        ctx.test_host = Some(TestBuildHost::Player);
    }
    ctx
}

#[test]
fn write_web_bridge_artifacts_writes_and_compiles_bridge_files_under_cache_dir() {
    let model = acacia_bindgen::ApiModel::load_workspace(&acacia_paths::engine_source_root()).unwrap();
    let expected_rust = acacia_bindgen::emit_web_bridge::emitters::emit_web_bridge_rust(&model);
    let expected_js = acacia_bindgen::emit_web_bridge::emitters::emit_web_bridge_js(&model);

    for testing in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let ctx = context(directory.path(), testing);
        let bridge_dir = ctx.paths.cache_dir().join("web-bridge");

        let artifacts = write_web_bridge_artifacts(&ctx).unwrap();

        assert_eq!(artifacts.object_path, bridge_dir.join("acacia_web_bridge.o"));
        assert_eq!(artifacts.js_library_path, bridge_dir.join("acacia_web_bridge.lib.js"));
        assert_eq!(artifacts.js_path, bridge_dir.join("acacia_web_bridge.js"));
        assert_eq!(artifacts.host_js_path, bridge_dir.join("acacia_web_host.js"));
        assert_eq!(
            artifacts.browser_exports_cs_path,
            bridge_dir.join("AcaciaBrowserExports.g.cs")
        );
        assert_eq!(
            std::fs::read_to_string(bridge_dir.join("acacia_web_bridge.rs")).unwrap(),
            expected_rust.rust_source
        );
        assert!(
            std::fs::read(&artifacts.object_path).unwrap().starts_with(b"\0asm"),
            "compiled bridge object must be a Wasm object"
        );
        assert_eq!(
            std::fs::read_to_string(&artifacts.js_library_path).unwrap(),
            expected_rust.js_library
        );
        assert_eq!(std::fs::read_to_string(&artifacts.js_path).unwrap(), expected_js);
        assert_eq!(
            std::fs::read_to_string(&artifacts.host_js_path).unwrap(),
            "export {};\n"
        );
        assert_eq!(
            std::fs::read_to_string(&artifacts.browser_exports_cs_path).unwrap(),
            emit_web_browser_exports_cs(testing),
        );
        assert_eq!(artifacts.emcc_exports, expected_rust.emcc_exported_functions(false));
    }
}

#[test]
fn an_unchanged_bridge_file_is_not_written_again() {
    let directory = tempfile::tempdir().unwrap();
    let ctx = context(directory.path(), false);
    let bridge_dir = ctx.paths.web_bridge_dir();
    let artifacts = write_web_bridge_artifacts(&ctx).unwrap();
    let first_object = std::fs::read(&artifacts.object_path).unwrap();
    let paths = [
        bridge_dir.join("acacia_web_bridge.rs"),
        artifacts.object_path.clone(),
        artifacts.js_library_path,
        artifacts.js_path,
        artifacts.host_js_path,
        artifacts.browser_exports_cs_path,
    ];
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    let set_old = |path: &Path| {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(old).unwrap();
    };
    let modified = |path: &Path| std::fs::metadata(path).unwrap().modified().unwrap();

    // Two compiles of the same source into distinct temp files must produce
    // byte-identical objects so write_if_different and BrowserPublishReceipt
    // see no change.
    for path in &paths {
        set_old(path);
    }
    write_web_bridge_artifacts(&ctx).unwrap();
    for path in &paths {
        assert_eq!(modified(path), old, "{}", path.display());
    }
    let recompiled = bridge_dir.join("acacia_web_bridge_second.o");
    compile_web_bridge_object(&ctx, &bridge_dir.join("acacia_web_bridge.rs"), &recompiled, false).unwrap();
    assert_eq!(std::fs::read(&recompiled).unwrap(), first_object);
    std::fs::remove_file(&recompiled).unwrap();

    for changed in 0..paths.len() {
        let expected = std::fs::read(&paths[changed]).unwrap();
        std::fs::write(&paths[changed], "changed").unwrap();
        for path in &paths {
            set_old(path);
        }
        write_web_bridge_artifacts(&ctx).unwrap();
        assert_eq!(std::fs::read(&paths[changed]).unwrap(), expected);
        for (index, path) in paths.iter().enumerate() {
            assert_eq!(modified(path) == old, index != changed, "{}", path.display());
        }
    }
}

#[test]
fn threaded_bridge_object_adds_cfg_and_recompiles_when_mode_changes() {
    let directory = tempfile::tempdir().unwrap();
    let ctx = context(directory.path(), false);
    let model = acacia_bindgen::ApiModel::load_workspace(&acacia_paths::engine_source_root()).unwrap();
    let rust_bridge = acacia_bindgen::emit_web_bridge::emitters::emit_web_bridge_rust(&model);
    let bridge_dir = ctx.paths.web_bridge_dir();
    let rs_path = bridge_dir.join("acacia_web_bridge.rs");
    let obj_path = bridge_dir.join("acacia_web_bridge.o");
    write_if_different(&rs_path, rust_bridge.rust_source.as_bytes()).unwrap();

    compile_web_bridge_object(&ctx, &rs_path, &obj_path, false).unwrap();
    let unthreaded = std::fs::read(&obj_path).unwrap();
    assert!(unthreaded.starts_with(b"\0asm"));

    compile_web_bridge_object(&ctx, &rs_path, &obj_path, true).unwrap();
    let threaded = std::fs::read(&obj_path).unwrap();
    assert!(threaded.starts_with(b"\0asm"));
    assert_ne!(unthreaded, threaded);
}
