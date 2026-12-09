use super::*;
use std::fs;

fn entry(package: &str, path: &str) -> Entry {
    Entry {
        package: package.to_string(),
        path: PathBuf::from(path),
        kind: Kind::Included,
    }
}

fn paths(paths: &[&str]) -> BTreeSet<PathBuf> {
    paths.iter().map(PathBuf::from).collect()
}

/// A root holding `files`, each empty.
fn tree(files: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().canonicalize().unwrap();
    for file in files {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    (temporary, root)
}

fn alpha() -> Vec<String> {
    vec!["alpha".to_string()]
}

#[test]
fn entries_skip_comments_and_keep_their_package_source_and_kind() {
    let text = "# header\n\nalpha\tsrc/a.rs\tincluded\nalpha\tsrc/b.rs\tgenerated\nbeta\tsrc/a.rs\tincluded\n";
    assert_eq!(
        parse(text).unwrap(),
        [
            entry("alpha", "src/a.rs"),
            Entry {
                package: "alpha".to_string(),
                path: PathBuf::from("src/b.rs"),
                kind: Kind::Generated,
            },
            entry("beta", "src/a.rs"),
        ]
    );
}

#[test]
fn an_entry_has_three_fields_with_no_spaces_around_them() {
    assert!(
        parse("alpha\tsrc/a.rs\n")
            .unwrap_err()
            .contains("line 1: expected a package, a source and a kind")
    );
    assert!(
        parse("alpha\tsrc/a.rs\tincluded\textra\n")
            .unwrap_err()
            .contains("line 1: expected a package, a source and a kind")
    );
    for line in [
        "alpha \tsrc/a.rs\tincluded",
        "alpha\t\tincluded",
        "alpha\tsrc/a.rs\t included",
    ] {
        assert!(
            parse(line)
                .unwrap_err()
                .contains("line 1: a field is empty or has spaces around it"),
            "{line}"
        );
    }
}

#[test]
fn a_source_is_a_relative_rust_file_spelled_with_forward_slashes() {
    for path in [
        "src/a.txt",
        "src\\a.rs",
        "/src/a.rs",
        "src//a.rs",
        "src/./a.rs",
        "src/../a.rs",
    ] {
        assert!(
            parse(&format!("alpha\t{path}\tincluded"))
                .unwrap_err()
                .contains("is not a `.rs` source relative to the workspace root"),
            "{path}"
        );
    }
}

#[test]
fn a_kind_is_included_or_generated() {
    assert!(
        parse("alpha\tsrc/a.rs\tvendored\n")
            .unwrap_err()
            .contains("line 1: unknown kind `vendored`; it is one of included, generated")
    );
}

#[test]
fn entries_are_sorted_by_package_then_source_and_listed_once() {
    for text in [
        "beta\tsrc/a.rs\tincluded\nalpha\tsrc/a.rs\tincluded\n",
        "alpha\tsrc/b.rs\tincluded\nalpha\tsrc/a.rs\tincluded\n",
        "alpha\tsrc/a.rs\tincluded\nalpha\tsrc/a.rs\tgenerated\n",
    ] {
        assert!(
            parse(text).unwrap_err().contains("line 2: entries are sorted"),
            "{text}"
        );
    }
}

#[test]
fn sources_sort_as_text_so_a_file_comes_before_its_folder() {
    parse("alpha\tsrc/a.rs\tincluded\nalpha\tsrc/a/b.rs\tincluded\n").unwrap();
    assert!(
        parse("alpha\tsrc/a/b.rs\tincluded\nalpha\tsrc/a.rs\tincluded\n")
            .unwrap_err()
            .contains("line 2: entries are sorted")
    );
}

#[test]
fn the_file_is_read_from_the_config_folder_and_named_in_its_errors() {
    let (_temporary, root) = tree(&[]);
    assert!(load(&root).unwrap_err().contains(".config/mutants-unlisted.tsv"));
    fs::create_dir(root.join(".config")).unwrap();
    fs::write(root.join(UNLISTED), "alpha\tsrc/a.rs\tincluded\n").unwrap();
    assert_eq!(load(&root).unwrap(), [entry("alpha", "src/a.rs")]);
    fs::write(root.join(UNLISTED), "alpha\n").unwrap();
    assert!(
        load(&root)
            .unwrap_err()
            .starts_with(".config/mutants-unlisted.tsv: line 1:")
    );
}

#[test]
fn every_production_source_cargo_mutants_lists_passes() {
    let (_temporary, root) = tree(&["src/lib.rs", "src/a.rs"]);
    let production = paths(&["src/lib.rs", "src/a.rs"]);
    judge(&root, &alpha(), &production, &production, &[]).unwrap();
}

#[test]
fn a_production_source_cargo_mutants_never_lists_is_refused_by_name() {
    let (_temporary, root) = tree(&["src/lib.rs", "src/included.rs"]);
    let error = judge(
        &root,
        &alpha(),
        &paths(&["src/lib.rs", "src/included.rs"]),
        &paths(&["src/lib.rs"]),
        &[],
    )
    .unwrap_err();
    assert!(error.contains("cargo-mutants never lists"), "{error}");
    assert!(error.contains("  src/included.rs"), "{error}");
    assert!(!error.contains("src/lib.rs"), "{error}");
}

#[test]
fn an_entry_of_the_package_admits_its_unlisted_source() {
    let (_temporary, root) = tree(&["src/lib.rs", "src/included.rs"]);
    judge(
        &root,
        &alpha(),
        &paths(&["src/lib.rs", "src/included.rs"]),
        &paths(&["src/lib.rs"]),
        &[entry("alpha", "src/included.rs")],
    )
    .unwrap();
}

#[test]
fn an_entry_of_another_package_admits_nothing() {
    let (_temporary, root) = tree(&["src/lib.rs", "src/included.rs"]);
    let error = judge(
        &root,
        &alpha(),
        &paths(&["src/lib.rs", "src/included.rs"]),
        &paths(&["src/lib.rs"]),
        &[entry("beta", "src/included.rs")],
    )
    .unwrap_err();
    assert!(error.contains("  src/included.rs"), "{error}");
}

#[test]
fn an_entry_cargo_mutants_lists_now_is_stale() {
    let (_temporary, root) = tree(&["src/lib.rs", "src/module.rs"]);
    let production = paths(&["src/lib.rs", "src/module.rs"]);
    let error = judge(
        &root,
        &alpha(),
        &production,
        &production,
        &[entry("alpha", "src/module.rs")],
    )
    .unwrap_err();
    assert!(error.contains("lists now, or that are gone; remove each"), "{error}");
    assert!(error.contains("  alpha\tsrc/module.rs"), "{error}");
}

#[test]
fn an_entry_whose_file_is_gone_is_stale() {
    let (_temporary, root) = tree(&["src/lib.rs"]);
    let error = judge(
        &root,
        &alpha(),
        &paths(&["src/lib.rs"]),
        &paths(&["src/lib.rs"]),
        &[entry("alpha", "src/removed.rs")],
    )
    .unwrap_err();
    assert!(error.contains("  alpha\tsrc/removed.rs"), "{error}");
}

#[test]
fn an_entry_the_host_does_not_compile_stays_while_its_file_exists() {
    let (_temporary, root) = tree(&["src/lib.rs", "src/apple.rs"]);
    judge(
        &root,
        &alpha(),
        &paths(&["src/lib.rs"]),
        &paths(&["src/lib.rs"]),
        &[entry("alpha", "src/apple.rs")],
    )
    .unwrap();
}

#[test]
fn entries_of_other_packages_wait_for_a_run_of_theirs() {
    let (_temporary, root) = tree(&["src/lib.rs"]);
    judge(
        &root,
        &alpha(),
        &paths(&["src/lib.rs"]),
        &paths(&["src/lib.rs"]),
        &[entry("beta", "src/removed.rs"), entry("beta", "src/lib.rs")],
    )
    .unwrap();
}

#[test]
fn the_listing_follows_modules_but_not_include_and_ignores_the_config() {
    let (_temporary, root) = tree(&[]);
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = 'unlisted-fixture'\nversion = '0.1.0'\nedition = '2021'\n[workspace]\n",
    )
    .unwrap();
    fs::write(
        root.join("src/lib.rs"),
        "mod module;\nmod alias;\ninclude!(\"included.rs\");\n",
    )
    .unwrap();
    fs::write(root.join("src/module.rs"), "pub fn module() -> u8 {\n    1\n}\n").unwrap();
    fs::create_dir(root.join("other")).unwrap();
    fs::write(
        root.join("src/alias.rs"),
        "#[path = \"../other/target.rs\"]\npub mod target;\n",
    )
    .unwrap();
    fs::write(root.join("other/target.rs"), "pub fn target() -> u8 {\n    2\n}\n").unwrap();
    fs::write(root.join("src/included.rs"), "pub fn included() -> u8 {\n    3\n}\n").unwrap();
    fs::write(root.join("mutants.toml"), "exclude_globs = [\"src/module.rs\"]\n").unwrap();

    assert_eq!(
        listed(&root, &["unlisted-fixture".to_string()]).unwrap(),
        paths(&["src/lib.rs", "src/module.rs", "src/alias.rs", "other/target.rs"])
    );
}

#[test]
fn a_listing_cargo_mutants_refuses_is_an_error() {
    let (_temporary, root) = tree(&["src/lib.rs"]);
    fs::write(root.join("Cargo.toml"), "[package]\nname = \n").unwrap();
    let error = listed(&root, &["unlisted-fixture".to_string()]).unwrap_err();
    assert!(error.starts_with("list mutation sources: "), "{error}");
}
