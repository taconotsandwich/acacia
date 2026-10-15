use super::*;

#[test]
fn resources_cannot_replace_generated_payloads_or_publish_a_broken_bundle() {
    for destination in [
        "data/runtime.bin",
        "data/catalog.bin",
        "scripts/GameAssembly.dll",
    ] {
        let project = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let executable = fake_linked_executable(project.path(), "linux", "game");
        let generated = executable.parent().unwrap().join(destination);
        std::fs::create_dir_all(generated.parent().unwrap()).unwrap();
        std::fs::write(&generated, "generated payload").unwrap();
        std::fs::write(project.path().join("replacement"), "user resource").unwrap();
        write_bundle_manifest(
            project.path(),
            &format!("[[bundle.resource]]\nsource='replacement'\ndestination='{destination}'\n"),
        );
        std::fs::create_dir(output.path().join("game")).unwrap();
        std::fs::write(output.path().join("game/previous"), "published").unwrap();
        let error = bundle_linux(output.path(), "game", &executable, None)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("generated") && error.contains("replacement"),
            "{error}"
        );
        assert_eq!(
            std::fs::read_to_string(output.path().join("game/previous")).unwrap(),
            "published"
        );
        assert!(!output.path().join("game").join(destination).exists());
    }
}
