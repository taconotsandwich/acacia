use super::*;

#[test]
fn detects_macho_magics() {
    assert!(is_macho_magic([0xCF, 0xFA, 0xED, 0xFE]));
    assert!(is_macho_magic([0xCA, 0xFE, 0xBA, 0xBE]));
    assert!(!is_macho_magic([b'M', b'Z', 0x90, 0x00]));
}

#[cfg(target_os = "macos")]
#[test]
fn macos_bundle_is_valid_after_resources_are_staged() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("main.c");
    let executable = temp.path().join("test-game");
    std::fs::write(&source, "int main(void) { return 0; }\n").unwrap();
    let status = std::process::Command::new("cc")
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .status()
        .unwrap();
    assert!(status.success());

    let linked = temp.path().join("linked");
    std::fs::create_dir_all(linked.join("data")).unwrap();
    std::fs::copy(&executable, linked.join("TestGame")).unwrap();
    std::fs::write(linked.join("data/catalog.bin"), "catalog").unwrap();

    let output = temp.path().join("bundle");
    bundle_macos(&output, "TestGame", &linked.join("TestGame")).unwrap();
    let app = output.join("TestGame.app");
    let verify = std::process::Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app)
        .status()
        .unwrap();
    assert!(verify.success());
}
