use std::{error::Error, fs, path::Path, sync::Arc};

use super::*;
use crate::{WalkOptions, walk_files_ignoring};

fn write_file(path: &Path, contents: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

#[test]
fn empty_rules_ignore_nothing_and_report_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let rules = IgnoreRules::empty(temp.path(), ".acaciaignore");
    assert_eq!(rules.root(), temp.path());
    assert_eq!(rules.filename(), ".acaciaignore");
    assert!(rules.is_empty());
    assert!(!rules.is_ignored(Path::new("assets/hero.png"), false));
    assert!(!rules.is_ignored(&temp.path().join("assets/hero.png"), false));
    assert!(rules.is_ignore_file(Path::new(".acaciaignore")));
    assert!(rules.is_ignore_file(&temp.path().join("assets/.acaciaignore")));
    assert!(!rules.is_ignore_file(Path::new(".gitignore")));
    assert!(!rules.is_ignore_file(Path::new("/outside/.acaciaignore")));
}

#[test]
fn root_rules_handle_globs_directories_negation_and_ancestors() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write_file(
        &root.join(".acaciaignore"),
        concat!(
            "# comments and blanks\n\n",
            "*.psd\n!assets/keep.psd\n",
            "assets/raw/\n!assets/raw/cannot-reinclude.png\n",
            "assets/scratch/*\n!assets/scratch/keep.txt\n",
            "/top-only.txt\n",
        )
        .as_bytes(),
    );

    let rules = IgnoreRules::from_root(root, ".acaciaignore", &[]).unwrap();
    assert!(!rules.is_empty());
    assert!(!rules.is_ignored(root, true));
    assert!(!rules.is_ignored(Path::new(""), true));
    assert!(!rules.is_ignored(Path::new("../outside.psd"), false));

    // Wildcard + negation
    assert!(rules.is_ignored(Path::new("assets/art/hero.psd"), false));
    assert!(!rules.is_ignored(Path::new("assets/keep.psd"), false));
    assert!(rules.is_ignored(&root.join("assets/art/hero.psd"), false));
    assert!(!rules.is_ignored(&root.join("assets/keep.psd"), false));

    // Leading `./` relative path
    assert!(rules.is_ignored(Path::new("./assets/art/hero.psd"), false));

    // Excluded directory cannot have children re-included
    assert!(rules.is_ignored(Path::new("assets/raw"), true));
    assert!(!rules.is_ignored(Path::new("assets/raw"), false));
    assert!(rules.is_ignored(Path::new("assets/raw/cannot-reinclude.png"), false));
    assert!(rules.is_ignored(Path::new("assets/raw/nested/deep.png"), false));

    // Excluded children can be selectively re-included
    assert!(!rules.is_ignored(Path::new("assets/scratch"), true));
    assert!(rules.is_ignored(Path::new("assets/scratch/drop.txt"), false));
    assert!(!rules.is_ignored(Path::new("assets/scratch/keep.txt"), false));

    // Anchored pattern
    assert!(rules.is_ignored(Path::new("top-only.txt"), false));
    assert!(!rules.is_ignored(Path::new("sub/top-only.txt"), false));
}

#[test]
fn nested_ignore_files_override_parent_and_respect_excluded_dirs_and_skip_dirs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write_file(&root.join(".acaciaignore"), b"*.psd\nignored_dir/\n");
    write_file(&root.join("assets/.acaciaignore"), b"!hero.psd\n/local-only.txt\n");
    write_file(&root.join("ignored_dir/.acaciaignore"), b"!escaped.psd\n");
    write_file(&root.join("skipped/.acaciaignore"), b"*.png\n");
    write_file(&root.join(".hidden/.acaciaignore"), b"*.wav\n");

    let rules = IgnoreRules::from_root(root, ".acaciaignore", &["skipped"]).unwrap();

    // Nested negation overrides parent rule
    assert!(!rules.is_ignored(Path::new("assets/hero.psd"), false));
    assert!(rules.is_ignored(Path::new("other/hero.psd"), false));
    assert!(rules.is_ignored(Path::new("assets/local-only.txt"), false));
    assert!(!rules.is_ignored(Path::new("assets/sub/local-only.txt"), false));

    // Nested file inside ignored directory does not un-ignore its contents
    assert!(rules.is_ignored(Path::new("ignored_dir/escaped.psd"), false));

    // Skipped and hidden directories were not descended for ignore files
    assert!(!rules.is_ignored(Path::new("skipped/a.png"), false));
    assert!(!rules.is_ignored(Path::new(".hidden/a.wav"), false));
}

#[test]
fn invalid_pattern_returns_parse_rule_error() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let ignore_file = root.join(".acaciaignore");
    write_file(&ignore_file, b"[z-a]\n");

    let err = IgnoreRules::from_root(root, ".acaciaignore", &[]).unwrap_err();
    assert!(matches!(err, IgnoreError::ParseRule { ref path, .. } if path == &ignore_file));
    assert!(err.to_string().contains("invalid ignore rule"));
    assert!(err.source().is_none());
}

#[test]
fn missing_root_returns_read_dir_error() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");

    let err = IgnoreRules::from_root(&missing, ".acaciaignore", &[]).unwrap_err();
    assert!(matches!(err, IgnoreError::ReadDir { ref path, .. } if path == &missing));
    assert!(err.to_string().contains("failed to read directory"));
    assert!(err.source().is_some());
}

#[test]
fn walk_files_ignoring_prunes_ignored_directories_and_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write_file(&root.join(".acaciaignore"), b"*.psd\nassets/raw/\n");
    write_file(&root.join("assets/keep.png"), b"keep");
    write_file(&root.join("assets/drop.psd"), b"drop");
    write_file(&root.join("assets/raw/hidden.png"), b"raw");

    let rules = Arc::new(IgnoreRules::from_root(root, ".acaciaignore", &[]).unwrap());
    let walked = walk_files_ignoring(&root.join("assets"), WalkOptions::default(), rules, |_| false).unwrap();
    assert_eq!(walked, vec![root.join("assets/keep.png")]);
}

#[test]
fn walk_files_ignoring_returns_empty_when_walk_dir_itself_is_ignored() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write_file(&root.join(".acaciaignore"), b"assets/\n");
    write_file(&root.join("assets/keep.png"), b"keep");

    let rules = Arc::new(IgnoreRules::from_root(root, ".acaciaignore", &[]).unwrap());
    let walked = walk_files_ignoring(&root.join("assets"), WalkOptions::default(), rules, |_| false).unwrap();
    assert!(walked.is_empty());
}

#[cfg(unix)]
#[test]
fn symlinked_root_matches_both_raw_and_canonical_paths() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    let link = temp.path().join("link");
    write_file(&real.join(".acaciaignore"), b"*.psd\n");
    symlink(&real, &link).unwrap();

    let rules = IgnoreRules::from_root(&link, ".acaciaignore", &[]).unwrap();
    assert!(rules.is_ignored(&link.join("a.psd"), false));
    assert!(rules.is_ignored(&real.canonicalize().unwrap().join("a.psd"), false));
    assert!(rules.is_ignore_file(&real.canonicalize().unwrap().join(".acaciaignore")));
}
