use super::*;

#[test]
fn native_plugin_staging_preserves_same_named_artifacts() {
    let dir = tempfile::tempdir().unwrap();
    let staging = dir.path().join("data");
    let first = dir.path().join("first/libnative.so");
    let second = dir.path().join("second/libnative.so");
    std::fs::create_dir_all(first.parent().unwrap()).unwrap();
    std::fs::create_dir_all(second.parent().unwrap()).unwrap();
    std::fs::write(&first, b"first implementation").unwrap();
    std::fs::write(&second, b"second implementation").unwrap();
    let first_path =
        native_plugins::stage_native_plugin_artifact(&first, &staging, "Math", "libnative.so")
            .unwrap();
    let second_path =
        native_plugins::stage_native_plugin_artifact(&second, &staging, "math", "libnative.so")
            .unwrap();
    assert_ne!(first_path.to_lowercase(), second_path.to_lowercase());
    assert_eq!(
        std::fs::read(staging.join(first_path)).unwrap(),
        b"first implementation"
    );
    assert_eq!(
        std::fs::read(staging.join(second_path)).unwrap(),
        b"second implementation"
    );
}
