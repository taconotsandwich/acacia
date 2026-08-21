use super::*;

#[test]
fn resolve_sibling_on_macos_bundle_picks_the_cli() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("Acacia.app/Contents/MacOS");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("acacia"), b"launcher").unwrap();
    std::fs::write(dir.join("acacia-cli"), b"cli").unwrap();

    assert_eq!(
        resolve_sibling_cli_for_platform(&dir, CliPlatform::MacOs),
        Some(dir.join("acacia-cli"))
    );
}

#[test]
fn resolve_sibling_on_macos_dev_build_picks_acacia() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("target/debug");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("acacia"), b"cli").unwrap();
    std::fs::write(dir.join("acacia-cli"), b"bundle cli").unwrap();

    assert_eq!(
        resolve_sibling_cli_for_platform(&dir, CliPlatform::MacOs),
        Some(dir.join("acacia"))
    );
}

#[test]
fn resolve_sibling_on_macos_requires_an_app_ancestor() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("Acacia/Contents/MacOS");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("acacia"), b"cli").unwrap();
    std::fs::write(dir.join("acacia-cli"), b"bundle cli").unwrap();

    assert_eq!(
        resolve_sibling_cli_for_platform(&dir, CliPlatform::MacOs),
        Some(dir.join("acacia"))
    );
}

#[test]
fn resolve_sibling_on_linux_bin_picks_acacia() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("bin");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("acacia"), b"cli").unwrap();

    assert_eq!(
        resolve_sibling_cli_for_platform(&dir, CliPlatform::Other),
        Some(dir.join("acacia"))
    );
}

#[test]
fn resolve_sibling_declines_when_cli_is_absent() {
    let temp = tempfile::tempdir().unwrap();

    assert_eq!(
        resolve_sibling_cli_for_platform(temp.path(), CliPlatform::MacOs),
        None
    );
    assert_eq!(
        resolve_sibling_cli_for_platform(temp.path(), CliPlatform::Other),
        None
    );
}
