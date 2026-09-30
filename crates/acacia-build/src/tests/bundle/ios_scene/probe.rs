use super::*;

// Opt-in packaging uses the production bundler rather than a hand-written
// plist. The caller builds acacia-winit's ios_scene_lifecycle staticlib first.
#[test]
#[ignore = "requires ACACIA_IOS_SCENE_PROBE_ARCHIVE and ACACIA_IOS_SCENE_PROBE_OUTPUT"]
fn package_ios_scene_lifecycle_probe() {
    let archive = std::path::PathBuf::from(
        std::env::var_os("ACACIA_IOS_SCENE_PROBE_ARCHIVE")
            .expect("path to built ios_scene_lifecycle staticlib"),
    );
    let output = std::path::PathBuf::from(
        std::env::var_os("ACACIA_IOS_SCENE_PROBE_OUTPUT")
            .expect("output directory for simulator QA"),
    );
    assert!(
        archive.is_file(),
        "probe archive does not exist: {}",
        archive.display()
    );
    let linked = tempfile::tempdir().unwrap();
    std::fs::copy(archive, linked.path().join("libacacia_runtime.a")).unwrap();
    std::fs::create_dir_all(linked.path().join("data")).unwrap();
    std::fs::create_dir_all(linked.path().join("scripts")).unwrap();
    for (name, project_tests) in [("player", false), ("tests", true)] {
        let output = output.join(name);
        bundle_ios(
            &output,
            "SceneProbe",
            linked.path(),
            linked.path(),
            &BundleSection::default(),
            TargetPlatform::IosSimulator,
            project_tests,
        )
        .unwrap();
        eprintln!(
            "Packaged simulator {name}: {}",
            output.join("SceneProbe-ios").display()
        );
    }
}
