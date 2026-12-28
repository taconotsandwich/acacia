use std::{fs, path::Path};

use tempfile::TempDir;

use super::*;

fn write(path: &Path, contents: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

#[test]
fn missing_acaciaignore_loads_as_empty_rule_set() {
    let project = TempDir::new().unwrap();
    let ignore = ProjectIgnore::load(project.path()).unwrap();
    assert!(ignore.is_empty());
    assert!(!ignore.is_ignored_relative("assets/hero.png", false));
    assert!(ignore.is_ignore_file(&project.path().join(".acaciaignore")));
    assert!(!ignore.is_ignore_file(&project.path().join("acacia.toml")));
}

#[test]
fn loads_root_and_nested_acaciaignore_and_skips_generated_dirs() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    write(&root.join(".acaciaignore"), b"*.psd\nassets/wip/\n");
    write(&root.join("assets/.acaciaignore"), b"!keep.psd\n");
    write(&root.join("builds/.acaciaignore"), b"*.png\n");
    write(&root.join("caches/.acaciaignore"), b"*.png\n");
    write(&root.join("target/.acaciaignore"), b"*.png\n");

    let ignore = ProjectIgnore::load(root).unwrap();
    assert!(!ignore.is_empty());
    assert!(ignore.is_ignored_relative("assets/art/hero.psd", false));
    assert!(!ignore.is_ignored_relative("assets/keep.psd", false));
    assert!(ignore.is_ignored_relative("assets/wip/draft.png", false));
    assert!(ignore.is_ignored(&root.join("assets/wip"), true));
    assert!(!ignore.is_ignored_relative("builds/out.png", false));
    assert!(!ignore.is_ignored_relative("caches/out.png", false));
    assert!(!ignore.is_ignored_relative("target/out.png", false));
    assert_eq!(ignore.rules().filename(), ACACIA_IGNORE_FILE);
}

#[test]
fn empty_constructor_ignores_nothing() {
    let project = TempDir::new().unwrap();
    let ignore = ProjectIgnore::empty(project.path());
    assert!(ignore.is_empty());
    assert!(!ignore.is_ignored_relative("assets/anything.psd", false));
}

#[test]
fn invalid_acaciaignore_pattern_returns_error() {
    let project = TempDir::new().unwrap();
    write(&project.path().join(".acaciaignore"), b"[z-a]\n");

    let error = ProjectIgnore::load(project.path()).unwrap_err();
    assert!(matches!(error, IgnoreError::ParseRule { .. }));
}
