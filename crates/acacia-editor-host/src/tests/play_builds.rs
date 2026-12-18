use crate::play_builds::check_play_builds;
use acacia_project::{manifest::ProjectManifest, native_plugins::play_image::ProjectPlayImage};

#[test]
fn prompt_preserves_the_reason_for_an_image_built_by_another_engine() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    let plugin = project.join("plugin");
    let api = project.join("script-api");
    let engine = project.join("engine");
    for directory in [
        plugin.join("src"),
        api.join("src"),
        api.join("script-rs/src"),
        engine.clone(),
    ] {
        std::fs::create_dir_all(directory).unwrap();
    }
    std::fs::write(project.join("acacia.toml"), "[project]\nname = \"prompt-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nsample = { path = \"plugin\", importers = false }\n").unwrap();
    std::fs::write(plugin.join("Cargo.toml"), "[package]\nname = \"sample-plugin\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\ncrate-type = [\"rlib\"]\n[dependencies]\nacacia = { path = \"../script-api\", features = [\"script\"] }\n").unwrap();
    std::fs::write(plugin.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        api.join("Cargo.toml"),
        "[package]\nname = \"acacia\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
         [dependencies]\nacacia-script-rs = { path = \"script-rs\", optional = true }\n\
         [features]\nscript = [\"dep:acacia-script-rs\"]\n",
    )
    .unwrap();
    std::fs::write(api.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        api.join("script-rs/Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(api.join("script-rs/src/lib.rs"), "").unwrap();
    acacia_project::cargo_workspace::write_default(&project, &["plugin", "script-api"]).unwrap();
    let identity = |commit: char| {
        serde_json::json!({
            "version": "0.1.0", "commit": commit.to_string().repeat(40), "dirty": false
        })
    };
    std::fs::write(engine.join("engine-build.json"), identity('b').to_string()).unwrap();
    let root = acacia_paths::project_cache_dir(&project).join("play");
    let directory = root.join("images/fixture");
    std::fs::create_dir_all(&directory).unwrap();
    for name in ["project-play", "scripts.json", "editor-declarations.json"] {
        std::fs::write(directory.join(name), "{}").unwrap();
    }
    let manifest = ProjectManifest::load(&project).unwrap();
    let descriptor = serde_json::json!({
        "input_fingerprint": ProjectPlayImage::fingerprint(&manifest).unwrap(),
        "executable": directory.join("project-play"),
        "manifest": directory.join("scripts.json"),
        "editor_declarations": directory.join("editor-declarations.json"),
        "project_root": project,
        "script_crates": [plugin],
        "engine_source": {"root": engine, "identity": identity('a')}
    });
    std::fs::write(root.join("current.json"), descriptor.to_string()).unwrap();

    let check = check_play_builds(&project);
    assert!(check.pending().native_plugins);
    let prompt = check.prompt().expect("an outdated image requires rebuilding");
    assert_eq!(prompt.title, "Rebuild Plugins");
    assert!(
        prompt.reason.contains("Native plugin 'sample-plugin'"),
        "{}",
        prompt.reason
    );
    assert!(
        prompt.reason.contains(&format!(
            "was built against engine 0.1.0 (aaaaaaaaaaaa) at {}, which is now 0.1.0 (bbbbbbbbbbbb); \
             rebuild the Play image",
            engine.display()
        )),
        "{}",
        prompt.reason
    );
    assert!(!prompt.reason.contains("not been built yet"), "{}", prompt.reason);
}
