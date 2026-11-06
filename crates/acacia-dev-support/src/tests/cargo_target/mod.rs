use super::*;

#[test]
fn the_target_folder_is_configured_relative_to_the_root_or_absolute() {
    let root = Path::new("/workspace");
    assert_eq!(
        configured_target_dir(root, None),
        Path::new("/workspace/target")
    );
    assert_eq!(
        configured_target_dir(root, Some(OsStr::new("shared"))),
        Path::new("/workspace/shared")
    );
    assert_eq!(
        configured_target_dir(root, Some(OsStr::new("/cache/target"))),
        Path::new("/cache/target")
    );
}
