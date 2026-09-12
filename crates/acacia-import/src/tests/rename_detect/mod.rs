use super::*;
use acacia_asset::AssetRegistry;
use std::fs;

fn make_temp_dir() -> PathBuf {
    let id = acacia_core::AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-rename-test-{}", id));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn detects_rename_by_content_hash() {
    let asset_dir = make_temp_dir();

    let content = b"unique file content for rename test";
    let content_hash = acacia_asset::hash_bytes(content);

    // Register original path.
    let mut registry = AssetRegistry::new();
    let id = registry
        .register_authored_source("assets/original.txt", "acacia.loader.text")
        .unwrap();

    // Record the known hash for the source file.
    let mut known_hashes = HashMap::new();
    known_hashes.insert("assets/original.txt".to_string(), content_hash);

    // The original file is gone, but a renamed version exists.
    let renamed_path = asset_dir.join("moved/renamed.txt");
    fs::create_dir_all(renamed_path.parent().expect("parent")).expect("create moved/");
    fs::write(&renamed_path, content).expect("write renamed");

    let detector = RenameDetector::with_known_hashes(&registry, &asset_dir, &known_hashes);
    assert!(detector.has_missing());
    let _ = id;

    let renames = detector.detect_renames(&asset_dir).unwrap();
    assert_eq!(renames.len(), 1);
    assert_eq!(renames[0].0, id);
    assert_eq!(renames[0].1, "assets/original.txt");

    fs::remove_dir_all(&asset_dir).ok();
}

#[test]
fn no_false_positives_when_file_exists() {
    let asset_dir = make_temp_dir();

    let content = b"stable content";
    let content_hash = acacia_asset::hash_bytes(content);

    let mut registry = AssetRegistry::new();
    let _id = registry
        .register_authored_source("assets/stable.txt", "acacia.loader.text")
        .unwrap();

    // File exists at original path.
    fs::write(asset_dir.join("stable.txt"), content).expect("write stable");

    let mut known_hashes = HashMap::new();
    known_hashes.insert("assets/stable.txt".to_string(), content_hash);

    let detector = RenameDetector::with_known_hashes(&registry, &asset_dir, &known_hashes);
    // File exists, so it should not be in the missing set.
    assert!(!detector.has_missing());

    fs::remove_dir_all(&asset_dir).ok();
}

#[test]
fn equal_content_candidates_are_returned_in_path_component_order() -> std::io::Result<()> {
    let directory = tempfile::tempdir()?;
    let asset_dir = directory.path();
    let content = b"same content at several new paths";
    let mut registry = AssetRegistry::new();
    let id = registry
        .register_authored_source("assets/original.txt", "acacia.loader.text")
        .unwrap();
    let known_hashes = HashMap::from([(
        "assets/original.txt".to_owned(),
        acacia_asset::hash_bytes(content),
    )]);
    for name in ["z/last.txt", "a-b/file.txt", "a/file.txt"] {
        let path = asset_dir.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, content)?;
    }
    let detector = RenameDetector::with_known_hashes(&registry, asset_dir, &known_hashes);
    let expected: Vec<_> = ["a/file.txt", "a-b/file.txt", "z/last.txt"]
        .into_iter()
        .map(|name| (id, "assets/original.txt".to_owned(), asset_dir.join(name)))
        .collect();
    assert_eq!(detector.detect_renames(asset_dir)?, expected);
    assert_eq!(
        detector.detect_renames(asset_dir)?.first(),
        expected.first()
    );
    Ok(())
}
