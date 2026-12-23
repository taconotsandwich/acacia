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
fn write_web_bridge_artifacts_writes_generated_bridge_files_under_cache_dir() {
    let model = acacia_bindgen::ApiModel::load_workspace(&acacia_paths::engine_source_root()).unwrap();
    let expected_c = acacia_bindgen::emit_web_bridge::emitters::emit_web_bridge_c(&model);
    let expected_js = acacia_bindgen::emit_web_bridge::emitters::emit_web_bridge_js(&model);

    for testing in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let ctx = context(directory.path(), testing);
        let bridge_dir = ctx.paths.cache_dir().join("web-bridge");

        let (c_path, js_path, host_js_path, browser_exports_cs_path) = write_web_bridge_artifacts(&ctx).unwrap();

        assert_eq!(c_path, bridge_dir.join("acacia_web_bridge.c"));
        assert_eq!(js_path, bridge_dir.join("acacia_web_bridge.js"));
        assert_eq!(host_js_path, bridge_dir.join("acacia_web_host.js"));
        assert_eq!(browser_exports_cs_path, bridge_dir.join("AcaciaBrowserExports.g.cs"));
        assert_eq!(std::fs::read_to_string(&c_path).unwrap(), expected_c);
        assert_eq!(std::fs::read_to_string(&js_path).unwrap(), expected_js);
        assert_eq!(std::fs::read_to_string(&host_js_path).unwrap(), "export {};\n");
        assert_eq!(
            std::fs::read_to_string(&browser_exports_cs_path).unwrap(),
            emit_web_browser_exports_cs(testing),
        );
    }
}

#[test]
fn an_unchanged_bridge_file_is_not_written_again() {
    let directory = tempfile::tempdir().unwrap();
    let ctx = context(directory.path(), false);
    let (c_path, js_path, host_js_path, browser_exports_cs_path) = write_web_bridge_artifacts(&ctx).unwrap();
    let paths = [c_path, js_path, host_js_path, browser_exports_cs_path];
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    let set_old = |path: &Path| {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(old).unwrap();
    };
    let modified = |path: &Path| std::fs::metadata(path).unwrap().modified().unwrap();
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
