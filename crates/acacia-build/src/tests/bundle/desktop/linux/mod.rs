use super::*;

#[test]
fn annotation_cleanup_preserves_executable_loading_and_debug_info() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("fixture.c");
    let binary = temp.path().join("fixture");
    std::fs::write(&source, "int main(void) { return 0; }\n").unwrap();
    assert!(
        Command::new("cc")
            .arg("-g")
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .status()
            .unwrap()
            .success()
    );
    let before = std::fs::metadata(&binary).unwrap().len();
    strip_annotations(
        &binary,
        &format!("{}-unknown-linux-gnu", std::env::consts::ARCH),
    )
    .unwrap();
    assert!(std::fs::metadata(&binary).unwrap().len() < before);
    assert!(Command::new(&binary).status().unwrap().success());
    let sections = Command::new("readelf")
        .arg("-SW")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(sections.status.success());
    let sections = String::from_utf8(sections.stdout).unwrap();
    assert!(sections.contains(".debug_info"));
    for section in [".comment", ".annobin.notes", ".gnu.build.attributes"] {
        assert!(!sections.contains(section));
    }
}
